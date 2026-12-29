//! 文档的可见区域。CPUI 绘制、鼠标命中和输入法候选框共用逻辑像素和 Winc 的显示列。

use std::ops::Range;

use cpui_render::{Font, FontSet, Frame, Rect, Renderer};
use serde::Serialize;
use winc_core::{Lines, Selection, movement, text};
use winc_editor::Document;
use winc_grid::draw_grid_char;
use winc_syntax::{Token, TokenKind};
use winc_theme::{DARK, LIGHT, Palette};

const TOP: f32 = 6.0;
const BAR: f32 = 13.0;

#[derive(Serialize)]
pub(super) struct Caret {
    x: f32,
    y: f32,
    height: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Layout {
    width: f32,
    height: f32,
    font: f32,
    cell: f32,
    row: f32,
    gutter: f32,
}

impl Default for Layout {
    fn default() -> Self {
        Self::new(900.0, 600.0, 1.0, 15.0, 1)
    }
}

impl Layout {
    fn new(width: f32, height: f32, density: f32, font: f32, lines: usize) -> Self {
        let rounded = |size: f32| (size * density).round() / density;
        let cell = rounded(font * 0.60);
        let row = rounded(font * 1.6);
        let gutter = rounded(26.0 + (lines.max(100).ilog10() + 1) as f32 * cell);
        Self {
            width,
            height,
            font,
            cell,
            row,
            gutter,
        }
    }

    pub(super) fn page(self) -> usize {
        ((self.height - TOP) / self.row).floor().max(1.0) as usize
    }

    fn max_line(self, doc: &Document) -> usize {
        doc.text().line_count().saturating_sub(self.page())
    }

    fn origin(self, doc: &Document) -> f32 {
        self.gutter - doc.scroll_x
    }

    fn x(self, doc: &Document, line: usize, col: usize, tab: usize) -> f32 {
        self.origin(doc) + doc.col_to_cell(line, col, tab) as f32 * self.cell
    }

    fn y(self, doc: &Document, line: usize) -> f32 {
        TOP + (line as f64 - doc.scroll_line) as f32 * self.row
    }

    pub(super) fn caret(self, doc: &Document, tab: usize) -> Caret {
        let (line, col) = doc.text().pos_to_line_col(doc.selection.head);
        Caret {
            x: self.x(doc, line, col, tab).max(self.gutter).min(self.width),
            y: self
                .y(doc, line)
                .max(0.0)
                .min((self.height - self.row).max(0.0)),
            height: self.row,
        }
    }

    pub(super) fn reveal(self, doc: &mut Document, tab: usize) {
        let (line, col) = doc.text().pos_to_line_col(doc.selection.head);
        let min = (line + 1).saturating_sub(self.page());
        doc.scroll_line = doc.scroll_line.clamp(min as f64, line as f64);
        let x = doc.col_to_cell(line, col, tab) as f32 * self.cell;
        let space = (self.width - BAR - self.gutter - self.cell).max(0.0);
        doc.scroll_x = doc.scroll_x.clamp((x - space).max(0.0), x);
        self.scroll(doc, 0.0, 0.0, tab);
    }

    pub(super) fn scroll(self, doc: &mut Document, lines: f64, cells: f32, tab: usize) {
        doc.scroll_line = (doc.scroll_line + lines).clamp(0.0, self.max_line(doc) as f64);
        if cells != 0.0 {
            let first = doc.scroll_line as usize;
            let end = (first + self.page() + 1).min(doc.text().line_count());
            let widest = (first..end)
                .map(|l| {
                    doc.whole_line_cells(l, tab).map_or_else(
                        || doc.col_to_cell(l, doc.text().line_len(l), tab),
                        |(len, _)| len,
                    )
                })
                .max()
                .unwrap_or(0);
            let limit = ((widest + 3) as f32 * self.cell + self.gutter + BAR - self.width).max(0.0);
            doc.scroll_x = (doc.scroll_x + cells * self.cell).clamp(0.0, limit);
        }
    }

    fn hit(self, doc: &Document, x: f32, y: f32, tab: usize) -> (usize, usize) {
        let row = doc.scroll_line + f64::from((y - TOP) / self.row);
        let line = (row.floor() as usize).min(doc.text().line_count() - 1);
        let cell = ((x - self.origin(doc)) / self.cell).round() as usize;
        let col = doc.cell_to_col(line, cell, tab);
        let pos = doc.text().line_col_to_pos(line, col);
        (line, movement::snap_to_grapheme(doc.text(), pos))
    }

    fn thumb(self, doc: &Document) -> Rect {
        let count = doc.text().line_count();
        let h = (self.height * self.page() as f32 / count as f32)
            .max(30.0)
            .min(self.height);
        let y = (self.height - h) * (doc.scroll_line / self.max_line(doc).max(1) as f64) as f32;
        Rect::new(self.width - 9.0, y, 5.0, h)
    }

