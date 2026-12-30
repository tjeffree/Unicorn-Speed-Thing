//! Text: letters are drawn once at the exact size they appear on screen and kept in a sheet.

use super::assets;
use super::canvas::{Area, Canvas, Colour};
use ab_glyph::{Font as _, FontVec, PxScale};
use std::collections::HashMap;

/// The letter sheet is this many pixels square. It must hold every letter of a frame, and at 4K a time that swells
/// needs new ones for each.
pub const GLYPHS: u32 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    /// Kenney Future: titles, buttons and numbers.
    Title,
    /// The system's reading font.
    Body,
    /// The same, bolder.
    Strong,
}

#[derive(Debug, Clone, Copy)]
pub struct Style {
    pub face: Face,
    pub size: f32,
    pub colour: Colour,
    /// Thickness in virtual pixels.
    pub outline: f32,
    /// Give every digit the same width, so a running clock keeps still.
    pub even: bool,
}

/// The dark edge around text that sits on scenery.
const EDGE: Colour = Colour(0.05, 0.06, 0.1, 0.9);

impl Style {
    pub const fn new(size: f32, colour: Colour) -> Self {
        Self { face: Face::Title, size, colour, outline: 0.0, even: false }
    }

    pub const fn face(self, face: Face) -> Self {
        Self { face, ..self }
    }

    pub const fn outlined(self, outline: f32) -> Self {
        Self { outline, ..self }
    }

    /// For times and other numbers that change while being looked at.
    pub const fn even(self) -> Self {
        Self { even: true, ..self }
    }

    pub fn fade(self, by: f32) -> Self {
        Self { colour: self.colour.fade(by), ..self }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Centre,
    Right,
}

#[derive(Clone, Copy)]
struct Glyph {
    uv: [u16; 4],
    /// From the pen to the picture's corner, in screen pixels.
    offset: (f32, f32),
}

type Key = (Face, u32, u32, char);

/// A letter drawn since the last frame: where it goes in the sheet (x, y, width, height), and its
/// pixels.
pub type Patch = ((u32, u32, u32, u32), Vec<u8>);

pub struct Type {
    fonts: [FontVec; 3],
    /// The digit that takes most room in each.
    widest: [char; 3],
    glyphs: HashMap<Key, Option<Glyph>>,
    new: Vec<Patch>,
    pen: (u32, u32),
    row: u32,
    scale: f32,
}

fn system_font(names: &[&str]) -> Option<FontVec> {
    let folder = std::env::var_os("WINDIR").map(|w| std::path::Path::new(&w).join("Fonts"))?;
    names.iter().find_map(|n| FontVec::try_from_vec(std::fs::read(folder.join(n)).ok()?).ok())
}

impl Default for Type {
    fn default() -> Self {
        let ours = |name: &str| {
            let bytes = assets::get(name).expect("the fonts are built in").into_owned();
            FontVec::try_from_vec(bytes).expect("the built-in fonts are valid")
        };
        let spare = || ours("fonts/Rajdhani-SemiBold.ttf");
        let mut t = Self {
            widest: ['0'; 3],
            fonts: [
                ours("fonts/Kenney_Future.ttf"),
                system_font(&["segoeui.ttf"]).unwrap_or_else(spare),
                system_font(&["seguisb.ttf", "segoeuib.ttf"]).unwrap_or_else(spare),
            ],
            glyphs: HashMap::new(),
            new: Vec::new(),
            pen: (0, 0),
            row: 0,
            scale: 1.0,
        };
        t.widest = [Face::Title, Face::Body, Face::Strong].map(|face| {
            let advance = |c: &char| t.space(Style::new(1.0, Colour::WHITE).face(face), *c).0;
            ('0'..='9').max_by(|a, b| advance(a).total_cmp(&advance(b))).unwrap_or('0')
        });
        t
    }
}

impl Type {
    /// Screen pixels per virtual pixel. Letters are redrawn when it changes.
    pub fn set_scale(&mut self, scale: f32) {
        if scale != self.scale && scale > 0.0 {
            self.scale = scale;
            self.forget();
        }
    }

    fn forget(&mut self) {
        self.glyphs.clear();
        self.new.clear();
        (self.pen, self.row) = ((0, 0), 0);
    }

    pub fn take_new(&mut self) -> Vec<Patch> {
        std::mem::take(&mut self.new)
    }

    /// The font that has this letter, trying the reading font for any the title font lacks.
    fn font(&self, face: Face, c: char) -> &FontVec {
        let f = &self.fonts[face as usize];
        if face == Face::Title && f.glyph_id(c).0 == 0 { &self.fonts[Face::Strong as usize] } else { f }
    }

    /// Size in virtual pixels to the font's own units.
    fn unit(font: &FontVec, size: f32) -> f32 {
        size / font.units_per_em().unwrap_or(1000.0)
    }

