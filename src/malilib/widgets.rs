//! The vanilla widgets Cloth Config places in its rows: `Button`, `EditBox` and
//! `AbstractSliderButton`, drawn with the game's sprites.

use mod_api::Text;

use crate::compat::CursorShape;

use super::gfx::{Cx, Dim, Gfx, KeyEvent, LINE_HEIGHT, MouseEvent, colored};

const WHITE: u32 = 0xFFFF_FFFF;
const INACTIVE: u32 = 0xFFA0_A0A0;

/// `Button`.
#[derive(Clone, Default)]
pub struct Button {
    pub dim: Dim,
    pub active: bool,
    pub focused: bool,
}

impl Button {
    pub fn new(width: i32) -> Self {
        Button { dim: Dim::new(0, 0, width, 20), active: true, focused: false }
    }

    pub fn render(&self, g: &mut Gfx, message: &Text) {
        let hovered = g.mouse_over(self.dim);
        let sprite = match (self.active, hovered || self.focused) {
            (false, _) => "widget/button_disabled",
            (true, true) => "widget/button_highlighted",
            (true, false) => "widget/button",
        };
        let d = self.dim;
        g.blit_sprite(sprite, d.x, d.y, d.width, d.height);
        let color = if self.active { WHITE } else { INACTIVE };
        g.scrolling_text(message, d.x + 2, d.x_limit() - 2, d.y, d.y_limit(), color);
        if hovered {
            g.control_cursor(self.active, CursorShape::PointingHand);
        }
    }

    /// True when a left click presses it, with its click sound.
    pub fn clicked(&self, cx: &Cx, e: &MouseEvent) -> bool {
        let hit = self.active && e.button == 0 && self.dim.contains(e.x, e.y);
        if hit {
            cx.play_down_sound();
        }
        hit
    }

    pub fn key_pressed(&self, cx: &Cx, e: &KeyEvent) -> bool {
        let hit = self.active && self.focused && e.is_selection();
        if hit {
            cx.play_down_sound();
        }
        hit
    }
}

/// `EditBox`, bordered. `value` is what `getValue` gives.
pub struct EditBox {
    pub dim: Dim,
    value: Vec<char>,
    cursor: usize,
    highlight: usize,
    display: usize,
    focused: bool,
    focused_time: u64,
    pub editable: bool,
    pub text_color: u32,
    /// `setBordered`: a borderless box draws its text at its corner.
    pub bordered: bool,
    /// `insertText` of the number entries (`stripAddText`).
    pub filter: fn(&str) -> String,
}

const MAX_LENGTH: usize = 999_999;

impl EditBox {
    pub fn new(value: &str, width: i32, height: i32) -> Self {
        let mut b = EditBox {
            dim: Dim::new(0, 0, width, height),
            value: Vec::new(),
            cursor: 0,
            highlight: 0,
            display: 0,
            focused: false,
            focused_time: 0,
            editable: true,
            text_color: 0xFFE0_E0E0,
            bordered: true,
            filter: |s| s.to_owned(),
        };
        b.set_value(value);
        b
    }

