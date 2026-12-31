//! Pictures: decodes every PNG and packs them into a few big sheets, so a whole frame can be drawn
//! without changing textures.

use super::assets;
use super::canvas::Colour;
use super::gfx::{MASK, SPRITE};
use super::made::{Fresh, Made, Making, Pixels};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Sheets are this many pixels square.
pub const LAYER: u32 = 2048;
/// The big background silhouettes are one colour each, so only their shape is stored.
pub const MASK_SIZE: (u32, u32) = (1920, 1600);

/// Where a picture is, and how big.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    pub kind: u32,
    pub uv: [u16; 4],
    /// Silhouettes are stored without their colour.
    pub tint: [u8; 3],
}

impl Sprite {
    pub fn w(&self) -> f32 {
        (self.uv[2] - self.uv[0]) as f32
    }

    pub fn h(&self) -> f32 {
        (self.uv[3] - self.uv[1]) as f32
    }

    /// A rectangle cut out of this picture.
    pub fn part(&self, x: u16, y: u16, w: u16, h: u16) -> Self {
        let (l, t) = (self.uv[0] + x, self.uv[1] + y);
        Self { uv: [l, t, l + w, t + h], ..*self }
    }

    /// One of `of` pictures side by side.
    pub fn frame(&self, n: u16, of: u16) -> Self {
        let w = (self.uv[2] - self.uv[0]) / of;
        self.part(n * w, 0, w, self.uv[3] - self.uv[1])
    }
}

pub struct Art {
    pub sheets: Vec<Vec<u8>>,
    pub masks: Vec<Vec<u8>>,
    sprites: HashMap<&'static str, Sprite>,
    made: Making,
}

pub struct Picture {
    name: &'static str,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// One picture by itself, by its path under `assets/`.
pub fn decode(name: &'static str) -> Result<Picture, String> {
    let bytes = assets::get(name).ok_or("missing")?;
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("too big")?];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::GrayscaleAlpha => buf.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        other => return Err(format!("{other:?} pictures are not supported")),
    };
    Ok(Picture { name, w: info.width, h: info.height, rgba })
}

/// If a picture is one solid colour and transparency, its colour.
fn silhouette(p: &Picture) -> Option<[u8; 3]> {
    if (p.w, p.h) != MASK_SIZE {
        return None;
    }
    let mut found = None;
    for px in p.rgba.as_chunks::<4>().0.iter().filter(|px| px[3] > 0) {
        let c = [px[0], px[1], px[2]];
        if *found.get_or_insert(c) != c {
            return None;
        }
    }
    found
}

impl Art {
    pub fn load() -> Self {
        let names: Vec<&'static str> = assets::names("images/").filter(|n| n.ends_with(".png")).collect();
        let next = AtomicUsize::new(0);
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
        let mut pictures: Vec<(Picture, Option<[u8; 3]>)> = std::thread::scope(|s| {
            let work = || {
                let mut mine = Vec::new();
                while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match decode(name) {
                        Ok(mut p) => {
                            let c = silhouette(&p);
                            if c.is_some() {
                                // Its shape is all there is to keep. They are big, and all of them wait to be packed.
                                p.rgba = p.rgba.as_chunks::<4>().0.iter().map(|px| px[3]).collect();
                            }
                            mine.push((p, c));
                        }
                        Err(e) => log::error!("{name}: {e}"),
                    }
                }
                mine
            };
            let workers: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
            workers.into_iter().flat_map(|w| w.join().expect("decoding never panics")).collect()
        });
        // Tallest first packs best; names break ties so the result is always the same.
        pictures.sort_by(|a, b| (b.0.h, b.0.w, a.0.name).cmp(&(a.0.h, a.0.w, b.0.name)));

