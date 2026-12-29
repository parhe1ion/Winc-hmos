//! 系统选择器授权的工作区。文件树、快速打开和项目搜索使用同一份项目规则。

use std::sync::{Arc, Weak};

use winc_config::{Config, project_config_path};
use winc_search::{DEFAULT_EXCLUDE, Rules};

use super::*;

/// 队列中的目录和文件可能已经被替换成符号链接，在执行读取的线程上重新检查。
pub(in crate::workspace) fn direct_path(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).is_ok_and(|relative| {
        relative
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
    }) && winc_config::files::canonicalize(path).is_ok_and(|real| real == path)
}

pub(super) struct Project {
    root: Arc<PathBuf>,
    rules: Rules,
}

/// 只有工作区持有项目。关闭工作区后，排队中的读取和预览不再拥有访问权。
#[derive(Debug)]
pub(super) struct Access(Option<Weak<Project>>);

impl Missing {
    pub(super) fn access(&self) -> Access {
        Access(self.project.as_ref().map(Arc::downgrade))
    }
}

impl Access {
    fn project(&self) -> io::Result<Option<Arc<Project>>> {
        self.0
            .as_ref()
            .map(|entry| {
                entry
                    .upgrade()
                    .ok_or_else(|| io::ErrorKind::PermissionDenied.into())
            })
            .transpose()
    }

    pub(super) fn permits(&self, path: &Path) -> bool {
        self.project()
            .is_ok_and(|scope| scope.is_none_or(|project| direct_path(&project.root, path)))
    }

    pub(super) fn require(&self, path: &Path) -> io::Result<()> {
        if self.permits(path) {
            return Ok(());
        }
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            t!("workspace-file-authorization"),
        ))
    }

    /// 新建时允许一次给出多级目录。对已存在的部分逐级检查，遇到失效链接也不能继续创建。
    fn require_new(&self, dir: &Path, name: &str) -> io::Result<()> {
        if self.0.is_none() {
            return Ok(());
        }
        let path = winc_backend::join(dir, name.trim().trim_matches('/'));
        self.require(dir)?;
        if below(dir, &path).is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                t!("workspace-tree-invalid-name"),
            ));
        }
        let mut at = dir.to_owned();
        for part in path
            .strip_prefix(dir)
            .map_err(|_| io::ErrorKind::InvalidInput)?
        {
            at.push(part);
            match winc_backend::fs::symlink_metadata(&at) {
                Ok(meta) if meta.is_symlink() => return Err(io::ErrorKind::PermissionDenied.into()),
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => break,
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// 即使再次打开同一路径，也不沿用上一次授权期间读取的结果。
    pub(super) fn same(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Weak::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }

    pub(super) fn rules(&self) -> io::Result<Option<Rules>> {
        Ok(self.project()?.map(|project| project.rules.clone()))
    }

    pub(super) fn read(&self, dir: &Path, listing: Listing) -> io::Result<Vec<DirEntry>> {
        match self.project()? {
            None => list_dir_with(dir, listing),
            Some(project) if direct_path(&project.root, dir) => {
                listing.read_project(dir, &project.rules)
            }
            Some(_) => Err(io::ErrorKind::PermissionDenied.into()),
        }
    }
}

fn project_rules(root: &Path, user: Option<&[String]>) -> Rules {
    let path = project_config_path(root);
    let extra = (direct_path(root, &path) && winc_backend::fs::is_file(&path))
        .then(|| Config::load_project(root))
        .flatten()
        .and_then(|(config, _)| config?.files_exclude);
    if user.is_none() && extra.is_none() {
        return Rules::default();
    }
    let default = || {
        DEFAULT_EXCLUDE
            .iter()
            .map(|name| (*name).to_owned())
            .collect()
    };
    let mut patterns = user.map_or_else(default, <[String]>::to_vec);
    patterns.extend(extra.unwrap_or_default());
    Rules::compile(root, &patterns).0
}

impl crate::Editor {
    /// 打开系统选择器已授权的本机目录。只读取目录内的普通文件，不追踪符号链接，也不恢复其他根目录。
    /// `later` 为真时由调用方在后台执行 [`Workspace::take_missing`] 返回的任务。
    ///
    /// # Errors
    ///
    /// 路径并非规范的本机目录或目录已不可用时返回错误。
    pub fn open_authorized_folder(&mut self, root: &Path, later: bool) -> io::Result<()> {
        if !root.is_absolute()
            || winc_backend::is_remote(root)
            || !direct_path(root, root)
            || !winc_backend::fs::is_dir(root)
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let access = Arc::new(Project {
            root: Arc::new(root.to_path_buf()),
            rules: project_rules(root, None),
        });
        let scope = crate::editorconfig::Scope::Authorized(Arc::downgrade(&access.root));
        self.workspace = Some(Workspace::open_with(root, later, Some(access))?);
        self.config_scope = scope;
        for doc in &mut self.documents {
            doc.config_scope = self.config_scope.clone();
        }
        self.bookmarks.clear();
        self.folds.clear();
        Ok(())
    }
}

impl Workspace {
    /// 重新合并用户和授权目录自身的排除规则。规则变化后撤销原来的目录请求并刷新可见行。
    pub fn refresh_project_rules(&mut self, user: Option<&[String]>) -> bool {
        let Some(current) = self.missing.project.as_ref() else {
            return false;
        };
        let rules = project_rules(&current.root, user);
        if rules.patterns() == current.rules.patterns() {
            return false;
        }
        self.missing.project = Some(Arc::new(Project {
            root: current.root.clone(),
            rules,
        }));
        self.missing.requested.clear();
        self.missing.wanted.clear();
        self.children.clear();
        self.rebuild();
        true
    }

    /// 单目录授权工作区的规则；普通桌面工作区按路径从登记表取用。
    pub fn project_rules(&self) -> Option<&Rules> {
        self.missing.project.as_ref().map(|project| &project.rules)
    }

    /// 系统选择器授权的工作区只允许读取根目录内且未经链接的路径。
    pub fn permits_path(&self, path: &Path) -> bool {
        self.missing.access().permits(path)
    }

    /// 将路径检查交给后台任务。授权工作区关闭或切换后，旧任务的检查失败。
    pub fn path_check(&self) -> impl Fn(&Path) -> bool + Send + Sync + use<> {
        let access = self.missing.access();
        move |path| access.permits(path)
    }

    /// 准备在 `dir` 中创建文件或目录的操作；实际执行时检查授权和已存在的各级目录。
    pub fn prepare_create(
        &self,
        dir: &Path,
    ) -> impl FnOnce(&str, EntryKind, &[u8]) -> io::Result<PathBuf> + Send + use<> {
        let access = self.missing.access();
        let root = self.folder_or_root(dir).to_owned();
        let dir = dir.to_owned();
        move |name, kind, contents| {
            access.require_new(&dir, name)?;
            create_at(&root, &dir, name, kind, contents)
        }
    }
}