    pub(super) fn pointer(
        self,
        doc: &mut Document,
        tab: usize,
        drag: &mut Option<Drag>,
        event: Pointer,
    ) {
        let Pointer { x, y, extend, kind } = event;
        if kind == PointerKind::Up {
            *drag = None;
            return;
        }
        if kind == PointerKind::Down && x >= self.width - BAR && self.max_line(doc) > 0 {
            let thumb = self.thumb(doc);
            let grab = if (thumb.y..=thumb.y + thumb.h).contains(&y) {
                y - thumb.y
            } else {
                thumb.h / 2.0
            };
            *drag = Some(Drag::Scrollbar(grab));
        } else if kind != PointerKind::Move {
            let (line, pos) = self.hit(doc, x, y, tab);
            let mut selection = doc.selection.moved_to(pos, extend);
            if x < self.gutter || kind == PointerKind::Line {
                let range = doc.text().line_span(line);
                selection = Selection::new(range.start, range.end);
                *drag = Some(Drag::Lines(line));
            } else {
                if kind == PointerKind::Word {
                    let (from, to) = movement::word_at(doc.text(), pos);
                    selection = Selection::new(from, to);
                }
                *drag = Some(Drag::Select);
            }
            doc.set_primary(selection);
            return;
        }
        match *drag {
            Some(Drag::Scrollbar(grab)) => {
                let travel = (self.height - self.thumb(doc).h).max(1.0);
                let fraction = ((y - grab) / travel).clamp(0.0, 1.0);
                doc.scroll_line = (f64::from(fraction) * self.max_line(doc) as f64).round();
            }
            Some(mode) => {
                let (line, pos) = self.hit(doc, x, y, tab);
                let selection = if let Drag::Lines(anchor) = mode {
                    let first = doc.text().line_span(anchor);
                    let last = doc.text().line_span(line);
                    if anchor <= line {
                        Selection::new(first.start, last.end)
                    } else {
                        Selection::new(first.end, last.start)
                    }
                } else {
                    doc.selection.moved_to(pos, true)
                };
                doc.set_primary(selection);
                self.reveal(doc, tab);
            }
            None => {}
        }
    }

