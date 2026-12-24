//! `GuiConfigs`, on the shared MaLiLib config screen.
use std::collections::HashMap;
use std::sync::Mutex;

use mod_api::ClientHost;

use super::kit::*;
use super::menu::Layers;
use crate::app;
use crate::cfg;
use crate::malilib::gfx::{KeyEvent, MouseEvent};
use crate::malilib::gui::{ConfigScreen, Tab};
use crate::options::*;

const NAMES: [&str; 7] = ["ALL", "GENERIC", "INFO_OVERLAYS", "VISUALS", "COLORS", "HOTKEYS", "RENDER_LAYERS"];
/// `ConfigGuiTab.getDisplayName`.
pub fn tab_names() -> [String; 7] {
    std::array::from_fn(|i| if i == 0 { tr!("malilib.gui.title.all") } else { tr!(&format!("litematica.gui.button.config_gui.{}", NAMES[i].to_lowercase())) })
}
/// The shared screen wants its tab names for good.
fn keep(s: String) -> &'static str {
    static KEPT: Mutex<Option<HashMap<String, &'static str>>> = Mutex::new(None);
    KEPT.lock().unwrap().get_or_insert_default().entry(s).or_insert_with_key(|s| Box::leak(s.clone().into_boxed_str()))
}
fn current() -> usize {
    let t = app::lock().config_tab.clone();
    NAMES.iter().position(|n| *n == t).unwrap_or(1)
}
fn set_current(i: usize) {
    app::lock().config_tab = NAMES[i].into();
}
fn screen(tab: usize) -> Box<dyn Screen> {
    if tab == 6 { Box::new(View::new(Layers { back })) } else { Box::new(Configs::new(tab)) }
}
/// A tab button of the layers screen.
fn back(ui: &mut Ui, tab: usize) {
    set_current(tab);
    ui.go = Some(Go::Fresh(screen(tab)));
}
pub fn open() {
    super::show(Go::Fresh(screen(current())));
}

pub struct Configs {
    s: ConfigScreen,
    parent: Option<Box<dyn Screen>>,
    size: (i32, i32),
}
impl Configs {
    fn new(tab: usize) -> Self {
        let names = tab_names();
        let (mut g, i, v, c, mut h) = (generic::OPTIONS.to_vec(), info_overlays::OPTIONS.to_vec(), visuals::OPTIONS.to_vec(), colors::OPTIONS.to_vec(), hotkeys::OPTIONS.to_vec());
        // The printer's `GuiConfigsMixin`.
        if crate::printer::get().is_some() {
            g.extend(crate::options::printer::OPTIONS);
            h.extend(crate::options::printer::HOTKEYS);
        }
        let all = g.iter().chain(&i).chain(&v).chain(&c).chain(&h).copied().collect();
        let rows = [(all, 204, true), (g, 180, true), (i, 140, false), (v, 180, true), (c, 100, false), (h, 204, true)];
        let tabs = rows
            .into_iter()
            .zip(names.iter())
            .map(|((rows, config_width, keybind_search), n)| Tab { name: keep(n.clone()), config_width, keybind_search, rows })
            .collect();
        let mut s = ConfigScreen::new(tr!("litematica.gui.title.configs", "0.29.2"), tabs, tab);
        s.extra_tab = Some(keep(names[6].clone()));
        Self { s, parent: None, size: (0, 0) }
    }
    /// What a click or key led to.
    fn after(&mut self) -> Option<Go> {
        if self.s.extra_clicked {
            set_current(6);
            return Some(Go::Fresh(screen(6)));
        }
        if current() != self.s.tab {
            set_current(self.s.tab);
        }
        self.s.closed.then_some(Go::Close(true))
    }
}
impl Screen for Configs {
    fn init(&mut self, _host: &dyn ClientHost, w: i32, h: i32) -> Option<Go> {
        self.size = (w, h);
        None
    }
    fn draw(&mut self, host: &dyn ClientHost, p: &mut Pen, mx: i32, my: i32, _top: bool) {
        p.flush();
        self.s.render(host, p.out, [mx as f32, my as f32], &mut cfg::lock());
    }
    fn click(&mut self, host: &dyn ClientHost, e: &MouseEvent) -> Option<Go> {
        self.s.mouse_clicked(host, &mut cfg::lock(), e);
        self.after()
    }
    fn drag(&mut self, host: &dyn ClientHost, e: &MouseEvent) -> Option<Go> {
        self.s.mouse_dragged(host, &mut cfg::lock(), e);
        None
    }
    fn release(&mut self) {
        self.s.mouse_released();
    }
    fn scroll(&mut self, host: &dyn ClientHost, _x: i32, _y: i32, amount: f64) -> Option<Go> {
        self.s.mouse_scrolled(host, &mut cfg::lock(), amount);
        None
    }
    fn key(&mut self, host: &dyn ClientHost, e: &KeyEvent) -> Option<Go> {
        self.s.key_pressed(host, &mut cfg::lock(), e.key, e.modifiers);
        self.after()
    }
    fn char(&mut self, host: &dyn ClientHost, c: char) -> Option<Go> {
        self.s.char_typed(host, &mut cfg::lock(), c);
        None
    }
    fn tick(&mut self, _host: &dyn ClientHost, _done: bool) -> Option<Go> {
        None
    }
    fn files(&mut self, _host: &dyn ClientHost, _files: &[std::path::PathBuf]) -> Option<Go> {
        None
    }
    fn closed(&mut self, _host: &dyn ClientHost) {
        self.s.on_close(&mut cfg::lock());
        // `onSettingsChanged`.
        app::redraw_all();
    }
    fn parent(&mut self) -> &mut Option<Box<dyn Screen>> {
        &mut self.parent
    }
    fn title(&self) -> String {
        self.s.title.clone()
    }
    fn size(&self) -> (i32, i32) {
        self.size
    }
}
