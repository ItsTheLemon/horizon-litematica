//! MaLiLib's screens (`GuiBase`, `GuiListBase`, `WidgetListBase` and the widgets), as the Litematica
//! screens use them. A screen is its own data (`Logic`) in a `View` that keeps the widgets.
use std::sync::Arc;

use mod_api::client::hud_layout::PoseOp;
use mod_api::{ClientHost, DrawContext, GuiDraw, Identifier, ItemStack, Text};

use crate::malilib::gfx::{Cx, Dim, Gfx, KeyEvent, MouseEvent};
use crate::malilib::widgets::EditBox;
use crate::msg::{self, Kind};

pub const WHITE: u32 = 0xffff_ffff;
pub const BAR: u32 = 0xff99_9999;
pub const GREEN: &str = "\u{a7}a";
pub const RED: &str = "\u{a7}c";
pub const GOLD: &str = "\u{a7}6";
pub const RST: &str = "\u{a7}r";

/// What a widget does: the screen, its surroundings and the mouse button.
pub type Act<S> = Arc<dyn Fn(&mut S, &mut Ui, i32) + Send + Sync>;
/// What a text field does with its text.
pub type Typed<S> = Arc<dyn Fn(&mut S, &mut Ui, &str) + Send + Sync>;

/// `Icons` and `ButtonIcons` (`u`, `v`, `w`, `h`), and MaLiLib's own.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Icon(pub i32, pub i32, pub i32, pub i32, pub bool);
macro_rules! icons {
    ($($name:ident $u:literal $v:literal $w:literal $h:literal;)*) => { $(pub const $name: Icon = Icon($u, $v, $w, $h, false);)* };
}
icons! {
    PLUS_MINUS_8 0 0 8 8; PLUS_MINUS_12 24 0 12 12; PLUS_MINUS_16 0 128 16 16;
    ENCLOSING_ON 0 144 16 16; ENCLOSING_OFF 0 160 16 16;
    FILE_LITEMATIC 144 0 12 12; FILE_SCHEMATIC 144 12 12 12; FILE_SPONGE 144 24 12 12; FILE_VANILLA 144 36 12 12;
    FILE_JSON 144 48 12 12; FILE_TEXT 144 60 12 12; DIR 156 0 12 12; DIR_UP 156 12 12 12; DIR_ROOT 156 24 12 12;
    SEARCH 156 36 12 12; CREATE_DIR 156 48 12 12; TYPE_FILE 144 0 12 12; TYPE_MEMORY 186 0 12 12;
    INFO 168 18 11 11; NOTICE 168 29 11 11; LOCKED 168 51 11 11; UNCHECKED 198 0 11 11; CHECKED 198 11 11 11;
    ARROW_UP 209 0 15 15; ARROW_DOWN 209 15 15 15;
    B_AREA_EDITOR 102 70 14 14; B_AREA_SELECTION 102 0 14 14; B_CONFIGURATION 102 84 14 14; B_LOADED 102 14 14 14;
    B_BROWSER 102 28 14 14; B_MANAGER 102 56 14 14; B_PLACEMENTS 102 42 14 14; B_PROJECTS 102 98 14 14; B_TASKS 102 112 14 14;
}
pub const M_ARROW_UP: Icon = Icon(108, 0, 15, 15, true);
pub const M_ARROW_DOWN: Icon = Icon(108, 15, 15, 15, true);
pub const M_PLUS_MINUS_16: Icon = Icon(153, 32, 16, 16, true);
impl Icon {
    pub fn draw(self, x: i32, y: i32, shift: i32) -> GuiDraw {
        let Icon(u, v, w, h, malilib) = self;
        let id = Identifier::parse(if malilib { "litematica_malilib:textures/gui/gui_widgets.png" } else { "litematica:textures/gui/gui_widgets.png" }).expect("a fixed id");
        GuiDraw::Texture { id, x, y, w, h, uv: [(u + shift * w) as f32, v as f32], src: [w, h], tex: [256, 256], color: WHITE }
    }
}

/// Drawing in Java's order: items and sprites go to the game between batches.
pub struct Pen<'a> {
    pub out: &'a mut dyn DrawContext,
    pub ops: Vec<GuiDraw>,
}
impl Pen<'_> {
    pub fn flush(&mut self) {
        if !self.ops.is_empty() {
            let _ = self.out.gui_paint(&std::mem::take(&mut self.ops));
        }
    }
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        self.ops.push(GuiDraw::Fill { x0: x, y0: y, x1: x + w, y1: y + h, color });
    }
    pub fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        crate::hud::outline(&mut self.ops, x, y, w, h, 1, color);
    }
    pub fn outlined_box(&mut self, x: i32, y: i32, w: i32, h: i32, bg: u32, border: u32) {
        crate::hud::outlined_box(&mut self.ops, x, y, w, h, bg, border);
    }
    pub fn text(&mut self, s: &str, x: i32, y: i32, color: u32) {
        self.ops.push(GuiDraw::Text { text: Text::literal(s), x, y, color, shadow: false });
    }
    pub fn shadowed(&mut self, s: &str, x: i32, y: i32, color: u32) {
        self.ops.push(GuiDraw::Text { text: Text::literal(s), x, y, color, shadow: true });
    }
    pub fn icon(&mut self, i: Icon, x: i32, y: i32) {
        self.ops.push(i.draw(x, y, 0));
    }
    /// `renderItem` with its decorations.
    pub fn item(&mut self, s: &ItemStack, x: i32, y: i32) {
        self.flush();
        crate::inv::item(self.out, s, x, y);
    }
    pub fn sprite(&mut self, name: &str, d: Dim) {
        self.flush();
        self.out.gui_nine_slice(&format!("gui/sprites/{name}"), d.rect(), WHITE);
    }
    pub fn push(&mut self, p: PoseOp) {
        self.ops.push(GuiDraw::Push(vec![p]));
    }
    pub fn pop(&mut self) {
        self.ops.push(GuiDraw::Pop);
    }
}

/// `StringUtils.getStringWidth`.
pub fn width(host: &dyn ClientHost, s: &str) -> i32 {
    if s.is_empty() { 0 } else { host.text_width(&Text::literal(s)).unwrap_or(0) }
}
/// `RenderUtils.drawHoverText`.
pub fn hover_text(host: &dyn ClientHost, p: &mut Pen, screen_width: i32, mx: i32, my: i32, lines: &[String]) {
    let lines: Vec<&str> = lines.iter().flat_map(|l| l.split('\n')).collect();
    if lines.is_empty() {
        return;
    }
    let w = lines.iter().map(|l| width(host, l)).max().unwrap_or(0);
    let h = lines.len() as i32 * 10 - 2;
    let y = 8.max(my - h - 6);
    let x = if mx + 4 + w + 6 > screen_width { 2.max(screen_width - w - 8) } else { mx + 4 };
    let border = 0xf010_0010;
    p.rect(x - 3, y - 4, w + 6, 1, border);
    p.rect(x - 3, y + h + 3, w + 6, 1, border);
    p.rect(x - 3, y - 3, w + 6, h + 6, border);
    p.rect(x - 4, y - 3, 1, h + 6, border);
    p.rect(x + w + 3, y - 3, 1, h + 6, border);
    let (top, bottom) = (0x5050_00ff, 0x5028_007f);
    for x0 in [x - 3, x + w + 2] {
        p.ops.push(GuiDraw::FillGradient { x0, y0: y - 2, x1: x0 + 1, y1: y + h + 2, top, bottom });
    }
    p.rect(x - 3, y - 3, w + 6, 1, top);
    p.rect(x - 3, y + h + 2, w + 6, 1, bottom);
    for (i, l) in lines.iter().enumerate() {
        p.text(l, x, y + 10 * i as i32, WHITE);
    }
}
/// `StringUtils.splitTextToLines`.
pub fn split(host: &dyn ClientHost, s: &str, max: i32) -> Vec<Text> {
    s.split('\n').flat_map(|l| host.text_split(&Text::literal(l), max).unwrap_or_default()).collect()
}

