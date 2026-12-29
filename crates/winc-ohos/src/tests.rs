//! 模拟 `ArkTS` 事件，直接与桌面端使用的 Document 比较文本和位置。
mod storage;

use super::*;
use serde_json::{Value, json};
use winc_core::Selection;

fn send(session: &mut Session, event: Value) -> State {
    session.dispatch(&serde_json::to_vec(&event).unwrap());
    let state = session.state().unwrap();
    assert!(state.error.is_empty(), "{event} -> {}", state.error);
    state
}

fn content(s: &Session) -> String {
    let text = s.editor.active().unwrap().text();
    text.substring(0, text.end_pos())
}

fn sample(source: &str) -> Session {
    let mut s = Session::default();
    s.editor.open_untitled_with("example.rs", source);
    s.editor
        .choose_active_language(winc_syntax::detect("example.rs"));
    s
}

#[test]
fn invalid_sizes_do_not_allocate_and_surface_release_keeps_the_document() {
    for (width, height) in [(0, 100), (100, 0), (u32::MAX, u32::MAX)] {
        assert!(winc_draw(width, height, 1.0).is_null());
    }
    assert!(winc_draw(100, 100, f32::NAN).is_null());
    SESSION.with_borrow(|s| assert!(s.is_none()));
    assert!(!winc_draw(1187, 779, 1.9).is_null());
    let id = with_session(|s| {
        let state = send(s, json!({"op":"input","text":"鸿蒙😀"}));
        assert!(state.tabs[0].dirty);
        state.active
    });
    winc_release();
    assert!(!winc_draw(911, 601, 1.25).is_null());
    with_session(|s| {
        assert_eq!(s.state().unwrap().active, id);
        assert!(content(s).starts_with("鸿蒙😀"));
    });
}

#[test]
fn mixed_script_drag_roundtrips_through_the_display_grid_after_scroll_and_resize() {
    let line = "Ab\t中文🧑‍💻e\u{301}文Z";
    let mut s = sample(&format!(
        "{}{}",
        "fn test() {}\n".repeat(16),
        (line.to_owned() + "\n").repeat(30)
    ));
    for (width, height, density) in [(1331, 731, 1.9), (888, 521, 1.25)] {
        s.draw(width, height, density).unwrap();
        send(&mut s, json!({"op":"scroll","lines":16}));
        let position = |s: &mut Session, col| {
            let d = s.editor.active_mut().unwrap();
            d.set_primary(Selection::point(d.text().line_col_to_pos(18, col)));
            let st = serde_json::to_value(s.state().unwrap()).unwrap();
            let caret = &st["caret"];
            (
                caret["x"].as_f64().unwrap(),
                caret["y"].as_f64().unwrap() + 8.0,
            )
        };
        let (from, y) = position(&mut s, 2);
        let (to, _) = position(&mut s, line.chars().count() - 1);
        send(&mut s, json!({"op":"pointer","kind":"down","x":from,"y":y}));
        let st = send(&mut s, json!({"op":"pointer","kind":"move","x":to,"y":y}));
        assert_eq!(st.line, 19);
        let copied = send(&mut s, json!({"op":"copy"}));
        assert_eq!(copied.clipboard, "\t中文🧑‍💻e\u{301}文");
        s.draw(width, height, density).unwrap();
        let pixels = &s.view.renderer.as_ref().unwrap().snapshot().unwrap().pixels;
        assert!(pixels.windows(2).any(|p| p[0] != p[1]));
        send(&mut s, json!({"op":"scroll","lines":-16}));
    }
}

