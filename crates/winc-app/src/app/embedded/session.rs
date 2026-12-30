//! 与桌面共用工作区的现场记录与恢复。宿主先核实文件授权，再把现场应用到已打开的文档。

use super::*;
use crate::app::git::form::FormKind;
use winc_config::{Session, State};

impl Host {
    /// 用户指定的密钥须在已授权范围内。把开头的 `~/` 展开后，将核实过的同一路径交给 SSH。
    pub(in crate::app) fn authorized_ssh_key(&self, key: &str) -> Option<PathBuf> {
        let path = match key.strip_prefix("~/") {
            Some(name) => workspace::picker::home_dir()?.join(name),
            None => PathBuf::from(key),
        };
        (self.permits(&path, false) && winc_backend::fs::is_file(&path)).then_some(path)
    }
}

/// 连接历史只用于用户下次手动选择主机。密钥只记录路径，恢复时须再次核实本机授权。
fn ssh_history(source: &State, dest: &mut State, host: Option<&Host>) {
    for folder in source.recent.iter().rev() {
        let Some(at) = winc_backend::locate(folder).filter(|at| at.target.is_ssh()) else {
            continue;
        };
        if let Some(time) = source.recent_opened(folder, true) {
            dest.remember_recent_folder(folder, time);
        } else {
            dest.remember(folder);
        }
        if let Some(alias) = source.recent_alias(folder) {
            dest.set_recent_alias(folder, alias);
        }
        if let Some(key) = source.remote_key(at.target.as_str())
            && host.and_then(|host| host.authorized_ssh_key(key)).is_some()
        {
            dest.set_remote_key(at.target.as_str(), key);
        }
    }
    for folder in source.recent.iter().filter(|p| source.recent_pinned(p)) {
        dest.set_recent_pinned(folder, true);
    }
}

impl Embedded {
    /// 密钥路径同时留在窗口现场和 SSH 客户端中。撤销后重连时由用户的 SSH 环境选择身份。
    pub(super) fn forget_ssh_identities(&mut self) {
        if let Some(dialog) = &mut self.app.overlays.form_dialog
            && matches!(dialog.kind, FormKind::Connect)
        {
            // 同时丢弃输入框的撤销历史，不能通过撤销操作重新填入旧路径。
            dialog.third = TextField::default();
        }
        if let Some(host) = self
            .app
            .connecting_host()
            .and_then(winc_backend::Target::ssh_target)
            && self.app.state.remote_key(host.as_str()).is_some()
        {
            self.app.cancel_remote();
        }
        for (host, _) in self.app.state.take_remote_keys() {
            if let Some(target) = winc_backend::Target::new(&host) {
                winc_backend::remote::set_identity(&target, None);
            }
        }
    }

    /// 主窗口的位置和大小由宿主系统按桌面设置记忆。
    pub(crate) fn restore_window(&self) -> bool {
        self.app.switch_on(Setting::RestoreWindow)
    }

    /// 按桌面的格式记录当前位置、面板和编辑设置。授权、草稿与窗格使用宿主核实过的标签序号。
    pub(crate) fn workspace_state(&mut self) -> State {
        let app = &mut self.app;
        app.record_session(false);
        let mut state = State::default();
        ssh_history(&app.state, &mut state, app.host.as_ref());
        state.places.clone_from(&app.state.places);
        state.panel_width = app.state.panel_width;
        state.panel_sizes = app.state.panel_sizes;
        state.section_heights.clone_from(&app.state.section_heights);
        state.hide_hidden_files = app.state.hide_hidden_files;
        if let Some(session) = app.current_session() {
            let mut session = session.clone();
            session.tabs.clear();
            session.active = None;
            session.panes = None;
            state.set_session(session);
        } else {
            state.standalone = app.standalone_session(false);
        }
        state
    }

