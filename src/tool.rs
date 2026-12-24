//! `ToolMode` and `ToolModeData`.
use std::sync::Mutex;

use crate::st::St;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ToolMode {
    AreaSelection,
    #[default]
    SchematicPlacement,
    Fill,
    ReplaceBlock,
    PasteSchematic,
    GridPaste,
    Move,
    Delete,
    Rebuild,
}

#[derive(Default)]
struct Blocks {
    primary: [Option<St>; 9],
    secondary: [Option<St>; 9],
    delete_placement: bool,
}
static BLOCKS: Mutex<Blocks> = Mutex::new(Blocks { primary: [None; 9], secondary: [None; 9], delete_placement: false });

impl ToolMode {
    pub const ALL: [ToolMode; 9] = [
        Self::AreaSelection,
        Self::SchematicPlacement,
        Self::Fill,
        Self::ReplaceBlock,
        Self::PasteSchematic,
        Self::GridPaste,
        Self::Move,
        Self::Delete,
        Self::Rebuild,
    ];
    const NAMES: [&'static str; 9] = ["AREA_SELECTION", "SCHEMATIC_PLACEMENT", "FILL", "REPLACE_BLOCK", "PASTE_SCHEMATIC", "GRID_PASTE", "MOVE", "DELETE", "REBUILD"];

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::NAMES.iter().position(|n| *n == s).map(|i| Self::ALL[i])
    }
    pub fn display(self) -> String {
        tr!(&format!("litematica.tool_mode.name.{}", self.name().to_lowercase()))
    }
    pub fn creative_only(self) -> bool {
        !matches!(self, Self::AreaSelection | Self::SchematicPlacement | Self::Rebuild)
    }
    pub fn uses_schematic(self) -> bool {
        match self {
            Self::SchematicPlacement | Self::PasteSchematic | Self::GridPaste | Self::Rebuild => true,
            Self::Delete => delete_placement(),
            _ => false,
        }
    }
    pub fn uses_area(self) -> bool {
        !self.uses_schematic() || crate::app::PROJECT_OPEN.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn uses_primary(self) -> bool {
        matches!(self, Self::Fill | Self::ReplaceBlock | Self::Rebuild)
    }
    pub fn uses_secondary(self) -> bool {
        self == Self::ReplaceBlock
    }
    pub fn primary(self) -> Option<St> {
        BLOCKS.lock().unwrap().primary[self as usize]
    }
    pub fn secondary(self) -> Option<St> {
        BLOCKS.lock().unwrap().secondary[self as usize]
    }
    pub fn set_primary(self, s: Option<St>) {
        BLOCKS.lock().unwrap().primary[self as usize] = s;
    }
    pub fn set_secondary(self, s: Option<St>) {
        BLOCKS.lock().unwrap().secondary[self as usize] = s;
    }
    pub fn cycle(self, creative: bool, forward: bool) -> Self {
        let n = Self::ALL.len();
        let mut i = self as usize;
        for _ in 0..n {
            i = (i + if forward { 1 } else { n - 1 }) % n;
            if creative || !Self::ALL[i].creative_only() {
                break;
            }
        }
        Self::ALL[i]
    }
}

/// `ToolModeData.DELETE.getUsePlacement`.
pub fn delete_placement() -> bool {
    BLOCKS.lock().unwrap().delete_placement
}
pub fn set_delete_placement(on: bool) {
    BLOCKS.lock().unwrap().delete_placement = on;
}
