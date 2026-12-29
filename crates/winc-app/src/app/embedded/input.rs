//! 宿主坐标按逻辑像素，输入法偏移按 UTF-16 码元。按键、预编辑和提交走桌面的焦点分发。

use super::*;
use winit::event::{Ime, MouseButton, MouseScrollDelta, TouchPhase};

pub use winit::event::MouseButton as PointerButton;

const CONTEXT: usize = 512;

/// 输入法可查询的光标附近文本。文本过长时截取一个窗口，避免复制整份文档。
#[derive(Default)]
pub struct ImeContext {
    /// 是否允许输入法接收文本。
    pub allowed: bool,
    /// 文档或当前输入框的局部文本。
    pub text: String,
    /// 选区锚点的 UTF-16 偏移。
    pub start: usize,
    /// 光标的 UTF-16 偏移。
    pub end: usize,
    /// 当前帧绘制的候选窗定位矩形，单位为系统逻辑像素。
    pub cursor: Option<Rect>,
    base: usize,
}

impl ImeContext {
    fn position(&self, offset: usize) -> usize {
        let mut left = offset;
        self.base
            + self
                .text
                .chars()
                .take_while(|ch| {
                    if left < ch.len_utf16() {
                        return false;
                    }
                    left -= ch.len_utf16();
                    true
                })
                .count()
    }
}

impl Embedded {
    /// 送入物理按键，键名为小写字符或命名键。可打印文字由系统输入法提交。
    pub fn key(&mut self, name: &str, ctrl: bool, shift: bool, alt: bool, pressed: bool) {
        self.app.embedded_key(name, ctrl, shift, alt, pressed);
    }

    /// 移动指针，必要时在当前位置按下或释放鼠标按钮。
    pub fn pointer(
        &mut self,
        x: f32,
        y: f32,
        button: Option<(MouseButton, bool)>,
        shift: bool,
        ctrl: bool,
    ) {
        let app = &mut *self.app;
        let zoom = app.zoom();
        app.pointer.cursor_inside = true;
        app.pointer.modifiers.set(ModifiersState::SHIFT, shift);
        app.pointer.modifiers.set(ModifiersState::CONTROL, ctrl);
        app.on_mouse_move(x / zoom, y / zoom);
        match button {
            Some((key, true)) => app.on_mouse_down(key),
            Some((key, false)) => app.on_mouse_up(key),
            None => {}
        }
    }

    /// 指针已离开表面。
    pub fn leave(&mut self) {
        self.app.cursor_left();
    }

    /// 系统报告的逻辑像素增量和本次手势的起点。桌面滚动事件按物理像素传入。
    pub fn scroll(&mut self, x: f32, y: f32, start: bool) {
        let Some((_, _, scale)) = self.surface else {
            return;
        };
        let delta = winit::dpi::PhysicalPosition::new(f64::from(x * scale), f64::from(y * scale));
        let phase = if start {
            TouchPhase::Started
        } else {
            TouchPhase::Moved
        };
        self.app
            .on_wheel_event(MouseScrollDelta::PixelDelta(delta), phase);
    }

    /// 提交键入或选中的文字。
    pub fn commit(&mut self, text: String) {
        // 普通字符由输入法直接交给宿主，桌面键盘分发不会收到打断 Shift 连按的字母键。
        if !text.is_empty() {
            self.app.input.taps = Default::default();
        }
        self.app.on_ime(Ime::Commit(text));
    }

    /// 显示组合中的文字，空值取消本次组字。
    pub fn preview(&mut self, text: String) {
        let caret = text.len();
        if caret > 0 {
            self.app.input.taps = Default::default();
        }
        self.app.on_ime(Ime::Preedit(text, Some((caret, caret))));
    }

    /// 当前焦点位置的预编辑文字。
    pub fn preedit(&self) -> &str {
        self.app.preedit_at(self.app.focus)
    }

    /// 查询当前焦点的上下文。密码字段不提供内容。
    pub fn ime_context(&mut self) -> ImeContext {
        let app = &mut *self.app;
        let zoom = app.zoom();
        let mut context = ImeContext {
            allowed: app.takes_text() && app.input.pending_chord.is_none(),
            cursor: app
                .ime
                .cursor
                .map(|rect| Rect::new(rect.x * zoom, rect.y * zoom, rect.w * zoom, rect.h * zoom)),
            ..Default::default()
        };
        if !context.allowed {
            return context;
        }
        if let Some(field) = app.focused_field() {
            if field.is_masked() {
                return context;
            }
            let (a, b) = field.selection();
            let caret = field.caret();
            let start_byte = field.text()[..caret]
                .char_indices()
                .rev()
                .nth(CONTEXT - 1)
                .map_or(0, |(i, _)| i);
            let end_byte = field.text()[caret..]
                .char_indices()
                .nth(CONTEXT)
                .map_or(field.text().len(), |(i, _)| caret + i);
            context.base = start_byte;
            context.text = field.text()[start_byte..end_byte].to_owned();
            let units = |at: usize| field.text()[start_byte..at].encode_utf16().count();
            context.end = units(caret);
            context.start = if a < start_byte || b > end_byte {
                context.end
            } else {
                units(if caret == a { b } else { a })
            };
        } else if app.focus == Focus::Editor
            && let Some(doc) = app.editor.active()
        {
            let head = doc.selection.head;
            let anchor = doc.selection.anchor;
            let base = head.saturating_sub(CONTEXT);
            let end = (head + CONTEXT).min(doc.text().end_pos());
            context.text = doc.text().substring(base, end);
            context.base = base;
            let units = |pos: usize| {
                context
                    .text
                    .chars()
                    .take(pos - base)
                    .map(char::len_utf16)
                    .sum()
            };
            context.end = units(head);
            context.start = if (base..=end).contains(&anchor) {
                units(anchor)
            } else {
                context.end
            };
        }
        context
    }

    /// 仅在输入法请求修改选区时把局部 UTF-16 偏移转回字段字节偏移或文档字符位置。
    pub fn select(&mut self, start: usize, end: usize) {
        let context = self.ime_context();
        if !context.allowed || (start, end) == (context.start, context.end) {
            return;
        }
        let app = &mut *self.app;
        if let Some(field) = app.focused_field() {
            if field.is_masked() {
                return;
            }
            let byte = |units| {
                context.base
                    + context
                        .text
                        .char_indices()
                        .nth(context.position(units) - context.base)
                        .map_or(context.text.len(), |(i, _)| i)
            };
            field.set_caret(byte(start), false);
            field.set_caret(byte(end), true);
        } else if app.focus == Focus::Editor
            && let Some(doc) = app.editor.active_mut()
        {
            let position = |offset| {
                winc_core::movement::snap_to_grapheme(doc.text(), context.position(offset))
            };
            doc.set_primary(Selection::new(position(start), position(end)));
        }
        app.reset_blink();
        app.request_redraw();
    }
}
