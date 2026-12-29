//! 在鸿蒙 PC 的单个 `XComponent` 上显示 Winc 源码。文档和 CPUI 缓存留在 UI 线程。

use std::cell::RefCell;
use std::ptr;

use cpui_render::{Font, FontSet, Frame, Rect, Renderer};
use winc_syntax::{Token, TokenKind, detect, highlight_block};
use winc_theme::LIGHT as THEME;

const SOURCE: &str = include_str!("../../winc-core/src/editing/selection.rs");
const TOP: f32 = 49.0;
const ROW: f32 = 24.0;
const STATUS: f32 = 30.0;
const CODE_X: f32 = 68.0;
const MONO: Font = Font::mono(15.0);

struct Preview {
    rows: Vec<(&'static str, Vec<Token>)>,
    first: usize,
    selected: usize,
    renderer: Option<Renderer>,
}

impl Preview {
    fn new() -> Self {
        let tokens = highlight_block(detect("selection.rs"), SOURCE);
        let rows = SOURCE.lines().zip(tokens).collect();
        Self {
            rows,
            first: 0,
            selected: 8,
            renderer: None,
        }
    }

    fn render(
        &mut self,
        width: u32,
        height: u32,
        density: f32,
        scroll: i32,
        click: f32,
    ) -> Option<*const u32> {
        let size = self
            .renderer
            .as_ref()
            .and_then(Renderer::snapshot)
            .map(|s| (s.width, s.height));
        if size != Some((width, height)) {
            // 先按物理尺寸分配，避免非整数缩放导致离屏缓冲区少一列。
            self.renderer = Some(
                Renderer::offscreen_with(
                    width as f32,
                    height as f32,
                    1.0,
                    THEME.frame_bg,
                    &fonts(),
                )
                .ok()?,
            );
        }
        let renderer = self.renderer.as_mut()?;
        renderer.set_zoom(density);
        let (w, h) = renderer.logical_size();
        let visible = ((h - TOP - STATUS) / ROW).floor().max(1.0) as usize;
        self.first = self
            .first
            .saturating_add_signed(scroll as isize)
            .min(self.rows.len().saturating_sub(visible));
        if (TOP..TOP + visible as f32 * ROW).contains(&click) {
            let index = self.first + ((click - TOP) / ROW) as usize;
            if index < self.rows.len() {
                self.selected = index;
            }
        }
        let first = self.first;
        let selected = self.selected;
        let rows = &self.rows;
        let ok = renderer.draw(|frame| {
            let bounds = frame.bounds();
            let ui = Font::ui(13.0);
            frame.rounded(Rect::new(12.0, 7.0, 121.0, 29.0), 7.0, THEME.tab_fill);
            frame.text(
                ui.bold(),
                (31.0, 26.0),
                "selection.rs",
                THEME.accent,
                bounds,
            );
            if w > 430.0 {
                frame.text(
                    ui,
                    (150.0, 26.0),
                    "crates  /  winc-core  /  src  /  editing",
                    THEME.text_muted,
                    bounds,
                );
            }
            let body = Rect::new(8.0, TOP - 7.0, w - 16.0, h - STATUS - TOP + 7.0);
            frame.rounded(body, 9.0, THEME.editor_bg);
            let clip = body.inset(4.0, 4.0);
            for (i, (line, tokens)) in rows.iter().enumerate().skip(first).take(visible) {
                let y = TOP + (i - first) as f32 * ROW;
                if i == selected {
                    frame.rect_clipped(
                        Rect::new(12.0, y, w - 24.0, ROW),
                        0.0,
                        THEME.current_line,
                        clip,
                    );
                    let len = frame.measure(MONO, line);
                    frame.rect_clipped(Rect::new(CODE_X, y, len, ROW), 0.0, THEME.selection, clip);
                    frame.rect_clipped(
                        Rect::new(CODE_X + len, y + 2.0, 1.5, ROW - 4.0),
                        0.0,
                        THEME.caret,
                        clip,
                    );
                }
                let ink = if i == selected {
                    THEME.gutter_text_current
                } else {
                    THEME.gutter_text
                };
                let number = format!("{:>3}", i + 1);
                frame.text(Font::mono(13.0), (22.0, y + 17.0), &number, ink, clip);
                draw_line(frame, line, tokens, y + 17.0, clip);
            }
            if visible < rows.len() {
                let step = (body.h - 16.0) / rows.len() as f32;
                frame.rounded(
                    Rect::new(
                        w - 16.0,
                        body.y + 8.0 + first as f32 * step,
                        4.0,
                        visible as f32 * step,
                    ),
                    2.0,
                    THEME.scrollbar,
                );
            }
            let label = format!("CPUI   ·   {width} × {height} px");
            frame.text(ui, (18.0, h - 10.0), &label, THEME.text_muted, bounds);
            if w > 500.0 {
                let info = format!("只读     第 {} 行     UTF-8     Rust", selected + 1);
                let x = w - 18.0 - frame.measure(ui, &info);
                frame.text(ui, (x, h - 10.0), &info, THEME.text_muted, bounds);
            }
        });
        if !ok {
            return None;
        }
        Some(renderer.snapshot()?.pixels.as_ptr())
    }
}

fn draw_line(frame: &mut Frame<'_>, line: &str, tokens: &[Token], baseline: f32, clip: Rect) {
    // Winc 高亮使用字符下标，CPUI 使用 UTF-8 字节范围。每行只转换一次。
    let offsets: Vec<_> = line
        .char_indices()
        .map(|(i, _)| i)
        .chain([line.len()])
        .collect();
    let mut x = CODE_X;
    let mut end = 0;
    let plain = THEME.token(TokenKind::Text);
    for token in tokens {
        let start = offsets[token.start];
        if start > end {
            x = frame.text_in(MONO, (x, baseline), line, end..start, plain, clip);
        }
        end = offsets[token.end];
        x = frame.text_in(
            MONO,
            (x, baseline),
            line,
            start..end,
            THEME.token(token.kind),
            clip,
        );
    }
    if end < line.len() {
        frame.text_in(MONO, (x, baseline), line, end..line.len(), plain, clip);
    }
}

#[cfg(target_env = "ohos")]
fn fonts() -> FontSet {
    use cpui_render::FontSpec::Path;
    let chinese = Path("/system/fonts/HarmonyOS_Sans_SC.ttf".into());
    let mut fonts = FontSet::default();
    fonts.mono = vec![
        Path("/system/fonts/NotoSansMono[wdth,wght].ttf".into()),
        chinese.clone(),
    ];
    fonts.ui = vec![Path("/system/fonts/HarmonyOS_Sans.ttf".into()), chinese];
    fonts
}

#[cfg(not(target_env = "ohos"))]
fn fonts() -> FontSet {
    FontSet::default()
}

thread_local! {
    static VIEW: RefCell<Option<Preview>> = const { RefCell::new(None) };
}

// C++ 在当前 UI 线程上同步复制快照。下次绘制或释放前指针有效。
#[allow(unsafe_code, reason = "向鸿蒙原生窗口导出 C 接口")]
#[unsafe(no_mangle)]
extern "C" fn winc_draw(
    width: u32,
    height: u32,
    density: f32,
    scroll: i32,
    click: f32,
) -> *const u32 {
    // 限制单帧快照为 128 MiB，避免原生窗口异常尺寸导致分配失败。
    if width == 0
        || height == 0
        || u64::from(width) * u64::from(height) > 33_554_432
        || !density.is_finite()
        || density <= 0.0
    {
        return ptr::null();
    }
    VIEW.with_borrow_mut(|view| {
        view.get_or_insert_with(Preview::new)
            .render(width, height, density, scroll, click)
            .unwrap_or(ptr::null())
    })
}

#[allow(unsafe_code, reason = "向鸿蒙原生窗口导出 C 接口")]
#[unsafe(no_mangle)]
extern "C" fn winc_release() {
    VIEW.set(None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_surface_does_not_allocate() {
        for (width, height) in [(0, 100), (100, 0), (u32::MAX, u32::MAX)] {
            assert!(winc_draw(width, height, 1.0, 0, -1.0).is_null());
        }
        assert!(winc_draw(100, 100, f32::NAN, 0, -1.0).is_null());
        VIEW.with_borrow(|state| assert!(state.is_none()));
    }

    #[test]
    fn redraw_and_resize_preserve_the_selected_source_line() {
        let mut view = Preview::new();
        assert_eq!(view.rows.len(), SOURCE.lines().count());
        let (width, height) = (1187, 779);
        let pixels = view.render(width, height, 1.9, 0, -1.0).unwrap();
        let before = view
            .renderer
            .as_ref()
            .unwrap()
            .snapshot()
            .unwrap()
            .pixels
            .clone();
        assert_eq!(before.len(), (width * height) as usize);
        assert!(before.windows(2).any(|pair| pair[0] != pair[1]));

        let click = TOP + 3.5 * ROW;
        assert_eq!(view.render(width, height, 1.9, 2, click), Some(pixels));
        assert_eq!((view.first, view.selected), (2, 5));
        assert_ne!(
            before,
            view.renderer.as_ref().unwrap().snapshot().unwrap().pixels
        );

        view.render(911, 601, 1.25, 0, -1.0).unwrap();
        let after = view.renderer.as_ref().unwrap().snapshot().unwrap();
        assert_eq!((after.width, after.height), (911, 601));
        assert_eq!((view.first, view.selected), (2, 5));
        view.render(911, 601, 1.25, i32::MAX, -1.0).unwrap();
        assert_eq!(view.first + 16, view.rows.len());
        view.render(911, 601, 1.25, i32::MIN, -1.0).unwrap();
        assert_eq!(view.first, 0);
    }
}
