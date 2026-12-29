//! 宿主串行读写系统剪贴板。只有收到成功回执且编辑位置未变时，才删除或插入文字。

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::app::editor::paste::PasteTarget;
use crate::app::input::keyboard::Recipient;
use crate::app::{App, DocumentId, NoticeKind};
use winc_editor::panes::PaneId;
use winc_i18n::t;

#[derive(Default)]
pub(super) struct Clipboard {
    queue: VecDeque<Request>,
    // 正在等待系统回执的请求仍在队首，剪切之后立即粘贴也能保持原顺序。
    active: Option<(u64, bool)>,
}

struct Request {
    text: Option<String>,
    line: Option<String>,
    edit: Option<Edit>,
}

type Apply = Box<dyn FnOnce(&mut App, String)>;

struct Edit {
    target: Target,
    apply: Apply,
}

#[derive(Clone, PartialEq)]
struct Target {
    recipient: Recipient,
    pane: PaneId,
    doc: Option<DocumentId>,
    position: Position,
}

#[derive(Clone, PartialEq)]
enum Position {
    Document(PasteTarget),
    Field {
        text: Arc<String>,
        selection: (usize, usize),
        masked: bool,
    },
}

impl Target {
    fn current(app: &mut App) -> Option<Self> {
        if app.overlays.alert.is_some()
            || app.tab_switch.list.is_some()
            || !app.ime.preedit.is_empty()
            || !app.ime.field_preedit.is_empty()
        {
            return None;
        }
        let position = if app.focus.is_field() {
            let field = app.focused_field()?;
            Position::Field {
                text: field.snapshot(),
                selection: field.selection(),
                masked: field.is_masked(),
            }
        } else {
            Position::Document(PasteTarget::new(app.editor.active()?))
        };
        Some(Self {
            recipient: app.ime_recipient(),
            pane: app.editor.panes.focused,
            doc: app.editor.active().map(|doc| doc.id),
            position,
        })
    }

    // 连续剪切、粘贴时，后续粘贴跟随本次操作引起的光标变化。用户改动过位置时不跟随。
    fn advance_pastes(&self, app: &mut App) {
        if app
            .host
            .as_ref()
            .is_none_or(|h| h.clipboard.queue.is_empty())
        {
            return;
        }
        let Some(next) = Self::current(app) else {
            return;
        };
        if next.recipient != self.recipient || next.doc != self.doc || next.pane != self.pane {
            return;
        }
        if let Some(host) = &mut app.host {
            for request in &mut host.clipboard.queue {
                if request.text.is_none()
                    && let Some(edit) = &mut request.edit
                    && edit.target == *self
                {
                    edit.target.position = next.position.clone();
                }
            }
        }
    }
}

impl App {
    pub(in crate::app) fn write_host_clipboard(
        &mut self,
        text: String,
        whole_line: bool,
        cut: bool,
        delete: impl FnOnce(&mut Self) + 'static,
    ) {
        let edit = if cut {
            Target::current(self).map(|target| Edit {
                target,
                apply: Box::new(move |app, _| delete(app)),
            })
        } else {
            None
        };
        if let Some(host) = &mut self.host {
            host.clipboard.queue.push_back(Request {
                line: whole_line.then(|| text.clone()),
                text: Some(text),
                edit,
            });
        }
    }

    pub(in crate::app) fn read_host_clipboard(
        &mut self,
        apply: impl FnOnce(&mut Self, String) + 'static,
    ) {
        if let Some(target) = Target::current(self)
            && let Some(host) = &mut self.host
        {
            host.clipboard.queue.push_back(Request {
                text: None,
                line: None,
                edit: Some(Edit {
                    target,
                    apply: Box::new(apply),
                }),
            });
        }
    }

    /// 焦点移开后即使再移回原处，先前的剪切也只复制，粘贴不再生效。
    pub(in crate::app) fn cancel_clipboard_target(&mut self) {
        if let Some(host) = &mut self.host {
            for request in &mut host.clipboard.queue {
                request.edit = None;
            }
        }
    }

