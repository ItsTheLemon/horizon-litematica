//! `GuiConfigsBase` with its list (`WidgetListConfigOptions`, `WidgetConfigOption`), search bar,
//! keybind buttons, sliders, `GuiKeybindSettings`, `GuiStringListEdit` and `GuiColorEditorHSV`.
//! Immediate mode: `build` lays the widgets out, `render` draws them, clicks look them up.
use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use mod_api::{ClientHost, DrawContext, Identifier, Text};

use super::config::ConfigFile;
use super::gfx::{Cx, Dim, Gfx, KeyEvent, MouseEvent};
use super::hotkeys::{self, key_name, parse_keys};
use super::options::{ACTIONS, CONTEXTS, Kind, Opt, java_double};
use super::widgets::EditBox;

pub struct Tab {
    pub name: &'static str,
    pub config_width: i32,
    pub keybind_search: bool,
    pub rows: Vec<&'static Opt>,
}

#[derive(Clone)]
enum Act {
    Tab(usize),
    ExtraTab,
    Toggle(&'static Opt),
    Cycle(&'static Opt),
    Reset(&'static Opt),
    ResetKeys(&'static Opt),
    Keybind(&'static Opt),
    Settings(&'static Opt),
    SliderMode(&'static Opt),
    Slider(&'static Opt),
    Color(&'static Opt),
    List(&'static Opt),
    Field(String),
    SearchIcon,
    SearchKey,
    Scrollbar,
    KeySetting(usize),
    ListAdd(usize),
    ListRemove(usize),
    ListMove(usize, bool),
    Sv,
    Hue,
    Channel(usize),
}

enum Draw {
    Rect(u32),
    Outline(u32),
    Label(String, u32),
    Button(String, bool),
    Field(String, String),
    Slider(f64, String),
    Swatch(u32),
    /// A region of `gui_widgets.png`.
    Icon(i32, i32),
    KeyIcon(&'static Opt),
    Sv(f32),
    HueBar,
    Gradient(u32, u32),
}

struct Item {
    dim: Dim,
    draw: Option<Draw>,
    act: Option<Act>,
    hover: Option<String>,
}

enum Popup {
    Keys(&'static Opt),
    List(&'static Opt, usize),
    /// Hue, saturation, value, alpha, each 0..1.
    Color(&'static Opt, [f32; 4]),
}

pub struct ConfigScreen {
    pub title: String,
    pub tabs: Vec<Tab>,
    pub tab: usize,
    scroll: usize,
    max_scroll: usize,
    width: i32,
    height: i32,
    search_open: bool,
    search_keys: String,
    /// The keybind being captured (`None` inside for the search bar's) and whether no key came yet.
    capture: Option<(Option<&'static Opt>, bool)>,
    capture_keys: Vec<String>,
    fields: HashMap<String, EditBox>,
    focused: Option<String>,
    popup: Option<Popup>,
    drag: Option<Act>,
    sliders: HashSet<&'static str>,
    pub closed: bool,
    /// A button after the tabs for a screen of the mod's own (MiniHUD's `Shapes`), and its click.
    pub extra_tab: Option<&'static str>,
    pub extra_clicked: bool,
}

const ICONS: &str = "textures/gui/gui_widgets.png";

impl ConfigScreen {
    pub fn new(title: String, tabs: Vec<Tab>, tab: usize) -> Self {
        Self {
            title,
            tabs,
            tab,
            scroll: 0,
            max_scroll: 0,
            width: 0,
            height: 0,
            search_open: false,
            search_keys: String::new(),
            capture: None,
            capture_keys: Vec::new(),
            fields: HashMap::new(),
            focused: None,
            popup: None,
            drag: None,
            sliders: HashSet::new(),
            closed: false,
            extra_tab: None,
            extra_clicked: false,
        }
    }

    fn field_value(&self, id: &str) -> String {
        self.fields.get(id).map(EditBox::value).unwrap_or_default()
    }

    /// The options left by the search text and search keybind (`addFilteredContents`).
    fn filtered(&self, c: &ConfigFile) -> Vec<&'static Opt> {
        let tab = &self.tabs[self.tab];
        let filter = if self.search_open { self.field_value("search").to_lowercase() } else { String::new() };
        let keys = parse_keys(&self.search_keys);
        tab.rows
            .iter()
            .copied()
            .filter(|o| {
                let text = filter.is_empty()
                    || filter.trim_end_matches('|').split('|').any(|f| {
                        o.name.to_lowercase().contains(f) || o.display.to_lowercase().contains(f) || (o.modified(c) && "modified".contains(f))
                    });
                let bound = keys.is_empty() || (o.has_hotkey() && parse_keys(o.keys(c)).iter().any(|k| keys.contains(k)));
                text && bound
            })
            .collect()
    }

    fn keybind_label(&self, o: Option<&'static Opt>, c: &ConfigFile) -> String {
        let capturing = self.capture.is_some_and(|(x, _)| x.map(|p| p.name) == o.map(|p| p.name));
        let keys = match (capturing && !self.capture.is_some_and(|c| c.1), o) {
            (true, _) => self.capture_keys.join(" + "),
            (false, Some(o)) => parse_keys(o.keys(c)).join(" + "),
            (false, None) => parse_keys(&self.search_keys).join(" + "),
        };
        let keys = if keys.is_empty() { "NONE".to_string() } else { keys };
        if capturing { format!("> \u{a7}e{keys}\u{a7}r <") } else { keys }
    }

    fn row(&self, o: &'static Opt, c: &ConfigFile, x: i32, y: i32, label: i32, w: i32, cx: &Cx, out: &mut Vec<Item>) {
        let item = |x, y, w, h, draw, act| Item { dim: Dim::new(x, y, w, h), draw: Some(draw), act, hover: None };
        out.push(item(x, y + 7, label, 8, Draw::Label(o.display.to_string(), 0xffff_ffff), None));
        out.push(Item { dim: Dim::new(x, y + 5, label, 12), draw: None, act: None, hover: Some(o.comment.to_string()) });
        let y = y + 1;
        let mut x = x + label + 10;
        let reset_w = cx.str_width("RESET") + 10;
        let reset = |x, modified: bool, act| item(x, y, reset_w, 20, Draw::Button("RESET".into(), modified), modified.then_some(act));
        let on_off = |b: bool| if b { "\u{a7}2true\u{a7}r" } else { "\u{a7}4false\u{a7}r" }.to_string();
        let button = |x, w, text: String, act| item(x, y, w, 20, Draw::Button(text, true), Some(act));
        match o.kind {
            Kind::Bool(_) => {
                out.push(button(x, w, on_off(o.bool(c)), Act::Toggle(o)));
                out.push(reset(x + w + 2, o.modified(c), Act::Reset(o)));
            }
            Kind::Options { values, .. } => {
                let now = o.string(c);
                let shown = values.iter().find(|v| v.0.eq_ignore_ascii_case(now)).map_or(now, |v| v.1);
                out.push(button(x, w, shown.to_string(), Act::Cycle(o)));
                out.push(reset(x + w + 2, o.modified(c), Act::Reset(o)));
            }
            Kind::StringList(_) => {
                let text = cx_shorten(cx, &format!("[ {} ]", o.list(c).join(", ")), w - 10);
                out.push(button(x, w, text, Act::List(o)));
                out.push(reset(x + w + 2, o.modified(c), Act::Reset(o)));
            }
            Kind::Hotkey { .. } | Kind::Toggle { .. } | Kind::Nested { .. } => {
                let mut kw = w - 22;
                let toggles = !matches!(o.kind, Kind::Hotkey { .. });
                if toggles {
                    out.push(button(x, 60, on_off(o.bool(c)), Act::Toggle(o)));
                    x += 62;
                    kw -= 62;
                }
                out.push(button(x, kw, self.keybind_label(Some(o), c), Act::Keybind(o)));
                x += kw + 2;
                out.push(item(x, y, 20, 20, Draw::KeyIcon(o), Some(Act::Settings(o))));
                x += 22;
                if toggles {
                    out.push(reset(x, o.modified(c) || o.keys_modified(c), Act::Reset(o)));
                } else {
                    out.push(reset(x, o.keys_modified(c), Act::ResetKeys(o)));
                }
            }
            Kind::Str(_) | Kind::Color(_) | Kind::Int { .. } | Kind::Double { .. } => {
                let reset_x = x + w + 2;
                let mut w = w;
                let number = matches!(o.kind, Kind::Int { .. } | Kind::Double { .. });
                if let Kind::Color(_) = o.kind {
                    w -= 22;
                    out.push(item(x + w + 2, y + 1, 18, 18, Draw::Swatch(o.color(c)), Some(Act::Color(o))));
                }
                if number {
                    w -= 18;
                }
                // Java sliders start on for the options declared with one.
                let slider = number && (matches!(o.kind, Kind::Int { slider: true, .. }) != self.sliders.contains(o.name));
                if slider {
                    let (rel, text) = match o.kind {
                        Kind::Int { min, max, .. } => ((o.int(c) - min) as f64 / (max - min).max(1) as f64, o.int(c).to_string()),
                        Kind::Double { min, max, .. } => ((o.double(c) - min) / (max - min), java_double(o.double(c))),
                        _ => (0.0, String::new()),
                    };
                    out.push(item(x, y, w, 20, Draw::Slider(rel.clamp(0.0, 1.0), text), Some(Act::Slider(o))));
                } else {
                    let id = o.name.to_string();
                    out.push(item(x, y + 1, w - 4, 17, Draw::Field(id.clone(), o.text(c)), Some(Act::Field(id))));
                }
                if number {
                    let v = if slider { 16 } else { 0 };
                    out.push(item(x + w + 2, y + 2, 16, 16, Draw::Icon(153, v), Some(Act::SliderMode(o))));
                }
                out.push(reset(reset_x, o.modified(c), Act::Reset(o)));
            }
        }
    }

    /// Every widget of the frame, the popup's last.
    fn build(&mut self, c: &ConfigFile, cx: &Cx) -> (Vec<Item>, usize) {
        let mut out = Vec::new();
        let item = |x, y, w, h, draw, act| Item { dim: Dim::new(x, y, w, h), draw: Some(draw), act, hover: None };
        out.push(item(20, 10, 0, 9, Draw::Label(self.title.clone(), 0xffff_ffff), None));
        let (mut x, mut y, mut rows) = (10, 26, 1);
        for (i, tab) in self.tabs.iter().enumerate() {
            let w = cx.str_width(tab.name) + 10;
            if x >= self.width - w - 10 {
                (x, y, rows) = (10, y + 22, rows + 1);
            }
            out.push(item(x, y, w, 20, Draw::Button(tab.name.to_string(), i != self.tab), (i != self.tab).then_some(Act::Tab(i))));
            x += w + 2;
        }
        if let Some(name) = self.extra_tab {
            let w = cx.str_width(name) + 10;
            if x >= self.width - w - 10 {
                (x, y, rows) = (10, y + 22, rows + 1);
            }
            out.push(item(x, y, w, 20, Draw::Button(name.to_string(), true), Some(Act::ExtraTab)));
        }
        let (px, py) = (10, 50 + (rows - 1) * 22);
        let (bw, bh) = (self.width - 20, self.height - 80);
        let keybind_search = self.tabs[self.tab].keybind_search;
        let offset = if keybind_search { 23 } else { 17 };
        let (sx, sy, sw) = (px + 2, py + 4 + if keybind_search { 3 } else { 0 }, bw - 14 - if keybind_search { 160 } else { 0 });
        out.push(item(sx + 2, sy + 1, 12, 12, Draw::Icon(201, 0), Some(Act::SearchIcon)));
        if self.search_open {
            out.push(item(sx + 18, sy, sw - 19, 14, Draw::Field("search".into(), String::new()), Some(Act::Field("search".into()))));
        }
        if keybind_search {
            let bx = px + 2 + (bw - 14) - 150;
            out.push(item(bx, py + 4, 140, 20, Draw::Button(self.keybind_label(None, c), true), Some(Act::SearchKey)));
        }
        let list = self.filtered(c);
        let label = list.iter().map(|o| cx.str_width(o.display)).max().unwrap_or(0);
        let visible = ((bh - 4 - offset) / 22).max(1) as usize;
        self.max_scroll = list.len().saturating_sub(visible);
        self.scroll = self.scroll.min(self.max_scroll);
        for (i, o) in list.iter().skip(self.scroll).take(visible).enumerate() {
            self.row(o, c, px + 2, py + 4 + offset + 22 * i as i32, label, self.tabs[self.tab].config_width, cx, &mut out);
        }
        // `GuiScrollBar`: 8 wide beside the list.
        let (bar_x, bar_y, bar_h) = (px + bw - 9, py + 4 + offset, bh - offset - 8);
        out.push(item(bar_x, bar_y, 8, bar_h, Draw::Rect(0x44ff_ffff), Some(Act::Scrollbar)));
        if self.max_scroll > 0 {
            let inner = bar_h - 2;
            let handle = ((visible as f32 / list.len() as f32) * inner as f32).max(8.0) as i32;
            let at = bar_y + 1 + ((inner - handle) as f32 * self.scroll as f32 / self.max_scroll as f32) as i32;
            out.push(item(bar_x + 1, at, 6, handle, Draw::Rect(0xffff_ffff), None));
        }
        let split = out.len();
        self.build_popup(c, cx, &mut out);
        (out, split)
    }

    fn build_popup(&mut self, c: &ConfigFile, cx: &Cx, out: &mut Vec<Item>) {
        let item = |x, y, w, h, draw, act| Item { dim: Dim::new(x, y, w, h), draw: Some(draw), act, hover: None };
        let (sw, sh) = (self.width, self.height);
        let frame = |w: i32, h: i32, title: String, out: &mut Vec<Item>| {
            let (l, t) = (sw / 2 - w / 2, sh / 2 - h / 2);
            out.push(item(l, t, w, h, Draw::Rect(0xff00_0000), None));
            out.push(item(l, t, w, h, Draw::Outline(0xff99_9999), None));
            out.push(item(l + 10, t + 6, 0, 9, Draw::Label(title, 0xffff_ffff), None));
            (l, t)
        };
        match self.popup {
            None => {}
            Some(Popup::Keys(o)) => {
                let s = o.settings(c);
                let on_off = |b: bool| if b { "\u{a7}2true\u{a7}r" } else { "\u{a7}4false\u{a7}r" }.to_string();
                let rows = [
                    ("Activate On", ACTIONS[s.activate_on as usize].to_string()),
                    ("Context", CONTEXTS[s.context as usize].to_string()),
                    ("Allow empty keybind", on_off(s.allow_empty)),
                    ("Allow extra keys", on_off(s.allow_extra_keys)),
                    ("Order Sensitive", on_off(s.order_sensitive)),
                    ("Exclusive", on_off(s.exclusive)),
                    ("Cancel further processing", on_off(s.cancel)),
                ];
                let title = format!("Advanced Keybind Settings for {}", o.name);
                let label = rows.iter().map(|r| cx.str_width(r.0)).max().unwrap_or(0);
                let w = (label + 130).max(cx.str_width(&title) + 20);
                let (l, t) = frame(w, rows.len() as i32 * 22 + 30, title, out);
                for (i, (name, value)) in rows.into_iter().enumerate() {
                    let y = t + 24 + 22 * i as i32;
                    out.push(item(l + 10, y + 4, label, 10, Draw::Label(name.to_string(), 0xffff_ffff), None));
                    out.push(item(l + 20 + label, y, 100, 20, Draw::Button(value, true), Some(Act::KeySetting(i))));
                }
            }
            Some(Popup::List(o, first)) => {
                let (w, h) = (400, sh - 90);
                let (l, t) = frame(w, h, format!("Edit string list for '{}'", o.name), out);
                let list = o.list(c);
                let visible = ((h - 30) / 22).max(1) as usize;
                let first = first.min(list.len().saturating_sub(visible));
                let fw = w - 14 - 160;
                for (row, i) in (first..list.len().max(1)).take(visible).enumerate() {
                    let y = t + 24 + 22 * row as i32;
                    let x = l + 12;
                    if i < list.len() {
                        out.push(item(x, y + 6, 20, 12, Draw::Label(format!("{:3}:", i + 1), 0xc0c0_c0c0), None));
                        let id = format!("list.{i}");
                        out.push(item(x + 20, y + 1, fw, 17, Draw::Field(id.clone(), list[i].clone()), Some(Act::Field(id))));
                    }
                    let mut bx = x + 20 + fw + 6;
                    out.push(item(bx, y + 4, 15, 15, Draw::Icon(108, 30), Some(Act::ListAdd(i))));
                    bx += 18;
                    if i < list.len() {
                        out.push(item(bx, y + 4, 15, 15, Draw::Icon(108, 45), Some(Act::ListRemove(i))));
                        out.push(item(bx + 18, y + 4, 15, 15, Draw::Icon(108, 15), Some(Act::ListMove(i, true))));
                        out.push(item(bx + 36, y + 4, 15, 15, Draw::Icon(108, 0), Some(Act::ListMove(i, false))));
                    }
                }
            }
            Some(Popup::Color(_, [h, s, v, a])) => {
                let (l, t) = frame(300, 180, "\u{a7}nColor Editor".into(), out);
                let (hs_x, y0) = (l + 6, t + 24);
                out.push(item(hs_x, y0, 102, 102, Draw::Sv(h), Some(Act::Sv)));
                out.push(item(hs_x - 1, y0 - 1, 104, 104, Draw::Outline(0xc0ff_ffff), None));
                out.push(item(hs_x + 4 + 102 * 0 + (102.0 * v) as i32 - 6, y0 + (102.0 * (1.0 - s)) as i32 - 2, 5, 5, Draw::Outline(0xffff_ffff), None));
                out.push(item(hs_x + 110, y0, 16, 102, Draw::HueBar, Some(Act::Hue)));
                out.push(item(hs_x + 108, y0 + (102.0 * (1.0 - h)) as i32 - 1, 20, 3, Draw::Outline(0xffff_ffff), None));
                let argb = hsv_argb(h, s, v, a);
                out.push(item(hs_x, y0 + 110, 32, 32, Draw::Swatch(argb), None));
                let rgb = [argb >> 16 & 0xff, argb >> 8 & 0xff, argb & 0xff];
                let values = [h, s, v, rgb[0] as f32 / 255.0, rgb[1] as f32 / 255.0, rgb[2] as f32 / 255.0, a];
                for (i, (name, rel)) in ["H", "S", "V", "R", "G", "B", "A"].iter().zip(values).enumerate() {
                    let y = y0 + 18 * i as i32;
                    let x = l + 160;
                    out.push(item(l + 148, y + 2, 12, 12, Draw::Label(format!("{name}:"), 0xffff_ffff), None));
                    let end = |t: f32| match i {
                        0 => hsv_argb(t, 1.0, 1.0, 1.0),
                        1 => hsv_argb(h, t, v, 1.0),
                        2 => hsv_argb(h, s, t, 1.0),
                        6 => (((t * 255.0) as u32) << 24) | (argb & 0x00ff_ffff),
                        _ => {
                            let shift = 16 - 8 * (i as u32 - 3);
                            0xff00_0000 | (argb & !(0xff << shift) & 0x00ff_ffff) | (((t * 255.0) as u32) << shift)
                        }
                    };
                    let segments = if i == 0 { 6 } else { 1 };
                    for n in 0..segments {
                        let (a0, a1) = (n as f32 / segments as f32, (n + 1) as f32 / segments as f32);
                        let sw = 90 / segments;
                        out.push(item(x + sw * n, y, sw, 12, Draw::Gradient(end(a0), end(a1.min(0.9999))), None));
                    }
                    out.push(item(x - 1, y - 1, 92, 14, Draw::Outline(0xc0ff_ffff), Some(Act::Channel(i))));
                    out.push(item(x + (rel * 88.0) as i32, y - 1, 3, 14, Draw::Outline(0xffff_ffff), None));
                    let shown = match i {
                        0 => (rel * 360.0).round(),
                        1 | 2 => (rel * 100.0).round(),
                        _ => (rel * 255.0).round(),
                    };
                    out.push(item(l + 258, y + 2, 32, 12, Draw::Label(shown.to_string(), 0xffe0_e0e0), None));
                }
                out.push(item(l + 134, y0 + 130, 24, 12, Draw::Label("HEX:".into(), 0xffff_ffff), None));
                out.push(item(l + 160, y0 + 128, 68, 14, Draw::Field("hex".into(), format!("#{argb:08X}")), Some(Act::Field("hex".into()))));
            }
        }
    }

    /// `applyPendingModifications`: the text fields' values into the config.
    fn apply_fields(&mut self, c: &mut ConfigFile) {
        let Some(id) = self.focused.clone() else { return };
        let value = self.field_value(&id);
        match &self.popup {
            Some(Popup::List(o, _)) => {
                if let Some(i) = id.strip_prefix("list.").and_then(|i| i.parse::<usize>().ok()) {
                    let mut list = o.list(c);
                    if i < list.len() && list[i] != value {
                        list[i] = value;
                        o.set_list(c, &list);
                    }
                }
            }
            Some(Popup::Color(..)) | Some(Popup::Keys(_)) => {}
            None => {
                let text_row = |o: &&&Opt| o.name == id && matches!(o.kind, Kind::Str(_) | Kind::Color(_) | Kind::Int { .. } | Kind::Double { .. });
                if let Some(o) = self.tabs[self.tab].rows.iter().find(text_row) {
                    o.set_text(c, &value);
                }
            }
        }
    }

    fn unfocus(&mut self, cx: &Cx, c: &mut ConfigFile) {
        self.apply_fields(c);
        if let Some(id) = self.focused.take() {
            if let Some(f) = self.fields.get_mut(&id) {
                f.set_focused(cx, false);
            }
        }
    }

    fn drop_fields(&mut self) {
        self.fields.retain(|k, _| k == "search");
        self.focused = None;
    }

    pub fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2], c: &mut ConfigFile) {
        let [w, h] = draw.size();
        (self.width, self.height) = (w as i32, h as i32);
        let cx = Cx { host, width: self.width, height: self.height };
        let (items, split) = self.build(c, &cx);
        let tooltip = Cell::new(None);
        let hover = Cell::new(None);
        let lines = Cell::new(None);
        let mut g = Gfx {
            cx: &cx,
            draw,
            mouse_x: mouse[0] as i32,
            mouse_y: mouse[1] as i32,
            a: 0.0,
            tooltip: &tooltip,
            hover: &hover,
            lines: &lines,
            list: (0, self.height),
        };
        let (mx, my) = (mouse[0] as f64, mouse[1] as f64);
        g.fill(0, 0, self.width, self.height, 0xb000_0000);
        let mut hovered: Option<String> = None;
        for (n, it) in items.iter().enumerate() {
            let d = it.dim;
            let active = self.popup.is_none() || n >= split;
            if n == split && self.popup.is_some() {
                g.fill(0, 0, self.width, self.height, 0x8000_0000);
            }
            let over = active && d.contains(mx, my);
            if over && let Some(h) = &it.hover {
                hovered = Some(h.clone());
            }
            let Some(kind) = &it.draw else { continue };
            match kind {
                Draw::Rect(color) => g.fill(d.x, d.y, d.x_limit(), d.y_limit(), *color),
                Draw::Outline(color) => g.outline(d.x, d.y, d.width, d.height, *color),
                Draw::Label(text, color) => g.text(&Text::literal(text.clone()), d.x, d.y, *color),
                Draw::Button(text, enabled) => {
                    let sprite = if !enabled { "widget/button_disabled" } else if over { "widget/button_highlighted" } else { "widget/button" };
                    g.blit_sprite(sprite, d.x, d.y, d.width, d.height);
                    let color = if !enabled { 0xffa0_a0a0 } else if over { 0xffff_ffff } else { 0xffe0_e0e0 };
                    let text = Text::literal(text.clone());
                    let tw = cx.width(&text);
                    g.text_shadow(&text, d.x + (d.width - tw) / 2, d.y + (d.height - 8) / 2, color, true);
                }
                Draw::Field(id, value) => {
                    let focused = self.focused.as_deref() == Some(id.as_str());
                    let f = self.fields.entry(id.clone()).or_insert_with(|| EditBox::new(value, d.width, d.height));
                    f.dim = d;
                    if !focused && id != "search" && f.value() != *value {
                        f.set_value(value);
                        f.move_to_start();
                    }
                    f.render(&mut g, None);
                }
                Draw::Slider(rel, text) => {
                    g.blit_sprite("widget/button_disabled", d.x + 1, d.y, d.width - 3, 20);
                    let handle = 8;
                    g.blit_sprite("widget/button", d.x + 2 + (rel * f64::from(d.width - 4 - handle)) as i32, d.y, handle, 20);
                    let text = Text::literal(text.clone());
                    let tw = cx.width(&text);
                    g.text(&text, d.x + d.width / 2 - tw / 2, d.y + 6, 0xffff_ffa0);
                }
                Draw::Swatch(color) => {
                    g.fill(d.x, d.y, d.x_limit(), d.y_limit(), 0xffff_ffff);
                    g.fill(d.x + 1, d.y + 1, d.x_limit() - 1, d.y_limit() - 1, 0xff00_0000);
                    g.fill(d.x + 2, d.y + 2, d.x_limit() - 2, d.y_limit() - 2, *color);
                }
                Draw::Icon(u, v) => {
                    // The sheet holds each icon's disabled, normal and hovered states side by side.
                    let id = Identifier::from_parts("litematica_malilib", ICONS).expect("a valid texture path");
                    // `SEARCH` has no hover offset; the others sit beside their disabled and hovered states.
                    let state = if *u == 201 { 0 } else if over { 2 } else { 1 };
                    g.region(&id, d, [u + state * d.width, *v], [256, 256]);
                }
                Draw::KeyIcon(o) => {
                    let s = o.settings(c);
                    let edge = if s != o.default_settings() { 0xffff_bb33 } else { 0xffff_ffff };
                    g.fill(d.x, d.y, d.x + 20, d.y + 20, edge);
                    g.fill(d.x + 1, d.y + 1, d.x + 19, d.y + 19, 0xff00_0000);
                    let id = Identifier::from_parts("litematica_malilib", ICONS).expect("a valid texture path");
                    let vs = [
                        i32::from(s.activate_on) * 18,
                        if s.allow_extra_keys { 0 } else { 18 },
                        if s.order_sensitive { 18 } else { 0 },
                        if s.exclusive { 18 } else { 0 },
                        if s.cancel { 18 } else { 0 },
                    ];
                    for (i, v) in vs.into_iter().enumerate() {
                        g.region(&id, Dim::new(d.x + 1, d.y + 1, 18, 18), [18 * i as i32, v], [256, 256]);
                    }
                }
                Draw::Sv(hue) => {
                    for i in 0..d.width {
                        let v = i as f32 / (d.width - 1) as f32;
                        g.fill_gradient(d.x + i, d.y, d.x + i + 1, d.y_limit(), hsv_argb(*hue, 1.0, v, 1.0), hsv_argb(*hue, 0.0, v, 1.0));
                    }
                }
                Draw::HueBar => {
                    for i in 0..6 {
                        let y = d.y + d.height * i / 6;
                        let top = hsv_argb((6 - i) as f32 / 6.0 - 0.0001, 1.0, 1.0, 1.0);
                        let bottom = hsv_argb((5 - i) as f32 / 6.0, 1.0, 1.0, 1.0);
                        g.fill_gradient(d.x, y, d.x_limit(), d.y + d.height * (i + 1) / 6, top, bottom);
                    }
                }
                Draw::Gradient(left, right) => g.gradient_horizontal(d.x, d.y, d.x_limit(), d.y_limit(), *left, *right),
            }
        }
        if let Some(text) = hovered.filter(|t| !t.is_empty()) {
            draw_hover(&mut g, &text, mouse[0] as i32, mouse[1] as i32);
        }
    }

    fn scroll_by(&mut self, host: &dyn ClientHost, c: &mut ConfigFile, rows: i32) {
        let cx = Cx { host, width: self.width, height: self.height };
        if let Some(Popup::List(o, first)) = self.popup {
            self.unfocus(&cx, c);
            self.drop_fields();
            let first = first.saturating_add_signed(rows as isize).min(o.list(c).len().saturating_sub(1));
            self.popup = Some(Popup::List(o, first));
        } else if self.popup.is_none() {
            self.unfocus(&cx, c);
            self.drop_fields();
            self.scroll = self.scroll.saturating_add_signed(rows as isize).min(self.max_scroll);
        }
    }

    pub fn mouse_scrolled(&mut self, host: &dyn ClientHost, c: &mut ConfigFile, vertical: f64) {
        self.scroll_by(host, c, if vertical < 0.0 { 3 } else { -3 });
    }

    fn drag_to(&mut self, c: &mut ConfigFile, act: &Act, dim: Dim, x: f64, y: f64) {
        let rx = ((x - f64::from(dim.x)) / f64::from(dim.width)).clamp(0.0, 1.0) as f32;
        let ry = ((y - f64::from(dim.y)) / f64::from(dim.height)).clamp(0.0, 1.0) as f32;
        match act {
            Act::Slider(o) => {
                let rel = ((x - f64::from(dim.x) - 4.0) / f64::from(dim.width - 12)).clamp(0.0, 1.0);
                let text = match o.kind {
                    Kind::Int { min, max, .. } => (min + (rel * (max - min) as f64).round() as i64).to_string(),
                    Kind::Double { min, max, .. } => java_double(min + rel * (max - min)),
                    _ => return,
                };
                o.set_text(c, &text);
            }
            Act::Scrollbar => self.scroll = (f64::from(ry) * self.max_scroll as f64).round() as usize,
            Act::Sv | Act::Hue | Act::Channel(_) => {
                let Some(Popup::Color(o, mut hsva)) = self.popup else { return };
                match act {
                    Act::Sv => (hsva[2], hsva[1]) = (rx, 1.0 - ry),
                    Act::Hue => hsva[0] = (1.0 - ry).min(0.9999),
                    Act::Channel(i) => match i {
                        0 => hsva[0] = rx.min(0.9999),
                        1 => hsva[1] = rx,
                        2 => hsva[2] = rx,
                        6 => hsva[3] = rx,
                        _ => {
                            let argb = hsv_argb(hsva[0], hsva[1], hsva[2], hsva[3]);
                            let shift = 16 - 8 * (*i as u32 - 3);
                            let new = (argb & !(0xff << shift)) | (((rx * 255.0).round() as u32) << shift);
                            let [h, s, v] = rgb_hsv(new);
                            (hsva[0], hsva[1], hsva[2]) = (h, s, v);
                        }
                    },
                    _ => {}
                }
                o.set_color(c, hsv_argb(hsva[0], hsva[1], hsva[2], hsva[3]));
                self.popup = Some(Popup::Color(o, hsva));
            }
            _ => {}
        }
    }

    fn end_capture(&mut self, c: &mut ConfigFile) {
        if let Some((target, first)) = self.capture.take()
            && !first
        {
            let keys = self.capture_keys.join(",");
            match target {
                Some(o) => o.set_hotkey(c, &keys, o.settings(c)),
                None => self.search_keys = keys,
            }
        }
        self.capture_keys.clear();
    }

    fn add_captured(&mut self, key: String) {
        if let Some((_, first)) = &mut self.capture {
            *first = false;
            if !self.capture_keys.contains(&key) {
                self.capture_keys.push(key);
            }
        }
    }

    pub fn mouse_clicked(&mut self, host: &dyn ClientHost, c: &mut ConfigFile, e: &MouseEvent) {
        let cx = Cx { host, width: self.width, height: self.height };
        if self.capture.is_some() {
            // A selected keybind button takes mouse buttons as keys; a click elsewhere ends it.
            let (items, _) = self.build(c, &cx);
            let target = self.capture.and_then(|x| x.0).map(|o| o.name);
            let on_button = items.iter().any(|i| {
                i.dim.contains(e.x, e.y)
                    && matches!(&i.act, Some(Act::Keybind(o)) if Some(o.name) == target)
                    || (target.is_none() && i.dim.contains(e.x, e.y) && matches!(i.act, Some(Act::SearchKey)))
            });
            if on_button {
                self.add_captured(key_name(["key.mouse.left", "key.mouse.right", "key.mouse.middle"].get(e.button as usize).copied().unwrap_or("key.mouse.4")));
                return;
            }
            self.end_capture(c);
        }
        let (items, split) = self.build(c, &cx);
        let from = if self.popup.is_some() { split } else { 0 };
        let hit = items[from..].iter().rev().find(|i| i.act.is_some() && i.dim.contains(e.x, e.y));
        let Some(hit) = hit else {
            self.unfocus(&cx, c);
            return;
        };
        let (act, dim) = (hit.act.clone().expect("filtered"), hit.dim);
        if !matches!(&act, Act::Field(id) if self.focused.as_deref() == Some(id)) {
            self.unfocus(&cx, c);
        }
        if !matches!(act, Act::Field(_) | Act::Scrollbar | Act::Sv | Act::Hue | Act::Channel(_)) {
            cx.play_down_sound();
        }
        match act {
            Act::ExtraTab => self.extra_clicked = true,
            Act::Tab(i) => {
                self.tab = i;
                self.scroll = 0;
                self.drop_fields();
            }
            Act::Toggle(o) => o.set_bool(c, !o.bool(c)),
            Act::Cycle(o) => o.cycle(c, e.button == 0),
            Act::Reset(o) => {
                o.reset(c);
                self.drop_fields();
            }
            Act::ResetKeys(o) => o.set_hotkey(c, match o.kind {
                Kind::Hotkey { keys, .. } => keys,
                _ => "",
            }, o.default_settings()),
            Act::Keybind(o) => {
                if e.button == 0 {
                    self.capture = Some((Some(o), true));
                }
            }
            Act::SearchKey => self.capture = Some((None, true)),
            Act::Settings(o) => {
                if e.button == 0 {
                    self.popup = Some(Popup::Keys(o));
                } else {
                    o.set_hotkey(c, &o.keys(c).to_string(), o.default_settings());
                }
            }
            Act::SliderMode(o) => {
                if !self.sliders.remove(o.name) {
                    self.sliders.insert(o.name);
                }
                self.drop_fields();
            }
            Act::Color(o) => {
                let argb = o.color(c);
                let [h, s, v] = rgb_hsv(argb);
                self.popup = Some(Popup::Color(o, [h, s, v, (argb >> 24) as f32 / 255.0]));
                self.drop_fields();
            }
            Act::List(o) => {
                self.drop_fields();
                self.popup = Some(Popup::List(o, 0));
            }
            Act::Field(id) => {
                if let Some(f) = self.fields.get_mut(&id) {
                    f.mouse_clicked(&cx, e);
                    self.focused = Some(id);
                }
            }
            Act::SearchIcon => {
                self.search_open = !self.search_open;
                self.scroll = 0;
                if self.search_open {
                    let f = self.fields.entry("search".into()).or_insert_with(|| EditBox::new("", 100, 14));
                    f.set_focused(&cx, true);
                    self.focused = Some("search".into());
                }
            }
            Act::KeySetting(i) => {
                if let Some(Popup::Keys(o)) = self.popup {
                    let mut s = o.settings(c);
                    let step = if e.button == 0 { 1 } else { 2 };
                    match i {
                        0 => s.activate_on = (s.activate_on + step) % 3,
                        1 => s.context = (s.context + step) % 3,
                        2 => s.allow_empty = !s.allow_empty,
                        3 => s.allow_extra_keys = !s.allow_extra_keys,
                        4 => s.order_sensitive = !s.order_sensitive,
                        5 => s.exclusive = !s.exclusive,
                        _ => s.cancel = !s.cancel,
                    }
                    o.set_hotkey(c, &o.keys(c).to_string(), s);
                }
            }
            Act::ListAdd(i) | Act::ListRemove(i) | Act::ListMove(i, _) => {
                if let Some(Popup::List(o, _)) = self.popup {
                    let mut list = o.list(c);
                    match act {
                        Act::ListAdd(_) => list.insert((i + 1).min(list.len()), String::new()),
                        Act::ListRemove(_) if i < list.len() => drop(list.remove(i)),
                        Act::ListMove(_, true) if i + 1 < list.len() => list.swap(i, i + 1),
                        Act::ListMove(_, false) if i > 0 => list.swap(i, i - 1),
                        _ => {}
                    }
                    o.set_list(c, &list);
                    self.drop_fields();
                }
            }
            Act::Scrollbar | Act::Slider(_) | Act::Sv | Act::Hue | Act::Channel(_) => {
                self.drag_to(c, &act, dim, e.x, e.y);
                self.drag = Some(act);
            }
        }
    }

    pub fn mouse_dragged(&mut self, host: &dyn ClientHost, c: &mut ConfigFile, e: &MouseEvent) {
        let cx = Cx { host, width: self.width, height: self.height };
        if let Some(act) = self.drag.clone() {
            let (items, _) = self.build(c, &cx);
            let same = |a: &Act| match (a, &act) {
                (Act::Slider(x), Act::Slider(y)) => x.name == y.name,
                (Act::Channel(x), Act::Channel(y)) => x == y,
                (Act::Sv, Act::Sv) | (Act::Hue, Act::Hue) | (Act::Scrollbar, Act::Scrollbar) => true,
                _ => false,
            };
            if let Some(dim) = items.iter().find(|i| i.act.as_ref().is_some_and(same)).map(|i| i.dim) {
                self.drag_to(c, &act, dim, e.x, e.y);
            }
        } else if let Some(f) = self.focused.as_ref().and_then(|id| self.fields.get_mut(id)) {
            f.mouse_dragged(&cx, e);
        }
    }

    pub fn mouse_released(&mut self) {
        self.drag = None;
    }

    pub fn key_pressed(&mut self, host: &dyn ClientHost, c: &mut ConfigFile, key: &str, modifiers: u32) {
        let cx = Cx { host, width: self.width, height: self.height };
        let escape = key == "key.keyboard.escape";
        if self.capture.is_some() {
            if escape {
                // Escape as the first key clears the keybind.
                if let Some((target, true)) = self.capture {
                    self.capture = None;
                    match target {
                        Some(o) => o.set_hotkey(c, "", o.settings(c)),
                        None => self.search_keys.clear(),
                    }
                } else {
                    self.end_capture(c);
                }
            } else {
                self.add_captured(key_name(key));
            }
            return;
        }
        let e = KeyEvent { key, modifiers };
        if let Some(id) = self.focused.clone() {
            if escape || key == "key.keyboard.enter" {
                self.commit_hex(c, &id);
                self.unfocus(&cx, c);
                if id == "search" && escape {
                    self.search_open = false;
                    self.fields.remove("search");
                }
                return;
            }
            if let Some(f) = self.fields.get_mut(&id) {
                f.key_pressed(&cx, &e);
                if id == "search" {
                    self.scroll = 0;
                }
                return;
            }
        }
        if escape {
            if self.popup.take().is_some() {
                self.drop_fields();
            } else {
                self.closed = true;
            }
        }
    }

    fn commit_hex(&mut self, c: &mut ConfigFile, id: &str) {
        if id == "hex"
            && let Some(Popup::Color(o, _)) = self.popup
        {
            o.set_text(c, &self.field_value("hex"));
            let argb = o.color(c);
            let [h, s, v] = rgb_hsv(argb);
            self.popup = Some(Popup::Color(o, [h, s, v, (argb >> 24) as f32 / 255.0]));
        }
    }

    pub fn char_typed(&mut self, host: &dyn ClientHost, c: &mut ConfigFile, ch: char) {
        let cx = Cx { host, width: self.width, height: self.height };
        if self.capture.is_some() {
            return;
        }
        if self.focused.is_none() {
            if self.popup.is_some() || ch.is_control() {
                return;
            }
            // Typing anywhere opens the search (`WidgetSearchBar.onCharTypedImpl`).
            self.search_open = true;
            let f = self.fields.entry("search".into()).or_insert_with(|| EditBox::new("", 100, 14));
            f.set_value("");
            f.set_focused(&cx, true);
            self.focused = Some("search".into());
        }
        if let Some(id) = self.focused.clone()
            && let Some(f) = self.fields.get_mut(&id)
        {
            f.char_typed(&cx, ch);
            if id == "search" {
                self.scroll = 0;
            } else {
                self.apply_fields(c);
            }
        }
    }

    /// `removed()`: the pending text goes into the config and the file is saved.
    pub fn on_close(&mut self, c: &mut ConfigFile) {
        self.apply_fields(c);
        self.end_capture(c);
        c.save_if_dirty();
    }

    /// Whether a key belongs to a capture or field rather than the game.
    pub fn busy(&self) -> bool {
        self.capture.is_some() || self.focused.is_some() || self.popup.is_some()
    }

    pub fn matches(&self, keys: &str, pressed: &[String]) -> bool {
        !self.busy() && hotkeys::matches(keys, pressed, &hotkeys::Settings::default())
    }
}

fn cx_shorten(cx: &Cx, s: &str, width: i32) -> String {
    if cx.str_width(s) <= width {
        return s.to_string();
    }
    let mut out: String = s.to_string();
    while !out.is_empty() && cx.str_width(&format!("{out}...")) > width {
        out.pop();
    }
    format!("{out}...")
}

/// `RenderUtils.drawHoverText`: wrapped lines in the dark box with the gradient border.
pub fn draw_hover(g: &mut Gfx, text: &str, mouse_x: i32, mouse_y: i32) {
    let max = g.cx.width;
    let lines: Vec<Text> = text.split('\n').flat_map(|l| g.cx.split(&Text::literal(l.to_string()), 256.min(max - 20))).collect();
    let widest = lines.iter().map(|l| g.cx.width(l)).max().unwrap_or(0);
    let line_height = 10;
    let height = lines.len() as i32 * line_height - 2;
    let mut x = mouse_x + 4;
    let y = 8.max(mouse_y - height - 6);
    if x + widest + 6 > max {
        x = 2.max(max - widest - 8);
    }
    let border = 0xf010_0010;
    g.fill(x - 3, y - 4, x + widest + 3, y - 3, border);
    g.fill(x - 3, y + height + 3, x + widest + 3, y + height + 4, border);
    g.fill(x - 3, y - 3, x + widest + 3, y + height + 3, border);
    g.fill(x - 4, y - 3, x - 3, y + height + 3, border);
    g.fill(x + widest + 3, y - 3, x + widest + 4, y + height + 3, border);
    g.fill_gradient(x - 3, y - 2, x - 2, y + height + 2, 0x505000ff, 0x5028007f);
    g.fill_gradient(x + widest + 2, y - 2, x + widest + 3, y + height + 2, 0x505000ff, 0x5028007f);
    g.fill(x - 3, y - 3, x + widest + 3, y - 2, 0x505000ff);
    g.fill(x - 3, y + height + 2, x + widest + 3, y + height + 3, 0x5028007f);
    for (i, line) in lines.iter().enumerate() {
        g.text_shadow(line, x, y + line_height * i as i32, 0xffff_ffff, true);
    }
}

pub fn hsv_argb(h: f32, s: f32, v: f32, a: f32) -> u32 {
    let h6 = (h - h.floor()) * 6.0;
    let f = h6 - h6.floor();
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match h6 as u32 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    let byte = |x: f32| (x * 255.0 + 0.5) as u32;
    byte(a) << 24 | byte(r) << 16 | byte(g) << 8 | byte(b)
}

pub fn rgb_hsv(argb: u32) -> [f32; 3] {
    let [r, g, b] = [16, 8, 0].map(|s| (argb >> s & 0xff) as f32 / 255.0);
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    let s = if max > 0.0 { d / max } else { 0.0 };
    let mut h = if d == 0.0 {
        0.0
    } else if max == r {
        (g - b) / d
    } else if max == g {
        2.0 + (b - r) / d
    } else {
        4.0 + (r - g) / d
    } / 6.0;
    if h < 0.0 {
        h += 1.0;
    }
    [h, s, max]
}
