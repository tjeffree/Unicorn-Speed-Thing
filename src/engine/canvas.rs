//! What a frame is drawn onto: turns pictures, boxes and shapes into quads.

use super::art::Sprite;
use super::gfx::{Camera, DISC, FRAME, GOO, GRADED, IN_WORLD, Quad, RAINBOW, RING, SCREEN, SOLID, SPRITE, STROKE, Step, VIVID, WATER, WHITE};
use std::ops::Range;

/// Red, green, blue and opacity, as stored in pictures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colour(pub f32, pub f32, pub f32, pub f32);

impl Colour {
    pub const WHITE: Self = Self(1.0, 1.0, 1.0, 1.0);

    pub const fn hex(rgb: u32) -> Self {
        Self(((rgb >> 16) & 0xff) as f32 / 255.0, ((rgb >> 8) & 0xff) as f32 / 255.0, (rgb & 0xff) as f32 / 255.0, 1.0)
    }

    /// From "#RRGGBB".
    pub fn parse(s: &str) -> Option<Self> {
        u32::from_str_radix(s.strip_prefix('#')?, 16).ok().map(Self::hex)
    }

    /// The same colour, this much as solid.
    pub fn fade(self, by: f32) -> Self {
        Self(self.0, self.1, self.2, self.3 * by)
    }

    pub fn times(self, o: Self) -> Self {
        Self(self.0 * o.0, self.1 * o.1, self.2 * o.2, self.3 * o.3)
    }

    fn bytes(self, tint: [u8; 3]) -> [u8; 4] {
        let m = |c: f32, t: u8| (c.clamp(0.0, 1.0) * t as f32 + 0.5) as u8;
        [m(self.0, tint[0]), m(self.1, tint[1]), m(self.2, tint[2]), m(self.3, 255)]
    }
}

/// A rectangle: left, top, width, height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn centred(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self::new(x - w * 0.5, y - h * 0.5, w, h)
    }

    pub fn grow(&self, by: f32) -> Self {
        Self::new(self.x - by, self.y - by, self.w + 2.0 * by, self.h + 2.0 * by)
    }

    /// The same place, for a picture that should face left if asked: it is drawn from right to left.
    pub fn facing(self, left: bool) -> Self {
        if left { Self::new(self.x + self.w, self.y, -self.w, self.h) } else { self }
    }

    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn middle(&self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
}

/// The parts water is drawn in: what is behind whoever is in it, what is in front of them along with the bed, and only the bed.
/// Then a wave as high as a house, what blows ahead of it, and what blows over its back. For those the colour is as solid as
/// the wave has curled over, and as it is near.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Body {
    Back,
    Front,
    Sand,
    Tide,
    Mist,
    Lee,
}

/// The row of art pixels that the surface of water is in when it is calm, counting from the mark over it.
pub const WATER_LEVEL: i32 = 64;

#[derive(Default)]
pub struct Canvas {
    pub quads: Vec<Quad>,
    pub steps: Vec<Step>,
    cut: u32,
    place: u32,
}

impl Canvas {
    pub fn clear(&mut self) {
        self.quads.clear();
        self.steps.clear();
        (self.cut, self.place) = (0, 0);
    }

    /// Whether what follows is placed in the world or on the screen.
    pub fn in_world(&mut self, yes: bool) {
        self.place = if yes { IN_WORLD } else { 0 };
    }

    /// Whether what follows on the screen belongs to the world, and turns brown in a photograph.
    pub fn graded(&mut self, yes: bool) {
        self.place = self.place & !GRADED | if yes { GRADED } else { 0 };
    }

    /// Whether what follows keeps its colours even in a photograph.
    pub fn vivid(&mut self, yes: bool) {
        self.place = self.place & !VIVID | if yes { VIVID } else { 0 };
    }

    /// Draws a stretch of the scenery uploaded beforehand.
    pub fn fixed(&mut self, range: Range<u32>) {
        self.finish();
        self.steps.push(Step::Fixed(range));
    }

    /// Keeps what follows inside a part of the screen, or lets it go anywhere again.
    pub fn within(&mut self, part: Option<Area>) {
        self.finish();
        self.steps.push(Step::Within(part));
    }

