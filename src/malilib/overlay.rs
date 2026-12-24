//! The world overlay primitives of `RenderUtils` / `ShapeRenderUtils` (box sides, box outlines,
//! lines, text plates), over Horizon's world draw context. Colours are ARGB, positions world blocks.
use mod_api::{WorldDepth, WorldDrawContext, WorldLine, WorldQuad, WorldText};

#[derive(Default)]
pub struct Overlay {
    pub quads: Vec<WorldQuad>,
    pub lines: Vec<WorldLine>,
    pub texts: Vec<WorldText>,
    /// `renderThrough`: draw over the world instead of depth testing.
    pub through_walls: bool,
}

impl Overlay {
    fn depth(&self) -> WorldDepth {
        if self.through_walls { WorldDepth::ThroughWalls } else { WorldDepth::Tested }
    }

    pub fn clear(&mut self) {
        self.quads.clear();
        self.lines.clear();
        self.texts.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.quads.is_empty() && self.lines.is_empty() && self.texts.is_empty()
    }

    pub fn line(&mut self, from: [f64; 3], to: [f64; 3], color: u32, width: f32) {
        let depth = self.depth();
        self.lines.push(WorldLine::new(from, to, color, width, depth));
    }

    /// A quad, corners in order around it.
    pub fn quad(&mut self, corners: [[f64; 3]; 4], color: u32) {
        let depth = self.depth();
        self.quads.push(WorldQuad::new(corners, color, depth));
    }

    /// `drawBoxAllSidesBatchedQuads`.
    pub fn box_sides(&mut self, a: [f64; 3], b: [f64; 3], color: u32) {
        let [x0, y0, z0] = a;
        let [x1, y1, z1] = b;
        for face in [
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
            [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]],
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
            [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
        ] {
            self.quad(face, color);
        }
    }

    /// `drawBoxAllEdgesBatchedLines`.
    pub fn box_edges(&mut self, a: [f64; 3], b: [f64; 3], color: u32, width: f32) {
        let p = |i: usize| [[a[0], b[0]][i & 1], [a[1], b[1]][i >> 1 & 1], [a[2], b[2]][i >> 2 & 1]];
        for i in 0..8 {
            for bit in [1, 2, 4] {
                if i & bit == 0 {
                    self.line(p(i), p(i | bit), color, width);
                }
            }
        }
    }

    /// `drawTextPlate`: a line of text facing the camera on a dark plate.
    pub fn text_plate(&mut self, at: [f64; 3], text: String, color: u32, scale: f32) {
        let depth = self.depth();
        let mut t = WorldText::new(at, text, color, depth);
        t.scale = scale;
        t.background = true;
        self.texts.push(t);
    }

    /// Submits everything, in batches so one over the view's capacity drops only the rest.
    pub fn draw(&self, out: &mut dyn WorldDrawContext) {
        for chunk in self.quads.chunks(512) {
            if out.quads(chunk).is_err() {
                break;
            }
        }
        for chunk in self.lines.chunks(512) {
            if out.lines(chunk).is_err() {
                break;
            }
        }
        for text in &self.texts {
            if out.text(text).is_err() {
                break;
            }
        }
    }
}