    fn paint(
        self,
        frame: &mut Frame<'_>,
        doc: &mut Document,
        tab: usize,
        preview: Option<Range<usize>>,
        p: &Palette,
    ) {
        let bounds = frame.bounds();
        frame.rect_clipped(bounds, 0.0, p.editor_bg, bounds);
        let first = doc.scroll_line as usize;
        let end = (first + self.page() + 1).min(doc.text().line_count());
        let width = (self.width - self.gutter - BAR).max(1.0);
        let clip = Rect::new(self.gutter - 2.0, 0.0, width + 2.0, self.height);
        let selected = doc.selection.range();
        let (active, head) = doc.text().pos_to_line_col(doc.selection.head);
        let font = Font::mono(self.font);
        let metric = frame.metrics(font);
        let offset = (self.row - metric.ascent - metric.descent) / 2.0 + metric.ascent;
        let mut tokens = Vec::new();
        doc.prepare_highlight_range(first..end);
        for line in first..end {
            let y = self.y(doc, line);
            let baseline = y + offset;
            let current = line == active;
            let tone = if current {
                p.gutter_text_current
            } else {
                p.gutter_text
            };
            let num = Font::mono(self.font - 2.0);
            let number = (line + 1).to_string();
            let left = self.gutter - 16.0 - frame.measure(num, &number);
            frame.text(num, (left, baseline), &number, tone, bounds);
            if current && selected.is_empty() {
                frame.rect_clipped(
                    Rect::new(clip.x, y, clip.w, self.row),
                    0.0,
                    p.current_line,
                    clip,
                );
            }
            let start = doc.text().line_start(line);
            let finish = doc.text().line_end(line);
            let line_range = |range: &Range<usize>| {
                if range.is_empty() || range.end <= start || range.start > finish {
                    return None;
                }
                let x = self.x(doc, line, range.start.saturating_sub(start), tab);
                let last = range.end.min(finish) - start;
                let right =
                    self.x(doc, line, last, tab) + if range.end > finish { self.cell } else { 0.0 };
                Some((x, right - x))
            };
            if let Some((x, w)) = line_range(&selected) {
                frame.rect_clipped(Rect::new(x, y, w, self.row), 0.0, p.selection, clip);
            }
            if let Some((x, w)) = preview.as_ref().and_then(line_range) {
                frame.rect_clipped(
                    Rect::new(x, y + self.row - 2.0, w, 1.5),
                    0.0,
                    p.accent,
                    clip,
                );
            }
            tokens.clear();
            doc.highlight_tokens(line, &mut tokens);
            let left_cell = (doc.scroll_x / self.cell) as usize;
            let right_cell = left_cell + (width / self.cell).ceil() as usize + 1;
            let span = doc.long_line_span(line, left_cell..right_cell, tab);
            let chars;
            let (slice, base, mut cell) = if let Some(span) = &span {
                (&span.chars[..], span.col, span.cell)
            } else {
                chars = doc
                    .text()
                    .line_content(line)
                    .slice()
                    .chars()
                    .take(doc.line_limit(line))
                    .collect::<Vec<_>>();
                (&chars[..], 0, 0)
            };
            let rule = doc.cell_rule(tab).with_advance(text::Advance::GRID);
            let mut behind = text::Behind::default();
            let mut ink = 0;
            let mut next = 0;
            for (index, &ch) in slice.iter().enumerate() {
                let at = cell;
                if at > right_cell {
                    break;
                }
                cell += behind.cells(ch, at, rule);
                if index < next || cell < left_cell || ch.is_control() || ch == ' ' {
                    continue;
                }
                let col = index + base;
                while ink < tokens.len() && tokens[ink].end <= col {
                    ink += 1;
                }
                let kind = tokens
                    .get(ink)
                    .filter(|t: &&Token| t.start <= col)
                    .map_or(TokenKind::Text, |t| t.kind);
                let x = self.origin(doc) + at as f32 * self.cell;
                let font = (font, self.cell, (cell - at) as f32 * self.cell);
                next = index
                    + draw_grid_char(
                        frame,
                        font,
                        (x, baseline),
                        (slice, index),
                        p.token(kind),
                        clip,
                    );
            }
            if current {
                let x = self.x(doc, line, head, tab);
                frame.rect_clipped(
                    Rect::new(x, y + 2.0, 1.6, self.row - 4.0),
                    0.0,
                    p.caret,
                    clip,
                );
            }
        }
        if self.max_line(doc) > 0 {
            frame.rounded(self.thumb(doc), 2.5, p.scrollbar);
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Drag {
    Select,
    Lines(usize),
    Scrollbar(f32),
}

#[derive(serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) enum PointerKind {
    Down,
    Move,
    Up,
    Word,
    Line,
}

#[derive(serde::Deserialize)]
pub(super) struct Pointer {
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub extend: bool,
    pub kind: PointerKind,
}

#[derive(Default)]
pub(super) struct View {
    pub layout: Layout,
    pub drag: Option<Drag>,
    pub renderer: Option<Renderer>,
    pub dark: bool,
}

impl View {
    pub(super) fn draw(
        &mut self,
        doc: &mut Document,
        tab: usize,
        preview: Option<Range<usize>>,
        size: (u32, u32),
        density: f32,
        font: f32,
    ) -> Option<*const u32> {
        let palette = if self.dark { &DARK } else { &LIGHT };
        let existing = self
            .renderer
            .as_ref()
            .and_then(Renderer::snapshot)
            .map(|s| (s.width, s.height));
        if existing != Some(size) {
            self.renderer = None;
            self.renderer = Some(
                Renderer::offscreen_with(
                    size.0 as f32,
                    size.1 as f32,
                    1.0,
                    palette.editor_bg,
                    &fonts(),
                )
                .ok()?,
            );
        }
        let renderer = self.renderer.as_mut()?;
        renderer.set_zoom(density);
        let (w, h) = renderer.logical_size();
        let layout = Layout::new(w, h, density, font, doc.text().line_count());
        self.layout = layout;
        layout.scroll(doc, 0.0, 0.0, tab);
        let ok = renderer.draw(|frame| layout.paint(frame, doc, tab, preview.clone(), palette));
        ok.then_some(renderer.snapshot()?.pixels.as_ptr())
    }
}

#[cfg(target_env = "ohos")]
fn fonts() -> FontSet {
    use cpui_render::FontSpec::Path;
    let chinese = Path("/system/fonts/HarmonyOS_Sans_SC.ttf".into());
    let emoji = Path("/system/fonts/HMOSColorEmojiCompat.ttf".into());
    let mut fonts = FontSet::default();
    fonts.mono = vec![
            Path("/system/fonts/NotoSansMono[wdth,wght].ttf".into()),
            chinese.clone(),
            emoji.clone(),
        ];
    fonts.ui = vec![
            Path("/system/fonts/HarmonyOS_Sans.ttf".into()),
            chinese,
            emoji,
        ];
    fonts
}

#[cfg(not(target_env = "ohos"))]
fn fonts() -> FontSet {
    FontSet::default()
}
