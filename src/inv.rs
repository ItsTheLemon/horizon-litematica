//! `InventoryOverlay` and `InventoryUtils.getTargetInventory`: what is in a container, drawn over
//! the game.
use crate::compat::HostExt;
use std::sync::Mutex;

use mod_api::GuiDraw;
use mod_api::client::hud_layout::Blend;
use mod_api::{ClientHost, DrawContext, ItemStack, LevelRef};

use crate::app::App;
use crate::cfg::Get;
use crate::nbt::{Compound, Tag};
use crate::native_api::Native;
use crate::pos::{Dir, P};
use crate::st::St;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Type {
    Furnace,
    BrewingStand,
    Crafter,
    Dispenser,
    Hopper,
    Fixed27,
    Fixed54,
    Bookshelf,
    WallShelf,
    SingleItem,
    Generic,
}

#[derive(Clone, Debug)]
pub struct Inv {
    pub kind: Type,
    pub slots: Vec<Option<ItemStack>>,
    pub disabled: Vec<i32>,
}

/// `InventoryProperties`.
struct Props {
    per_row: i32,
    offset: i32,
    width: i32,
    height: i32,
    total: i32,
}

impl Inv {
    /// `getInventoryPropsTemp`.
    fn props(&self) -> Props {
        let total = self.slots.len() as i32;
        let p = |per_row, offset, width, height, total| Props { per_row, offset, width, height, total };
        match self.kind {
            Type::Furnace => p(1, 0, 96, 68, total),
            Type::BrewingStand => p(9, 0, 109, 72, total),
            Type::Crafter | Type::Dispenser => p(3, 8, 68, 68, total),
            Type::Hopper => p(5, 8, 105, 32, total),
            Type::SingleItem => p(1, 8, 32, 32, total),
            Type::Bookshelf => p(3, 8, 68, 50, 6),
            Type::WallShelf => p(3, 8, 68, 50, 3),
            Type::Fixed27 | Type::Fixed54 | Type::Generic => {
                let n = match self.kind {
                    Type::Fixed27 => 27,
                    Type::Fixed54 => 54,
                    _ => total,
                };
                p(9, 8, n.min(9) * 18 + 14, (n + 8) / 9 * 18 + 14, total)
            }
        }
    }

    /// `RenderUtils.renderInventoryOverlay`; the height it takes.
    pub fn draw(&self, out: &mut dyn DrawContext, center: bool, right: bool, off_y: i32) -> i32 {
        let [w, h] = out.size().map(|v| v as i32);
        let p = self.props();
        let half = p.width / 2;
        let x = w / 2 - half + if right { half + 4 } else { -(half + 4) };
        let y = if center { h / 2 - p.height - off_y } else { off_y };
        let mut d = vec![];
        self.background(&mut d, x, y, &p);
        let _ = out.gui_paint(&d);
        self.stacks(out, x + p.offset, y + p.offset, p.per_row);
        p.height
    }