/// Where the screen goes next.
pub enum Go {
    /// `closeGui`: to the parent, or all the way.
    Close(bool),
    /// A screen with this one as its parent.
    Child(Box<dyn Screen>),
    /// A screen instead of this one, with this one's parent.
    Sibling(Box<dyn Screen>),
    /// A screen with no parent.
    Fresh(Box<dyn Screen>),
}

/// What a screen has at hand while it handles something.
pub struct Ui<'a> {
    pub host: &'a dyn ClientHost,
    pub w: i32,
    pub h: i32,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub go: Option<Go>,
    /// `initGui` again.
    pub init: bool,
    /// `refreshEntries`.
    pub relist: bool,
    /// Back to the first entry.
    pub to_top: bool,
    /// No entry of the list is chosen any more.
    pub unselect: bool,
    /// `Logic::accept` with the page.
    pub accept: bool,
    /// `updateElements`: `Logic::update` with the page.
    pub update: bool,
}
impl<'a> Ui<'a> {
    pub fn new(host: &'a dyn ClientHost, w: i32, h: i32) -> Self {
        let down = |k: &str| crate::input::held(k);
        let ctrl = if cfg!(target_os = "macos") {
            down("LEFT_SUPER") || down("RIGHT_SUPER")
        } else {
            down("LEFT_CONTROL") || down("RIGHT_CONTROL")
        };
        Ui {
            host,
            w,
            h,
            shift: down("LEFT_SHIFT") || down("RIGHT_SHIFT"),
            ctrl,
            alt: down("LEFT_ALT") || down("RIGHT_ALT"),
            go: None,
            init: false,
            relist: false,
            to_top: false,
            unselect: false,
            accept: false,
            update: false,
        }
    }
    pub fn width(&self, s: &str) -> i32 {
        width(self.host, s)
    }
    pub fn message(&self, k: Kind, s: String) {
        msg::gui(k, s);
    }
    pub fn child(&mut self, s: impl Logic) {
        self.go = Some(Go::Child(Box::new(View::new(s))));
    }
    pub fn sibling(&mut self, s: impl Logic) {
        self.go = Some(Go::Sibling(Box::new(View::new(s))));
    }
    pub fn fresh(&mut self, s: impl Logic) {
        self.go = Some(Go::Fresh(Box::new(View::new(s))));
    }
}

// ---- widgets

