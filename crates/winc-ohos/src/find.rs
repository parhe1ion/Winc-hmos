//! 当前文档的纯文本查找。起点、大小写和首尾循环规则与桌面端共用。

use winc_core::Selection;
use winc_editor::{Document, Search};

pub(crate) fn find(doc: &mut Document, text: &str, backwards: bool) -> Result<(), String> {
    if text.is_empty() {
        return Err("请输入查找内容".into());
    }
    let mut search = Search::default();
    search.query = text.to_owned();
    let pos = search.navigation_start(doc.selection, backwards);
    loop {
        search.update(doc);
        if let Some(message) = search.error() {
            return Err(message.to_owned());
        }
        if let Some((start, end)) = search.next_from(pos, backwards) {
            doc.set_primary(Selection::new(start, end));
            doc.reveal(start);
            doc.reveal(end);
            return Ok(());
        }
        // 分段查找尚未到达起点，或超过匹配窗口后需要重新加载相邻的一段。
        if search.is_complete() {
            return Err("未找到匹配内容".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winc_editor::{DocumentId, MAX_MATCHES};

    #[test]
    fn wraps_in_both_directions_and_uses_character_offsets() {
        let mut doc = Document::from_text(DocumentId(1), "中🌊aB\r\n空 Ab");
        for (backwards, start) in [(false, 2), (false, 8), (false, 2), (true, 8), (true, 2)] {
            find(&mut doc, "ab", backwards).unwrap();
            assert_eq!(doc.selection, Selection::new(start, start + 2));
        }
        doc.set_primary(Selection::new(10, 8));
        find(&mut doc, "AB", true).unwrap();
        assert_eq!(doc.selection, Selection::new(2, 4));
        assert!(!doc.is_dirty());
    }

    #[test]
    fn literal_query_and_failed_search_keep_document_and_selection() {
        let mut doc = Document::from_text(DocumentId(2), "abc a.c");
        find(&mut doc, "a.c", false).unwrap();
        let before = doc.selection;
        assert_eq!(before, Selection::new(4, 7));
        assert!(find(&mut doc, "", false).is_err());
        assert!(find(&mut doc, "不存在", true).is_err());
        assert_eq!(doc.selection, before);
        assert!(!doc.is_dirty());
        assert!(doc.replace_text_range(4..7, "编辑".into(), Selection::point(0)));
        find(&mut doc, "编辑", false).unwrap();
        assert_eq!(doc.selection, Selection::new(4, 6));
        assert!(doc.is_dirty());
    }

    #[test]
    fn moves_beyond_a_full_search_window() {
        let total = MAX_MATCHES + 5;
        let mut doc = Document::from_text(DocumentId(3), &"x\n".repeat(total));
        find(&mut doc, "x", true).unwrap();
        assert_eq!(doc.selection, Selection::new(2 * total - 2, 2 * total - 1));
        find(&mut doc, "x", false).unwrap();
        assert_eq!(doc.selection, Selection::new(0, 1));
    }
}
