//! 键盘和输入法只提交 Winc 命令。发送给系统的上下文限制在光标附近，偏移使用 UTF-16。

use std::ops::Range;

use serde::Serialize;
use winc_core::{Lines, Selection, movement, transform::JsonLayout};
use winc_editor::{Command, Document};

use super::view::Layout;

const CONTEXT: usize = 512;

#[derive(Serialize)]
pub(super) struct Surrounding {
    pub text: String,
    pub start: usize,
    pub end: usize,
    #[serde(skip)]
    base: usize,
}

impl Surrounding {
    pub fn new(doc: &Document) -> Self {
        let head = doc.selection.head;
        let anchor = doc.selection.anchor;
        let base = head.saturating_sub(CONTEXT);
        let end = (head + CONTEXT).min(doc.text().end_pos());
        let text = doc.text().substring(base, end);
        // 过长的选区只告诉输入法光标位置。剪切、粘贴仍对原选区执行。
        let anchor = if (base..=end).contains(&anchor) {
            anchor
        } else {
            head
        };
        let units = |pos: usize| text.chars().take(pos - base).map(char::len_utf16).sum();
        Self {
            start: units(anchor),
            end: units(head),
            text,
            base,
        }
    }

    fn position(&self, units: usize) -> usize {
        let mut left = units;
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

    pub fn selection(&self, doc: &Document, start: usize, end: usize) -> Selection {
        let pos = |units| movement::snap_to_grapheme(doc.text(), self.position(units));
        Selection::new(pos(start), pos(end))
    }
}

pub(super) fn command(name: &str, word: bool, extend: bool) -> Result<Command, String> {
    use Command::*;
    Ok(match name {
        "left" => MoveLeft { word, extend },
        "right" => MoveRight { word, extend },
        "up" => MoveUp { extend },
        "down" => MoveDown { extend },
        "pageUp" => PageUp { extend },
        "pageDown" => PageDown { extend },
        "home" if word => DocStart { extend },
        "end" if word => DocEnd { extend },
        "home" => LineStart { extend },
        "end" => LineEnd { extend },
        "all" => SelectAll,
        "backspace" => Backspace { word },
        "delete" => Delete { word },
        "newline" => Newline,
        "tab" if extend => Outdent,
        "tab" => Indent,
        "comment" => ToggleComment,
        "undo" => Undo,
        "redo" => Redo,
        "duplicate" => Duplicate,
        "deleteLine" => DeleteLine,
        "format" => ReformatJson(JsonLayout::Pretty),
        _ => return Err(format!("无法识别编辑命令 {name}")),
    })
}

#[derive(Default)]
pub(super) struct Composition {
    before: Option<Selection>,
}

impl Composition {
    pub fn range(&self, doc: &Document) -> Option<Range<usize>> {
        self.before
            .map(|selection| selection.from()..doc.selection.head)
    }

    pub fn cancel(&mut self, doc: &mut Document) {
        if let Some(selection) = self.before.take() {
            doc.end_provisional();
            doc.set_primary(selection);
        }
    }

    pub fn preview(
        &mut self,
        doc: &mut Document,
        mut text: String,
        start: i32,
        end: i32,
        layout: Layout,
        tab: usize,
    ) -> Result<(), String> {
        if start >= 0 && end >= start {
            let context = Surrounding::new(doc);
            let selection = context.selection(doc, start as usize, end as usize);
            if let Some(range) = self.range(doc) {
                if selection.from() < range.start || selection.to() > range.end {
                    return Err("预编辑范围超出当前组词区域".into());
                }
                let prefix = doc.text().substring(range.start, selection.from());
                let suffix = doc.text().substring(selection.to(), range.end);
                text = format!("{prefix}{text}{suffix}");
            } else {
                doc.set_primary(selection);
            }
        }
        self.cancel(doc);
        if !text.is_empty() {
            let cmd = Command::Paste(text);
            if let Some(reason) = doc.edit_blocked(&cmd) {
                return Err(reason.into());
            }
            self.before = Some(doc.selection);
            doc.begin_provisional();
            doc.execute_provisional(cmd, layout.page(), tab, winc_config::AutoPairs::default());
        }
        layout.reveal(doc, tab);
        Ok(())
    }

    pub fn commit(
        &mut self,
        doc: &mut Document,
        text: String,
        layout: Layout,
        tab: usize,
    ) -> Result<(), String> {
        let composing = self.before.is_some();
        self.cancel(doc);
        if text.is_empty() {
            return Ok(());
        }
        let command = if composing || !text.is_ascii() || text.len() > 1 {
            // 将候选词作为完整的一次编辑，避免与前后的连续按键合并。
            Command::Paste(text)
        } else {
            Command::Insert(text)
        };
        execute(doc, command, layout, tab)
    }
}

pub(super) fn delete(
    doc: &mut Document,
    left: bool,
    length: usize,
    layout: Layout,
    tab: usize,
) -> Result<(), String> {
    if length == 0 {
        return Ok(());
    }
    let cmd = if left {
        Command::Backspace { word: false }
    } else {
        Command::Delete { word: false }
    };
    if let Some(reason) = doc.edit_blocked(&cmd) {
        return Err(reason.into());
    }
    if doc.selection.is_empty() && length > 1 {
        let head = doc.selection.head;
        let from = if left {
            head.saturating_sub(length)
        } else {
            head
        };
        let to = if left {
            head
        } else {
            head.saturating_add(length).min(doc.text().end_pos())
        };
        let text = doc.text().substring(from, to);
        let mut units = 0;
        let mut count = 0;
        let mut iter = text.chars();
        while units < length {
            let Some(ch) = (if left { iter.next_back() } else { iter.next() }) else {
                break;
            };
            units += ch.len_utf16();
            count += 1;
        }
        let target = if left { head - count } else { head + count };
        let start = movement::snap_to_grapheme(doc.text(), target);
        let end = if !left && start != target {
            movement::next_grapheme(doc.text(), start)
        } else {
            start
        };
        doc.set_primary(Selection::new(head, end));
    }
    execute(doc, cmd, layout, tab)
}

pub(super) fn execute(
    doc: &mut Document,
    cmd: Command,
    layout: Layout,
    tab: usize,
) -> Result<(), String> {
    if let Some(reason) = doc.edit_blocked(&cmd) {
        return Err(reason.into());
    }
    if let Command::ReformatJson(mode) = cmd
        && doc.json_problem(mode).is_some()
    {
        return Err("请选中有效的 JSON，或打开 JSON 文档".into());
    }
    doc.execute(cmd, layout.page(), tab);
    layout.reveal(doc, tab);
    Ok(())
}