pub struct Button<S: ?Sized> {
    pub dim: Dim,
    pub text: String,
    pub icon: Option<Icon>,
    /// `setIconAlignment(RIGHT)`.
    pub icon_right: bool,
    pub centered: bool,
    pub background: bool,
    pub enabled: bool,
    pub hover: Vec<String>,
    pub needs_shift: bool,
    pub act: Act<S>,
}
impl<S> Button<S> {
    /// `ButtonGeneric(x, y, width, 20, text)`; a width of -1 fits the text.
    pub fn new(ui: &Ui, x: i32, y: i32, w: i32, text: impl Into<String>, act: impl Fn(&mut S, &mut Ui, i32) + Send + Sync + 'static) -> Self {
        let text = text.into();
        let w = if w < 0 { ui.width(&text) + 10 } else { w };
        Button {
            dim: Dim::new(x, y, w, 20),
            text,
            icon: None,
            icon_right: false,
            centered: true,
            background: true,
            enabled: true,
            hover: vec![],
            needs_shift: false,
            act: Arc::new(act),
        }
    }
    /// `ButtonGeneric(x, y, icon)`.
    pub fn icon(x: i32, y: i32, i: Icon, act: impl Fn(&mut S, &mut Ui, i32) + Send + Sync + 'static) -> Self {
        Button {
            dim: Dim::new(x, y, i.2, i.3),
            text: String::new(),
            icon: Some(i),
            icon_right: false,
            centered: false,
            background: false,
            enabled: true,
            hover: vec![],
            needs_shift: false,
            act: Arc::new(act),
        }
    }
    /// `ButtonOnOff`; the x is its right edge with `right`.
    pub fn on_off(ui: &Ui, x: i32, y: i32, w: i32, right: bool, key: &str, on: bool, act: impl Fn(&mut S, &mut Ui, i32) + Send + Sync + 'static) -> Self {
        let of = |on: bool| tr!(key, tr!(if on { "malilib.gui.label_colored.on" } else { "malilib.gui.label_colored.off" }));
        let w = if w < 0 { ui.width(&of(true)).max(ui.width(&of(false))) + 10 } else { w };
        Self::new(ui, if right { x - w } else { x }, y, w, of(on), act)
    }
    /// The x given is the right edge.
    pub fn from_right(mut self) -> Self {
        self.dim.x -= self.dim.width;
        self
    }
    /// An icon before the text, which is then not centred; `auto` widens the button for it.
    pub fn with_icon(mut self, i: Icon, auto: bool) -> Self {
        self.icon = Some(i);
        self.centered = false;
        if auto {
            self.dim.width += i.2 + 8;
        }
        self
    }
    pub fn height(mut self, h: i32) -> Self {
        self.dim.height = h;
        self
    }
    /// `setHoverStrings`: keys, each split at `\n`.
    pub fn hover(mut self, keys: &[&str]) -> Self {
        self.hover = keys.iter().flat_map(|k| tr!(*k).split('\n').map(str::to_string).collect::<Vec<_>>()).collect();
        self
    }
    pub fn hover_lines(mut self, lines: Vec<String>) -> Self {
        self.hover = lines;
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    fn draw(&self, host: &dyn ClientHost, p: &mut Pen, mx: i32, my: i32) {
        let d = self.dim;
        let over = d.contains(f64::from(mx), f64::from(my));
        if self.background {
            p.sprite(if !self.enabled { "widget/button_disabled" } else if over { "widget/button_highlighted" } else { "widget/button" }, d);
        }
        if let Some(i) = self.icon {
            let off = if self.background { 4 } else { 0 };
            let x = if self.icon_right { d.x + d.width - i.2 - off } else { d.x + off };
            p.ops.push(i.draw(x, d.y + (d.height - i.3) / 2, if !self.enabled { 0 } else if over { 2 } else { 1 }));
        }
        if !self.text.trim().is_empty() {
            let y = d.y + (d.height - 8) / 2;
            let color = if !self.enabled { 0xffa0_a0a0 } else if over { WHITE } else { 0xffe0_e0e0 };
            let x = if self.centered {
                d.x + d.width / 2 - width(host, &self.text) / 2
            } else {
                d.x + 6 + self.icon.filter(|_| !self.icon_right).map_or(0, |i| i.2 + 2)
            };
            p.shadowed(&self.text, x, y, color);
        }
    }
}

#[derive(Clone)]
pub struct Label {
    pub dim: Dim,
    pub lines: Vec<String>,
    pub color: u32,
    pub centered: bool,
}
impl Label {
    fn draw(&self, host: &dyn ClientHost, p: &mut Pen) {
        let d = self.dim;
        let y = d.y + d.height / 2 - 1 - self.lines.len() as i32 * 9 / 2;
        for (i, l) in self.lines.iter().enumerate() {
            let x = if self.centered { d.x + d.width / 2 - width(host, l) / 2 } else { d.x };
            p.shadowed(l, x, y + 9 * i as i32, self.color);
        }
    }
}
pub struct Check<S: ?Sized> {
    pub dim: Dim,
    pub text: String,
    pub on: bool,
    pub hover: Vec<String>,
    pub act: Act<S>,
}
/// `WidgetDropDownList`.
pub struct Drop<S: ?Sized> {
    pub dim: Dim,
    pub all: Vec<String>,
    shown: Vec<usize>,
    pub selected: Option<usize>,
    pub open: bool,
    visible: usize,
    bar: Scroll,
    search: EditBox,
    pub act: Arc<dyn Fn(&mut S, &mut Ui, usize) + Send + Sync>,
}
impl<S> Drop<S> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ui: &Ui,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        max_height: i32,
        max_visible: i32,
        all: Vec<String>,
        selected: Option<usize>,
        act: impl Fn(&mut S, &mut Ui, usize) + Send + Sync + 'static,
    ) -> Self {
        let w = if w < 0 { all.iter().map(|s| ui.width(s) + 20).max().unwrap_or(0) } else { w };
        let visible = max_visible.min(all.len() as i32).min(max_height / h).min((ui.h - y) / h).max(1);
        let mut search = EditBox::new("", w - 2, 16);
        (search.dim.x, search.dim.y) = (x + 1, y - 18);
        let cx = Cx { host: ui.host, width: ui.w, height: ui.h };
        search.set_focused(&cx, true);
        let mut d = Drop {
            dim: Dim::new(x, y, w, h),
            all,
            shown: vec![],
            selected,
            open: false,
            visible: visible as usize,
            bar: Scroll::default(),
            search,
            act: Arc::new(act),
        };
        d.filter();
        d
    }
    fn filter(&mut self) {
        let f = self.search.value();
        self.shown = (0..self.all.len()).filter(|i| !self.open || f.is_empty() || self.all[*i].to_lowercase().contains(&f)).collect();
        if self.open && !f.is_empty() {
            self.bar.value = 0;
        }
        self.bar.set_max(self.shown.len() as i32 - self.visible as i32);
    }
    fn over(&self, x: i32, y: i32) -> bool {
        let d = self.dim;
        let h = if self.open { (self.visible as i32 + 1) * d.height } else { d.height };
        x >= d.x && x < d.x + d.width && y >= d.y && y < d.y + h
    }
    /// The entry chosen by this click.
    fn click(&mut self, x: i32, y: i32) -> Option<usize> {
        let d = self.dim;
        let mut picked = None;
        if self.open && y > d.y + d.height {
            let rel = y - d.y - d.height;
            if x < d.x + d.width - 10 {
                let i = self.bar.value + rel / d.height;
                picked = usize::try_from(i).ok().and_then(|i| self.shown.get(i)).copied();
                if picked.is_some() {
                    self.selected = picked;
                }
            } else {
                if !self.bar.over {
                    let h = d.height * self.visible as i32;
                    self.bar.set((f64::from(rel) / f64::from(h) * f64::from(self.bar.max)) as i32);
                }
                self.bar.dragging = true;
            }
        }
        if !self.open || x < d.x + d.width - 10 || y < d.y + d.height {
            self.open = !self.open;
            if !self.open {
                self.search.set_value("");
            }
            self.filter();
        }
        picked
    }
    fn draw(&mut self, g: &mut Gfx2, on_top: bool) {
        let d = self.dim;
        let ty = d.y + d.height / 2 - 4;
        if !on_top {
            g.p.outlined_box(d.x + 1, d.y, d.width - 2, d.height - 1, 0xff10_1010, 0xffc0_c0c0);
            let s = self.selected.map_or("-", |i| self.all[i].as_str()).to_string();
            g.p.text(&s, d.x + 4, ty, 0xffe0_e0e0);
        }
        if self.open {
            self.draw_open(g, ty);
        }
        if !on_top {
            let i = if self.open { M_ARROW_UP } else { M_ARROW_DOWN };
            g.p.ops.push(i.draw(d.x + d.width - 16, d.y + 2, 1));
        }
    }
    fn draw_open(&mut self, g: &mut Gfx2, ty: i32) {
        let d = self.dim;
        let n = self.visible.min(self.shown.len()) as i32;
        if !self.search.value().is_empty() {
            g.edit(&mut self.search);
        }
        let p = &mut *g.p;
        p.outlined_box(d.x + 1, d.y + d.height, d.width - 2, n * d.height + 1, 0xff10_1010, 0xffe0_e0e0);
        let from = self.bar.value.max(0) as usize;
        for (row, i) in self.shown.iter().enumerate().skip(from).take(self.visible) {
            let k = (row - from) as i32;
            let y = d.y + d.height + 1 + k * d.height;
            let over = g.mx >= d.x && g.mx < d.x + d.width - 10 && g.my >= y && g.my < y + d.height;
            p.rect(d.x, y, d.width - 10, d.height, if over { 0x60ff_ffff } else if row & 1 != 0 { 0x20ff_ffff } else { 0x30ff_ffff });
            p.text(&self.all[*i], d.x + 4, ty + d.height + 1 + k * d.height, 0xffe0_e0e0);
        }
        let h = n * d.height;
        self.bar.draw(p, g.mx, g.my, d.x + d.width - 11, d.y + d.height + 1, 10, h, h.max(self.shown.len() as i32 * d.height));
    }
}

