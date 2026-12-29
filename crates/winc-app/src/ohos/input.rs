//! 输入法按 UTF-16 码元报告文本范围，普通按键交由桌面键位设置处理。

use super::Session;

/// 找到不拆开代理对的字节边界。
fn byte(text: &str, mut offset: usize) -> Option<usize> {
    for (i, ch) in text.char_indices() {
        if offset == 0 {
            return Some(i);
        }
        offset = offset.checked_sub(ch.len_utf16())?;
    }
    (offset == 0).then_some(text.len())
}

impl Session {
    pub(super) fn press(&mut self, name: &str, ctrl: bool, shift: bool) {
        let (name, ctrl) = match name {
            "all" => ("a", true),
            "copy" => ("c", true),
            "cut" => ("x", true),
            "paste" => ("v", true),
            _ => (name, ctrl),
        };
        self.desktop.key(name, ctrl, shift, false, true);
        self.desktop.key(name, false, false, false, false);
    }

    pub(super) fn preview(&mut self, mut text: String, start: i32, end: i32) -> Result<(), String> {
        if start >= 0 && end >= start {
            let context = self.desktop.ime_context();
            let current = self.desktop.preedit();
            if current.is_empty() {
                self.desktop.select(start as usize, end as usize);
            } else {
                let base = context.start.min(context.end);
                let index = |offset: i32| {
                    (offset as usize)
                        .checked_sub(base)
                        .and_then(|n| byte(current, n))
                        .ok_or(winc_i18n::t!("ohos-preedit-outside"))
                };
                let from = index(start)?;
                let to = index(end)?;
                text = format!("{}{}{}", &current[..from], text, &current[to..]);
            }
        }
        self.desktop.preview(text);
        Ok(())
    }

    pub(super) fn delete(&mut self, left: bool, length: usize) {
        if length == 0 {
            return;
        }
        let context = self.desktop.ime_context();
        // 一个码元仍按桌面的字素删除，避免把 emoji 拆开。已有选区时只删除选区。
        if length > 1 && context.start == context.end {
            let head = context.end;
            let tail = if left {
                head.saturating_sub(length)
            } else {
                head.saturating_add(length)
            };
            self.desktop.select(head, tail);
        }
        self.press(if left { "backspace" } else { "delete" }, false, false);
    }
}
