//! The dialogs: `GuiTextInput`, `GuiTextInputStackedMultiLine`'s users, `GuiConfirmAction`, `GuiStringListSelection`.
use mod_api::Text;

use super::kit::*;
use crate::malilib::gfx::Dim;

type Apply = Box<dyn FnMut(&mut Ui, &str) -> bool + Send>;
pub struct TextInput {
    title: String,
    original: String,
    max: usize,
    apply: Apply,
}
impl TextInput {
    pub fn new(title: &str, text: &str, max: usize, apply: impl FnMut(&mut Ui, &str) -> bool + Send + 'static) -> Self {
        Self::titled(tr!(title), text, max, apply)
    }
    pub fn titled(title: String, text: &str, max: usize, apply: impl FnMut(&mut Ui, &str) -> bool + Send + 'static) -> Self {
        Self { title, original: text.chars().take(max).collect(), max, apply: Box::new(apply) }
    }
    fn done(&mut self, ui: &mut Ui, text: &str) {
        if (self.apply)(ui, text) && ui.go.is_none() {
            ui.go = Some(Go::Close(true));
        }
    }
}
impl Logic for TextInput {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        let total = (self.max as i32 * 10).min(240);
        let d = Dim::new(ui.w / 2 - (total + 20) / 2, ui.h / 2 - 80 / 2, total + 20, 80);
        p.dialog = Some(d);
        p.hierarchy = false;
        p.title = self.title.clone();
        let text = self.original.clone();
        let cx = crate::malilib::gfx::Cx { host: ui.host, width: ui.w, height: ui.h };
        p.field(d.x + 12, d.y + 20, total, 20, &text, self.max, FieldKind::Text, |_, _, _| {}).edit.set_focused(&cx, true);
        let mut x = d.x + 10;
        let y = d.y + 50;
        for (k, key) in ["ok", "reset", "cancel"].into_iter().enumerate() {
            let mut b = Button::new(ui, x, y, -1, tr!(&format!("malilib.gui.button.{key}")), move |s: &mut Self, ui, _| match k {
                0 => ui.accept = true,
                1 => {
                    ui.init = true;
                    let _ = s;
                }
                _ => ui.go = Some(Go::Close(true)),
            });
            b.dim.width = b.dim.width.max(40);
            x += p.button(b) + 2;
        }
    }
    fn accept(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        let t = p.fields[0].edit.value();
        self.done(ui, &t);
    }
    fn key(&mut self, ui: &mut Ui, p: &mut Page<Self>, key: &str) -> bool {
        match key {
            "enter" => self.accept(ui, p),
            "escape" => ui.go = Some(Go::Close(true)),
            _ => return false,
        }
        true
    }
}

type Then = Box<dyn FnMut(&mut Ui) + Send>;
/// `GuiConfirmAction`.
pub struct Confirm {
    width: i32,
    title: String,
    message: String,
    lines: Vec<Text>,
    box_of: Dim,
    ok: Then,
}
impl Confirm {
    pub fn new(width: i32, title: &str, message: String, ok: impl FnMut(&mut Ui) + Send + 'static) -> Self {
        Self { width, title: tr!(title), message, lines: vec![], box_of: Dim::new(0, 0, 0, 0), ok: Box::new(ok) }
    }
}
impl Logic for Confirm {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        self.lines = split(ui.host, &self.message, self.width - 30);
        let h = self.lines.len() as i32 * 10 - 1 + 5 + 50;
        let d = Dim::new(ui.w / 2 - self.width / 2, ui.h / 2 - h / 2, self.width, h);
        self.box_of = d;
        p.dialog = Some(d);
        p.dialog_color = 0xf000_0000;
        p.hierarchy = false;
        p.title = self.title.clone();
        let names = [("ok", GREEN), ("cancel", RED)].map(|(k, c)| format!("{c}{}{RST}", tr!(&format!("malilib.gui.button.{k}"))));
        let w = names.iter().map(|n| ui.width(n) + 10).max().unwrap_or(0);
        for (k, n) in names.into_iter().enumerate() {
            p.button(Button::new(ui, d.x + 10 + (w + 10) * k as i32, d.y + h - 24, w, n, move |s: &mut Self, ui, _| {
                if k == 0 {
                    (s.ok)(ui);
                }
                if ui.go.is_none() {
                    ui.go = Some(Go::Close(true));
                }
            }));
        }
    }
    fn under(&mut self, g: &mut Gfx2) {
        for (i, l) in self.lines.iter().enumerate() {
            g.p.ops.push(mod_api::GuiDraw::Text {
                text: l.clone(),
                x: self.box_of.x + 10,
                y: self.box_of.y + 20 + 10 * i as i32,
                color: 0xffc0_c0c0,
                shadow: false,
            });
        }
    }
}