pub enum Widget<S: ?Sized> {
    Button(Button<S>),
    Label(Label),
    /// `WidgetHoverInfo`.
    Hover(Dim, Vec<String>),
    Icon(i32, i32, Icon),
    Check(Check<S>),
    Drop(Drop<S>),
}
impl<S: 'static> Widget<S> {
    fn over(&self, x: i32, y: i32) -> bool {
        let at = (f64::from(x), f64::from(y));
        match self {
            Widget::Button(b) => b.enabled && b.dim.contains(at.0, at.1),
            Widget::Label(l) => l.dim.contains(at.0, at.1),
            Widget::Hover(d, _) => d.contains(at.0, at.1),
            Widget::Icon(..) => false,
            Widget::Check(c) => c.dim.contains(at.0, at.1),
            Widget::Drop(d) => d.over(x, y),
        }
    }
    fn draw(&mut self, g: &mut Gfx2) {
        match self {
            Widget::Button(b) => b.draw(g.host, g.p, g.mx, g.my),
            Widget::Label(l) => l.draw(g.host, g.p),
            Widget::Hover(..) => {}
            Widget::Icon(x, y, i) => g.p.icon(*i, *x, *y),
            Widget::Check(c) => {
                let icon = if c.on { CHECKED } else { UNCHECKED };
                g.p.icon(icon, c.dim.x, c.dim.y);
                g.p.shadowed(&c.text, c.dim.x + icon.2 + 3, c.dim.y + 1 + (c.dim.height - 9) / 2, if c.on { WHITE } else { 0xb0b0_b0b0 });
            }
            Widget::Drop(d) => d.draw(g, false),
        }
    }
    /// `postRenderHovered`.
    fn hovered(&mut self, g: &mut Gfx2) {
        match self {
            Widget::Button(b) if !b.hover.is_empty() => {
                if b.needs_shift && !g.shift {
                    g.tooltip(&[tr!("malilib.gui.button.hover.hold_shift_for_info")]);
                } else {
                    g.tooltip(&b.hover);
                }
            }
            Widget::Hover(_, l) => g.tooltip(l),
            Widget::Check(c) => g.tooltip(&c.hover),
            Widget::Drop(d) if d.open => d.draw(g, true),
            _ => {}
        }
    }
    /// Whether the click did something, and what for the screen.
    fn click(&mut self, ui: &Ui, x: i32, y: i32, button: i32) -> Option<Act<S>> {
        if !self.over(x, y) {
            return None;
        }
        match self {
            Widget::Button(b) => {
                Cx { host: ui.host, width: ui.w, height: ui.h }.play_down_sound();
                let _ = button;
                Some(b.act.clone())
            }
            Widget::Check(c) => {
                c.on = !c.on;
                Some(c.act.clone())
            }
            Widget::Drop(d) => {
                let picked = d.click(x, y);
                let act = d.act.clone();
                Some(Arc::new(move |s, ui, _| {
                    if let Some(i) = picked {
                        act(s, ui, i);
                    }
                }))
            }
            _ => None,
        }
    }
}

/// Everything needed while drawing.
pub struct Gfx2<'a, 'b> {
    pub host: &'a dyn ClientHost,
    pub p: &'a mut Pen<'b>,
    pub w: i32,
    pub h: i32,
    pub mx: i32,
    pub my: i32,
    pub shift: bool,
}
impl Gfx2<'_, '_> {
    pub fn tooltip(&mut self, lines: &[String]) {
        hover_text(self.host, self.p, self.w, self.mx, self.my, lines);
    }
    pub fn width(&self, s: &str) -> i32 {
        width(self.host, s)
    }
    pub fn over(&self, d: Dim) -> bool {
        d.contains(f64::from(self.mx), f64::from(self.my))
    }
    pub fn edit(&mut self, b: &mut EditBox) {
        self.p.flush();
        let cx = Cx { host: self.host, width: self.w, height: self.h };
        let (tooltip, hover, lines) = Default::default();
        let mut g = Gfx { cx: &cx, draw: self.p.out, mouse_x: self.mx, mouse_y: self.my, a: 0.0, tooltip: &tooltip, hover: &hover, lines: &lines, list: (0, self.h) };
        b.render(&mut g, None);
    }
}