    pub fn value(&self) -> String {
        self.value.iter().collect()
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// `setValue`: the cursor goes to the end.
    pub fn set_value(&mut self, value: &str) {
        self.value = value.chars().take(MAX_LENGTH).collect();
        self.cursor = self.value.len();
        self.highlight = self.cursor;
        self.display = 0;
    }

    pub fn set_focused(&mut self, cx: &Cx, focused: bool) {
        if focused && !self.focused {
            self.focused_time = cx.host.millis();
        }
        self.focused = focused;
    }

    fn padding(&self) -> i32 {
        if self.bordered { 4 } else { 0 }
    }

    fn inner_width(&self) -> i32 {
        self.dim.width - 2 * self.padding()
    }

    /// `moveCursorToStart(false)`.
    pub fn move_to_start(&mut self) {
        (self.cursor, self.highlight, self.display) = (0, 0, 0);
    }

    fn part(&self, from: usize, to: usize) -> String {
        self.value[from..to.max(from)].iter().collect()
    }

    /// `font.plainSubstrByWidth(value.substring(display), inner)`, as a count.
    fn visible_from(&self, cx: &Cx, from: usize) -> usize {
        let mut end = from;
        while end < self.value.len() && cx.str_width(&self.part(from, end + 1)) <= self.inner_width() {
            end += 1;
        }
        end - from
    }

    fn scroll_to(&mut self, cx: &Cx, position: usize) {
        self.display = self.display.min(self.value.len());
        let last = self.display + self.visible_from(cx, self.display);
        if position == self.display {
            let mut back = position;
            while back > 0 && cx.str_width(&self.part(back - 1, position)) <= self.inner_width() {
                back -= 1;
            }
            self.display = back;
        } else if position > last {
            self.display += position - last;
        } else if position <= self.display {
            self.display = position;
        }
    }

    fn move_to(&mut self, cx: &Cx, position: usize, select: bool) {
        self.cursor = position.min(self.value.len());
        if !select {
            self.highlight = self.cursor;
        }
        self.scroll_to(cx, self.cursor);
    }

    fn selection(&self) -> (usize, usize) {
        (self.cursor.min(self.highlight), self.cursor.max(self.highlight))
    }

    /// `insertText`: over the selection.
    fn insert(&mut self, cx: &Cx, text: &str) {
        if !self.editable {
            return;
        }
        let text: Vec<char> =
            (self.filter)(text).chars().filter(|c| *c != '§' && *c >= ' ' && *c != '\u{7f}').collect();
        let (start, end) = self.selection();
        let room = MAX_LENGTH - (self.value.len() - (end - start));
        let n = text.len().min(room);
        self.value.splice(start..end, text.into_iter().take(n));
        self.cursor = start + n;
        self.highlight = self.cursor;
        self.scroll_to(cx, self.cursor);
    }

    fn word_position(&self, direction: i32) -> usize {
        let mut i = self.cursor;
        if direction < 0 {
            while i > 0 && self.value[i - 1] == ' ' {
                i -= 1;
            }
            while i > 0 && self.value[i - 1] != ' ' {
                i -= 1;
            }
        } else {
            while i < self.value.len() && self.value[i] != ' ' {
                i += 1;
            }
            while i < self.value.len() && self.value[i] == ' ' {
                i += 1;
            }
        }
        i
    }

    fn delete(&mut self, cx: &Cx, direction: i32, word: bool) {
        if !self.editable {
            return;
        }
        if self.cursor == self.highlight {
            let other = if word {
                self.word_position(direction)
            } else if direction < 0 {
                self.cursor.saturating_sub(1)
            } else {
                (self.cursor + 1).min(self.value.len())
            };
            self.highlight = other;
        }
        let (start, end) = self.selection();
        self.value.drain(start..end);
        self.cursor = start;
        self.highlight = start;
        self.scroll_to(cx, start);
    }

    pub fn key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        if !self.focused {
            return false;
        }
        let (shift, control) = (e.has_shift_down(), e.has_control_down());
        match e.name() {
            "left" => {
                let to = if control { self.word_position(-1) } else { self.cursor.saturating_sub(1) };
                self.move_to(cx, to, shift);
            }
            "right" => {
                let to = if control { self.word_position(1) } else { self.cursor + 1 };
                self.move_to(cx, to, shift);
            }
            "backspace" => self.delete(cx, -1, control),
            "delete" => self.delete(cx, 1, control),
            "home" => self.move_to(cx, 0, shift),
            "end" => self.move_to(cx, self.value.len(), shift),
            _ if e.is_select_all() => {
                self.move_to(cx, self.value.len(), false);
                self.highlight = 0;
            }
            _ if e.is_copy() || e.is_cut() => {
                let (start, end) = self.selection();
                cx.host.set_clipboard_text(&self.part(start, end));
                if e.is_cut() {
                    self.insert(cx, "");
                }
            }
            _ if e.is_paste() => {
                let text = cx.host.clipboard_text().unwrap_or_default();
                self.insert(cx, &text);
            }
            _ => return false,
        }
        true
    }

    pub fn char_typed(&mut self, cx: &Cx, c: char) -> bool {
        if !self.focused || !self.editable {
            return false;
        }
        self.insert(cx, &c.to_string());
        true
    }