        let mut art = Art { sheets: Vec::new(), masks: Vec::new(), sprites: HashMap::new(), made: Making::default() };
        let (mut x, mut y, mut row) = (0, LAYER, 0);
        for (p, colour) in pictures {
            let key = p.name.trim_start_matches("images/").trim_end_matches(".png");
            if let Some(tint) = colour {
                let kind = MASK | (art.masks.len() as u32) << 8;
                art.masks.push(p.rgba);
                art.sprites.insert(key, Sprite { kind, uv: [0, 0, p.w as u16, p.h as u16], tint });
                continue;
            }
            if x + p.w > LAYER {
                (x, y, row) = (0, y + row, 0);
            }
            if y + p.h > LAYER {
                art.sheets.push(vec![0; (LAYER * LAYER * 4) as usize]);
                (x, y, row) = (0, 0, 0);
            }
            let layer = art.sheets.len() - 1;
            let sheet = &mut art.sheets[layer];
            for (j, line) in p.rgba.chunks_exact(p.w as usize * 4).enumerate() {
                let at = (((y + j as u32) * LAYER + x) * 4) as usize;
                for (to, px) in sheet[at..].as_chunks_mut::<4>().0.iter_mut().zip(line.as_chunks::<4>().0) {
                    // Colour already multiplied by alpha, so soft edges do not pick up dark fringes.
                    let a = px[3] as u32;
                    let m = |c: u8| ((c as u32 * a + 127) / 255) as u8;
                    *to = [m(px[0]), m(px[1]), m(px[2]), px[3]];
                }
            }
            let uv = [x as u16, y as u16, (x + p.w) as u16, (y + p.h) as u16];
            art.sprites.insert(key, Sprite { kind: SPRITE | (layer as u32) << 8, uv, tint: [255; 3] });
            x += p.w;
            row = row.max(p.h);
        }
        art
    }

    /// How solid one pixel of a picture is.
    pub fn alpha(&self, s: &Sprite, x: u32, y: u32) -> u8 {
        self.pixel(s, x, y)[3]
    }

    /// How many sheets the graphics card needs. The last is for what is made while the game runs.
    pub fn layers(&self) -> u32 {
        self.sheets.len() as u32 + 1
    }

    /// One pixel of a picture, its colour already multiplied by how solid it is.
    pub fn pixel(&self, s: &Sprite, x: u32, y: u32) -> [u8; 4] {
        let at = (((s.uv[1] as u32 + y) * LAYER + s.uv[0] as u32 + x) * 4) as usize;
        let sheet = &self.sheets[(s.kind >> 8 & 0xff) as usize];
        [sheet[at], sheet[at + 1], sheet[at + 2], sheet[at + 3]]
    }

    /// To be called before a level's pictures are made.
    pub fn begin(&self) {
        self.made.begin();
    }

    /// A picture that is not in `assets/`, by a number that says exactly what it shows: see [`super::made`]. `draw` makes
    /// it if it is not there yet, or says that none is needed.
    pub fn make(&self, number: u128, draw: impl FnOnce() -> Option<Box<Pixels>>) -> Option<Made> {
        self.made.get(self.sheets.len(), number, draw)
    }

    /// The pictures made since this was last asked, for the graphics card.
    pub fn take_new(&self) -> Vec<Fresh> {
        self.made.take_new()
    }

    /// The average colour of a picture, not counting where it is see-through.
    pub fn average(&self, s: &Sprite) -> Colour {
        if s.kind & 0xff != SPRITE {
            return Colour(s.tint[0] as f32 / 255.0, s.tint[1] as f32 / 255.0, s.tint[2] as f32 / 255.0, 1.0);
        }
        let sheet = &self.sheets[(s.kind >> 8 & 0xff) as usize];
        let mut sum = [0u32; 4];
        for y in s.uv[1] as u32..s.uv[3] as u32 {
            let row = ((y * LAYER + s.uv[0] as u32) * 4) as usize;
            for px in sheet[row..row + s.w() as usize * 4].as_chunks::<4>().0 {
                for (total, v) in sum.iter_mut().zip(px) {
                    *total += *v as u32;
                }
            }
        }
        let of = |c: u32| c as f32 / sum[3].max(1) as f32;
        Colour(of(sum[0]), of(sum[1]), of(sum[2]), 1.0)
    }

    /// A picture by its path under `assets/images`, without the ending.
    pub fn find(&self, name: &str) -> Option<Sprite> {
        self.sprites.get(name).copied()
    }

    /// A picture that is known to exist.
    pub fn get(&self, name: &str) -> Sprite {
        self.find(name).unwrap_or_else(|| panic!("there is no picture called {name}"))
    }
}

/// Unpacked once for all the tests that only look at it.
#[cfg(test)]
pub(crate) static ART: std::sync::LazyLock<Art> = std::sync::LazyLock::new(Art::load);