    /// How far a letter moves the pen, and how far into that space it is drawn.
    fn space(&self, style: Style, c: char) -> (f32, f32) {
        let advance = |c| {
            let f = self.font(style.face, c);
            f.h_advance_unscaled(f.glyph_id(c)) * Self::unit(f, style.size)
        };
        let own = advance(c);
        if !style.even || !c.is_ascii_digit() {
            return (own, 0.0);
        }
        let widest = advance(self.widest[style.face as usize]);
        (widest, (widest - own) * 0.5)
    }

    pub fn width(&self, style: Style, text: &str) -> f32 {
        text.chars().map(|c| self.space(style, c).0).sum()
    }

    /// A style small enough for these words to be no wider than this.
    pub fn fit(&self, style: Style, words: &str, wide: f32) -> Style {
        Style { size: style.size * (wide / self.width(style, words).max(1.0)).min(1.0), ..style }
    }

    pub fn ascent(&self, face: Face, size: f32) -> f32 {
        let f = &self.fonts[face as usize];
        f.ascent_unscaled() * Self::unit(f, size)
    }

    pub fn line_height(&self, face: Face, size: f32) -> f32 {
        let f = &self.fonts[face as usize];
        (f.ascent_unscaled() - f.descent_unscaled()) * Self::unit(f, size)
    }

    fn glyph(&mut self, face: Face, size: f32, outline: f32, c: char) -> Option<Glyph> {
        let px = size * self.scale;
        // Quarter pixels are fine enough to tell sizes apart.
        let key = (face, (px * 4.0).round() as u32, (outline * self.scale * 4.0).round() as u32, c);
        if let Some(g) = self.glyphs.get(&key) {
            return *g;
        }
        let font = self.font(face, c);
        let scale = PxScale::from(Self::unit(font, px) * font.height_unscaled());
        let made = font.outline_glyph(font.glyph_id(c).with_scale(scale)).map(|o| {
            let b = o.px_bounds();
            let radius = outline * self.scale;
            let pad = radius.ceil() as i32 + 1;
            let (w, h) = (b.width().ceil() as i32 + 2 * pad, b.height().ceil() as i32 + 2 * pad);
            let mut plain = vec![0.0f32; (w * h) as usize];
            o.draw(|x, y, v| {
                if let Some(p) = plain.get_mut(((y as i32 + pad) * w + x as i32 + pad) as usize) {
                    *p = v;
                }
            });
            let pixels = if outline > 0.0 { thicken(&plain, w, h, radius) } else { plain };
            let bytes = pixels.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect::<Vec<u8>>();
            (bytes, w as u32, h as u32, (b.min.x - pad as f32, b.min.y - pad as f32))
        });
        let glyph = made.map(|(bytes, w, h, offset)| {
            // A clear pixel all round keeps neighbours out of each other's soft edges.
            if self.pen.0 + w + 1 > GLYPHS {
                self.pen = (0, self.pen.1 + self.row + 1);
                self.row = 0;
            }
            if self.pen.1 + h + 1 > GLYPHS {
                self.forget();
            }
            let (x, y) = self.pen;
            self.pen.0 += w + 1;
            self.row = self.row.max(h);
            self.new.push(((x, y, w, h), bytes));
            Glyph { uv: [x, y, x + w, y + h].map(|v| v as u16), offset }
        });
        self.glyphs.insert(key, glyph);
        glyph
    }

    /// Draws one line with its top at `y`, and returns its width.
    pub fn line(&mut self, canvas: &mut Canvas, text: &str, x: f32, y: f32, align: Align, style: Style) -> f32 {
        let width = self.width(style, text);
        let left = match align {
            Align::Left => x,
            Align::Centre => x - width * 0.5,
            Align::Right => x - width,
        };
        let base = y + self.ascent(style.face, style.size);
        let s = self.scale;
        let layers = [(style.outline, EDGE.fade(style.colour.3)), (0.0, style.colour)];
        for (outline, colour) in layers.into_iter().skip((style.outline <= 0.0) as usize) {
            let mut pen = left;
            for c in text.chars() {
                let (space, inset) = self.space(style, c);
                if let Some(g) = self.glyph(style.face, style.size, outline, c) {
                    // Whole screen pixels keep letters sharp.
                    let at = (((pen + inset) * s).round() + g.offset.0, (base * s).round() + g.offset.1);
                    let size = ((g.uv[2] - g.uv[0]) as f32, (g.uv[3] - g.uv[1]) as f32);
                    canvas.glyph(Area::new(at.0 / s, at.1 / s, size.0 / s, size.1 / s), g.uv, colour);
                }
                pen += space;
            }
        }
        width
    }