    /// 现场只提供显示与编辑设置，不从中恢复文件访问权限、其他项目或工具许可。
    pub(crate) fn restore_workspace_state(&mut self, mut state: State) {
        let app = &mut self.app;
        ssh_history(&state, &mut app.state, app.host.as_ref());
        let known = |path: &Path| {
            app.editor
                .documents
                .iter()
                .any(|d| d.path.as_deref() == Some(path))
        };
        state.places.retain(|(path, _)| known(path));
        app.state.places = state.places;
        app.state.panel_width = state.panel_width;
        app.state.panel_sizes = state.panel_sizes;
        app.state.section_heights = state.section_heights;
        app.state.hide_hidden_files = state.hide_hidden_files;

        let session = match app.editor.root() {
            Some(root) => state.sessions.into_iter().find(|s| s.folder == root),
            None => state.standalone,
        };
        if let Some(mut session) = session {
            session.bookmarks.retain(|(path, _)| known(path));
            session.breakpoints.retain(|(path, _)| known(path));
            session.folds.retain(|(path, _)| known(path));
            lifecycle::backup::restore_document_state(&mut app.editor, Some(&session), |doc| {
                doc.is_dirty()
            });
            if app.editor.root().is_some() {
                app.panels.open_editors.visible = session.open_editors;
                app.state.set_session(Session {
                    folder: session.folder,
                    sidebar_hidden: session.sidebar_hidden,
                    outline_open: session.outline_open,
                    sections: session.sections,
                    open_editors: session.open_editors,
                    ..Session::default()
                });
                app.restore_sidebar_for_window();
            }
        }
        app.restore_text_places();
        app.restore_panel_sizes();
        app.apply_hidden_files();
        app.relayout();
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
        self.app.reveal_restored();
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_ssh_history_preserves_aliases_and_rechecks_private_key_access() {
        let identity = tempfile::NamedTempFile::new().unwrap();
        let local = identity.path().canonicalize().unwrap();
        let key = local.to_str().unwrap();
        let target = winc_backend::Target::new("ssh-history").unwrap();
        let root = winc_backend::virtual_path(&target, b"/project");
        let mut window = Embedded::new(Config::default(), None, FontSet::default()).unwrap();
        window.authorize(&local, false);
        let state = &mut window.app.state;
        state.remember(local.parent().unwrap());
        state.remember_recent_folder(&root, 42);
        state.set_recent_alias(&root, "示例");
        state.set_recent_pinned(&root, true);
        state.set_remote_key(target.as_str(), key);
        window.app.register_ssh_identity(&target);
        assert_eq!(
            winc_backend::remote::identity(&target).as_deref(),
            Some(key)
        );

        let saved = window.workspace_state();
        assert_eq!(saved.recent, vec![root.clone()]);
        assert_eq!(saved.remote_key(target.as_str()), Some(key));
        assert!(window.forget());
        assert!(winc_backend::remote::identity(&target).is_none());
        window.app.state = State::default();
        window.restore_workspace_state(saved);
        let restored = &window.app.state;
        assert_eq!(restored.recent_alias(&root), Some("示例"));
        assert_eq!(restored.recent_opened(&root, true), Some(42));
        assert!(restored.recent_pinned(&root));
        assert!(restored.remote_key(target.as_str()).is_none());
        assert!(window.app.editor.root().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn embedded_ssh_rechecks_identity_for_open_forms_and_terminal_launch() {
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().canonicalize().unwrap().join("key");
        std::fs::write(&key, "").unwrap();
        let target = winc_backend::Target::new("ssh-key-check").unwrap();
        let mut window = Embedded::new(Config::default(), None, FontSet::default()).unwrap();
        let enabled = |app: &App| {
            app.form_plan(app.overlays.form_dialog.as_ref().unwrap())
                .enabled
        };
        window.app.open_connect_dialog(target.as_str(), "", false);
        assert!(enabled(&window.app));
        window.app.key_file_picked(&key);
        assert!(!enabled(&window.app));

        window.authorize(&key, false);
        assert!(enabled(&window.app));
        window
            .app
            .state
            .set_remote_key(target.as_str(), key.to_str().unwrap());
        window.app.register_ssh_identity(&target);
        assert_eq!(
            winc_backend::remote::identity(&target).as_deref(),
            key.to_str()
        );

        let other = tempfile::NamedTempFile::new().unwrap();
        std::fs::remove_file(&key).unwrap();
        std::os::unix::fs::symlink(other.path(), &key).unwrap();
        // 备用终端在启动时从后端查询密钥，即使表单仍打开也必须拒绝后来换上的链接。
        assert!(winc_backend::remote::identity(&target).is_none());
        assert!(!enabled(&window.app));
        window.app.register_ssh_identity(&target);
        assert!(winc_backend::remote::identity(&target).is_none());
        std::fs::remove_file(&key).unwrap();
        std::fs::write(&key, "").unwrap();
        assert!(enabled(&window.app));
        let pending = window.app.begin_connection_for_test();
        window
            .app
            .state
            .set_remote_key("devbox", key.to_str().unwrap());
        assert!(window.forget());
        assert!(pending.is_aborted());
        let dialog = window.app.overlays.form_dialog.as_ref().unwrap();
        assert!(dialog.third.text().is_empty());
        assert!(enabled(&window.app));
        window.app.key_file_picked(&key);
        assert!(!enabled(&window.app));
        assert!(window.app.state.remote_key(target.as_str()).is_none());
    }
}