/// `GuiScrollBar`.
#[derive(Clone, Default, Debug)]
pub struct Scroll {
    pub value: i32,
    pub max: i32,
    over: bool,
    pub dragging: bool,
    from: (i32, i32),
}
impl Scroll {
    pub fn set(&mut self, v: i32) {
        self.value = v.clamp(0, self.max);
    }
    pub fn set_max(&mut self, m: i32) {
        self.max = m.max(0);
        self.value = self.value.min(self.max);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, p: &mut Pen, mx: i32, my: i32, x: i32, y: i32, w: i32, h: i32, total: i32) {
        p.rect(x, y, w, h, 0x44ff_ffff);
        if total <= 0 {
            return;
        }
        let slide = h - 2;
        let bar = ((slide as f32 / total as f32).min(1.0) * slide as f32) as i32;
        let travel = slide - bar;
        let at = y + 1 + if self.max > 0 { (self.value as f32 / self.max as f32 * travel as f32) as i32 } else { 0 };
        p.rect(x + 1, at, w - 2, bar, WHITE);
        self.over = mx > x && mx < x + w && my > at && my < at + bar;
        if self.dragging {
            let per = self.max as f32 / travel as f32;
            self.set((self.from.0 as f32 + (my - self.from.1) as f32 * per) as i32);
        } else {
            self.from = (self.value, my);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FieldKind {
    Text,
    Int,
    Double,
}
pub struct Field<S: ?Sized> {
    pub edit: EditBox,
    pub max: usize,
    pub kind: FieldKind,
    pub act: Typed<S>,
    /// What it does not use goes on to the list.
    pub pass_on: bool,
}
impl<S> Field<S> {
    fn valid(&self) -> Option<String> {
        let v = self.edit.value();
        match self.kind {
            FieldKind::Int if v.parse::<i32>().is_err() => Some(tr!("malilib.gui.text_field.invalid_integer")),
            FieldKind::Double if v.trim().parse::<f64>().is_err() => Some(tr!("malilib.gui.text_field.invalid_double")),
            _ => None,
        }
    }
}

/// `WidgetSearchBar`, also the right part of a browser's navigation.
pub struct Search {
    pub dim: Dim,
    pub right: bool,
    pub offset: i32,
    pub open: bool,
    pub edit: EditBox,
}
impl Search {
    /// `WidgetSearchBar(x, y, width, height, offset, icon, alignment)`.
    pub fn new(x: i32, y: i32, w: i32, h: i32, offset: i32, right: bool) -> Self {
        let mut edit = EditBox::new("", w - 12 - 7 - offset.abs(), h);
        (edit.dim.x, edit.dim.y) = (if right { x - offset + 1 } else { x + 12 + 6 + offset }, y);
        Search { dim: Dim::new(x, y, w, h), right, offset, open: false, edit }
    }
    fn icon(&self) -> Dim {
        Dim::new(if self.right { self.dim.x + self.dim.width - 13 } else { self.dim.x + 2 }, self.dim.y + 1, 12, 12)
    }
    pub fn filter(&self) -> String {
        if self.open { self.edit.value().to_lowercase() } else { String::new() }
    }
}

/// `WidgetListBase`; the entries themselves are the screen's.
pub struct List {
    pub dim: Dim,
    /// Of the box the entries are in, when it is not the whole list.
    pub browser_width: i32,
    pub entry_height: i32,
    pub offset_y: i32,
    pub search: Option<Search>,
    pub keyboard: bool,
    pub bar: Scroll,
    pub last: Option<usize>,
    pub count: usize,
    visible: usize,
    /// The box around a file browser.
    pub boxed: bool,
}
impl List {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        List {
            dim: Dim::new(x, y, w, h),
            browser_width: w,
            entry_height: 14,
            offset_y: 0,
            search: None,
            keyboard: false,
            bar: Scroll::default(),
            last: None,
            count: 0,
            visible: 0,
            boxed: false,
        }
    }
    fn row_width(&self) -> i32 {
        self.browser_width - 14
    }
}

/// A row's own drawing.
pub type Paint = Box<dyn Fn(&mut Gfx2, bool) + Send>;
pub struct Row<S: ?Sized> {
    pub dim: Dim,
    pub index: Option<usize>,
    pub widgets: Vec<Widget<S>>,
    /// Told whether the mouse is over the row.
    pub paint: Paint,
    /// Drawn last when the mouse is over the row, but not over one of its widgets' hover texts.
    pub hover: Option<Paint>,
    /// A click on the row itself, or none of its widgets.
    pub act: Option<Act<S>>,
    /// Where a click does not select the entry (`canSelectAt`): from this x on.
    pub select_to: i32,
}
impl<S> Row<S> {
    pub fn new(dim: Dim, index: usize, paint: impl Fn(&mut Gfx2, bool) + Send + 'static) -> Self {
        Row { dim, index: Some(index), widgets: vec![], paint: Box::new(paint), hover: None, act: None, select_to: i32::MAX }
    }
    pub fn button(&mut self, b: Button<S>) -> i32 {
        let w = b.dim.width;
        self.widgets.push(Widget::Button(b));
        w
    }
    pub fn label(&mut self, x: i32, y: i32, h: i32, color: u32, text: &str) {
        self.widgets.push(Widget::Label(Label { dim: Dim::new(x, y, 1, h), lines: vec![text.into()], color, centered: false }));
    }
}

/// The widgets of a screen, made anew by `init`.
pub struct Page<S: ?Sized> {
    pub title: String,
    pub hierarchy: bool,
    pub widgets: Vec<Widget<S>>,
    pub buttons: Vec<Button<S>>,
    pub fields: Vec<Field<S>>,
    pub list: Option<List>,
    /// A dialog's box, drawn over the parent.
    pub dialog: Option<Dim>,
    pub dialog_color: u32,
}
impl<S> Page<S> {
    pub fn button(&mut self, b: Button<S>) -> i32 {
        let w = b.dim.width;
        self.buttons.push(b);
        w
    }
    /// `addLabel(x, y, -1, height, color, text)`; its width.
    pub fn label(&mut self, ui: &Ui, x: i32, y: i32, h: i32, color: u32, text: &str) -> i32 {
        let w = ui.width(text);
        self.widgets.push(Widget::Label(Label { dim: Dim::new(x, y, w, h), lines: vec![text.into()], color, centered: false }));
        w
    }
    pub fn hover(&mut self, dim: Dim, text: &str) {
        self.widgets.push(Widget::Hover(dim, text.split('\n').map(str::to_string).collect()));
    }
    /// `WidgetCheckBox`; its width.
    pub fn check(&mut self, ui: &Ui, x: i32, y: i32, on: bool, text: &str, hover: Option<&str>, act: impl Fn(&mut S, &mut Ui, i32) + Send + Sync + 'static) -> i32 {
        let w = CHECKED.2 + 3 + ui.width(text);
        let hover = hover.map(|h| h.split('\n').map(str::to_string).collect()).unwrap_or_default();
        self.widgets.push(Widget::Check(Check { dim: Dim::new(x, y, w, 11), text: text.into(), on, hover, act: Arc::new(act) }));
        w
    }
    #[allow(clippy::too_many_arguments)]
    pub fn field(&mut self, x: i32, y: i32, w: i32, h: i32, value: &str, max: usize, kind: FieldKind, act: impl Fn(&mut S, &mut Ui, &str) + Send + Sync + 'static) -> &mut Field<S> {
        let mut edit = EditBox::new(value, w, h);
        (edit.dim.x, edit.dim.y) = (x, y);
        self.fields.push(Field { edit, max, kind, act: Arc::new(act), pass_on: false });
        self.fields.last_mut().expect("just pushed")
    }
}

/// A screen's own part.
pub trait Logic: Sized + Send + 'static {
    /// `initGui`.
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>);
    /// `refreshBrowserEntries`: how many entries there are with this filter.
    fn entries(&mut self, _ui: &mut Ui, _filter: &str) -> usize {
        0
    }
    fn entry_height(&self, _i: usize) -> Option<i32> {
        None
    }
    /// `createHeaderWidget`; always the first row.
    fn header(&mut self, _ui: &Ui, _at: Dim) -> Option<Row<Self>> {
        None
    }
    fn row(&mut self, _ui: &Ui, _i: usize, at: Dim, _odd: bool) -> Row<Self> {
        Row::new(at, 0, |_, _| {})
    }
    /// The row of a file browser's entry.
    fn file_row(&mut self, _ui: &Ui, i: usize, at: Dim, odd: bool, last: bool) -> Row<Self> {
        self.browser().expect("only asked of a browser").row(i, at, odd, last)
    }
    /// Where the scroll bar was the last time such a screen was open.
    fn scroll_memory(&self) -> Option<&'static std::sync::atomic::AtomicI32> {
        None
    }
    /// Told before the rows are made.
    fn search_open(&mut self, _open: bool) {}
    /// `onEntryClicked`; `None` clears the selection.
    fn select(&mut self, _ui: &mut Ui, _i: Option<usize>) {}
    /// The file browser of a screen that has one.
    fn browser(&mut self) -> Option<&mut super::browser::Browser> {
        None
    }
    /// Before the list.
    fn under(&mut self, _g: &mut Gfx2) {}
    /// After the list.
    fn over(&mut self, _g: &mut Gfx2) {}
    /// `updateElements`.
    fn update(&mut self, _ui: &mut Ui, _p: &mut Page<Self>) {}
    /// What a dialog's OK does.
    fn accept(&mut self, _ui: &mut Ui, _p: &mut Page<Self>) {}
    /// Before anything else gets the key.
    fn key(&mut self, _ui: &mut Ui, _p: &mut Page<Self>, _key: &str) -> bool {
        false
    }
    fn chars(&mut self, _ui: &mut Ui, _c: char) -> bool {
        false
    }
    fn mouse(&mut self, _ui: &mut Ui, _x: i32, _y: i32, _button: i32) -> bool {
        false
    }
    fn dragged(&mut self, _ui: &mut Ui, _x: i32, _y: i32) {}
    fn released(&mut self) {}
    fn scrolled(&mut self, _ui: &mut Ui, _x: i32, _y: i32, _amount: f64) -> bool {
        false
    }
    /// `onMouseDropFiles`.
    fn files(&mut self, _ui: &mut Ui, _files: &[std::path::PathBuf]) {}
    /// `removed`.
    fn closed(&mut self, _host: &dyn ClientHost) {}
    /// `onTaskCompleted`; the parent's is asked through a dialog.
    fn task_done(&mut self, _ui: &mut Ui) {}
    /// Every tick while it is open.
    fn tick(&mut self, _ui: &mut Ui) {}
}

/// A screen as the stack sees it.
pub trait Screen: Send {
    fn init(&mut self, host: &dyn ClientHost, w: i32, h: i32) -> Option<Go>;
    fn draw(&mut self, host: &dyn ClientHost, p: &mut Pen, mx: i32, my: i32, top: bool);
    fn click(&mut self, host: &dyn ClientHost, e: &MouseEvent) -> Option<Go>;
    fn drag(&mut self, host: &dyn ClientHost, e: &MouseEvent) -> Option<Go>;
    fn release(&mut self);
    fn scroll(&mut self, host: &dyn ClientHost, x: i32, y: i32, amount: f64) -> Option<Go>;
    fn key(&mut self, host: &dyn ClientHost, e: &KeyEvent) -> Option<Go>;
    fn char(&mut self, host: &dyn ClientHost, c: char) -> Option<Go>;
    fn tick(&mut self, host: &dyn ClientHost, done: bool) -> Option<Go>;
    fn files(&mut self, host: &dyn ClientHost, files: &[std::path::PathBuf]) -> Option<Go>;
    fn closed(&mut self, host: &dyn ClientHost);
    fn parent(&mut self) -> &mut Option<Box<dyn Screen>>;
    fn title(&self) -> String;
    fn size(&self) -> (i32, i32);
}