#[test]
fn ime_cancel_commit_utf16_and_undo() {
    let mut s = sample("a😀旧文\txyz");
    let selection = send(&mut s, json!({"op":"select","start":3,"end":5}));
    assert_eq!((selection.ime.start, selection.ime.end), (3, 5));
    for word in ["zh", "zhong", "zhong'wen"] {
        let state = send(
            &mut s,
            json!({"op":"preview","text":word,"start":-1,"end":-1}),
        );
        assert!(state.composing);
        assert!(!state.tabs.last().unwrap().dirty);
        assert_eq!(content(&s), format!("a😀{word}\txyz"));
    }
    send(&mut s, json!({"op":"cancel"}));
    assert_eq!(content(&s), "a😀旧文\txyz");
    assert_eq!(s.editor.active().unwrap().selection, Selection::new(2, 4));
    send(
        &mut s,
        json!({"op":"preview","text":"zh","start":-1,"end":-1}),
    );
    send(
        &mut s,
        json!({"op":"preview","text":"ong","start":5,"end":5}),
    );
    assert_eq!(content(&s), "a😀zhong\txyz");
    send(&mut s, json!({"op":"input","text":"中文"}));
    send(&mut s, json!({"op":"cancel"}));
    assert_eq!(content(&s), "a😀中文\txyz");
    send(&mut s, json!({"op":"edit","name":"undo"}));
    assert_eq!(content(&s), "a😀旧文\txyz");
    send(&mut s, json!({"op":"select","start":3,"end":3}));
    send(&mut s, json!({"op":"delete","left":true,"length":2}));
    assert_eq!(content(&s), "a旧文\txyz");
}

#[test]
fn same_command_sequence_as_desktop() {
    use Command::*;
    let original = "fn test() {\r\n\t// 中文😊\r\n}";
    let mut s = sample(original);
    let mut desktop = Document::from_text(DocumentId(100), original);
    desktop.choose_language(winc_syntax::detect("example.rs"));
    for (event, cmd) in [
        (json!({"op":"edit","name":"end"}), LineEnd { extend: false }),
        (json!({"op":"edit","name":"newline"}), Newline),
        (json!({"op":"input","text":"a"}), Insert("a".into())),
        (
            json!({"op":"edit","name":"left"}),
            MoveLeft {
                word: false,
                extend: false,
            },
        ),
        (json!({"op":"edit","name":"delete"}), Delete { word: false }),
        (json!({"op":"edit","name":"up"}), MoveUp { extend: false }),
        (
            json!({"op":"edit","name":"down","extend":true}),
            MoveDown { extend: true },
        ),
        (json!({"op":"edit","name":"all"}), SelectAll),
        (
            json!({"op":"edit","name":"backspace"}),
            Backspace { word: false },
        ),
        (json!({"op":"edit","name":"undo"}), Undo),
        (json!({"op":"edit","name":"redo"}), Redo),
    ] {
        send(&mut s, event.clone());
        desktop.execute(cmd, s.view.layout.page(), s.editor.active_tab_width());
        assert_eq!(
            content(&s),
            desktop.text().substring(0, desktop.text().end_pos()),
            "{event}"
        );
        assert_eq!(
            s.editor.active().unwrap().selection,
            desktop.selection,
            "{event}"
        );
    }
}

#[test]
fn cut_paste_and_stale_clipboard_protection() {
    let mut s = sample("abc中文");
    send(&mut s, json!({"op":"edit","name":"all"}));
    let clip = send(&mut s, json!({"op":"copy"}));
    let after = send(&mut s, json!({"op":"cut","guard":clip.guard}));
    assert_eq!(content(&s), "");
    send(
        &mut s,
        json!({"op":"paste","text":clip.clipboard,"guard":after.guard}),
    );
    assert_eq!(content(&s), "abc中文");
    send(&mut s, json!({"op":"new"}));
    assert!(s.handle(Event::Cut { guard: clip.guard }).is_err());
    assert_eq!(content(&s), "");
}

#[test]
fn formatting_is_a_single_undo() {
    let json = r#"{"中文":[1,true,null],"text":"😀"}"#;
    let mut s = sample(json);
    send(&mut s, json!({"op":"edit","name":"format"}));
    assert!(content(&s).contains('\n'));
    send(&mut s, json!({"op":"edit","name":"undo"}));
    assert_eq!(content(&s), json);
}