    pub(super) fn take_clipboard_request(&mut self) -> Option<(u64, Option<String>)> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let clipboard = &mut self.host.as_mut()?.clipboard;
        if clipboard.active.is_some() {
            return None;
        }
        while let Some(request) = clipboard.queue.front_mut() {
            if request.text.is_none() && request.edit.is_none() {
                clipboard.queue.pop_front();
                continue;
            }
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            clipboard.active = Some((id, request.text.is_some()));
            return Some((id, request.text.take()));
        }
        None
    }

    pub(super) fn finish_clipboard(&mut self, id: u64, success: bool, text: Option<String>) {
        let Some(host) = &mut self.host else {
            return;
        };
        let clipboard = &mut host.clipboard;
        let Some((expected, write)) = clipboard.active else {
            return;
        };
        if id != expected {
            return;
        }
        clipboard.active = None;
        let Some(request) = clipboard.queue.pop_front() else {
            return;
        };
        if !success {
            self.notify(NoticeKind::Error, t!("editor-paste-clipboard-unavailable"));
            return;
        }
        if write {
            self.clipboard.host_text_written(request.line);
            self.forget_remote_copy();
        } else if text.as_deref().is_none_or(str::is_empty) {
            return;
        }
        if let Some(edit) = request.edit
            && Target::current(self).as_ref() == Some(&edit.target)
        {
            (edit.apply)(self, text.unwrap_or_default());
            edit.target.advance_pastes(self);
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Focus, TextField, embedded::Host};
    use winc_core::Selection;
    use winc_editor::{Command, Editor};
    use winc_keymap::Action;

    fn editor(text: &str, host: bool) -> App {
        let mut editor = Editor::default();
        editor.open_untitled_with("测试.txt", text);
        let mut app = App::for_test(editor, winc_config::Config::default());
        app.host = host.then(Host::default);
        app.set_focus(Focus::Editor);
        app
    }

    fn text(app: &App) -> String {
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    }

    fn request(app: &mut App, expected: Option<&str>) -> u64 {
        let (id, output) = app.take_clipboard_request().unwrap();
        assert_eq!(output.as_deref(), expected);
        assert!(app.take_clipboard_request().is_none());
        id
    }

    #[test]
    fn cut_waits_for_success_and_ignores_duplicate_or_wrong_replies() {
        let mut app = editor("中文🙂", true);
        app.run(Command::SelectAll);
        app.copy(true);
        let failed = request(&mut app, Some("中文🙂"));
        assert_eq!(text(&app), "中文🙂");
        app.finish_clipboard(failed, false, None);
        assert_eq!(text(&app), "中文🙂");
        app.copy(true);
        let id = request(&mut app, Some("中文🙂"));
        app.finish_clipboard(failed, true, None);
        assert_eq!(text(&app), "中文🙂");
        app.finish_clipboard(id, true, None);
        assert_eq!(text(&app), "");
        app.run(Command::Undo);
        app.finish_clipboard(id, true, None);
        assert_eq!(text(&app), "中文🙂");
        assert!(app.clipboard.copied.is_none());
    }

    #[test]
    fn whole_line_copy_then_paste_preserves_desktop_order_and_position() {
        let mut desktop = editor("甲\n乙", false);
        let mut host = editor("甲\n乙", true);
        for app in [&mut desktop, &mut host] {
            app.editor
                .active_mut()
                .unwrap()
                .set_primary(Selection::point(3));
            app.copy(false);
            app.paste();
        }
        let copied = desktop.clipboard.copied.as_deref().unwrap();
        assert_eq!(copied, "乙\n");
        let id = request(&mut host, Some(copied));
        host.finish_clipboard(id, true, None);
        let id = request(&mut host, None);
        host.finish_clipboard(id, true, Some(copied.into()));
        assert_eq!(text(&host), text(&desktop));
        assert_eq!(text(&host), "甲\n乙\n乙");
        assert_eq!(
            host.editor.active().unwrap().selection,
            desktop.editor.active().unwrap().selection
        );
    }

    #[test]
    fn queued_pastes_follow_a_confirmed_cut_but_not_unrelated_edits() {
        let mut app = editor("甲乙", true);
        app.editor
            .active_mut()
            .unwrap()
            .set_primary(Selection::new(0, 1));
        app.copy(true);
        app.paste();
        app.paste();
        let id = request(&mut app, Some("甲"));
        app.finish_clipboard(id, true, None);
        assert_eq!(text(&app), "乙");
        for expected in ["甲乙", "甲甲乙"] {
            let id = request(&mut app, None);
            app.finish_clipboard(id, true, Some("甲".into()));
            assert_eq!(text(&app), expected);
        }
        app.paste();
        app.paste();
        let id = request(&mut app, None);
        app.run(Command::Insert("改".into()));
        app.finish_clipboard(id, true, Some("迟到".into()));
        let id = request(&mut app, None);
        app.finish_clipboard(id, true, Some("迟到".into()));
        assert_eq!(text(&app), "甲甲改乙");
    }

    #[test]
    fn multiple_selections_cut_and_paste_match_desktop() {
        let mut desktop = editor("a甲\nb乙", false);
        let mut host = editor("a甲\nb乙", true);
        for app in [&mut desktop, &mut host] {
            app.editor
                .active_mut()
                .unwrap()
                .set_selections(vec![Selection::new(1, 2), Selection::new(4, 5)], 1);
            app.copy(true);
        }
        let copied = desktop.clipboard.copied.clone().unwrap();
        let id = request(&mut host, Some(&copied));
        host.finish_clipboard(id, true, None);
        assert_eq!(text(&host), text(&desktop));
        assert_eq!(text(&host), "a\nb");
        desktop.paste();
        host.paste();
        let id = request(&mut host, None);
        host.finish_clipboard(id, true, Some(copied));
        assert_eq!(text(&host), text(&desktop));
        assert_eq!(text(&host), "a甲\nb乙");
    }

    #[test]
    fn stale_edit_does_not_follow_the_cursor_revision_tab_or_window() {
        let mut app = editor("原文", true);
        app.run(Command::SelectAll);
        app.copy(true);
        let id = request(&mut app, Some("原文"));
        app.editor
            .active_mut()
            .unwrap()
            .set_primary(Selection::point(0));
        app.finish_clipboard(id, true, None);
        assert_eq!(text(&app), "原文");
        app.paste();
        let id = request(&mut app, None);
        app.run(Command::Insert("改".into()));
        app.editor
            .active_mut()
            .unwrap()
            .set_primary(Selection::point(0));
        app.finish_clipboard(id, true, Some("迟到".into()));
        assert_eq!(text(&app), "改原文");
        app.paste();
        let id = request(&mut app, None);
        app.editor.open_untitled_with("另一个标签", "另一份");
        app.finish_clipboard(id, true, Some("迟到".into()));
        assert_eq!(text(&app), "另一份");
        app.paste();
        let id = request(&mut app, None);
        app.cancel_clipboard_target();
        app.finish_clipboard(id, true, Some("迟到".into()));
        assert_eq!(text(&app), "另一份");
    }

    #[test]
    fn search_fields_use_the_desktop_filter_and_undo_after_acknowledgement() {
        let mut app = editor("原文", true);
        let mut desktop = editor("原文", false);
        for focus in [
            Focus::Search,
            Focus::Replace,
            Focus::GlobalQuery,
            Focus::GlobalReplace,
            Focus::GlobalInclude,
            Focus::GlobalExclude,
            Focus::Picker,
            Focus::SearchDialog,
            Focus::SearchMask,
            Focus::SearchExclude,
        ] {
            for window in [&mut app, &mut desktop] {
                window.set_focus(focus);
                window.focused_field().unwrap().set_text("甲");
            }
            for action in [Action::Copy, Action::Cut, Action::Paste, Action::Undo] {
                if action == Action::Paste {
                    desktop.clipboard.copied = Some("乙🙂\n下一行".into());
                }
                assert!(desktop.run_field_action(action));
                assert!(app.run_field_action(action));
                match action {
                    Action::Copy | Action::Cut => {
                        let id = request(&mut app, desktop.clipboard.copied.as_deref());
                        assert_eq!(app.focused_field().unwrap().text(), "甲");
                        app.finish_clipboard(id, true, None);
                    }
                    Action::Paste => {
                        let id = request(&mut app, None);
                        app.finish_clipboard(id, true, desktop.clipboard.copied.clone());
                    }
                    _ => {}
                }
                assert_eq!(
                    app.focused_field().unwrap().text(),
                    desktop.focused_field().unwrap().text(),
                    "{focus:?} {action:?}"
                );
                assert_eq!(app.bars.search.query, desktop.bars.search.query);
                assert_eq!(app.bars.search.replacement, desktop.bars.search.replacement);
            }
            assert_eq!(text(&app), "原文");
        }
    }

    #[test]
    fn physical_shortcuts_route_to_the_focused_control() {
        let mut app = editor("正文", true);
        let press = |app: &mut App, key: &str| {
            app.embedded_key(key, true, false, false, true);
            app.embedded_key(key, true, false, false, false);
        };
        press(&mut app, "a");
        press(&mut app, "c");
        let id = request(&mut app, Some("正文"));
        app.finish_clipboard(id, true, None);
        press(&mut app, "f");
        assert_eq!(app.focus, Focus::Search);
        press(&mut app, "a");
        press(&mut app, "v");
        let id = request(&mut app, None);
        app.finish_clipboard(id, true, Some("查找".into()));
        assert_eq!(app.bars.search.query, "查找");
        press(&mut app, "a");
        press(&mut app, "x");
        let id = request(&mut app, Some("查找"));
        app.finish_clipboard(id, false, None);
        assert_eq!(app.bars.search.query, "查找");
        assert_eq!(text(&app), "正文");
    }

    #[test]
    fn different_fields_and_masked_inputs_cannot_receive_a_late_edit() {
        let mut app = editor("正文", true);
        app.set_focus(Focus::Search);
        app.focused_field().unwrap().set_text("查询");
        app.copy_field(true);
        let id = request(&mut app, Some("查询"));
        app.set_focus(Focus::Replace);
        app.set_focus(Focus::Search);
        app.finish_clipboard(id, true, None);
        assert_eq!(app.bars.find.input.text(), "查询");
        app.paste();
        let id = request(&mut app, None);
        app.focused_field().unwrap().set_text("更改");
        app.finish_clipboard(id, true, Some("迟到".into()));
        assert_eq!(app.bars.find.input.text(), "更改");
        app.paste();
        let id = request(&mut app, None);
        app.set_focus(Focus::Replace);
        app.finish_clipboard(id, true, Some("迟到".into()));
        assert!(app.bars.find.replace_input.text().is_empty());
        app.bars.find.replace_input = TextField::masked();
        app.focused_field().unwrap().set_text("不可复制");
        app.copy_field(false);
        app.copy_field(true);
        assert!(app.take_clipboard_request().is_none());
        assert_eq!(app.bars.find.replace_input.text(), "不可复制");
    }
}
