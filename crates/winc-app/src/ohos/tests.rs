//! 从鸿蒙窗口入口驱动实际桌面工作区。

mod panes;
mod storage;

use super::*;
use tempfile::{TempDir, tempdir};
use winc_core::{Lines, Selection};

fn new_file(s: &mut Session) {
    if cfg!(target_os = "macos") {
        s.press("n", true, false);
    } else {
        s.desktop.key("insert", false, false, true, true);
        s.desktop.key("insert", false, false, false, false);
    }
}

fn sample(source: &str) -> (TempDir, Session) {
    let dir = tempdir().unwrap();
    // 直接用绘制后的光标矩形做命中测试，取布局终点的坐标。
    std::fs::write(
        dir.path().join("config.json"),
        r#"{"ui":{"animations":false}}"#,
    )
    .unwrap();
    let mut s = Session::new(dir.path(), false).unwrap();
    s.dispatch(Event::Restore { grants: vec![] });
    new_file(&mut s);
    let doc = s.desktop.editor_mut().active_mut().unwrap();
    assert!(doc.path.is_none());
    if !source.is_empty() {
        s.desktop.commit(source.into());
        s.desktop
            .editor_mut()
            .active_mut()
            .unwrap()
            .set_primary(Selection::point(0));
    }
    (dir, s)
}

fn content(s: &Session) -> String {
    let text = s.desktop.editor().active().unwrap().text();
    text.substring(0, text.end_pos())
}

