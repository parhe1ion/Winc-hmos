//! 系统选择器返回的路径和当前进程获准访问的本机范围。

use super::*;
use std::io;
use std::sync::Arc;

/// 系统需要弹出的文件选择器。
pub enum FilePanel {
    /// 选择一个文件。
    File,
    /// 选择一个目录。
    Folder,
    /// 另存为，附带建议的文件名。
    Save(String),
}

#[derive(Default)]
pub(super) struct Access {
    files: Vec<PathBuf>,
    roots: Vec<PathBuf>,
    active: Arc<()>,
}

impl Host {
    pub(in crate::app) fn pick(&mut self, kind: Pick, panel: FilePanel) {
        if self.picker.is_none() {
            self.picker = Some(kind);
            self.panel = Some(panel);
        }
    }

    /// 仅按选择器登记的目录判断范围，供表单展示使用，不访问磁盘。
    pub(in crate::app) fn covers_folder(&self, path: &Path) -> bool {
        Self::covered(&self.files.roots, path)
    }

    fn covered(roots: &[PathBuf], path: &Path) -> bool {
        path.is_absolute()
            && !winc_backend::is_remote(path)
            && !path
                .components()
                .any(|part| part == std::path::Component::ParentDir)
            && roots.iter().any(|root| path.starts_with(root))
    }

    /// 后台任务只使用排队时已有的目录授权。撤销授权后，旧任务也不能继续使用。
    pub(in crate::app) fn authorized_roots(&self) -> impl Fn(&Path) -> bool + Send + Sync + use<> {
        let active = Arc::downgrade(&self.files.active);
        let roots = self.files.roots.clone();
        move |path| active.upgrade().is_some() && Self::covered(&roots, path)
    }

    /// 授权目录中克隆出的仓库也可以直接打开。单文件授权不授予父目录访问权。
    pub(in crate::app) fn permits_folder(&self, path: &Path) -> bool {
        self.covers_folder(path) && Self::direct_path(path, false) && winc_backend::fs::is_dir(path)
    }

    /// 目录授权不延伸到链接指向的目标。文件可能已在另一个进程中被替换。
    pub(in crate::app) fn permits(&self, path: &Path, create: bool) -> bool {
        let file = path.is_absolute()
            && !winc_backend::is_remote(path)
            && self.files.files.iter().any(|p| p == path);
        (file || self.covers_folder(path)) && Self::direct_path(path, create)
    }

    /// 排队的任务只持有授权的弱引用。执行前重新检查授权和目标，包含新建目录的父目录。
    pub(in crate::app) fn folder_check(
        &self,
        path: &Path,
        create: bool,
    ) -> impl FnOnce() -> bool + Send + use<> {
        let authorized = self.authorized_roots();
        let path = path.to_owned();
        move || authorized(&path) && Self::direct_path(&path, create)
    }

    fn direct_path(path: &Path, create: bool) -> bool {
        let real =
            |p: &Path| winc_config::files::canonicalize(p).is_ok_and(|resolved| resolved == p);
        real(path)
            || (create
                && winc_backend::fs::symlink_metadata(path)
                    .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
                && path.file_name().is_some()
                && path.parent().is_some_and(real))
    }

    pub(in crate::app) fn authorize(&mut self, path: &Path, directory: bool) {
        let paths = if directory {
            &mut self.files.roots
        } else {
            &mut self.files.files
        };
        if !paths.iter().any(|p| p == path) {
            paths.push(path.to_path_buf());
        }
    }
}

impl Embedded {
    /// 登记由系统选择器授予或重新激活的文件或目录。
    pub fn authorize(&mut self, path: &Path, directory: bool) {
        if let Some(host) = &mut self.app.host {
            host.authorize(path, directory);
        }
    }

    /// 取出下一次系统文件选择请求，等待 `picked` 交回结果。
    pub fn file_panel(&mut self) -> Option<FilePanel> {
        self.app.host.as_mut()?.panel.take()
    }

