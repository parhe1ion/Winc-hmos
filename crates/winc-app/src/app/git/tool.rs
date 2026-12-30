//! 后台任务共用的 Git 程序、运行环境和仓库访问检查。

use super::{App, Git, Unavailable, UserEvent};
use std::sync::{Arc, Mutex, PoisonError};
use winc_editor::shell::Shell;

/// 界面线程与各后台任务共用的 [`Git`]。
///
/// 第一个找到 `git` 的任务写入结果，之后的任务直接使用；未找到时不写入，由下一个任务重新查找
/// （用户可能刚安装 `git`）。每个 [`Git`] 各自记录仓库的信任状态，共用同一个实例才能使用户对
/// 仓库配置的信任决定在各任务之间一致。
#[derive(Debug, Clone, Default)]
pub(crate) struct SharedGit(Arc<Mutex<Option<Git>>>);

impl SharedGit {
    /// 返回已找到的 `git`；尚未查找或未找到时返回 `None`。
    pub(crate) fn get(&self) -> Option<Git> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// 返回共用的 `git`，尚未找到时就地查找并写入；两个任务同时找到时保留先写入的结果。
    ///
    /// 第一次查找需要等待读取用户 shell 的环境，因此只在后台线程上调用。
    pub(in crate::app) fn resolve(
        &self,
        shell: &Shell,
        program: Option<&str>,
    ) -> Result<Git, Unavailable> {
        if let Some(git) = self.get() {
            return Ok(git);
        }
        let found = match Git::find_with(shell, program) {
            // Windows 上安装 `git` 会改动系统记录的 `PATH`，有变化时再找一次。
            Err(Unavailable::NotInstalled) if cfg!(windows) && shell.refresh_path() => {
                Git::find_with(shell, program)?
            }
            found => found?,
        };
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(slot.get_or_insert(found).clone())
    }

    /// 记录已找到的 `git`，之后不再查找。
    pub(in crate::app) fn keep(&self, git: Git) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(git);
    }
}

impl App {
    /// 在后台执行一项 Git 任务，完成后以 `done` 唤醒界面线程接收结果。
    ///
    /// 线程的启动与唤醒见 [`App::spawn_blocking_then`]。
    ///
    /// `work` 收到共用的 `git`（尚未找到时在后台查找，找不到时为原因）。`work` 运行 `git` 并等待
    /// 其结束（拉取、推送等待网络，提交等待钩子），因此使用单独的线程，不占用共用的线程池；
    /// 各 Git 功能的后台任务都由此启动。
    pub(in crate::app) fn spawn_git(
        &mut self,
        done: UserEvent,
        work: impl FnOnce(Result<Git, Unavailable>) + Send + 'static,
    ) {
        let resolve = self.git_resolver();
        self.spawn_blocking_then(done, move || work(resolve()));
    }

    // 各种后台任务共用配置快照的构造和解析逻辑。
    #[inline(never)]
    fn git_resolver(&self) -> impl FnOnce() -> Result<Git, Unavailable> + Send + use<> {
        let (tool, shell) = (self.git.tool.clone(), self.format.formatter.shell().clone());
        let program = self.config.git_path.clone();
        // 后台任务执行时，工作树的 gitdir 或 commondir 可能已经换了位置。
        let active = self
            .git
            .root
            .as_ref()
            .filter(|path| self.is_embedded() && !winc_backend::is_remote(path))
            .map(|path| (path.clone(), self.repository_check()));
        // 共用的 `git` 只在这里取得：是否信任所有仓库、是否借用本机的提交者身份由各副本共用。
        let trust_all = self.config.git_trust_all_repositories == Some(true);
        let identity = self.config.remote_git_identity == Some(true);
        #[inline(never)]
        move || {
            let git = tool.resolve(&shell, program.as_deref())?;
            if let Some((path, check)) = active
                && check(&path).is_err()
            {
                return Err(Unavailable::RepositoryAccess);
            }
            git.trust_all(trust_all);
            git.borrow_identity(identity);
            Ok(git)
        }
    }
}
