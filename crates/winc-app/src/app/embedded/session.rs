//! 与桌面共用工作区的现场记录与恢复。宿主先核实文件授权，再把现场应用到已打开的文档。

use super::*;
use winc_config::{Session, State};

impl Embedded {
    /// 主窗口的位置和大小由宿主系统按桌面设置记忆。
    pub(crate) fn restore_window(&self) -> bool {
        self.app.switch_on(Setting::RestoreWindow)
    }

    /// 按桌面的格式记录当前位置、面板和编辑设置。授权、草稿与窗格使用宿主核实过的标签序号。
    pub(crate) fn workspace_state(&mut self) -> State {
        let app = &mut self.app;
        app.record_session(false);
        let mut state = State::default();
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
