//! 嵌入宿主的按键名转换。普通文字由宿主使用输入法提交事件传入。

use winit::event::ElementState;
use winit::keyboard::{Key, KeyCode, KeyLocation, ModifiersState, NamedKey, PhysicalKey};

use super::keyboard::{KeyEvent, us_shifted};
use crate::app::App;

impl App {
    /// 宿主失去焦点时可能收不到松开事件，清除长按和修饰键状态。
    pub(crate) fn reset_embedded_keys(&mut self) {
        self.pointer.modifiers = ModifiersState::empty();
        self.input.embedded_held.clear();
        self.input.taps = Default::default();
        self.input.menu_key = None;
    }

    /// 宿主传入按键及当时的修饰键状态，后续处理与桌面窗口相同。
    pub(crate) fn embedded_key(
        &mut self,
        name: &str,
        ctrl: bool,
        shift: bool,
        alt: bool,
        pressed: bool,
    ) {
        let mut modifiers = ModifiersState::empty();
        // macOS 的主修饰键是 Command，切换标签时仍使用 Control。
        let command =
            if cfg!(target_os = "macos") && name != "tab" && self.tab_switch.list.is_none() {
                ModifiersState::SUPER
            } else {
                ModifiersState::CONTROL
            };
        modifiers.set(command, ctrl);
        modifiers.set(ModifiersState::SHIFT, shift);
        modifiers.set(ModifiersState::ALT, alt);
        if modifiers != self.pointer.modifiers {
            self.modifiers_changed(modifiers);
        }
        self.tab_switch_modifiers();

        let Some((plain, code)) = key_for_name(name) else {
            return;
        };
        let logical_key = match &plain {
            Key::Character(text) if shift => Key::Character(text.chars().map(us_shifted).collect()),
            _ => plain.clone(),
        };
        let physical_key = PhysicalKey::Code(code);
        let (state, repeat) = if pressed {
            (
                ElementState::Pressed,
                !self.input.embedded_held.insert(physical_key),
            )
        } else {
            self.input.embedded_held.remove(&physical_key);
            (ElementState::Released, false)
        };
        self.dispatch_key(&KeyEvent {
            plain,
            logical_key,
            physical_key,
            location: KeyLocation::Standard,
            state,
            repeat,
            text: None,
        });
        self.settle_focus();
    }
}

/// 宿主传入去掉修饰键的英文字母和标点。保留物理键供菜单长按和终端组合键判定使用。
fn key_for_name(name: &str) -> Option<(Key, KeyCode)> {
    use KeyCode::*;
    use NamedKey as N;
    let (key, code) = match name {
        "up" => (N::ArrowUp, ArrowUp),
        "down" => (N::ArrowDown, ArrowDown),
        "left" => (N::ArrowLeft, ArrowLeft),
        "right" => (N::ArrowRight, ArrowRight),
        "home" => (N::Home, Home),
        "end" => (N::End, End),
        "pageUp" => (N::PageUp, PageUp),
        "pageDown" => (N::PageDown, PageDown),
        "insert" => (N::Insert, Insert),
        "backspace" => (N::Backspace, Backspace),
        "delete" => (N::Delete, Delete),
        "tab" => (N::Tab, Tab),
        "enter" | "newline" => (N::Enter, Enter),
        "escape" | "cancel" => (N::Escape, Escape),
        "space" | " " => (N::Space, Space),
        "+" => return Some((Key::Character("=".into()), Equal)),
        "ctrl" | "meta" if cfg!(target_os = "macos") => (N::Super, SuperLeft),
        "ctrl" | "meta" => (N::Control, ControlLeft),
        "shift" => (N::Shift, ShiftLeft),
        "alt" => (N::Alt, AltLeft),
        "f1" => (N::F1, F1),
        "f2" => (N::F2, F2),
        "f3" => (N::F3, F3),
        "f4" => (N::F4, F4),
        "f5" => (N::F5, F5),
        "f6" => (N::F6, F6),
        "f7" => (N::F7, F7),
        "f8" => (N::F8, F8),
        "f9" => (N::F9, F9),
        "f10" => (N::F10, F10),
        "f11" => (N::F11, F11),
        "f12" => (N::F12, F12),
        _ => {
            let code = match *name.as_bytes() {
                [c @ b'a'..=b'z'] => [
                    KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM,
                    KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
                ][usize::from(c - b'a')],
                [c @ b'0'..=b'9'] => [
                    Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
                ][usize::from(c - b'0')],
                [b'-'] => Minus,
                [b'='] => Equal,
                [b'['] => BracketLeft,
                [b']'] => BracketRight,
                [b'\\'] => Backslash,
                [b';'] => Semicolon,
                [b'\''] => Quote,
                [b','] => Comma,
                [b'.'] => Period,
                [b'/'] => Slash,
                [b'`'] => Backquote,
                _ => return None,
            };
            return Some((Key::Character(name.into()), code));
        }
    };
    Some((Key::Named(key), code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Config, Editor, Focus};
    use winit::event::Ime;

    fn editor() -> App {
        let mut editor = Editor::default();
        editor.new_untitled();
        App::for_test(editor, Config::default())
    }

    fn press(app: &mut App, name: &str, ctrl: bool, shift: bool) {
        app.embedded_key(name, ctrl, shift, false, true);
        app.embedded_key(name, ctrl, shift, false, false);
    }

    #[test]
    fn movement_and_ime_commit_replace_one_character_once() {
        let mut app = editor();
        app.on_ime(Ime::Commit("甲乙丙".into()));
        press(&mut app, "left", false, false);
        press(&mut app, "left", false, true);
        press(&mut app, "x", false, false);
        assert_eq!(
            app.editor.active().unwrap().text().rope().unwrap(),
            "甲乙丙"
        );
        app.on_ime(Ime::Commit("x".into()));
        assert_eq!(app.editor.active().unwrap().text().rope().unwrap(), "甲x丙");
    }

    #[test]
    fn shortcuts_and_escape_obey_find_focus() {
        let mut app = editor();
        app.on_ime(Ime::Commit("abc".into()));
        press(&mut app, "f", true, false);
        assert!(app.bars.find.open);
        assert_eq!(app.focus, Focus::Search);
        app.on_ime(Ime::Commit("a".into()));
        press(&mut app, "escape", false, false);
        assert!(!app.bars.find.open);
        assert_eq!(app.focus, Focus::Editor);
        assert_eq!(app.editor.active().unwrap().text().rope().unwrap(), "abc");
    }

    #[test]
    fn tab_switch_waits_for_control_release() {
        let mut app = editor();
        let previous = app.editor.active;
        app.new_file();
        let current = app.editor.active;
        assert_ne!(current, previous);
        press(&mut app, "tab", true, false);
        assert!(app.tab_switch.list.is_some());
        assert_eq!(app.editor.active, current);
        app.embedded_key("ctrl", false, false, false, false);
        assert!(app.tab_switch.list.is_none());
        assert_eq!(app.editor.active, previous);
    }

    #[test]
    fn focus_loss_clears_a_missing_key_release() {
        let mut app = editor();
        app.embedded_key("left", false, true, false, true);
        app.reset_embedded_keys();
        assert!(app.input.embedded_held.is_empty());
        assert!(app.pointer.modifiers.is_empty());
    }
}