/// `GuiStringListSelection`.
pub struct Choose {
    title: String,
    all: Vec<String>,
    shown: Vec<usize>,
    picked: std::collections::BTreeSet<usize>,
    done: Box<dyn FnMut(&mut Ui, Vec<String>) + Send>,
}
impl Choose {
    pub fn new(title: String, all: Vec<String>, done: impl FnMut(&mut Ui, Vec<String>) + Send + 'static) -> Self {
        Self { title, all, shown: vec![], picked: Default::default(), done: Box::new(done) }
    }
}
impl Logic for Choose {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        p.title = self.title.clone();
        let mut l = List::new(10, 30, ui.w - 20, ui.h - 60);
        l.entry_height = 22;
        p.list = Some(l);
        let mut x = 12;
        for (k, key) in ["ok", "cancel"].into_iter().enumerate() {
            x += 2 + p.button(Button::new(ui, x, ui.h - 32, -1, tr!(&format!("malilib.gui.button.{key}")), move |s: &mut Self, ui, _| {
                if k == 0 {
                    let l = s.picked.iter().map(|i| s.all[*i].clone()).collect();
                    (s.done)(ui, l);
                } else {
                    ui.go = Some(Go::Close(true));
                }
            }));
        }
    }
    fn entries(&mut self, _ui: &mut Ui, f: &str) -> usize {
        self.shown = (0..self.all.len()).filter(|i| matches(&self.all[*i], f)).collect();
        self.shown.len()
    }
    fn select(&mut self, _ui: &mut Ui, i: Option<usize>) {
        if let Some(i) = i.and_then(|i| self.shown.get(i)).copied()
            && !self.picked.remove(&i)
        {
            self.picked.insert(i);
        }
    }
    fn row(&mut self, _ui: &Ui, i: usize, d: Dim, odd: bool) -> Row<Self> {
        let k = self.shown[i];
        let (text, on) = (self.all[k].clone(), self.picked.contains(&k));
        Row::new(d, i, move |g, over| {
            let color = if on || over { 0xa070_7070 } else if odd { 0xa010_1010 } else { 0xa030_3030 };
            g.p.rect(d.x, d.y, d.width, d.height, color);
            if on {
                g.p.outline(d.x, d.y, d.width, d.height, 0xff90_d0f0);
            }
            g.p.shadowed(&text, d.x + 2, d.y + (d.height - 9) / 2 + 1, WHITE);
        })
    }
}
/// `matchesFilter`: the filter's parts between `|`.
pub fn matches(s: &str, filter: &str) -> bool {
    let s = s.to_lowercase();
    filter.is_empty() || parts(filter).any(|f| s.contains(f))
}
/// Java's `split("\\|")`, without the empty parts at the end.
pub fn parts(filter: &str) -> impl Iterator<Item = &str> {
    let f = filter.trim_end_matches('|');
    f.split('|').filter(move |_| !f.is_empty())
}

