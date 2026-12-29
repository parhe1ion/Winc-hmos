//! 系统选择器返回的路径和当前进程获准访问的本机范围。

use super::*;
use std::io;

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
}

impl Host {
    pub(in crate::app) fn pick(&mut self, kind: Pick, panel: FilePanel) {
        if self.picker.is_none() {
            self.picker = Some(kind);
            self.panel = Some(panel);
        }
    }

    /// 目录授权不延伸到链接指向的目标。文件可能已在另一个进程中被替换。
    pub(in crate::app) fn permits(&self, path: &Path, create: bool) -> bool {
        if !path.is_absolute()
            || winc_backend::is_remote(path)
            || !(self.files.files.iter().any(|p| p == path)
                || self.files.roots.iter().any(|root| path.starts_with(root)))
        {
            return false;
        }
        let real =
            |p: &Path| winc_config::files::canonicalize(p).is_ok_and(|resolved| resolved == p);
        real(path)
            || (create
                && winc_backend::fs::symlink_metadata(path)
                    .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
                && path.file_name().is_some()
                && path.parent().is_some_and(real))
    }
}

impl Embedded {
    /// 登记由系统选择器授予或重新激活的文件或目录。
    pub fn authorize(&mut self, path: &Path, directory: bool) {
        let Some(host) = &mut self.app.host else {
            return;
        };
        let paths = if directory {
            &mut host.files.roots
        } else {
            &mut host.files.files
        };
        if !paths.iter().any(|p| p == path) {
            paths.push(path.to_path_buf());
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
            if !host.permits(path, true) {
                self.app.on_picked(pick, None);
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            if matches!(pick, Pick::OpenFolder | Pick::FolderOf(_)) {
                return self.folder(path);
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
            .is_some_and(|host| host.files.roots.iter().any(|root| root == path))
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        self.app.open_authorized_folder(path)?;
        self.app.request_redraw();
        Ok(())
    }

    /// 共享桌面端的窗格布局。每个标签槽对应一份文档，可同时显示在多个窗格中。
    pub(crate) fn session_panes(
        &self,
        slots: &[(DocumentId, usize)],
    ) -> Option<winc_config::SessionPanes> {
        self.app.session_panes(slots)
    }

    /// 无法重新打开的文件保留空槽，避免后面的标签移到错误的窗格。
    pub(crate) fn restore_session_panes(
        &mut self,
        mut panes: winc_config::SessionPanes,
        opened: &[Option<DocumentId>],
    ) {
        let available = |&at: &usize| opened.get(at).is_some_and(Option::is_some);
        for pane in &mut panes.panes {
            if !pane.active.as_ref().is_some_and(available) {
                pane.active = pane.tabs.iter().copied().find(available);
            }
        }
        let session = winc_config::Session {
            panes: Some(panes),
            ..Default::default()
        };
        lifecycle::backup::restore_session_panes(&mut self.app.editor, &session, opened, &[]);
    }

    /// 恢复会话时，重新加载上次已打开的标签。
    pub fn resume_tabs(&mut self) {
        self.app.load_at_launch(Vec::new());
        if self.app.editor.panes.is_split() {
            self.app.relayout();
        }
        if self.app.editor.active().is_some() {
            self.app.set_focus(Focus::Editor);
        }
        self.app.request_redraw();
    }

    /// 空工作区使用桌面端的启动页设置，已有文件或目录时不改变当前视图。
    pub(crate) fn show_startup_view(&mut self) {
        self.app.show_startup_view();
    }

    /// 结束授权前关闭已保存的文件、释放项目索引并清除历史。保留未命名草稿。
    pub fn forget(&mut self) -> bool {
        if self
            .app
            .editor
            .documents
            .iter()
            .any(|d| self.app.saving(d.id) || d.path.is_some() && d.is_dirty())
        {
            return false;
        }
        let files: Vec<_> = self
            .app
            .editor
            .documents
            .iter()
            .filter(|d| d.path.is_some())
            .map(|d| d.id)
            .collect();
        self.app.close_documents(&files);
        self.app.close_folder_now();
        self.app.history.files.clear();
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
