//! `RenderUtils.renderText`: the info-line HUD block.
use mod_api::client::hud_layout::PoseOp;
use mod_api::{GuiDraw, Text};

const FONT_HEIGHT: i32 = 9;

/// `HudAlignment` by its config string.
pub struct TextBlock<'a> {
    pub x_off: i32,
    pub y_off: i32,
    pub scale: f64,
    pub text_color: u32,
    pub bg_color: u32,
    pub alignment: &'a str,
    pub background: bool,
    pub shadow: bool,
}

/// `lines` are each a text and its width in font pixels; `width`/`height` are the GUI's.
pub fn render_text(b: &TextBlock, width: i32, height: i32, lines: Vec<(Text, i32)>, ops: &mut Vec<GuiDraw>) {
    render_text_shifted(b, width, height, 0, lines, ops);
}
/// The same moved down by `getHudOffsetForPotions`; returns the height in font pixels.
pub fn render_text_shifted(b: &TextBlock, width: i32, height: i32, shift: i32, lines: Vec<(Text, i32)>, ops: &mut Vec<GuiDraw>) -> i32 {
    if b.scale < 0.0125 || lines.is_empty() {
        return 0;
    }
    let line_height = FONT_HEIGHT + 2;
    let content = lines.len() as i32 * line_height - 2;
    let margin = 2;
    let (w, h) = (width as f64 / b.scale, height as f64 / b.scale);
    let mut y = if b.alignment.starts_with("bottom") {
        h - content as f64 - b.y_off as f64
    } else if b.alignment.starts_with("center") {
        h / 2.0 - content as f64 / 2.0 + b.y_off as f64
    } else {
        (b.y_off + margin) as f64
    };
    y = (y as i32 + shift) as f64;
    if b.scale != 1.0 {
        ops.push(GuiDraw::Push(vec![PoseOp::Scale(b.scale as f32, b.scale as f32)]));
    }
    for (text, text_width) in lines {
        let x = if b.alignment.ends_with("right") {
            (w - text_width as f64 - b.x_off as f64 - margin as f64) as i32
        } else if b.alignment.ends_with("center") || b.alignment == "center" {
            (w / 2.0 - text_width as f64 / 2.0 - b.x_off as f64) as i32
        } else {
            b.x_off + margin
        };
        let top = y as i32;
        y += line_height as f64;
        if b.background {
            ops.push(GuiDraw::Fill { x0: x - margin, y0: top - margin, x1: x + text_width, y1: top + FONT_HEIGHT, color: b.bg_color });
        }
        ops.push(GuiDraw::Text { text, x, y: top, color: b.text_color, shadow: b.shadow });
    }
    if b.scale != 1.0 {
        ops.push(GuiDraw::Pop);
    }
    content + margin * 2
}