    /// `renderInventoryBackground`.
    fn background(&self, d: &mut Vec<GuiDraw>, x: i32, y: i32, p: &Props) {
        let mut t = |texture: &'static str, parts: &[[i32; 6]]| {
            for [dx, dy, u, v, w, h] in parts {
                d.push(GuiDraw::Blit {
                    texture: texture.into(),
                    blend: Blend::Textured,
                    x: x + dx,
                    y: y + dy,
                    w: *w,
                    h: *h,
                    uv: [*u as f32, *v as f32],
                    src: [*w, *h],
                    tex: [256, 256],
                    color: 0xffff_ffff,
                });
            }
        };
        const DOUBLE: &str = "gui/container/generic_54";
        match self.kind {
            Type::Furnace => t(
                "gui/container/furnace",
                &[[0, 0, 0, 0, 4, 64], [4, 0, 84, 0, 92, 4], [0, 64, 0, 162, 92, 4], [92, 4, 172, 102, 4, 64], [4, 4, 52, 13, 88, 60]],
            ),
            Type::BrewingStand => t(
                "gui/container/brewing_stand",
                &[[0, 0, 0, 0, 4, 68], [4, 0, 63, 0, 113, 4], [0, 68, 0, 162, 113, 4], [113, 4, 172, 98, 4, 68], [4, 4, 13, 13, 109, 64]],
            ),
            Type::Crafter | Type::Dispenser => t(
                "gui/container/dispenser",
                &[[0, 0, 0, 0, 7, 61], [7, 0, 115, 0, 61, 7], [0, 61, 0, 159, 61, 7], [61, 7, 169, 105, 7, 61], [7, 7, 61, 16, 54, 54]],
            ),
            Type::Hopper => t(
                "gui/container/hopper",
                &[[0, 0, 0, 0, 7, 25], [7, 0, 79, 0, 97, 7], [0, 25, 0, 126, 97, 7], [97, 7, 169, 108, 7, 25], [7, 7, 43, 19, 90, 18]],
            ),
            Type::Fixed27 => t(
                "gui/container/shulker_box",
                &[[0, 0, 0, 0, 7, 61], [7, 0, 7, 0, 169, 7], [0, 61, 0, 159, 169, 7], [169, 7, 169, 105, 7, 61], [7, 7, 7, 17, 162, 54]],
            ),
            Type::Fixed54 => t(DOUBLE, &[[0, 0, 0, 0, 7, 115], [7, 0, 7, 0, 169, 7], [0, 115, 0, 215, 169, 7], [169, 7, 169, 107, 7, 115], [7, 7, 7, 17, 162, 108]]),
            _ => {
                let rows = (p.total + p.per_row - 1) / p.per_row;
                let (bw, bh) = (p.total.min(p.per_row) * 18 + 7, rows * 18 + 7);
                t(DOUBLE, &[[0, 0, 0, 0, 7, bh], [7, 0, 176 - bw, 0, bw, 7], [0, bh, 0, 215, bw, 7], [bw, 7, 169, 222 - bh, 7, bh]]);
                for row in 0..rows {
                    let len = (p.total - row * p.per_row).clamp(1, p.per_row);
                    t(DOUBLE, &[[7, row * 18 + 7, 7, 17, len * 18, 18]]);
                    if rows > 1 && len < p.per_row {
                        let (left, rest) = (len * 18 + 7, (p.per_row - len) * 18);
                        t(DOUBLE, &[[left, row * 18 + 7, 7, 3, rest, 9], [left, row * 18 + 16, 7, 3, rest, 9]]);
                    }
                }
            }
        }
    }

    /// `renderInventoryStacks`.
    fn stacks(&self, out: &mut dyn DrawContext, x: i32, y: i32, per_row: i32) {
        let places: &[[i32; 2]] = match self.kind {
            Type::Furnace => &[[8, 8], [8, 44], [68, 26]],
            Type::BrewingStand => &[[47, 42], [70, 49], [93, 42], [70, 8], [8, 8]],
            _ => &[],
        };
        for (i, s) in self.slots.iter().enumerate() {
            let at = if places.is_empty() {
                let i = i as i32;
                [i % per_row * 18, i / per_row * 18]
            } else if let Some(p) = places.get(i) {
                *p
            } else {
                break;
            };
            let (px, py) = (x + at[0], y + at[1]);
            if self.disabled.contains(&(i as i32)) {
                let sprite = "container/crafter/disabled_slot".into();
                let _ = out.gui_paint(&[GuiDraw::AtlasSprite { sprite, x: px - 1, y: py - 1, w: 18, h: 18, color: 0xffff_ffff }]);
            } else if let Some(s) = s {
                item(out, s, px, py);
            }
        }
    }
}

/// `renderItem` and `renderItemDecorations`.
pub fn item(out: &mut dyn DrawContext, s: &ItemStack, x: i32, y: i32) {
    out.gui_draw_item_with(s, [x as f32, y as f32], None);
}

/// How many slots the block's container has, and how it is shown. 0 slots: its data decides.
fn container(s: St) -> Option<(usize, Type)> {
    Some(match s.id() {
        "furnace" | "blast_furnace" | "smoker" => (3, Type::Furnace),
        "brewing_stand" => (5, Type::BrewingStand),
        "crafter" => (9, Type::Crafter),
        "dispenser" | "dropper" => (9, Type::Dispenser),
        "hopper" => (5, Type::Hopper),
        "barrel" => (27, Type::Fixed27),
        "chiseled_bookshelf" => (6, Type::Bookshelf),
        "decorated_pot" | "jukebox" => (1, Type::SingleItem),
        "lectern" => (0, Type::SingleItem),
        "campfire" | "soul_campfire" => (0, Type::Generic),
        id if id.ends_with("shulker_box") || id.ends_with("chest") && id != "ender_chest" => (27, Type::Fixed27),
        id if id.ends_with("_shelf") => (3, Type::WallShelf),
        _ => return None,
    })
}
pub fn has_container(s: St) -> bool {
    container(s).is_some()
}