    /// 交回选择器返回的授权路径。取消时传入空值，保留原工作区。
    ///
    /// # Errors
    ///
    /// 路径失效、未获授权或打开目录失败时返回错误。
    pub fn picked(&mut self, path: Option<PathBuf>) -> io::Result<()> {
        let Some(host) = &mut self.app.host else {
            return Ok(());
        };
        let Some(pick) = host.picker.take() else {
            return Ok(());
        };
        host.panel = None;
        if let Some(path) = &path {
            if matches!(pick, Pick::OpenFolder | Pick::FolderOf(_)) {
                return self.folder(path);
            }
            let permitted = if pick.chooses_folder() {
                host.permits_folder(path)
            } else {
                host.permits(path, pick.saves_file())
            };
            if !permitted {
                self.app.on_picked(pick, None);
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            if matches!(pick, Pick::Open) {
                self.app.open_path(path);
                return Ok(());
            }
        }
        self.app.on_picked(pick, path);
        Ok(())
    }

    /// 载入已通过系统授权的工作目录。
    ///
    /// # Errors
    ///
    /// 缺少目录授权，或目录在授权后已失效时返回错误。
    pub fn folder(&mut self, path: &Path) -> io::Result<()> {
        if !self
            .app
            .host
            .as_ref()
            .is_some_and(|host| host.permits_folder(path))
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if self.app.editor.root().is_some_and(winc_backend::is_remote)
            || self.app.has_local_terminal()
        {
            self.app.switch_folder(path);
        } else {
            self.app.open_authorized_folder(path)?;
        }
        self.app.request_redraw();
        Ok(())
    }

    /// 结束本机授权前关闭已保存的本机文件、释放项目索引并清除本机历史。保留草稿和远程工作区。
    pub fn forget(&mut self) -> bool {
        if self.app.has_local_terminal() {
            return false;
        }
        let mut files = Vec::new();
        for doc in &self.app.editor.documents {
            if doc.path.as_deref().is_some_and(winc_backend::is_remote) {
                continue;
            }
            if self.app.saving(doc.id) || doc.path.is_some() && doc.is_dirty() {
                return false;
            }
            if doc.path.is_some() {
                files.push(doc.id);
            }
        }
        self.forget_ssh_identities();
        self.app.forget_local_lsp_approvals();
        self.app.cancel_local_clone();
        self.app.close_documents(&files);
        if !self.app.editor.root().is_some_and(winc_backend::is_remote) {
            self.app.close_folder_now();
        }
        self.app
            .history
            .files
            .retain(|p| winc_backend::is_remote(p));
        self.app
            .state
            .places
            .retain(|(p, _)| winc_backend::is_remote(p));
        self.app
            .state
            .sessions
            .retain(|s| winc_backend::is_remote(&s.folder));
        self.app.state.standalone = None;
        if let Some(host) = &mut self.app.host {
            host.files = Access::default();
        }
        true
    }

    /// 在后台保存或当前标签尚未读完时返回真。
    pub fn busy(&self) -> bool {
        let editor = &self.app.editor;
        editor.active().is_some_and(|d| d.is_pending())
            || editor.documents.iter().any(|d| self.app.saving(d.id))
    }

    /// 在应用切入后台前等待已提交的保存任务。
    pub fn wait_for_saves(&mut self) {
        self.app.wait_for_saves();
    }
}

impl Embedded {
    /// 交由桌面保存对话框确认退出。如果勾选了保留草稿，宿主在关闭窗口前完成持久化。
    pub fn quit(&mut self) {
        if !self.app.closing.quit_requested {
            self.app.ask_quit();
        }
    }

    /// 用户已同意关闭，且此后没有新的修改。
    pub fn can_quit(&self) -> bool {
        self.app.window.hidden
            || self.app.closing.quit_requested
                && self.app.closing.approved == self.app.unsaved_on_quit()
    }

    /// 用户明确放弃了这份未保存的修改。退出时不保留它的草稿。
    pub fn discarded(&self, id: DocumentId) -> bool {
        self.app.closing.quit_requested
            && self.app.closing.approved.iter().any(|(doc, _)| *doc == id)
    }
}

#[cfg(all(test, unix))]
mod tests;