    /// Draws lines split by `\n`, and returns the height they took.
    pub fn lines(&mut self, canvas: &mut Canvas, text: &str, x: f32, y: f32, align: Align, style: Style) -> f32 {
        let step = self.line_height(style.face, style.size) + LINE_GAP;
        let mut n = 0.0;
        for l in text.split('\n') {
            self.line(canvas, l, x, y + n * step, align, style);
            n += 1.0;
        }
        n * step - LINE_GAP
    }
}

pub const LINE_GAP: f32 = 3.0;

/// Grows a shape by a soft-edged disc, for outlines.
fn thicken(from: &[f32], w: i32, h: i32, radius: f32) -> Vec<f32> {
    let reach = radius.ceil() as i32;
    let mut disc = Vec::new();
    for dy in -reach..=reach {
        for dx in -reach..=reach {
            let cover = (radius + 0.5 - ((dx * dx + dy * dy) as f32).sqrt()).clamp(0.0, 1.0);
            if cover > 0.0 {
                disc.push((dx, dy, cover));
            }
        }
    }
    let mut to = vec![0.0f32; from.len()];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let v = from[i];
            if v <= 0.0 {
                continue;
            }
            // With nothing fainter beside it a pixel adds nothing but itself: whatever it reaches, one of those beside
            // it reaches from nearer by.
            let inside = x > 0 && y > 0 && x + 1 < w && y + 1 < h;
            if inside && [i - 1, i + 1, i - w as usize, i + w as usize].iter().all(|n| from[*n] >= v) {
                to[i] = to[i].max(v * (radius + 0.5).min(1.0));
                continue;
            }
            for (dx, dy, cover) in &disc {
                let (tx, ty) = (x + dx, y + dy);
                if tx >= 0 && ty >= 0 && tx < w && ty < h {
                    let t = &mut to[(ty * w + tx) as usize];
                    *t = t.max(v * cover);
                }
            }
        }
    }
    to
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Skipping the insides of letters is only a short cut.
    #[test]
    fn outlines_are_the_same_as_the_long_way_round() {
        let (w, h) = (40, 32);
        let mut seed = 7;
        for radius in [0.4f32, 1.0, 1.9, 3.5, 7.0] {
            for shape in 0..12 {
                // Discs and boxes with soft edges, some over the edge of the picture, and specks.
                let blobs: Vec<[f32; 4]> = (0..4).map(|_| [0.0; 4].map(|_: f32| crate::chance::roll(&mut seed))).collect();
                let at = |x: i32, y: i32| {
                    let far = |b: &[f32; 4]| {
                        let (dx, dy) = ((x as f32 - b[0] * w as f32).abs(), (y as f32 - b[1] * h as f32).abs());
                        if b[3] < 0.5 { dx.hypot(dy) } else { dx.max(dy) }
                    };
                    let v = blobs.iter().map(|b| (b[2] * 12.0 - far(b)).clamp(0.0, 1.0)).fold(0.0, f32::max);
                    if shape % 3 == 0 && (x * 7 + y * 13) % 11 == 0 { 0.6 } else { v }
                };
                let from: Vec<f32> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect();
                let long = |x: i32, y: i32| {
                    let mut most = 0.0f32;
                    for (i, v) in from.iter().enumerate().filter(|p| *p.1 > 0.0) {
                        let (dx, dy) = (x - i as i32 % w, y - i as i32 / w);
                        if dx.abs() <= radius.ceil() as i32 && dy.abs() <= radius.ceil() as i32 {
                            most = most.max(v * (radius + 0.5 - ((dx * dx + dy * dy) as f32).sqrt()).clamp(0.0, 1.0));
                        }
                    }
                    most
                };
                let to = thicken(&from, w, h, radius);
                assert!((0..h).all(|y| (0..w).all(|x| to[(y * w + x) as usize] == long(x, y))), "radius {radius}, shape {shape}");
            }
        }
    }

    #[test]
    fn a_clock_keeps_still_as_it_runs() {
        let mut text = Type::default();
        let style = Style::new(44.0, Colour::WHITE).outlined(2.5).even();
        // Where every letter of a right-aligned time is drawn, whatever the digits are.
        let mut places = |words: &str| {
            let mut c = Canvas::default();
            text.line(&mut c, words, 1892.0, 14.0, Align::Right, style);
            assert_eq!(c.quads.len(), words.len() * 2, "each letter and its outline");
            c.quads.iter().map(|q| q.centre[0]).collect::<Vec<_>>()
        };
        let zeros = places("0:00.000");
        for words in ["0:01.111", "1:47.417", "8:88.888", "0:59.996"] {
            // The colon and the point do not move by a hair, and digits stay in their own space.
            for (i, (a, b)) in zeros.iter().zip(places(words)).enumerate() {
                let fixed = [1, 4].contains(&(i % words.len()));
                assert!((a - b).abs() < if fixed { 0.01 } else { 9.0 }, "{words}: letter {i} moved from {a} to {b}");
            }
        }
        let plain = Style::new(44.0, Colour::WHITE);
        assert_ne!(text.width(plain, "0:11.111"), text.width(plain, "0:00.000"), "or there was nothing to fix");
    }
}