fn stack(host: &dyn ClientHost, c: &Compound) -> Option<ItemStack> {
    ItemStack::from_nbt(host, &c.to_game())
}
/// The items of one block's data.
fn read(host: &dyn ClientHost, data: &Compound, size: usize) -> Vec<Option<ItemStack>> {
    for key in ["item", "Item", "Book", "RecordItem"] {
        if let Some(c) = data.get(key).and_then(Tag::as_compound) {
            return vec![stack(host, c)];
        }
    }
    let items = data.list("Items");
    let mut out = vec![None; size.max(if size == 0 { items.len() } else { 0 })];
    for c in items.iter().filter_map(Tag::as_compound) {
        let i = c.int_or("Slot", 0) as u8 as usize;
        if i < out.len() {
            out[i] = stack(host, c);
        }
    }
    out
}
/// What is in a container's data, in as many slots as asked for.
pub fn items(host: &dyn ClientHost, data: &Compound, size: usize) -> Vec<Option<ItemStack>> {
    read(host, data, size)
}
/// How many slots a container has.
pub fn size(s: St) -> usize {
    container(s).map_or(0, |c| c.0)
}
/// A block entity's own data in the client's world, without asking a server.
pub fn client_tile(host: &dyn ClientHost, p: P) -> Option<Compound> {
    let level = host.client_level()?;
    host.block_entity(level, p).and_then(|e| e.data(host)).map(|c| Compound::from_game(&c))
}
/// The other half of a double chest, and whether this one is the right half.
pub fn other_half(s: St, p: P) -> Option<(P, bool)> {
    let kind = s.get("type").filter(|t| *t != "single" && s.id().ends_with("chest"))?;
    let f = Dir::parse(s.get("facing")?)?;
    let side = if kind == "left" { f.clockwise() } else { f.clockwise().opposite() };
    Some((crate::pos::step(p, side, 1), kind == "right"))
}

/// `getTargetInventory` over any world.
fn target(host: &dyn ClientHost, p: P, state: &dyn Fn(P) -> St, tile: &dyn Fn(P) -> Option<Compound>) -> Option<Inv> {
    let s = state(p);
    let (size, mut kind) = container(s)?;
    let data = tile(p).unwrap_or_default();
    let mut slots = read(host, &data, size);
    if size == 0 && slots.is_empty() {
        return None;
    }
    if let Some((q, right)) = other_half(s, p) {
        let t = state(q);
        if t.same_block(s) && t.get("type") != Some("single") && t.get("facing") == s.get("facing") {
            let mut more = read(host, &tile(q).unwrap_or_default(), size);
            if !right {
                std::mem::swap(&mut slots, &mut more);
            }
            slots.append(&mut more);
            kind = Type::Fixed54;
        }
    }
    let disabled = match data.get("disabled_slots") {
        Some(Tag::IntArray(l)) if kind == Type::Crafter => l.clone(),
        _ => vec![],
    };
    Some(Inv { kind, slots, disabled })
}

pub fn schematic(host: &dyn ClientHost, a: &App, p: P) -> Option<Inv> {
    let w = &a.manager.world;
    target(host, p, &|p| w.get(p), &|p| w.tile(p).cloned())
}

/// What the integrated server is asked for, and what it said.
struct Ask {
    want: Option<P>,
    got: Option<(P, Vec<(P, Compound)>)>,
}
static ASK: Mutex<Ask> = Mutex::new(Ask { want: None, got: None });

/// The real world's container; empty until (or unless) the server tells what is in it.
pub fn client(host: &dyn ClientHost, level: LevelRef, p: P) -> Option<Inv> {
    let state = |p| crate::trace::client_state(host, level, p);
    container(state(p))?;
    let mut ask = ASK.lock().unwrap_or_else(|e| e.into_inner());
    ask.want = Some(p);
    if ask.got.as_ref().is_some_and(|g| g.0 != p) {
        ask.got = None;
    }
    let got = ask.got.as_ref().map(|g| g.1.clone()).unwrap_or_default();
    drop(ask);
    if !crate::tasks::integrated() {
        crate::tweaks::look_at_block(p);
    }
    let own = |p: P| host.block_entity(level, p).and_then(|e| e.data(host)).map(|c| Compound::from_game(&c));
    target(host, p, &state, &|p| {
        got.iter().find(|g| g.0 == p).map(|g| g.1.clone()).or_else(|| if crate::tasks::integrated() { own(p) } else { crate::servux::block_entity(p, || own(p)) })
    })
}
/// `EntityDataChestTracker.getEnderCache`: the own ender chest, as the integrated server has it.
static ENDER: Mutex<Vec<ItemStack>> = Mutex::new(Vec::new());
pub fn ender() -> Vec<ItemStack> {
    ENDER.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
/// The integrated server's side, every tick.
pub fn serve(n: &mut dyn Native, level: LevelRef) {
    if crate::options::generic::MATERIAL_LIST_COUNT_ENDER_CACHE.on() {
        *ENDER.lock().unwrap_or_else(|e| e.into_inner()) = n.ender_items();
    }
    let Some(p) = ASK.lock().unwrap_or_else(|e| e.into_inner()).want.take() else { return };
    let mut all = vec![p];
    all.extend(other_half(n.world_state(p), p).map(|h| h.0));
    let got = all.into_iter().filter_map(|p| Some((p, n.world_tile(level, p)?))).collect();
    ASK.lock().unwrap_or_else(|e| e.into_inner()).got = Some((p, got));
}
pub fn clear() {
    *ASK.lock().unwrap_or_else(|e| e.into_inner()) = Ask { want: None, got: None };
    ENDER.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