pub struct View<S: Logic> {
    s: S,
    page: Page<S>,
    rows: Vec<Row<S>>,
    parent: Option<Box<dyn Screen>>,
    size: (i32, i32),
}
impl<S: Logic> View<S> {
    pub fn new(s: S) -> Self {
        let page = Page { title: String::new(), hierarchy: true, widgets: vec![], buttons: vec![], fields: vec![], list: None, dialog: None, dialog_color: 0xe000_0000 };
        View { s, page, rows: vec![], parent: None, size: (0, 0) }
    }
    /// Runs something of the screen and does what it asked for.
    fn run(&mut self, host: &dyn ClientHost, f: impl FnOnce(&mut S, &mut Page<S>, &mut Ui)) -> Option<Go> {
        let mut ui = Ui::new(host, self.size.0, self.size.1);
        f(&mut self.s, &mut self.page, &mut ui);
        self.finish(ui)
    }
    fn rebuild(&mut self, ui: &mut Ui) {
        let old = self.page.list.take();
        let first = old.is_none();
        let p = &mut self.page;
        p.widgets.clear();
        p.buttons.clear();
        p.fields.clear();
        self.s.init(ui, p);
        if let Some(b) = self.s.browser() {
            p.list = Some(b.list(ui));
        }
        if let (Some(l), Some(old)) = (&mut p.list, old) {
            l.bar.value = old.bar.value;
            l.bar.max = old.bar.max;
            l.last = old.last;
            if let (Some(a), Some(b)) = (&mut l.search, old.search) {
                a.open = b.open;
                a.edit.set_value(&b.edit.value());
                let cx = Cx { host: ui.host, width: ui.w, height: ui.h };
                a.edit.set_focused(&cx, b.edit.is_focused());
            }
        }
        self.relist(ui);
        if first
            && let (Some(m), Some(l)) = (self.s.scroll_memory(), &mut self.page.list)
            && m.load(std::sync::atomic::Ordering::Relaxed) <= l.bar.max
        {
            l.bar.value = m.load(std::sync::atomic::Ordering::Relaxed);
            self.rows(ui);
        }
    }
    fn relist(&mut self, ui: &mut Ui) {
        ui.relist = false;
        let Some(l) = &mut self.page.list else { return };
        let filter = l.search.as_ref().map(Search::filter).unwrap_or_default();
        l.count = match self.s.browser() {
            Some(b) => b.refresh(&filter),
            None => self.s.entries(ui, &filter),
        };
        if std::mem::take(&mut ui.to_top) {
            l.bar.value = 0;
        }
        self.rows(ui);
    }
    /// `reCreateListEntryWidgets`.
    fn rows(&mut self, ui: &Ui) {
        self.rows.clear();
        let Some(l) = &mut self.page.list else { return };
        let (x, w) = (l.dim.x + 2, l.row_width());
        if let Some(m) = self.s.scroll_memory().filter(|_| self.size.0 > 0) {
            m.store(l.bar.value, std::sync::atomic::Ordering::Relaxed);
        }
        self.s.search_open(l.search.as_ref().is_some_and(|s| s.open));
        let mut y = l.dim.y + 4 + l.offset_y;
        let room = l.dim.height - 4 - l.offset_y;
        let mut used = 0;
        if let Some(r) = self.s.header(ui, Dim::new(x, y, w, l.entry_height)) {
            used += r.dim.height;
            y += r.dim.height;
            self.rows.push(r);
        }
        l.visible = 0;
        for i in l.bar.value.max(0) as usize..l.count {
            let h = self.s.entry_height(i).unwrap_or(l.entry_height);
            if used + h > room {
                break;
            }
            let at = Dim::new(x, y, w, h);
            let odd = i & 1 != 0;
            let last = l.last == Some(i);
            let files = self.s.browser().is_some();
            self.rows.push(if files { self.s.file_row(ui, i, at, odd, last) } else { self.s.row(ui, i, at, odd) });
            l.visible += 1;
            used += h;
            y += h;
        }
        l.bar.set_max(l.count as i32 - l.visible as i32);
    }
    fn select(&mut self, ui: &mut Ui, i: Option<usize>) {
        if let Some(l) = &mut self.page.list {
            l.last = i;
        }
        if let Some(b) = self.s.browser() {
            b.selected = i.and_then(|i| b.entries.get(i).cloned());
        }
        self.s.select(ui, i);
    }
    /// The filter changed.
    fn searched(&mut self, ui: &mut Ui) {
        self.select(ui, None);
        ui.to_top = true;
        self.relist(ui);
    }
    /// `offsetSelectionOrScrollbar`.
    fn offset(&mut self, ui: &mut Ui, amount: i32, select: bool) {
        let Some(l) = &mut self.page.list else { return };
        let to = if !select {
            l.bar.set(l.bar.value + amount);
            None
        } else if let Some(last) = l.last.filter(|_| l.count > 0) {
            let i = (last as i32 + amount).clamp(0, l.count as i32 - 1);
            if i == last as i32 {
                return;
            }
            if i < l.bar.value || i >= l.bar.value + l.visible as i32 {
                l.bar.set(l.bar.value + i - last as i32);
            }
            Some(i as usize)
        } else {
            Some(l.bar.value as usize).filter(|i| *i < l.count)
        };
        if to.is_some() {
            self.select(ui, to);
        }
        self.rows(ui);
    }
    fn finish(&mut self, ui: Ui) -> Option<Go> {
        let mut ui = ui;
        if std::mem::take(&mut ui.unselect) {
            if let Some(l) = &mut self.page.list {
                l.last = None;
            }
            if let Some(b) = self.s.browser() {
                b.selected = None;
            }
        }
        if std::mem::take(&mut ui.accept) {
            self.s.accept(&mut ui, &mut self.page);
        }
        if std::mem::take(&mut ui.update) {
            self.s.update(&mut ui, &mut self.page);
        }
        if ui.init && ui.go.is_none() {
            ui.init = false;
            self.rebuild(&mut ui);
        } else if ui.relist {
            self.relist(&mut ui);
        }
        ui.go
    }
}