    /// Shows another canvas, with a world on it, through a window in this one. `fixed` is the scenery it draws
    /// stretches of, and `camera` what the window looks at.
    pub fn window(&mut self, world: &Canvas, fixed: &[Quad], camera: Camera, to: Area) {
        self.within(Some(to));
        // The sky and all else that belongs to the screen fills the window, and its foot is at the window's foot.
        let fit = (to.w / SCREEN.0).max(to.h / SCREEN.1);
        let sky = (to.x + (to.w - SCREEN.0 * fit) * 0.5, to.y + to.h - SCREEN.1 * fit);
        for step in &world.steps {
            let quads = match step {
                Step::Fresh(r) => &world.quads[r.start as usize..r.end as usize],
                Step::Fixed(r) => &fixed[r.start as usize..r.end as usize],
                Step::Within(_) => continue,
            };
            for q in quads {
                let (scale, at) = if q.kind & IN_WORLD != 0 {
                    (camera.zoom, (to.x - camera.x * camera.zoom, to.y - camera.y * camera.zoom))
                } else {
                    (fit, sky)
                };
                let mut q = *q;
                q.centre = [q.centre[0] * scale + at.0, q.centre[1] * scale + at.1];
                let reach = [q.right[0].abs() + q.down[0].abs(), q.right[1].abs() + q.down[1].abs()].map(|v| v * scale);
                let (x, y) = to.middle();
                if (q.centre[0] - x).abs() > to.w * 0.5 + reach[0] || (q.centre[1] - y).abs() > to.h * 0.5 + reach[1] {
                    continue;
                }
                q.right = q.right.map(|v| v * scale);
                q.down = q.down.map(|v| v * scale);
                if q.kind & 0xff == FRAME {
                    // These say how big they are in so many words.
                    q.uv = q.uv.map(|v| (v as f32 * scale).round() as u16);
                }
                q.kind &= !(IN_WORLD | GRADED | VIVID);
                self.quads.push(q);
            }
        }
        self.within(None);
    }

    pub fn finish(&mut self) {
        let n = self.quads.len() as u32;
        if n > self.cut {
            self.steps.push(Step::Fresh(self.cut..n));
            self.cut = n;
        }
    }

    fn push(&mut self, a: Area, uv: [u16; 4], colour: [u8; 4], kind: u32) {
        let (x, y) = a.middle();
        self.quads.push(Quad {
            centre: [x, y],
            right: [a.w * 0.5, 0.0],
            down: [0.0, a.h * 0.5],
            uv,
            colour,
            kind: kind | self.place,
        });
    }

    pub fn fill(&mut self, a: Area, c: Colour) {
        self.push(a, [0; 4], c.bytes([255; 3]), SOLID);
    }

    /// A picture stretched to fit.
    pub fn sprite(&mut self, s: &Sprite, a: Area, c: Colour) {
        self.push(a, s.uv, c.bytes(s.tint), s.kind);
    }

    /// A picture's shape in one colour.
    pub fn shape(&mut self, s: &Sprite, a: Area, c: Colour) {
        self.push(a, s.uv, c.bytes([255; 3]), s.kind - SPRITE + WHITE);
    }

    /// A picture with its middle at a point and its top pointing along `up`.
    pub fn turned(&mut self, s: &Sprite, x: f32, y: f32, scale: f32, up: (f32, f32), c: Colour) {
        let (w, h) = (s.w() * scale * 0.5, s.h() * scale * 0.5);
        self.quads.push(Quad {
            centre: [x, y],
            right: [-up.1 * w, up.0 * w],
            down: [-up.0 * h, -up.1 * h],
            uv: s.uv,
            colour: c.bytes(s.tint),
            kind: s.kind | self.place,
        });
    }

    pub fn disc(&mut self, x: f32, y: f32, r: f32, c: Colour) {
        self.push(Area::centred(x, y, r * 2.0, r * 2.0), [0; 4], c.bytes([255; 3]), DISC);
    }

    pub fn oval(&mut self, x: f32, y: f32, rx: f32, ry: f32, c: Colour) {
        self.push(Area::centred(x, y, rx * 2.0, ry * 2.0), [0; 4], c.bytes([255; 3]), DISC);
    }

    /// A ring that runs down: `left` goes from 1 to 0.
    pub fn ring(&mut self, a: Area, left: f32, c: Colour) {
        let left = (left.clamp(0.0, 1.0) * 65535.0) as u16;
        self.push(a, [left, 0, 0, 0], c.bytes([255; 3]), RING);
    }

    /// A rounded outline.
    pub fn outline(&mut self, a: Area, radius: f32, thick: f32, c: Colour) {
        let uv = [a.w * 0.5, a.h * 0.5, radius, thick].map(|v| v.round() as u16);
        self.push(a, uv, c.bytes([255; 3]), FRAME);
    }