/// Vanilla's `MultiLineEditBox`: lines broken at its width, a scroll bar beside it.
struct Multi {
    text: Vec<char>,
    at: usize,
    mark: usize,
    scroll: i32,
    dim: Dim,
    focused: bool,
    limit: usize,
    lines: Vec<(usize, usize)>,
}
impl Multi {
    fn width(host: &dyn mod_api::ClientHost, t: &[char]) -> i32 {
        width(host, &t.iter().collect::<String>())
    }
    fn wrap(host: &dyn mod_api::ClientHost, t: &[char], max: i32) -> Vec<(usize, usize)> {
        let mut out = vec![];
        let (mut start, mut space, mut i) = (0, None, 0);
        while i < t.len() {
            if t[i] == '\n' {
                out.push((start, i));
                (start, space) = (i + 1, None);
            } else if i > start && Self::width(host, &t[start..=i]) > max {
                let end = space.unwrap_or(i);
                out.push((start, end));
                start = if space.is_some() { end + 1 } else { end };
                space = None;
                i = start;
                continue;
            } else if t[i] == ' ' {
                space = Some(i);
            }
            i += 1;
        }
        out.push((start, t.len()));
        out
    }
    fn replace(&mut self, host: &dyn mod_api::ClientHost, new: &str) {
        let (a, b) = (self.at.min(self.mark), self.at.max(self.mark));
        let mut t = self.text.clone();
        let new: Vec<char> = new.chars().filter(|c| *c == '\n' || !c.is_control()).collect();
        t.splice(a..b, new.iter().copied());
        let lines = Self::wrap(host, &t, self.dim.width - 8);
        if lines.len() <= self.limit {
            (self.text, self.lines) = (t, lines);
            self.at = a + new.len();
            self.mark = self.at;
        }
        self.follow();
    }
    fn line(&self) -> usize {
        self.lines.iter().rposition(|l| l.0 <= self.at).unwrap_or(0)
    }
    fn max_scroll(&self) -> i32 {
        (self.lines.len() as i32 * 9 + 8 - self.dim.height).max(0)
    }
    fn follow(&mut self) {
        let y = self.line() as i32 * 9;
        self.scroll = self.scroll.min(y).max(y + 9 + 8 - self.dim.height).clamp(0, self.max_scroll());
    }
    fn go(&mut self, to: usize, select: bool) {
        self.at = to.min(self.text.len());
        if !select {
            self.mark = self.at;
        }
        self.follow();
    }
    fn at_x(&self, host: &dyn mod_api::ClientHost, line: usize, x: i32) -> usize {
        let (a, b) = self.lines[line.min(self.lines.len() - 1)];
        (a..=b).rev().find(|i| Self::width(host, &self.text[a..*i]) <= x).unwrap_or(a)
    }
    fn click(&mut self, ui: &Ui, x: i32, y: i32, select: bool) {
        let line = ((y - self.dim.y - 4 + self.scroll) / 9).clamp(0, self.lines.len() as i32 - 1);
        let to = self.at_x(ui.host, line as usize, x - self.dim.x - 4);
        self.go(to, select);
    }
    fn word(&self, back: bool) -> usize {
        let mut i = self.at;
        if back {
            while i > 0 && self.text[i - 1].is_whitespace() {
                i -= 1;
            }
            while i > 0 && !self.text[i - 1].is_whitespace() {
                i -= 1;
            }
        } else {
            while i < self.text.len() && !self.text[i].is_whitespace() {
                i += 1;
            }
            while i < self.text.len() && self.text[i].is_whitespace() {
                i += 1;
            }
        }
        i
    }
    fn key(&mut self, ui: &Ui, key: &str) {
        let line = self.line();
        let selected: String = self.text[self.at.min(self.mark)..self.at.max(self.mark)].iter().collect();
        match key {
            "a" if ui.ctrl => (self.mark, self.at) = (0, self.text.len()),
            "c" | "x" if ui.ctrl => {
                ui.host.set_clipboard_text(&selected);
                if key == "x" {
                    self.replace(ui.host, "");
                }
            }
            "v" if ui.ctrl => {
                let t = ui.host.clipboard_text().unwrap_or_default();
                self.replace(ui.host, &t);
            }
            "left" => self.go(if ui.ctrl { self.word(true) } else { self.at.saturating_sub(1) }, ui.shift),
            "right" => self.go(if ui.ctrl { self.word(false) } else { self.at + 1 }, ui.shift),
            "up" | "down" => {
                let x = Self::width(ui.host, &self.text[self.lines[line].0..self.at]);
                let to = if key == "up" { line.checked_sub(1) } else { Some(line + 1).filter(|l| *l < self.lines.len()) };
                if let Some(l) = to {
                    let i = self.at_x(ui.host, l, x);
                    self.go(i, ui.shift);
                }
            }
            "home" => self.go(if ui.ctrl { 0 } else { self.lines[line].0 }, ui.shift),
            "end" => self.go(if ui.ctrl { self.text.len() } else { self.lines[line].1 }, ui.shift),
            "page.up" => self.go(0, ui.shift),
            "page.down" => self.go(self.text.len(), ui.shift),
            "enter" | "keypad.enter" => self.replace(ui.host, "\n"),
            "backspace" | "delete" => {
                if self.at == self.mark {
                    let back = key == "backspace";
                    self.mark = match (back, ui.ctrl) {
                        (_, true) => self.word(back),
                        (true, _) => self.at.saturating_sub(1),
                        (false, _) => (self.at + 1).min(self.text.len()),
                    };
                }
                self.replace(ui.host, "");
            }
            _ => {}
        }
    }
    fn draw(&self, g: &mut Gfx2) {
        let d = self.dim;
        g.p.sprite(if self.focused { "widget/text_field_highlighted" } else { "widget/text_field" }, d);
        let blink = std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.as_millis()) / 300 % 2 == 0;
        let (from, to) = (self.at.min(self.mark), self.at.max(self.mark));
        for (i, (a, b)) in self.lines.iter().copied().enumerate() {
            let y = d.y + 4 + i as i32 * 9 - self.scroll;
            if y < d.y || y + 9 > d.y + d.height {
                continue;
            }
            let x = |k: usize| d.x + 4 + Self::width(g.host, &self.text[a..k]);
            if from < to && from <= b && to > a {
                let (l, r) = (x(from.max(a)), x(to.min(b)));
                g.p.shadowed(&self.text[a..b].iter().collect::<String>(), d.x + 4, y, WHITE);
                g.p.rect(l, y - 1, r - l, 10, 0x8000_00ff);
            } else {
                g.p.shadowed(&self.text[a..b].iter().collect::<String>(), d.x + 4, y, WHITE);
            }
            if self.focused && blink && self.line() == i {
                let x = x(self.at.min(b));
                if self.at == self.text.len() {
                    g.p.shadowed("_", x, y, 0xffd0_d0d0);
                } else {
                    g.p.rect(x, y - 1, 1, 11, 0xffd0_d0d0);
                }
            }
        }
        let max = self.max_scroll();
        if max > 0 {
            let h = (d.height * d.height / (max + d.height)).clamp(32.min(d.height), d.height);
            let y = d.y + self.scroll * (d.height - h) / max;
            g.p.sprite("widget/scroller_background", Dim::new(d.x + d.width, d.y, 6, d.height));
            g.p.sprite("widget/scroller", Dim::new(d.x + d.width, y, 6, h));
        }
    }
}

