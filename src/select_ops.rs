//! The parts of `SelectionManager`, `SchematicPlacementManager` and `PositionUtils` that need the
//! player's look or the world.
use crate::compat::HostExt;
use mod_api::ClientHost;

use crate::app::App;
use crate::cfg::Get;
use crate::msg::{self, Kind};
use crate::options::{generic as g, hotkeys as hk};
use crate::pos::{self, Axis, Bb, Corner, P};
use crate::trace::{self, Target, View};

pub const MAX_DISTANCE: f64 = 200.0;

/// `BlockPos.containing(mc.player.position())`.
pub fn player_pos(host: &dyn ClientHost) -> Option<P> {
    Some(host.local_player()?.entity().position(host)?.map(|c| c.floor() as i32))
}

/// The player's own place, not the block's.
pub fn player_exact(host: &dyn ClientHost) -> [f64; 3] {
    host.local_player().and_then(|p| p.entity().position(host)).map_or([0.0; 3], |p| p.map(f64::from))
}

impl App {
    /// `SelectionManager.changeSelection`.
    pub fn change_selection(&mut self, host: &dyn ClientHost, view: &View) -> bool {
        if self.selections.area().is_none() {
            return false;
        }
        let t = trace::wrapped(host, self, view, MAX_DISTANCE);
        self.select_target(&t)
    }
    fn select_target(&mut self, t: &Target) -> bool {
        let Some(area) = self.selections.area_mut() else { return false };
        match t {
            Target::SelectionCorner { name, .. } | Target::SelectionBody { name, .. } => {
                let corner = if let Target::SelectionCorner { corner, .. } = t { *corner } else { Corner::None };
                area.corner(Corner::None);
                area.select(Some(name));
                area.origin_selected = false;
                area.corner(corner);
                true
            }
            Target::SelectionOrigin => {
                area.corner(Corner::None);
                area.select(None);
                area.origin_selected = true;
                true
            }
            Target::Miss => {
                area.corner(Corner::None);
                area.select(None);
                area.origin_selected = false;
                true
            }
            _ => false,
        }
    }
    pub fn grab_element(&mut self, host: &dyn ClientHost, view: &View) -> bool {
        if self.selections.area().is_none_or(|a| a.boxes.is_empty()) {
            return false;
        }
        let t = trace::wrapped(host, self, view, MAX_DISTANCE);
        let (name, corner, at) = match &t {
            Target::SelectionCorner { name, corner, at } => (name.clone(), *corner, *at),
            Target::SelectionBody { name, at } => (name.clone(), Corner::None, *at),
            _ => return false,
        };
        self.select_target(&t);
        let Some(original) = self.selections.area().and_then(|a| a.boxes.get(&name)).cloned() else { return false };
        let distance = (0..3).map(|i| (at[i] - view.eye[i]).powi(2)).sum::<f64>().sqrt();
        self.selections.grabbed = Some(crate::select::Grabbed { box_name: name, corner, original, at, distance });
        msg::bar(tr!("litematica.message.grabbed_element_for_moving"));
        true
    }
    /// `GrabbedElement.moveElement`.
    pub fn move_grabbed(&mut self, view: &View) {
        let Some(gr) = &self.selections.grabbed else { return };
        let to = view.end(gr.distance);
        let change: P = std::array::from_fn(|i| (to[i] - gr.at[i]).floor() as i32);
        let (name, corner, original) = (gr.box_name.clone(), gr.corner, gr.original.clone());
        let Some(area) = self.selections.area_mut() else { return };
        for c in [Corner::One, Corner::Two] {
            if (corner == Corner::None || corner == c)
                && let Some(p) = original.get(c)
            {
                area.set_box_corner(&name, c, pos::add(p, change));
            }
        }
    }
    /// `SelectionManager.setPositionOfCurrentSelectionToRayTrace`.
    pub fn set_selection_to_look(&mut self, host: &dyn ClientHost, view: &View, corner: Corner, entire: bool) {
        let Some(area) = self.selections.area() else { return };
        let origin = area.origin_selected;
        if !(area.selected_box().is_some() && corner != Corner::None) && !origin {
            return;
        }
        let Some(p) = trace::targeted(host, view, MAX_DISTANCE, true) else { return };
        if origin {
            self.move_selection_origin(p, entire);
            return;
        }
        let Some(area) = self.selections.area_mut() else { return };
        area.set_corner_pos(corner, p);
        if g::CHANGE_SELECTED_CORNER.on() {
            area.corner(corner);
        }
        msg::chat(tr!("litematica.message.set_selection_box_point", corner as i32, pos::text(p)));
    }
    pub fn move_selection_origin(&mut self, to: P, entire: bool) {
        let Some(area) = self.selections.area_mut() else { return };
        if entire {
            area.move_entire(to, true);
        } else {
            let old = area.effective_origin();
            area.set_origin(Some(to));
            msg::gui_or_bar(Kind::Success, tr!("litematica.message.moved_area_origin", pos::text(old), pos::text(to)));
        }
    }
    /// `handleCuboidModeMouseClick`.
    pub fn cuboid_click(&mut self, host: &dyn ClientHost, view: &View, right: bool, entire: bool) {
        let Some(area) = self.selections.area() else { return };
        let origin = area.origin_selected;
        if !origin && area.selected_box().is_none() {
            return;
        }
        let Some(p) = trace::targeted(host, view, MAX_DISTANCE, true) else { return };
        if origin {
            return self.move_selection_origin(p, entire);
        }
        let Some(area) = self.selections.area_mut() else { return };
        let (a, b) = if right {
            (p, p)
        } else {
            let Some(b) = area.selected_box() else { return };
            let (p1, p2) = (b.pos1.unwrap_or(p), b.pos2.unwrap_or(p));
            (pos::min(pos::min(p1, p2), p), pos::max(pos::max(p1, p2), p))
        };
        area.set_corner_pos(Corner::One, a);
        area.set_corner_pos(Corner::Two, b);
    }
    /// `createNewSubRegion`.
    pub fn create_sub_region(&mut self, host: &dyn ClientHost, print: bool) -> bool {
        let (Some(p), Some(area)) = (player_pos(host), self.selections.area_mut()) else { return false };
        let name = area.name.clone();
        if area.create_box(p, &name).is_none() {
            return false;
        }
        if print {
            msg::gui_or_bar(Kind::Success, tr!("litematica.message.added_selection_box", pos::text(p)));
        }
        true
    }
    /// `createNewSubRegionIfDoesntExist`.
    pub fn create_sub_region_named(&mut self, host: &dyn ClientHost, name: &str) -> bool {
        let (Some(p), Some(area)) = (player_pos(host), self.selections.area_mut()) else { return false };
        if area.boxes.get(name).is_some() {
            msg::error(tr!("litematica.error.area_editor.create_sub_region.exists", name));
            return false;
        }
        if area.create_box(p, name).is_none() {
            return false;
        }
        msg::success(tr!("litematica.message.added_selection_box", pos::text(p)));
        true
    }
    /// `SchematicPlacementManager.changeSelection`.
    pub fn change_placement(&mut self, host: &dyn ClientHost, view: &View) -> bool {
        if self.manager.list.is_empty() {
            return false;
        }
        let t = trace::wrapped(host, self, view, MAX_DISTANCE);
        if let Some(p) = self.manager.selected.and_then(|id| self.manager.get_mut(id)) {
            p.selected_sub = None;
        }
        let (id, region) = match t {
            Target::PlacementRegion { id, region } => (id, Some(region)),
            Target::PlacementOrigin { id } => (id, None),
            Target::Miss => {
                self.manager.select(None);
                return true;
            }
            _ => return false,
        };
        self.manager.select(Some(id));
        if let Some(p) = self.manager.get_mut(id) {
            p.selected_sub = region.filter(|_| hk::SELECTION_GRAB_MODIFIER.held());
        }
        true
    }
    /// `SchematicPlacementManager.setPositionOfCurrentSelectionToRayTrace`.
    pub fn set_placement_to_look(&mut self, host: &dyn ClientHost, view: &View) {
        if self.manager.current().is_none() {
            return;
        }
        let trace::World::Block(h) = trace::world(host, view, false, MAX_DISTANCE) else { return };
        let sneaking = host.local_player().and_then(|p| p.entity().is_shift_key_down(host)).unwrap_or(false);
        self.manager.move_current_to(if sneaking { h.pos } else { pos::step(h.pos, h.side, 1) });
    }
    /// `PositionUtils.growOrShrinkCurrentSelection`.
    pub fn fit_selection(&mut self, host: &dyn ClientHost, grow: bool) {
        let level = host.client_level();
        let (Some(area), Some(level)) = (self.selections.area_mut(), level) else {
            return msg::error(tr!("litematica.message.error.no_area_selected"));
        };
        let Some(mut b) = area.selected_box().filter(|b| b.pos1.is_some() || b.pos2.is_some()).cloned() else {
            return msg::error(tr!("litematica.error.area_selection.grow.no_sub_region_selected"));
        };
        let empty = |a: P, b: P| Bb::of(a, b).iter().all(|p| trace::client_state(host, level, p).is_air());
        for _ in 0..256 {
            if grow {
                b = b.grown(1);
            }
            let (p1, p2) = (b.pos1.or(b.pos2).unwrap(), b.pos2.or(b.pos1).unwrap());
            let (mut lo, mut hi) = (pos::min(p1, p2), pos::max(p1, p2));
            let mut sides = 0;
            for axis in [Axis::X, Axis::Y, Axis::Z].map(Axis::i) {
                let mut far = hi;
                far[axis] = lo[axis];
                if empty(lo, far) {
                    lo[axis] += 1;
                    sides += 1;
                }
                let mut near = lo;
                near[axis] = hi[axis];
                if empty(near, hi) {
                    hi[axis] -= 1;
                    sides += 1;
                }
            }
            b.pos1 = Some(lo);
            b.pos2 = Some(hi);
            if (grow && sides >= 6) || (!grow && sides == 0) {
                break;
            }
        }
        let (a, c) = (b.pos1.unwrap(), b.pos2.unwrap());
        area.set_corner_pos(Corner::One, a);
        area.set_corner_pos(Corner::Two, c);
    }
}