impl<S: Logic> Screen for View<S> {
    fn parent(&mut self) -> &mut Option<Box<dyn Screen>> {
        &mut self.parent
    }
    fn size(&self) -> (i32, i32) {
        self.size
    }
    fn title(&self) -> String {
        match &self.parent {
            Some(p) if self.page.hierarchy && !p.title().is_empty() => format!("{} => {}", p.title(), self.page.title),
            _ => self.page.title.clone(),
        }
    }
    fn init(&mut self, host: &dyn ClientHost, w: i32, h: i32) -> Option<Go> {
        self.size = (w, h);
        if let Some(p) = &mut self.parent {
            p.init(host, w, h);
        }
        let mut ui = Ui::new(host, w, h);
        self.rebuild(&mut ui);
        ui.go
    }
    fn files(&mut self, host: &dyn ClientHost, files: &[std::path::PathBuf]) -> Option<Go> {
        self.run(host, |s, _, ui| s.files(ui, files))
    }
    fn closed(&mut self, host: &dyn ClientHost) {
        self.s.closed(host);
    }
    fn tick(&mut self, host: &dyn ClientHost, done: bool) -> Option<Go> {
        if self.page.dialog.is_some()
            && let Some(p) = &mut self.parent
        {
            p.tick(host, done);
        }
        self.run(host, |s, _, ui| {
            if done {
                s.task_done(ui);
            }
            s.tick(ui);
        })
    }

    fn draw(&mut self, host: &dyn ClientHost, p: &mut Pen, mx: i32, my: i32, top: bool) {
        let (w, h) = self.size;
        let ui = Ui::new(host, w, h);
        let title = self.title();
        if let Some(d) = self.page.dialog {
            if let Some(parent) = &mut self.parent {
                parent.draw(host, p, mx, my, false);
            } else {
                p.rect(0, 0, w, h, 0xb000_0000);
            }
            p.outlined_box(d.x, d.y, d.width, d.height, self.page.dialog_color, BAR);
            p.shadowed(&title, d.x + 10, d.y + 4, WHITE);
        } else {
            p.rect(0, 0, w, h, 0xb000_0000);
            p.text(&title, 20, 10, WHITE);
        }
        self.rows(&ui);
        let mut g = Gfx2 { host, p, w, h, mx, my, shift: ui.shift };
        for x in &mut self.page.widgets {
            x.draw(&mut g);
        }
        for b in &self.page.buttons {
            b.draw(host, g.p, mx, my);
        }
        self.s.under(&mut g);
        if let Some(l) = &mut self.page.list {
            let d = l.dim;
            if l.boxed {
                g.p.outlined_box(d.x, d.y, l.browser_width, d.height, 0xb000_0000, BAR);
            }
            let bar_h = d.height - l.offset_y - 8;
            let total: i32 = (0..l.count).map(|i| self.s.entry_height(i).unwrap_or(l.entry_height)).sum();
            l.bar.draw(g.p, mx, my, d.x + l.browser_width - 9, d.y + 4 + l.offset_y, 8, bar_h, total.max(bar_h));
            for r in &mut self.rows {
                let over = r.dim.contains(f64::from(mx), f64::from(my));
                (r.paint)(&mut g, over);
                for x in &mut r.widgets {
                    x.draw(&mut g);
                }
            }
            if let Some(s) = &mut l.search {
                let i = s.icon();
                g.p.icon(SEARCH, i.x, i.y);
                if g.over(i) {
                    g.p.outlined_box(i.x, i.y, 12, 12, 0x20c0_c0c0, 0xe0ff_ffff);
                }
                if s.open {
                    g.edit(&mut s.edit);
                }
            }
        }
        if let Some(b) = self.s.browser()
            && let Some(l) = &self.page.list
        {
            b.draw_navigation(&mut g, l);
        }
        self.s.over(&mut g);
        for f in &mut self.page.fields {
            g.edit(&mut f.edit);
        }
        if top {
            for f in &self.page.fields {
                if g.over(f.edit.dim)
                    && let Some(t) = f.valid()
                {
                    g.tooltip(&[t]);
                }
            }
            if let Some(x) = self.page.widgets.iter_mut().rev().find(|x| x.over(mx, my)) {
                x.hovered(&mut g);
            }
            if let Some(r) = self.rows.iter_mut().rev().find(|r| r.dim.contains(f64::from(mx), f64::from(my))) {
                if let Some(h) = &r.hover {
                    h(&mut g, true);
                }
                if let Some(x) = r.widgets.iter_mut().rev().find(|x| x.over(mx, my)) {
                    x.hovered(&mut g);
                }
            }
            if let Some(b) = self.s.browser()
                && let Some(l) = &self.page.list
            {
                b.navigation_hover(&mut g, l);
            }
            for b in &self.page.buttons {
                if b.enabled && g.over(b.dim) && !b.hover.is_empty() {
                    if b.needs_shift && !g.shift {
                        g.tooltip(&[tr!("malilib.gui.button.hover.hold_shift_for_info")]);
                    } else {
                        g.tooltip(&b.hover);
                    }
                }
            }
        }
        g.p.flush();
    }

