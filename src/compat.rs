//! What later Horizon builds give a mod directly and the build of 22 November 2026 does not. Read through
//! what that build has, or from the game itself, which `mixin/native.rs` hands over as an [`Engine`].
use std::sync::{Mutex, OnceLock};

use mod_api::text::TextContent;
use mod_api::{BlockState, ClientHost, Compound, ItemStack, LevelRef, MenuRef, StructureMirror, StructureRotation, Tag, Text};

/// The collision boxes of a state, as far as they can be known from the state alone.
pub enum StateCollision {
    Fixed(Vec<[f64; 6]>),
    /// Without an entity's or a placement's context.
    Contextual(Vec<[f64; 6]>),
    /// They depend on the place.
    Positional,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DataKind {
    BlockState,
    BlockEntity,
    Entity,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CursorShape {
    PointingHand,
    Ibeam,
    NotAllowed,
    ResizeEw,
}

/// The game's tables, whole for as long as the game runs.
pub trait Engine: Send + Sync {
    fn is_air(&self, s: BlockState) -> bool;
    fn is_redstone_conductor(&self, s: BlockState) -> bool;
    fn lets_sky_through(&self, s: BlockState) -> bool;
    fn collision(&self, s: BlockState) -> StateCollision;
    fn rotated(&self, s: BlockState, r: StructureRotation) -> Option<BlockState>;
    fn mirrored(&self, s: BlockState, m: StructureMirror) -> Option<BlockState>;
    fn fix_state(&self, version: i32, nbt: Compound) -> Option<Compound>;
    fn fix_block_entity(&self, version: i32, nbt: Compound) -> Option<Compound>;
    fn fix_entity(&self, version: i32, nbt: Compound) -> Option<Compound>;
    /// Width and height.
    fn entity_size(&self, id: &str) -> Option<[f32; 2]>;
    /// A saved text component as JSON.
    fn text_json(&self, tag: &Tag) -> String;
    fn cursor(&self, shape: CursorShape);
}
static ENGINE: OnceLock<Box<dyn Engine>> = OnceLock::new();
pub fn set_engine(e: impl FnOnce() -> Box<dyn Engine>) {
    ENGINE.get_or_init(e);
}
pub fn engine() -> Option<&'static dyn Engine> {
    ENGINE.get().map(|e| &**e)
}

/// The player's 36 slots as of this tick.
static INVENTORY: Mutex<Vec<Option<ItemStack>>> = Mutex::new(Vec::new());
pub fn set_inventory(slots: Vec<Option<ItemStack>>) {
    *INVENTORY.lock().unwrap_or_else(|e| e.into_inner()) = slots;
}
pub fn inventory() -> Vec<Option<ItemStack>> {
    INVENTORY.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The lines for the place over the hotbar.
static BAR: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub fn show_action_bar(line: String) {
    BAR.lock().unwrap_or_else(|e| e.into_inner()).push(line);
}
pub fn take_action_bar() -> Vec<String> {
    std::mem::take(&mut *BAR.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The mods in this game, told once when they are loaded.
static MODS: OnceLock<Vec<String>> = OnceLock::new();
pub fn set_mods<'a>(ids: impl Iterator<Item = &'a str>) {
    let _ = MODS.set(ids.map(str::to_string).collect());
}
pub fn has_mod(id: &str) -> bool {
    MODS.get().is_some_and(|m| m.iter().any(|x| x == id))
}

pub trait HostExt {
    fn client_level(&self) -> Option<LevelRef>;
    /// A screen is open.
    fn in_screen(&self) -> bool;
    /// The menu of the open screen.
    fn screen_menu(&self) -> Option<MenuRef>;
    fn local_selected_slot(&self) -> Option<u8>;
    fn local_held_stack(&self, hand: mod_api::Hand) -> Option<ItemStack>;
    fn data_fix(&self, kind: DataKind, nbt: Compound, from: i32) -> Option<Compound>;
    fn text_from_nbt(&self, tag: &Tag) -> Option<Text>;
}
impl HostExt for dyn ClientHost + '_ {
    fn client_level(&self) -> Option<LevelRef> {
        self.local_player()?.level(self)
    }
    fn in_screen(&self) -> bool {
        self.observed_screen_id().is_some()
    }
    fn screen_menu(&self) -> Option<MenuRef> {
        self.observed_screen_id()?;
        self.local_player()?.container_menu(self)
    }
    fn local_selected_slot(&self) -> Option<u8> {
        self.local_player()?.selected_slot(self).map(|s| s as u8)
    }
    fn local_held_stack(&self, hand: mod_api::Hand) -> Option<ItemStack> {
        self.living(self.local_player()?.entity())?.hand_item(self, hand).filter(|s| s.count() > 0)
    }
    fn data_fix(&self, kind: DataKind, nbt: Compound, from: i32) -> Option<Compound> {
        let e = engine()?;
        match kind {
            DataKind::BlockState => e.fix_state(from, nbt),
            DataKind::BlockEntity => e.fix_block_entity(from, nbt),
            DataKind::Entity => e.fix_entity(from, nbt),
        }
    }
    fn text_from_nbt(&self, tag: &Tag) -> Option<Text> {
        self.text_from_json(&engine()?.text_json(tag)).ok()?
    }
}

pub trait StackExt {
    /// The stacks inside, one level down: a container's, then a bundle's.
    fn contained_stacks(&self, host: &dyn ClientHost) -> Vec<ItemStack>;
}
impl StackExt for ItemStack {
    fn contained_stacks(&self, host: &dyn ClientHost) -> Vec<ItemStack> {
        let mut out = vec![];
        if let Some(Tag::List(all)) = self.components().and_then(|c| c.as_nbt().get(&"minecraft:container".into())) {
            for e in all.iter().take(256) {
                if let Tag::Compound(e) = e
                    && let Some(Tag::Compound(i)) = e.get(&"item".into())
                {
                    out.extend(ItemStack::from_nbt(host, i));
                }
            }
        }
        if let Some(Tag::List(all)) = self.components().and_then(|c| c.as_nbt().get(&"minecraft:bundle_contents".into())) {
            for e in all.iter().take(256) {
                if let Tag::Compound(i) = e {
                    out.extend(ItemStack::from_nbt(host, i));
                }
            }
        }
        out
    }
}

pub trait TextExt {
    /// The characters alone; a translation gives its fallback with the arguments in it, or its key.
    fn plain(&self) -> String;
}
impl TextExt for Text {
    fn plain(&self) -> String {
        fn write(t: &Text, out: &mut String, depth: usize) {
            if depth > 512 {
                return;
            }
            match &t.content {
                TextContent::Literal(s) | TextContent::Keybind(s) => out.push_str(s),
                TextContent::Translatable { key, fallback, arguments } => match fallback {
                    None => out.push_str(key),
                    Some(f) => {
                        let mut args = arguments.iter();
                        let mut rest = f.as_str();
                        while let Some(i) = rest.find("%s") {
                            out.push_str(&rest[..i]);
                            if let Some(a) = args.next() {
                                write(a, out, depth + 1);
                            }
                            rest = &rest[i + 2..];
                        }
                        out.push_str(rest);
                    }
                },
                TextContent::Selector { pattern, .. } => out.push_str(pattern),
                _ => {}
            }
            for c in &t.children {
                write(c, out, depth + 1);
            }
        }
        let mut out = String::new();
        write(self, &mut out, 0);
        out
    }
}