type Apply2 = Box<dyn FnMut(&mut Ui, &str, &str) -> bool + Send>;
/// `GuiTextInputStackedMultiLine`: a name and a text of two lines shown and eight at most.
pub struct TwoTexts {
    title: String,
    original: [String; 2],
    name: String,
    max: usize,
    box2: Multi,
    apply: Apply2,
}
impl TwoTexts {
    pub fn new(title: &str, name: &str, text: &str, max: usize, apply: impl FnMut(&mut Ui, &str, &str) -> bool + Send + 'static) -> Self {
        let box2 = Multi { text: text.chars().collect(), at: 0, mark: 0, scroll: 0, dim: Dim::new(0, 0, 240, 40), focused: false, limit: 8, lines: vec![] };
        Self { title: tr!(title), original: [name.into(), text.into()], name: name.into(), max, box2, apply: Box::new(apply) }
    }
}
impl Logic for TwoTexts {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        let w = (self.max as i32 * 10).min(240);
        let d = Dim::new(ui.w / 2 - (w + 20) / 2, ui.h / 2 - 122 / 2, w + 20, 122);
        p.dialog = Some(d);
        p.hierarchy = false;
        p.title = self.title.clone();
        let cx = crate::malilib::gfx::Cx { host: ui.host, width: ui.w, height: ui.h };
        let f = p.field(d.x + 12, d.y + 20, w, 20, &self.name, self.max, FieldKind::Text, |s, _, t| s.name = t.into());
        f.edit.set_focused(&cx, !self.box2.focused);
        self.box2.dim = Dim::new(d.x + 12, d.y + 42, w, 40);
        self.box2.lines = Multi::wrap(ui.host, &self.box2.text, w - 8);
        let mut x = d.x + 10;
        for (k, key) in ["ok", "reset", "cancel"].into_iter().enumerate() {
            let mut b = Button::new(ui, x, d.y + 92, -1, tr!(&format!("malilib.gui.button.{key}")), move |s: &mut Self, ui, _| match k {
                0 => ui.accept = true,
                1 => {
                    s.name = s.original[0].clone();
                    s.box2.text = s.original[1].chars().collect();
                    (s.box2.at, s.box2.mark, s.box2.scroll, s.box2.focused) = (0, 0, 0, false);
                    ui.init = true;
                }
                _ => ui.go = Some(Go::Close(true)),
            });
            b.dim.width = b.dim.width.max(40);
            x += p.button(b) + 2;
        }
    }
    fn accept(&mut self, ui: &mut Ui, _p: &mut Page<Self>) {
        let text: String = self.box2.text.iter().collect();
        let name = self.name.clone();
        if (self.apply)(ui, &name, &text) && ui.go.is_none() {
            ui.go = Some(Go::Close(true));
        }
    }
    fn under(&mut self, g: &mut Gfx2) {
        self.box2.draw(g);
    }
    fn key(&mut self, ui: &mut Ui, p: &mut Page<Self>, key: &str) -> bool {
        match key {
            "escape" => ui.go = Some(Go::Close(true)),
            _ if self.box2.focused => self.box2.key(ui, key),
            "enter" => self.accept(ui, p),
            _ => return false,
        }
        true
    }
    fn chars(&mut self, ui: &mut Ui, c: char) -> bool {
        if self.box2.focused {
            self.box2.replace(ui.host, &c.to_string());
        }
        self.box2.focused
    }
    fn mouse(&mut self, ui: &mut Ui, x: i32, y: i32, _button: i32) -> bool {
        let inside = self.box2.dim.contains(f64::from(x), f64::from(y));
        let name = Dim::new(self.box2.dim.x, self.box2.dim.y - 22, self.box2.dim.width, 20).contains(f64::from(x), f64::from(y));
        if inside {
            self.box2.click(ui, x, y, ui.shift);
        }
        if inside != self.box2.focused && (inside || name) {
            self.box2.focused = inside;
            ui.init = true;
        }
        inside
    }
    fn dragged(&mut self, ui: &mut Ui, x: i32, y: i32) {
        if self.box2.focused {
            self.box2.click(ui, x, y, true);
        }
    }
    fn scrolled(&mut self, _ui: &mut Ui, x: i32, y: i32, amount: f64) -> bool {
        let inside = self.box2.dim.contains(f64::from(x), f64::from(y));
        if inside {
            self.box2.scroll = (self.box2.scroll - (amount * 4.5) as i32).clamp(0, self.box2.max_scroll());
        }
        inside
    }
}