    fn click(&mut self, host: &dyn ClientHost, e: &MouseEvent) -> Option<Go> {
        let (x, y, button) = (e.x as i32, e.y as i32, e.button as i32);
        let mut ui = Ui::new(host, self.size.0, self.size.1);
        let cx = Cx { host, width: ui.w, height: ui.h };
        if self.s.mouse(&mut ui, x, y, button) {
            return self.finish(ui);
        }
        let over = |b: &&Button<S>| b.enabled && b.dim.contains(e.x, e.y);
        if let Some(b) = self.page.buttons.iter().find(over) {
            cx.play_down_sound();
            let act = b.act.clone();
            act(&mut self.s, &mut ui, button);
            return self.finish(ui);
        }
        let mut handled = false;
        let mut change = None;
        for f in &mut self.page.fields {
            if f.edit.dim.contains(e.x, e.y) {
                f.edit.mouse_clicked(&cx, e);
                if button == 1 {
                    f.edit.set_value("");
                    change = Some(f.act.clone());
                }
                f.edit.set_focused(&cx, true);
                handled = true;
            } else {
                f.edit.set_focused(&cx, false);
            }
        }
        let _ = change;
        if handled {
            return self.finish(ui);
        }
        if let Some(act) = self.page.widgets.iter_mut().find_map(|x| x.click(&ui, x_of(e), y, button)) {
            act(&mut self.s, &mut ui, button);
            return self.finish(ui);
        }
        self.click_list(&mut ui, e);
        self.finish(ui)
    }
    fn release(&mut self) {
        self.s.released();
        if let Some(l) = &mut self.page.list {
            l.bar.dragging = false;
        }
        for x in &mut self.page.widgets {
            if let Widget::Drop(d) = x {
                d.bar.dragging = false;
            }
        }
    }
    fn drag(&mut self, host: &dyn ClientHost, e: &MouseEvent) -> Option<Go> {
        let mut ui = Ui::new(host, self.size.0, self.size.1);
        let cx = Cx { host, width: ui.w, height: ui.h };
        for f in &mut self.page.fields {
            if f.edit.dim.contains(e.x, e.y) {
                f.edit.mouse_dragged(&cx, e);
            }
        }
        self.s.dragged(&mut ui, e.x as i32, e.y as i32);
        self.finish(ui)
    }
    fn scroll(&mut self, host: &dyn ClientHost, x: i32, y: i32, amount: f64) -> Option<Go> {
        let mut ui = Ui::new(host, self.size.0, self.size.1);
        if self.s.scrolled(&mut ui, x, y, amount) {
            return self.finish(ui);
        }
        let button = i32::from(amount < 0.0);
        let at = (f64::from(x), f64::from(y));
        if let Some(b) = self.page.buttons.iter().find(|b| b.enabled && b.dim.contains(at.0, at.1)) {
            Cx { host, width: ui.w, height: ui.h }.play_down_sound();
            let act = b.act.clone();
            act(&mut self.s, &mut ui, button);
            return self.finish(ui);
        }
        for w in &mut self.page.widgets {
            if let Widget::Drop(d) = w
                && d.open
                && d.over(x, y)
            {
                d.bar.set(d.bar.value + if amount < 0.0 { 1 } else { -1 });
            }
        }
        if let Some(l) = &self.page.list {
            let d = l.dim;
            if x >= d.x && x <= d.x + l.browser_width && y >= d.y && y <= d.y + d.height {
                self.offset(&mut ui, if amount < 0.0 { 3 } else { -3 }, false);
            }
        }
        self.finish(ui)
    }
    fn key(&mut self, host: &dyn ClientHost, e: &KeyEvent) -> Option<Go> {
        let mut ui = Ui::new(host, self.size.0, self.size.1);
        (ui.shift, ui.ctrl) = (e.has_shift_down(), e.has_control_down());
        let name = e.name();
        if self.s.key(&mut ui, &mut self.page, name) {
            return self.finish(ui);
        }
        let cx = Cx { host, width: ui.w, height: ui.h };
        let escape = name == "escape";
        if let Some(i) = self.page.fields.iter().position(|f| f.edit.is_focused())
            && !escape
            && !(self.page.fields[i].pass_on && matches!(name, "up" | "down" | "page.up" | "page.down" | "enter"))
        {
            let n = self.page.fields.len();
            let f = &mut self.page.fields[i];
            if name == "tab" {
                f.edit.set_focused(&cx, false);
                let to = if ui.shift { (i + n - 1) % n } else { (i + 1) % n };
                self.page.fields[to].edit.set_focused(&cx, true);
            } else {
                let before = f.edit.value();
                if (f.edit.key_pressed(&cx, e) && f.edit.value() != before) || matches!(name, "enter" | "keypad.enter") {
                    limit(f);
                    let (act, v) = (f.act.clone(), f.edit.value());
                    act(&mut self.s, &mut ui, &v);
                }
            }
            return self.finish(ui);
        }
        for w in &mut self.page.widgets {
            if let Widget::Drop(d) = w
                && d.open
                && !escape
            {
                if d.search.key_pressed(&cx, e) {
                    d.filter();
                }
                return self.finish(ui);
            }
        }
        if let Some(s) = self.page.list.as_mut().and_then(|l| l.search.as_mut())
            && s.open
        {
            if escape {
                s.open = false;
                s.edit.set_focused(&cx, false);
                if ui.shift {
                    ui.go = Some(Go::Close(false));
                } else {
                    self.searched(&mut ui);
                }
                return self.finish(ui);
            }
            if s.edit.key_pressed(&cx, e) {
                self.searched(&mut ui);
                return self.finish(ui);
            }
        }
        if let Some(l) = self.page.list.as_ref().filter(|l| l.keyboard) {
            let (page, all) = (l.visible as i32 / 2, l.count as i32);
            let by = match name {
                "up" => -1,
                "down" => 1,
                "page.up" => -page,
                "page.down" => page,
                "home" => -all,
                "end" => all,
                _ => 0,
            };
            if matches!(name, "up" | "down" | "page.up" | "page.down" | "home" | "end") {
                self.offset(&mut ui, by, true);
                return self.finish(ui);
            }
        }
        if let Some(b) = self.s.browser()
            && b.key(name)
        {
            self.select(&mut ui, None);
            (ui.relist, ui.to_top) = (true, true);
            return self.finish(ui);
        }
        if escape {
            ui.go = Some(Go::Close(!ui.shift));
        }
        self.finish(ui)
    }
    fn char(&mut self, host: &dyn ClientHost, c: char) -> Option<Go> {
        let mut ui = Ui::new(host, self.size.0, self.size.1);
        if self.s.chars(&mut ui, c) {
            return self.finish(ui);
        }
        let cx = Cx { host, width: ui.w, height: ui.h };
        if let Some(f) = self.page.fields.iter_mut().find(|f| f.edit.is_focused()) {
            let before = f.edit.value();
            if f.edit.char_typed(&cx, c) {
                limit(f);
                let v = f.edit.value();
                if v != before {
                    let act = f.act.clone();
                    act(&mut self.s, &mut ui, &v);
                }
            }
            return self.finish(ui);
        }
        for w in &mut self.page.widgets {
            if let Widget::Drop(d) = w
                && d.open
            {
                d.search.char_typed(&cx, c);
                d.filter();
                return self.finish(ui);
            }
        }
        if let Some(s) = self.page.list.as_mut().and_then(|l| l.search.as_mut()) {
            if !s.open {
                s.open = true;
                s.edit.set_value("");
            }
            s.edit.set_focused(&cx, true);
            s.edit.char_typed(&cx, c);
            self.searched(&mut ui);
        }
        self.finish(ui)
    }
}
fn x_of(e: &MouseEvent) -> i32 {
    e.x as i32
}
/// `setMaxLength`.
fn limit<S>(f: &mut Field<S>) {
    let v = f.edit.value();
    if v.chars().count() > f.max {
        f.edit.set_value(&v.chars().take(f.max).collect::<String>());
    }
}
impl<S: Logic> View<S> {
    /// `WidgetListBase.onMouseClicked`.
    fn click_list(&mut self, ui: &mut Ui, e: &MouseEvent) {
        let (x, y, button) = (e.x as i32, e.y as i32, e.button as i32);
        let Some(l) = &mut self.page.list else { return };
        if button == 0 && l.bar.over {
            l.bar.dragging = true;
            return;
        }
        let cx = Cx { host: ui.host, width: ui.w, height: ui.h };
        if let Some(s) = &mut l.search {
            if s.open && s.edit.dim.contains(e.x, e.y) {
                s.edit.mouse_clicked(&cx, e);
                if button == 1 {
                    s.edit.set_value("");
                    self.searched(ui);
                }
                return;
            }
            if s.icon().contains(e.x, e.y) {
                s.open = !s.open;
                s.edit.set_focused(&cx, s.open);
                self.searched(ui);
                return;
            }
        }
        if let Some(b) = self.s.browser() {
            let l = self.page.list.as_ref().expect("just seen");
            if let Some(changed) = b.navigation_click::<S>(ui, l, x, y, button) {
                if changed {
                    self.select(ui, None);
                    (ui.relist, ui.to_top) = (true, true);
                }
                return;
            }
        }
        let Some(k) = self.rows.iter().position(|r| r.dim.contains(e.x, e.y)) else { return };
        if x < self.rows[k].select_to
            && let Some(i) = self.rows[k].index
        {
            self.select(ui, Some(i));
        }
        if let Some(b) = self.s.browser()
            && let Some(i) = self.rows[k].index
            && b.enter(i, button)
        {
            self.select(ui, None);
            (ui.relist, ui.to_top) = (true, true);
            return;
        }
        let r = &mut self.rows[k];
        let act = r.widgets.iter_mut().find_map(|w| w.click(ui, x, y, button)).or_else(|| r.act.clone());
        if let Some(act) = act {
            act(&mut self.s, ui, button);
        }
    }
}