    fn line(&mut self, from: (f32, f32), to: (f32, f32), thick: f32, c: Colour, kind: u32) {
        let (dx, dy) = ((to.0 - from.0) * 0.5, (to.1 - from.1) * 0.5);
        let half = dx.hypot(dy).max(1e-3);
        // A little longer than asked, so that turns in a line of strokes have no gaps.
        let longer = 1.0 + thick * 0.25 / half;
        self.quads.push(Quad {
            centre: [from.0 + dx, from.1 + dy],
            right: [dx * longer, dy * longer],
            down: [-dy / half * thick * 0.5, dx / half * thick * 0.5],
            uv: [0; 4],
            colour: c.bytes([255; 3]),
            kind: kind | self.place,
        });
    }

    pub fn stroke(&mut self, from: (f32, f32), to: (f32, f32), thick: f32, c: Colour) {
        self.line(from, to, thick, c, STROKE);
    }

    /// A stroke striped like a rainbow, red on the left of the way it goes.
    pub fn rainbow(&mut self, from: (f32, f32), to: (f32, f32), thick: f32, fade: f32) {
        self.line(from, to, thick, Colour::WHITE.fade(fade), RAINBOW);
    }

    /// Some columns of water that are equally high, or another of its parts. `art` is where its corners are in art pixels: how far
    /// along the lake, how far down from a mark that is [`WATER_LEVEL`] over the surface, and the same for the far corner, which is at the bed.
    /// What moves in the water goes by `time`, in seconds, and comes round again every 4096 sixtieths.
    pub fn water(&mut self, a: Area, art: [u16; 4], c: Colour, body: Body, time: f32) {
        let clock = (time * 60.0) as u32;
        self.push(a, art, c.bytes([255; 3]), WATER | (body as u32) << 8 | (clock & 0xfff) << 20);
    }

    /// Part of a toxic pool. `art` is where its corners are in art pixels of the world. It either has its surface at the top or goes
    /// on up under something. What moves in it goes by `time`, as in water.
    pub fn goo(&mut self, a: Area, art: [u16; 4], open: bool, time: f32) {
        let clock = (time * 60.0) as u32;
        self.push(a, art, [255; 4], GOO | (open as u32) << 8 | (clock & 0xfff) << 20);
    }

    /// A frame whose corners keep their size while its middle stretches.
    pub fn panel(&mut self, s: &Sprite, a: Area, margin: f32, c: Colour) {
        let m = margin as u16;
        let (w, h) = (s.w() as u16, s.h() as u16);
        let xs = [(0, m, a.x, margin), (m, w - 2 * m, a.x + margin, a.w - 2.0 * margin), (w - m, m, a.x + a.w - margin, margin)];
        let ys = [(0, m, a.y, margin), (m, h - 2 * m, a.y + margin, a.h - 2.0 * margin), (h - m, m, a.y + a.h - margin, margin)];
        for (sy, sh, y, dh) in ys {
            for (sx, sw, x, dw) in xs {
                self.sprite(&s.part(sx, sy, sw, sh), Area::new(x, y, dw, dh), c);
            }
        }
    }

    pub fn glyph(&mut self, a: Area, uv: [u16; 4], c: Colour) {
        self.push(a, uv, c.bytes([255; 3]), super::gfx::GLYPH);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_shows_a_world_at_its_own_size_and_nothing_outside_it() {
        let block = |x: f32| {
            let mut c = Canvas::default();
            c.in_world(true);
            c.fill(Area::new(x, 100.0, 20.0, 20.0), Colour::WHITE);
            c.quads
        };
        let mut world = Canvas::default();
        world.fill(Area::new(0.0, 0.0, SCREEN.0, SCREEN.1), Colour::WHITE);
        // One of these is in sight and the other is not.
        let fixed = [block(100.0), block(900.0)].concat();
        world.fixed(0..2);
        world.finish();
        let mut page = Canvas::default();
        let to = Area::new(500.0, 200.0, 270.0, 270.0);
        page.window(&world, &fixed, Camera { x: 50.0, y: 50.0, zoom: 0.5, sepia: 0.0 }, to);
        assert_eq!(page.quads.len(), 2);
        let (sky, tile) = (&page.quads[0], &page.quads[1]);
        assert_eq!((sky.centre, sky.right[0], sky.down[1]), ([635.0, 335.0], 240.0, 135.0), "the sky fills it from top to bottom");
        assert_eq!((tile.centre, tile.right[0]), ([530.0, 230.0], 5.0));
        assert!(page.quads.iter().all(|q| q.kind & (IN_WORLD | GRADED | VIVID) == 0), "it does not move with the page's own camera");
        assert!(matches!(page.steps[..], [Step::Within(Some(a)), Step::Fresh(_), Step::Within(None)] if a == to));
    }
}