#[test]
fn window_rejects_corrupt_events_and_allows_a_failed_boot_to_be_retried() {
    let mut window = Window::default();
    let state =
        |w: &mut Window| serde_json::from_slice::<serde_json::Value>(&w.state().unwrap()).unwrap();
    assert!(!window.dispatch(b"{"));
    assert!(!state(&mut window)["error"].as_str().unwrap().is_empty());
    assert!(!window.dispatch(br#"{"op":"boot","folder":"relative","dark":false}"#));
    assert!(!state(&mut window)["error"].as_str().unwrap().is_empty());
    assert!(window.draw(320, 200, 1.0).is_none());
    let dir = tempdir().unwrap();
    let boot = serde_json::json!({"op": "boot", "folder": dir.path(), "dark": false});
    window.dispatch(boot.to_string().as_bytes());
    let reply = state(&mut window);
    assert_eq!(reply["error"], "");
    assert_eq!(reply["restore"], true);
    assert_eq!(reply["restore_window"], true);
    window.dispatch(br#"{"op":"restore","grants":[]}"#);
    assert_eq!(state(&mut window)["restore"], false);
    assert_eq!(window.draw(640, 400, 1.0).unwrap().len(), 640 * 400);
    window.detach();
}

#[test]
fn window_position_setting_is_independent_of_reopening_files() {
    let private = tempdir().unwrap();
    std::fs::write(
        private.path().join("config.json"),
        r#"{"editor":{"restoreWindow":false,"restoreFolder":true}}"#,
    )
    .unwrap();
    let mut session = Session::new(private.path(), false).unwrap();
    assert!(!session.state().restore_window);
    session.restore(vec![]).unwrap();
    assert!(!session.state().restore_window);
}

#[test]
fn new_document_survives_surface_recreation() {
    let (_dir, mut s) = sample("");
    for (width, height) in [(0, 100), (100, 0), (u32::MAX, u32::MAX)] {
        assert!(s.desktop.draw(width, height, 1.).is_none());
    }
    assert!(s.desktop.draw(100, 100, f32::NAN).is_none());
    let frame = s.desktop.draw(1187, 779, 1.9).unwrap();
    assert_eq!(frame.len(), 1187 * 779);
    assert!(frame.iter().any(|&p| p != frame[0]));
    s.dispatch(Event::Input {
        text: "鸿蒙😀".into(),
    });
    let id = s.desktop.editor().active().unwrap().id;
    s.desktop.detach();
    assert!(s.desktop.draw(911, 601, 1.25).is_some());
    assert_eq!(s.desktop.editor().active().unwrap().id, id);
    assert_eq!(content(&s), "鸿蒙😀");
}

#[test]
fn preedit_and_selection_follow_the_current_desktop_field() {
    let (_dir, mut s) = sample("A😀字");
    s.dispatch(Event::Select { start: 1, end: 3 });
    s.dispatch(Event::Preview {
        text: "zhong".into(),
        start: -1,
        end: -1,
    });
    assert_eq!(content(&s), "A😀字");
    s.dispatch(Event::Cancel);
    assert_eq!(content(&s), "A😀字");
    s.dispatch(Event::Preview {
        text: "zhong".into(),
        start: -1,
        end: -1,
    });
    s.dispatch(Event::Input { text: "中".into() });
    s.dispatch(Event::Finish);
    assert_eq!(content(&s), "A中字");
    s.press("z", true, false);
    assert_eq!(content(&s), "A😀字");
    s.press("f", true, false);
    s.press("a", true, false);
    s.desktop.commit("查找😀".into());
    assert_eq!(s.desktop.ime_context().text, "查找😀");
    s.press("escape", false, false);
    assert_eq!(content(&s), "A😀字");
}

#[test]
fn clipboard_callbacks_do_not_edit_another_tab() {
    let (_dir, mut s) = sample("剪切文字");
    s.press("a", true, false);
    s.press("x", true, false);
    let clipboard = s.state().clipboard.unwrap();
    assert_eq!(clipboard.text.as_deref(), Some("剪切文字"));
    new_file(&mut s);
    s.dispatch(Event::Clipboard {
        id: clipboard.id,
        success: true,
        text: None,
    });
    assert_eq!(content(&s), "");
    let first = &s.desktop.editor().documents[0];
    assert_eq!(
        first.text().substring(0, first.text().end_pos()),
        "剪切文字"
    );
}

#[test]
fn close_prompt_can_cancel_or_discard_an_unsaved_tab() {
    let (_dir, mut s) = sample("草稿");
    let close = if cfg!(target_os = "macos") { "w" } else { "f4" };
    let id = s.desktop.editor().active().unwrap().id;
    s.press(close, true, false);
    s.press("escape", false, false);
    s.dispatch(Event::Poll);
    assert_eq!(content(&s), "草稿");
    assert!(s.desktop.editor().document(id).unwrap().is_dirty());
    s.press(close, true, false);
    s.press("d", true, false);
    s.dispatch(Event::Poll);
    assert!(s.desktop.editor().document(id).is_none());
}

#[test]
fn mixed_text_selection_uses_the_same_graphemes_after_scroll_and_resize() {
    let line = "Ab\t中文🧑‍💻e\u{301}文Z\n";
    let (_dir, mut s) = sample(&line.repeat(180));
    let desktop = &mut s.desktop;
    for (line_index, width, height, scale) in [(0, 1397, 817, 1.9), (85, 1280, 800, 1.25)] {
        let at = line.chars().count() * line_index;
        let mut caret = |offset| {
            let doc = desktop.editor_mut().active_mut().unwrap();
            doc.scroll_line = line_index.saturating_sub(4) as f64;
            doc.set_primary(Selection::point(at + offset));
            desktop.draw(width, height, scale).unwrap();
            let area = desktop.ime_context().cursor.unwrap();
            (area.x, area.y + area.h * 0.5)
        };
        let (from, y) = caret(3);
        let (to, _) = caret(10);
        assert!(to > from);
        desktop.pointer(from, y, Some((PointerButton::Left, true)), false, false);
        desktop.pointer(to, y, None, false, false);
        desktop.pointer(to, y, Some((PointerButton::Left, false)), false, false);
        let doc = desktop.editor().active().unwrap();
        assert_eq!(doc.selection, Selection::new(at + 3, at + 10));
        desktop.key("c", true, false, false, true);
        desktop.key("c", false, false, false, false);
        let (id, text) = desktop.clipboard().unwrap();
        assert_eq!(text.as_deref(), Some("中文🧑‍💻e\u{301}"));
        desktop.finish_clipboard(id, true, None);
    }
}