    /// A click puts the cursor before the character under it.
    pub fn mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        if !(e.button == 0 && self.dim.contains(e.x, e.y)) {
            return false;
        }
        self.set_focused(cx, true);
        let room = (e.x as i32 - self.dim.x - self.padding()).max(0);
        let mut i = self.display;
        while i < self.value.len() && cx.str_width(&self.part(self.display, i + 1)) <= room {
            i += 1;
        }
        self.move_to(cx, i, e.has_shift_down());
        true
    }

    pub fn mouse_dragged(&mut self, cx: &Cx, e: &MouseEvent) {
        if !self.focused {
            return;
        }
        let room = (e.x as i32 - self.dim.x - self.padding()).max(0);
        let mut i = self.display;
        while i < self.value.len() && cx.str_width(&self.part(self.display, i + 1)) <= room {
            i += 1;
        }
        self.move_to(cx, i, true);
    }

    pub fn render(&mut self, g: &mut Gfx, suggestion: Option<&Text>) {
        let d = self.dim;
        let sprite = if self.focused { "widget/text_field_highlighted" } else { "widget/text_field" };
        if self.bordered {
            g.blit_sprite(sprite, d.x, d.y, d.width, d.height);
        }
        if g.mouse_over(d) {
            g.control_cursor(self.editable, CursorShape::Ibeam);
        }
        let color = if self.editable { self.text_color } else { 0xFF70_7070 };
        self.display = self.display.min(self.value.len());
        let shown = self.visible_from(g.cx, self.display);
        let (x, y) = if self.bordered { (d.x + 4, d.y + (d.height - 8) / 2) } else { (d.x, d.y) };
        let end = self.display + shown;
        let visible = self.part(self.display, end);
        let cursor_on_screen = self.cursor >= self.display && self.cursor <= end;
        let text = |s: String| Text::literal(s);
        let cursor_x = x + g.cx.str_width(&self.part(self.display, self.cursor.clamp(self.display, end)));
        let (start, stop) = self.selection();
        if start != stop && self.focused {
            let a = x + g.cx.str_width(&self.part(self.display, start.clamp(self.display, end)));
            let b = x + g.cx.str_width(&self.part(self.display, stop.clamp(self.display, end)));
            g.fill(a, y - 1, b.min(d.x_limit() - self.padding()), y + LINE_HEIGHT, 0xFF00_00FF);
        }
        if !visible.is_empty() {
            g.text(&text(visible), x, y, color);
        }
        let inside = self.cursor < self.value.len();
        if !inside && let Some(suggestion) = suggestion {
            g.text(&colored(suggestion.clone(), "gray"), cursor_x - 1, y, 0xFF80_8080);
        }
        let blink = (g.cx.host.millis().saturating_sub(self.focused_time) / 300) % 2 == 0;
        if self.focused && blink && cursor_on_screen {
            if inside {
                g.fill(cursor_x, y - 1, cursor_x + 1, y + LINE_HEIGHT + 1, 0xFFD0_D0D0);
            } else {
                g.text(&text("_".into()), cursor_x, y, color);
            }
        }
    }
}

/// `AbstractSliderButton`; `value` runs 0..1.
pub struct Slider {
    pub dim: Dim,
    pub value: f64,
    pub active: bool,
    pub focused: bool,
    dragging: bool,
}

impl Slider {
    pub fn new(value: f64) -> Self {
        Slider { dim: Dim::new(0, 0, 150, 20), value: value.clamp(0.0, 1.0), active: true, focused: false, dragging: false }
    }

    pub fn render(&self, g: &mut Gfx, message: &Text) {
        let d = self.dim;
        let hovered = g.mouse_over(d);
        g.blit_sprite("widget/slider", d.x, d.y, d.width, d.height);
        let handle =
            if self.active && (hovered || self.dragging) { "widget/slider_handle_highlighted" } else { "widget/slider_handle" };
        g.blit_sprite(handle, d.x + (self.value * (d.width - 8) as f64) as i32, d.y, 8, d.height);
        let color = if self.active { WHITE } else { INACTIVE };
        g.scrolling_text(message, d.x + 2, d.x_limit() - 2, d.y, d.y_limit(), color);
        if hovered {
            let shape = if self.dragging { CursorShape::ResizeEw } else { CursorShape::PointingHand };
            g.control_cursor(self.active, shape);
        }
    }

    fn set_from_mouse(&mut self, x: f64) {
        self.value = ((x - (self.dim.x + 4) as f64) / (self.dim.width - 8) as f64).clamp(0.0, 1.0);
    }

    /// True when the value may have changed.
    pub fn mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        if !(self.active && e.button == 0 && self.dim.contains(e.x, e.y)) {
            return false;
        }
        cx.play_down_sound();
        self.dragging = true;
        self.set_from_mouse(e.x);
        true
    }

    pub fn mouse_dragged(&mut self, e: &MouseEvent) -> bool {
        if self.dragging {
            self.set_from_mouse(e.x);
        }
        self.dragging
    }

    pub fn mouse_released(&mut self) {
        self.dragging = false;
    }

    pub fn key_pressed(&mut self, e: &KeyEvent) -> bool {
        if !(self.active && self.focused) {
            return false;
        }
        let step = match e.name() {
            "left" => -1.0,
            "right" => 1.0,
            _ => return false,
        };
        self.value = (self.value + step / (self.dim.width - 8) as f64).clamp(0.0, 1.0);
        true
    }
}
