//! 桌面和鸿蒙编辑区共用的 CPUI 等宽字形绘制，支持 emoji 序列和复杂文字整形。

pub mod shaped;

use cpui_render::{Color, Font, Frame, Rect};
use shaped::SHAPED_RUN;
use winc_core::text;

/// 在等宽网格上绘制从 `chars[col]` 起的一个单位，返回已处理的字符数。
///
/// 字体参数依次为字体、字符格宽度和当前字符的像素宽度。
/// 表情序列仍以整格合成，整形范围不超过当前显示行。
///
/// # Panics
///
/// `col` 不在 `chars` 内时触发异常。
pub fn draw_grid_char(
    frame: &mut Frame<'_>,
    font: (Font, f32, f32),
    at: (f32, f32),
    (chars, col): (&[char], usize),
    color: Color,
    clip: Rect,
) -> usize {
    draw_grid_unit(frame, font, at, &chars[col..], true, color, clip)
}

/// 与 [`draw_grid_char`] 相同，需要整形的一段文字只画开头的一个字形簇：块状光标下的字。
///
/// # Panics
///
/// `col` 不在 `chars` 内时触发异常。
pub fn draw_grid_cluster(
    frame: &mut Frame<'_>,
    font: (Font, f32, f32),
    at: (f32, f32),
    (chars, col): (&[char], usize),
    color: Color,
    clip: Rect,
) -> usize {
    draw_grid_unit(frame, font, at, &chars[col..], false, color, clip)
}

/// 槽位按整数物理像素取整引入的最大误差（物理像素）。
const SLOT_ROUNDING: f32 = 1.5;

/// 返回绘制宽字符 `c` 时交给 [`Frame::cell_char`] 的宽度。
///
/// 槽位 `slot` 取整后可能略窄于字体的字宽，宽度小于字宽时 `cell_char` 会把墨迹宽于槽位的字形
/// 缩小，斜体的倾斜部分也计入墨迹，同一段文字中只有部分字符变小。字宽只超出槽位取整的误差时
/// 改用字宽，字形照常绘制。字宽更大的字形（后备字体）仍按槽位缩放。
fn wide_width(frame: &mut Frame<'_>, font: Font, c: char, slot: f32) -> f32 {
    let advance = frame.advance(font, c);
    if advance > slot && (advance - slot) * frame.scale() <= SLOT_ROUNDING {
        advance
    } else {
        slot
    }
}

/// 绘制 `chars` 开头的一个单位：emoji 序列、需要整形的一段文字（`whole` 为假时只画其中第一个
/// 字形簇）或单个字符，返回绘制的字符数（至少为 1）。
fn draw_grid_unit(
    frame: &mut Frame<'_>,
    (font, cell, slot): (Font, f32, f32),
    (x, baseline): (f32, f32),
    chars: &[char],
    whole: bool,
    color: Color,
    clip: Rect,
) -> usize {
    let c = chars[0];
    let next = chars.get(1).copied();
    if !next.is_some_and(|next| winc_emoji::may_join(c, next)) {
        let shaped = text::shaping::needs_shaping;
        if (shaped(c) || next.is_some_and(shaped))
            && let Some(len) = draw_shaped(
                frame,
                (font, cell),
                (x, baseline),
                chars,
                whole,
                color,
                clip,
            )
        {
            return len;
        }
        let width = match slot {
            slot if slot > cell => wide_width(frame, font, c, slot),
            slot if slot > 0.0 => slot,
            _ => cell,
        };
        frame.cell_char(font, (x, baseline), width, 1, c, color, clip);
        return 1;
    }
    let len = winc_emoji::sequence_len(chars.iter().copied());
    let span = text::sequence_cells(chars[..len].iter().copied(), 0, 1).max(1);
    let unit: String = chars[..len].iter().collect();
    if len == 1 || !frame.cell_sequence(font.size, (x, baseline), cell, span, &unit, color, clip) {
        frame.cell_char(font, (x, baseline), cell, span, c, color, clip);
    }
    len
}

/// 整形绘制 `chars` 开头需要整形的一段文字（见 [`shaped::draw_shaped_run`]），返回绘制的字符数；
/// 开头只有一个不需要整形的字符时不绘制，返回 `None`。`whole` 为假时只画第一个字形簇。
fn draw_shaped(
    frame: &mut Frame<'_>,
    font: (Font, f32),
    at: (f32, f32),
    chars: &[char],
    whole: bool,
    color: Color,
    clip: Rect,
) -> Option<usize> {
    let run = SHAPED_RUN.min(chars.len());
    let len = 1 + chars[1..run]
        .iter()
        .take_while(|&&c| shaped::joins(c))
        .count();
    if len == 1 && !text::shaping::needs_shaping(chars[0]) {
        return None;
    }
    let mut buf = [0; SHAPED_RUN * 4];
    let mut bytes = 0;
    for &c in &chars[..len] {
        bytes += c.encode_utf8(&mut buf[bytes..]).len();
    }
    let run = std::str::from_utf8(&buf[..bytes]).unwrap_or_default();
    let more = chars.get(len).is_some_and(|&c| shaped::joins(c));
    let cells_of = |c| text::char_cells(c, 0, 1);
    let drawn = shaped::draw_shaped_run(frame, font, at, run, cells_of, (whole, more), color, clip);
    let count = run[..drawn].chars().count();
    (count > 0).then_some(count)
}
