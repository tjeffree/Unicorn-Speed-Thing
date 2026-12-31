//! Where two kinds of ground meet.
//!
//! A sheet of terrain only knows ground and air. So where rock ran into wood there was a straight cut, a rainbow left a
//! piece of itself in the corner of a snowfield, and rubber stood a little off the wall with the sky in between. The tiles
//! at such places are made here, out of the pictures there already are, the first time that a level needs them. It is all
//! only a picture: to the rules nothing is any different.
//!
//! - Rock and wood follow the same rules, so the line between them may wander. Where the wood of a biome is something that
//!   grew there, stones lie across it, in the colours of the biome's own walls. Where somebody built it, it gets a trim.
//! - Rubber, cloud and rainbow do something to whoever touches them, so they stay just as big as they are.
//!
//! Everything about a tile follows from the eight around it and from where it is in a pattern that repeats every
//! [`AGAIN`] tiles. That is what its number is made of, so most of them are made once and used many times.
//!
//! The builder makes all of this anew with every stroke, on as many as 100,000 tiles. So what is asked of each of them is
//! next to nothing, and only the few at such places are looked at any closer.

use super::biome::{BIOMES, of};
use super::view::{TILE, sheets, tile, version};
use crate::chance;
use crate::engine::art::{Art, Sprite};
use crate::engine::canvas::{Area, Colour};
use crate::engine::made::{Made, Pixels, SIDE};
use crate::sim::level::{BOTTOM, Cell, LEFT, Level, Material, RIGHT, Slope, TOP, place};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::LazyLock;

type Px = [u8; 4];

/// A tile in pixels of the art, each of which is two of the screen.
const T: i32 = SIDE as i32;
const HALF: i32 = T / 2;
/// No rainbow is any thicker than this.
const BOW: i32 = 20;
/// The darkest there is in any ground: cracks, shadows, and what is behind rubber and cloud.
const DARK: Px = [0x17, 0x11, 0x1E, 255];
pub const BEHIND: Colour = Colour::hex(0x17111E);
/// How far that reaches to both sides of where rubber or cloud touches the ground, and how far it stays away from the open
/// air, where corners are round.
const REACH: f32 = 10.0;
/// How much of the foot of a tile what hangs from it takes up, and there is sky between that.
const HANGING: f32 = 26.0;
/// Not more than what is drawn of a column that is only just out of sight.
const BESIDE: f32 = 8.0;

/// The place in a sheet of the tile with just these sides open.
const SIDES: [u16; 16] = {
    let (mut all, mut open) = ([0; 16], 0);
    while open < all.len() {
        all[open] = place(open as u8) as u16;
        open += 1;
    }
    all
};
/// That of the tile with nothing but ground around it.
pub const INSIDE: u16 = SIDES[0];

/// How many shades there are of a stone, or of a board.
const SHADES: usize = 4;

/// Which of the two, rock or wood, ground is drawn as. Rubber, cloud and pools are neither.
fn kind(m: Material) -> Option<Material> {
    match m {
        Material::Wood => Some(Material::Wood),
        Material::Rock | Material::Rainbow | Material::Bedrock => Some(Material::Rock),
        Material::Pool | Material::Rubber | Material::Cloud => None,
    }
}

/// Whether a pixel so far down a tile is one of the stripes of a rainbow.
fn is_stripe(p: Px, j: i32) -> bool {
    j < BOW && p[3] > 0 && p[..3].iter().any(|c| *c > 90)
}

fn mix(a: Px, b: Px, t: f32) -> Px {
    let m = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8;
    [m(0), m(1), m(2), a[3]]
}

/// A pixel of the art in a tile of a sheet.
fn pixel(art: &Art, sheet: &Sprite, id: u16, i: i32, j: i32) -> Px {
    art.pixel(&tile(sheet, id), i as u32 * 2, j as u32 * 2)
}

/// Every pixel of a tile, row by row: how far across and how far down.
fn all_pixels() -> impl Iterator<Item = (i32, i32)> {
    (0..T).flat_map(|j| (0..T).map(move |i| (i, j)))
}

// ---------------------------------------------------------------- stones

/// After this many tiles across or down the stones are the same again.
const AGAIN: i32 = 4;
const WIDE: i32 = AGAIN * T;
/// How many stones there are to that, across and down.
const STONES: (i32, i32) = (18, 20);

/// What a pixel of crazy paving belongs to.
#[derive(Clone, Copy)]
struct Paved {
    /// From here to the middle of its stone.
    middle: (f32, f32),
    /// How much further it is to the next stone. Next to nothing is a crack.
    rim: f32,
    /// A number from 0 to 1 that the stone has to itself.
    luck: f32,
}

static PAVING: LazyLock<Vec<Paved>> = LazyLock::new(|| {
    let size = (WIDE as f32 / STONES.0 as f32, WIDE as f32 / STONES.1 as f32);
    // They are a little flatter than they are wide.
    let flat = size.0 / size.1;
    // The middle of each stone and its number, with two more all round, which are those of the other side again.
    let across = STONES.0 + 4;
    let stone = |n: i32| {
        let (i, j) = (n % across - 2, n / across - 2);
        let luck = |k: u32| chance::at(i.rem_euclid(STONES.0), j.rem_euclid(STONES.1), k);
        ((i as f32 + 0.12 + 0.76 * luck(41)) * size.0, (j as f32 + 0.12 + 0.76 * luck(42)) * size.1, luck(43))
    };
    let stones: Vec<_> = (0..across * (STONES.1 + 4)).map(stone).collect();
    let pixel = |n: i32| {
        let (x, y) = ((n % WIDE) as f32 + 0.5, (n / WIDE) as f32 + 0.5);
        let (left, top) = ((x / size.0) as i32, (y / size.1) as i32);
        // The nearest stone and how far it is, and how far the next one is, all of it squared until the end.
        let (mut near, mut far, mut next) = ((0.0, 0.0, 0.0), f32::MAX, f32::MAX);
        for row in top..top + 5 {
            for s in &stones[(row * across + left) as usize..][..5] {
                let (dx, dy) = (s.0 - x, (s.1 - y) * flat);
                let d = dx * dx + dy * dy;
                if d < far {
                    (near, far, next) = (*s, d, far);
                } else if d < next {
                    next = d;
                }
            }
        }
        Paved { middle: (near.0 - x, near.1 - y), rim: next.sqrt() - far.sqrt(), luck: near.2 }
    };
    (0..WIDE * WIDE).map(pixel).collect()
});

// ---------------------------------------------------------------- a tile and what is around it

/// A tile and the eight around it, column by column: how far across and down.
const AROUND: [(i32, i32); 9] = [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 0), (0, 1), (1, -1), (1, 0), (1, 1)];

/// Everything that a tile's picture goes by.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Spot {
    /// In the order of [`AROUND`]. Past the edges of a level the outermost ones carry on.
    around: [Option<Cell>; 9],
    /// It is in the top row, and there is more ground over it, whatever is said above.
    top: bool,
    /// Where it is in the pattern of stones, if there are any.
    phase: (i32, i32),
    /// Its place in a sheet, the same once more but with the versions that bedrock has, and that of its lower half if that
    /// is another.
    id: u16,
    shown: u16,
    hem: Option<u16>,
}

impl Spot {
    fn cell(&self, dx: i32, dy: i32) -> Option<Cell> {
        self.around[((dx + 1) * 3 + dy + 1) as usize]
    }

    fn material(&self, dx: i32, dy: i32) -> Option<Material> {
        self.cell(dx, dy).map(|c| c.material)
    }

    fn kind(&self, dx: i32, dy: i32) -> Option<Material> {
        self.material(dx, dy).and_then(kind)
    }

    fn slope(&self, dx: i32, dy: i32) -> Option<Slope> {
        if self.top && dy < 0 { None } else { self.cell(dx, dy).and_then(|c| c.slope) }
    }

    /// Whether there is ground there that ordinary ground is drawn as one with.
    fn is_one_with(&self, dx: i32, dy: i32) -> bool {
        self.top && dy < 0 || self.material(dx, dy).is_some_and(|m| !m.is_soft())
    }

    /// Whether it is a slope, or right under one that is drawn as one with it.
    fn is_sloping(&self) -> bool {
        let own = |dy: i32| self.material(0, dy).filter(|m| m.is_soft());
        self.slope(0, 0).is_some() || self.slope(0, -1).is_some() && own(-1) == own(0)
    }

    /// Whether ground beside it comes up to exactly where its own does. `side` is -1 for the left and 1 for the right.
    fn is_level_with(&self, side: i32) -> bool {
        let near_end = |s: Slope| if side < 0 { s.tops().1 } else { s.tops().0 };
        match (self.slope(side, 0), self.slope(side, -1)) {
            (Some(s), _) => near_end(s) == 0.0,
            (None, Some(s)) => near_end(s) == TILE as f64,
            (None, None) => !self.is_one_with(side, -1),
        }
    }

    /// The places in a sheet for one of its rows of pixels: what shape it is, and what is shown.
    fn ids(&self, j: i32) -> (u16, u16) {
        self.hem.filter(|_| j >= HALF).map_or((self.id, self.shown), |h| (h, h))
    }

    /// Where around it there is rock if it is wood, or wood if it is rock.
    fn others(&self) -> Vec<(i32, i32)> {
        let Some(own) = self.kind(0, 0) else { return Vec::new() };
        AROUND.into_iter().filter(|(dx, dy)| self.kind(*dx, *dy).is_some_and(|k| k != own)).collect()
    }
}

/// How far a pixel is from the nearest of some tiles around its own: across, and up or down.
fn gap(tiles: &[(i32, i32)], (i, j): (i32, i32)) -> (i32, i32) {
    let one = |p: i32, t: i32| (t * T - p).max(p - t * T - T + 1).max(0);
    let all = tiles.iter().map(|(dx, dy)| (one(i, *dx), one(j, *dy)));
    all.min_by_key(|(x, y)| x * x + y * y).unwrap_or((i32::MAX, i32::MAX))
}

// ---------------------------------------------------------------- what is where

/// What there is in a tile or the eight around it, one bit for each.
mod near {
    use super::{Cell, Level, Material};

    pub const AIR: u8 = 1;
    pub const STONE: u8 = 2;
    pub const WOOD: u8 = 4;
    pub const RAINBOW: u8 = 8;
    pub const POOL: u8 = 16;
    pub const RUBBER: u8 = 32;
    pub const CLOUD: u8 = 64;
    pub const SLOPE: u8 = 128;
    /// All that is drawn as one with rock.
    pub const HARD: u8 = STONE | WOOD | RAINBOW | POOL;

    /// For every tile of a level, row by row.
    pub fn all(level: &Level) -> Vec<u8> {
        let own = |c: &Option<Cell>| {
            let Some(c) = c else { return AIR };
            let slope = if c.slope.is_some() { SLOPE } else { 0 };
            slope | match c.material {
                Material::Rock | Material::Bedrock => STONE,
                Material::Wood => WOOD,
                Material::Rainbow => RAINBOW,
                Material::Pool => POOL,
                Material::Rubber => RUBBER,
                Material::Cloud => CLOUD,
            }
        };
        let wide = level.w as usize;
        let mut rows: Vec<u8> = level.cells().iter().map(own).collect();
        // Both ways along each row, and then the same up and down.
        for row in rows.chunks_exact_mut(wide) {
            let mut last = 0;
            for x in 0..wide {
                let next = row.get(x + 1).copied().unwrap_or(0);
                (last, row[x]) = (row[x], last | row[x] | next);
            }
        }
        let mut all = rows.clone();
        let mut or = |to: usize, from: usize| all[to * wide..][..wide].iter_mut().zip(&rows[from * wide..]).for_each(|(a, b)| *a |= b);
        for y in 1..level.h as usize {
            or(y, y - 1);
            or(y - 1, y);
        }
        all
    }
}

/// Numbers that are all different in more or less every bit do not need much of a stir.
#[derive(Default)]
struct Stir(u64);

impl Hasher for Stir {
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.write_u128(*b as u128));
    }

    fn write_u128(&mut self, n: u128) {
        const ODD: u64 = 0x9E37_79B9_7F4A_7C15;
        let n = (self.0 ^ n as u64).wrapping_mul(ODD) ^ (n >> 64) as u64;
        self.0 = (n ^ n >> 32).wrapping_mul(ODD);
    }

    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 32
    }
}

// ---------------------------------------------------------------- the pictures

/// Makes the tiles of one level.
pub struct Joins<'a> {
    level: &'a Level,
    art: &'a Art,
    biome: usize,
    /// In the order of [`Material`].
    sheets: [Sprite; 7],
    /// Rock and wood of the place that rainbows come from.
    far: [Sprite; 2],
    /// From dark to light: the stones down the side of the biome's walls, and the edge of its wood.
    stones: [Px; SHADES],
    boards: [Px; SHADES],
    near: Vec<u8>,
    /// Those of this level so far, by their numbers.
    seen: HashMap<u128, Option<Sprite>, BuildHasherDefault<Stir>>,
    /// They are only there for as long as somebody holds on to these.
    pub made: Vec<Made>,
}

impl<'a> Joins<'a> {
    pub fn new(level: &'a Level, art: &'a Art) -> Self {
        let biome = of(level);
        let light = |p: &Px| p[0] as u32 * 30 + p[1] as u32 * 59 + p[2] as u32 * 11;
        let shades = |s: &Sprite, percent: [usize; SHADES]| {
            // The left side of a wall, where the light falls on it. What is behind the first stones is too dark to count.
            let edge = (0..9 * T).map(|n| pixel(art, s, SIDES[LEFT as usize], n % 9, n / 9));
            let mut edge: Vec<Px> = edge.filter(|p| p[3] == 255 && light(p) > 4500).collect();
            edge.sort_by_key(light);
            percent.map(|t| edge.get(edge.len().saturating_sub(1) * t / 100).copied().unwrap_or(DARK))
        };
        let sheets = sheets(art, BIOMES[biome].key);
        let [rock, wood, ..] = &sheets;
        art.begin();
        Self {
            level,
            art,
            biome,
            far: ["rock", "wood"].map(|m| art.get(&format!("biomes/rainbow/terrain_{m}"))),
            stones: shades(rock, [12, 40, 68, 88]),
            boards: shades(wood, [5, 35, 60, 90]),
            sheets,
            near: near::all(level),
            seen: HashMap::default(),
            made: Vec::new(),
        }
    }

    fn near(&self, x: i32, y: i32) -> u8 {
        self.near[(y * self.level.w + x) as usize]
    }

    /// Whether a tile has nothing but ground of its own sort around it, and is not even near a slope. Then its place in a
    /// sheet is [`INSIDE`]. Pools go by rules of their own.
    pub fn is_inside(&self, x: i32, y: i32, m: Material) -> bool {
        let near = self.near(x, y);
        m != Material::Pool && (near & !near::HARD == 0 || near == near::RUBBER || near == near::CLOUD)
    }

    /// Whether a tile might look different from what is on its sheet. Most of those for which it says so do not, but none of
    /// the others does.
    fn may_differ(&self, x: i32, y: i32, m: Material) -> bool {
        use near::*;
        let near = self.near(x, y);
        let has = |what: u8| near & what != 0;
        match m {
            Material::Pool => false,
            Material::Rubber | Material::Cloud => has(SLOPE),
            // It is on rock from somewhere else.
            Material::Rainbow if self.far[0] != self.sheets[0] => true,
            _ => (near & (STONE | WOOD | RAINBOW)).count_ones() > 1 || has(SLOPE) && has(AIR | RUBBER | CLOUD),
        }
    }

    /// Where a tile is in the pattern of stones, if there are any: only they are different from place to place.
    fn phase(&self, x: i32, y: i32, m: Material) -> (i32, i32) {
        let near = self.near(x, y);
        let meets = kind(m).is_some() && near & near::WOOD != 0 && near & (near::STONE | near::RAINBOW) != 0;
        if meets && !BIOMES[self.biome].built { (x.rem_euclid(AGAIN), y.rem_euclid(AGAIN)) } else { (0, 0) }
    }

    /// Different for any two tiles that do not look the same.
    fn number(&self, x: i32, y: i32, m: Material) -> u128 {
        let mut n = self.biome as u128;
        let mut add = |bits: u32, v: usize| {
            debug_assert!(v >> bits == 0, "{v} does not fit");
            n = n << bits | v as u128;
        };
        for (dx, dy) in AROUND {
            let c = self.level.nearest(x + dx, y + dy);
            add(6, c.map_or(0, |c| 1 + c.material as usize * 7 + c.slope.map_or(0, |s| 1 + s as usize)));
        }
        add(1, (y == 0) as usize);
        let (right, down) = self.phase(x, y, m);
        add(4, (right * AGAIN + down) as usize);
        // The versions of bedrock are the only other thing that goes by the place.
        add(7, if m == Material::Bedrock { version(m, self.level.tile_id(x, y) as u16, x, y) as usize } else { 0 });
        n
    }

    fn spot(&self, x: i32, y: i32, m: Material) -> Spot {
        let id = self.level.tile_id(x, y) as u16;
        Spot {
            around: AROUND.map(|(dx, dy)| self.level.nearest(x + dx, y + dy)),
            top: y == 0,
            phase: self.phase(x, y, m),
            id,
            shown: version(m, id, x, y),
            hem: self.level.hem_id(x, y).map(|h| h as u16),
        }
    }

    /// The picture of a tile, if the one on its sheet will not do.
    pub fn picture(&mut self, x: i32, y: i32) -> Option<Sprite> {
        let m = self.level.cell(x, y)?.material;
        if !self.may_differ(x, y, m) {
            return None;
        }
        let number = self.number(x, y, m);
        if let Some(s) = self.seen.get(&number) {
            return *s;
        }
        let made = self.art.make(number, || self.draw(&self.spot(x, y, m)));
        let sprite = made.as_deref().copied();
        self.made.extend(made);
        self.seen.insert(number, sprite);
        sprite
    }

    /// As it is on its sheet.
    fn plain(&self, spot: &Spot) -> Box<Pixels> {
        let mut out = Box::new([[0; 4]; SIDE * SIDE]);
        if let Some(m) = spot.material(0, 0) {
            out.iter_mut().zip(all_pixels()).for_each(|(p, (i, j))| *p = pixel(self.art, &self.sheets[m as usize], spot.ids(j).1, i, j));
        }
        out
    }

    /// Nothing, if it comes out as it is on its sheet.
    fn draw(&self, spot: &Spot) -> Option<Box<Pixels>> {
        let m = spot.material(0, 0)?;
        let was = self.plain(spot);
        let mut out = was.clone();
        for (p, at) in out.iter_mut().zip(all_pixels()) {
            let id = spot.ids(at.1).0;
            *p = match m {
                Material::Rubber | Material::Cloud => self.hemmed(spot, at, m, id, *p),
                Material::Rainbow => self.mended(spot, at, m, id, self.on(m, id, at)),
                _ => self.mended(spot, at, m, id, *p),
            };
        }
        let others = spot.others();
        if !others.is_empty() {
            // In some places a rainbow is thicker than what else grows there.
            let is_open = |p: Px, at: (i32, i32)| p[3] > 0 && self.is_ground(spot.ids(at.1).0, at) && !(m == Material::Rainbow && is_stripe(p, at.1));
            let ground = out.iter_mut().zip(all_pixels()).filter(|(p, at)| is_open(**p, *at));
            if BIOMES[self.biome].built { self.trim(spot, &others, ground) } else { self.pave(spot, ground) }
        }
        (out != was).then_some(out)
    }

    /// A pixel of a tile. A rainbow lies on the rock of the place it is in, whatever is in its own picture.
    fn on(&self, m: Material, id: u16, (i, j): (i32, i32)) -> Px {
        let from = |s: &Sprite, id: u16| pixel(self.art, s, id, i, j);
        let p = from(&self.sheets[m as usize], id);
        if m == Material::Rainbow && p[3] > 0 && p == from(&self.far[0], id) && p != from(&self.far[1], id) {
            // What grows here may reach further down than the rainbow does.
            let here = from(&self.sheets[0], if self.is_ground(id, (i, j)) { id } else { INSIDE });
            return if here[3] > 0 { here } else { p };
        }
        p
    }

    /// Where a picture is ground, and not what grows on it or hangs from it. That is where rock and wood differ.
    fn is_ground(&self, id: u16, (i, j): (i32, i32)) -> bool {
        let [rock, wood, ..] = &self.sheets;
        pixel(self.art, rock, id, i, j) != pixel(self.art, wood, id, i, j)
    }

    /// Slopes of rubber and cloud have no edge at the side or the foot in their pictures, so they get that of a block.
    fn hemmed(&self, spot: &Spot, (i, j): (i32, i32), m: Material, id: u16, p: Px) -> Px {
        if p[3] == 0 || !spot.is_sloping() {
            return p;
        }
        let stops = |dx: i32, dy: i32| spot.material(dx, dy) != Some(m);
        let deep = if m == Material::Rubber { 8 } else { 4 };
        let mut open = 0;
        for (side, is_near, dx, dy) in [(LEFT, i < deep, -1, 0), (RIGHT, i >= T - deep, 1, 0), (BOTTOM, j >= T - deep, 0, 1)] {
            if is_near && stops(dx, dy) {
                open |= side;
            }
        }
        // Not over the surface of the slope itself.
        let is_slope = spot.slope(0, 0).is_some();
        let under = |k: i32| if j >= k { self.on(m, id, (i, j - k))[3] > 0 } else { !is_slope };
        if open != 0 && (1..=6).all(under) { self.on(m, SIDES[open as usize], (i, j)) } else { p }
    }

    fn mended(&self, spot: &Spot, at: (i32, i32), m: Material, id: u16, p: Px) -> Px {
        let (i, j) = at;
        // How deep it is from the side of the tile that is nearer.
        let (side, open, deep) = if i < HALF { (-1, LEFT, i) } else { (1, RIGHT, T - 1 - i) };
        if spot.is_sloping() {
            // The side of a wall goes on up to the slope on top of it.
            let wall = SIDES[open as usize];
            if spot.material(side, 0).is_none_or(Material::is_soft) && p[3] > 0 && self.is_ground(id, at) {
                if deep < 13 && self.is_ground(wall, at) {
                    return self.on(m, wall, at);
                }
                if deep < 3 && self.on(m, wall, at)[3] == 0 {
                    return [0; 4];
                }
            }
            return p;
        }
        // The rest is about rainbows.
        let Some(o) = spot.material(side, 0).filter(|o| *o != m && kind(*o).is_some() && (*o == Material::Rainbow || m == Material::Rainbow)) else {
            return p;
        };
        // An inside corner shows the end of the ground beside it, so it is made of that.
        let up = if j < BOW { -1 } else { 1 };
        if spot.slope(side, 0).is_none() && !spot.is_one_with(side, up) && spot.is_one_with(0, up) {
            return self.on(o, id, at);
        }
        // Where a rainbow stops, what grows on the ground beside it laps over the end of it.
        if o == Material::Rainbow && deep < 5 && !spot.is_one_with(0, -1) && spot.is_level_with(side) {
            let end = SIDES[(TOP | open) as usize];
            let e = self.on(m, end, at);
            if e[3] > 0 && !self.is_ground(end, at) {
                return e;
            }
            let bow = self.on(o, SIDES[TOP as usize], at);
            if is_stripe(bow, j) {
                return bow;
            }
        }
        p
    }

    /// Stones across the line between rock and wood. Each is all of it on one side, so the line goes round them.
    fn pave<'p>(&self, spot: &Spot, ground: impl Iterator<Item = (&'p mut Px, (i32, i32))>) {
        /// The shadow of a stone is so long.
        const EDGE: i32 = 2;
        const GRID: i32 = T + EDGE;
        let own = spot.kind(0, 0);
        let stone = |i: i32, j: i32| {
            let (x, y) = ((spot.phase.0 * T + i).rem_euclid(WIDE), (spot.phase.1 * T + j).rem_euclid(WIDE));
            let s = PAVING[(y * WIDE + x) as usize];
            (s, ((i as f32 + 0.5 + s.middle.0).floor() as i32, (j as f32 + 0.5 + s.middle.1).floor() as i32))
        };
        // Which pixels are rock now, also a little way over the edges of the tile.
        let is_rock = |n: i32| {
            let (_, (x, y)) = stone(n % (GRID + EDGE) - EDGE, n / (GRID + EDGE) - EDGE);
            spot.kind(x.div_euclid(T), y.div_euclid(T)).or(own) == Some(Material::Rock)
        };
        let rock: [bool; ((GRID + EDGE) * (GRID + EDGE)) as usize] = std::array::from_fn(|n| is_rock(n as i32));
        let is_rock = |i: i32, j: i32| rock[((j + EDGE) * (GRID + EDGE) + i + EDGE) as usize];
        // All of the stones are on the side of the rock, so it is wood that they are near to.
        let wood: Vec<_> = AROUND.into_iter().filter(|(dx, dy)| spot.kind(*dx, *dy) == Some(Material::Wood)).collect();
        for (p, (i, j)) in ground {
            let here = if is_rock(i, j) { Material::Rock } else { Material::Wood };
            if Some(here) != own {
                *p = self.on(here, spot.ids(j).0, (i, j));
            }
            if here == Material::Wood {
                // In the shadow of the stones, which is longer below and to the right of them.
                let beside = |steps: &[(i32, i32)]| steps.iter().any(|(dx, dy)| is_rock(i + dx, j + dy));
                if beside(&[(-1, 0), (0, -1), (1, 0), (0, 1)]) {
                    *p = mix(*p, DARK, 0.85);
                } else if beside(&[(-2, 0), (0, -2), (-1, -1)]) {
                    *p = mix(*p, DARK, 0.45);
                }
                continue;
            }
            let (s, middle) = stone(i, j);
            let (x, y) = gap(&wood, middle);
            let far = (x as f32).hypot(y as f32);
            // One row of them along the line, and here and there one behind it, half in the dark.
            let first = far <= 7.0;
            if !first && (far > 15.0 || s.luck > 0.55) {
                continue;
            }
            if s.rim < 1.3 {
                *p = mix(*p, DARK, 0.9);
                continue;
            }
            // Light comes from the left and above.
            let lit = s.middle.0 * 0.55 + s.middle.1 * 0.8 + (s.luck - 0.5) * 1.2;
            let shade = [-1.6, 0.1, 1.6].iter().filter(|least| lit > **least).count();
            *p = mix(self.stones[shade], *p, if first { 0.0 } else { 0.62 });
        }
    }

    /// A board along the edge of the wood, and its shadow on the rock.
    fn trim<'p>(&self, spot: &Spot, others: &[(i32, i32)], ground: impl Iterator<Item = (&'p mut Px, (i32, i32))>) {
        let is_rock = spot.kind(0, 0) == Some(Material::Rock);
        for (p, (i, j)) in ground {
            let (x, y) = gap(others, (i, j));
            // Each board is a tile long, with a nail at both ends.
            let along = if x >= y { j } else { i };
            *p = match x.max(y) {
                1 if is_rock => DARK,
                2 if is_rock => mix(*p, DARK, 0.55),
                3 if is_rock => mix(*p, DARK, 0.25),
                _ if is_rock => *p,
                1..=5 if along == 0 => mix(self.boards[0], DARK, 0.5),
                3 if matches!(along, 3 | 29) => DARK,
                1 => self.boards[3],
                2 | 3 => self.boards[2],
                4 => self.boards[1],
                5 => self.boards[0],
                6 => DARK,
                7 => mix(*p, DARK, 0.5),
                _ => *p,
            };
        }
    }

    /// The strips to darken behind a tile, to its right and under it, before anything else is drawn there. Rubber and cloud
    /// have round corners and rock has an uneven side, so between them the sky would show.
    pub fn gaps(&self, x: i32, y: i32) -> [Option<Area>; 2] {
        let near = self.near(x, y);
        if [near::HARD, near::RUBBER, near::CLOUD].iter().filter(|sort| near & **sort != 0).count() < 2 {
            return [None; 2];
        }
        // Rubber and cloud each keep to themselves, and all the rest are one.
        let sort = |x: i32, y: i32| self.level.cell(x, y).map(|c| Some(c.material).filter(|m| m.is_soft()));
        let Some(own) = sort(x, y) else { return [None; 2] };
        // How far down the ground begins at both ends of a tile.
        let tops = |x: i32, y: i32| self.level.slope_at(x, y).map_or((0.0, 0.0), |s| (s.tops().0 as f32, s.tops().1 as f32));
        let is_open = |a: (i32, i32), b: (i32, i32)| sort(a.0, a.1).is_none() || sort(b.0, b.1).is_none();
        let (left, top) = (x as f32 * TILE, y as f32 * TILE);
        let beside = sort(x + 1, y).filter(|o| *o != own).and_then(|_| {
            // A slope is only as tall as the end of it.
            let begins = tops(x, y).1.max(tops(x + 1, y).0);
            // Over and under the end of it there may be an inside corner, which is not quite full either.
            let corner = |y: i32| [x, x + 1].iter().all(|x| sort(*x, y) == Some(None) && self.level.slope_at(*x, y).is_none());
            let from = if begins > 0.0 {
                begins + 6.0
            } else if corner(y - 1) {
                -HANGING
            } else if y > 0 && is_open((x, y - 1), (x + 1, y - 1)) {
                REACH
            } else {
                0.0
            };
            let to = if is_open((x, y + 1), (x + 1, y + 1)) && y + 1 < self.level.h {
                TILE - HANGING
            } else if corner(y + 1) {
                TILE + REACH + 2.0
            } else {
                TILE
            };
            (to > from).then(|| Area::new(left + TILE - REACH, top + from, REACH + BESIDE, to - from))
        });
        let under = sort(x, y + 1).filter(|o| *o != own && self.level.slope_at(x, y + 1).is_none()).and_then(|_| {
            let up = if own.is_none() { HANGING } else { REACH + 2.0 };
            // Where a slope runs out there is nothing to hide it.
            let (l, r) = tops(x, y);
            let runs_out = |here: f32, there: f32| if here == TILE { up * TILE / (TILE - there) } else { 0.0 };
            let from = runs_out(l, r).max(if x > 0 && is_open((x - 1, y), (x - 1, y + 1)) { REACH } else { 0.0 });
            let to = TILE - runs_out(r, l).max(if x + 1 < self.level.w && is_open((x + 1, y), (x + 1, y + 1)) { REACH } else { 0.0 });
            (to > from).then(|| Area::new(left + from, top + TILE - up, to - from, up + BESIDE))
        });
        [beside, under]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::art::ART;
    use crate::game::blocks::{lone_blocks, without};
    use crate::game::every_level;

    /// Every level there is, as its ground is drawn.
    fn grounds() -> Vec<Level> {
        every_level().iter().map(|l| without(l, &lone_blocks(l))).collect()
    }

    fn level(biome: &str, rows: &str) -> Level {
        Level::parse("01", &format!("name x\nbiome {biome}\nsize 40 20\n{rows}")).unwrap()
    }

    fn cells(l: &Level) -> impl Iterator<Item = (i32, i32)> + use<> {
        let (w, h) = (l.w, l.h);
        (0..w).flat_map(move |x| (0..h).map(move |y| (x, y)))
    }

    /// What there is to see of a tile, whether or not it had to be made.
    fn look(j: &Joins, x: i32, y: i32) -> Box<Pixels> {
        let Some(m) = material(j, x, y) else { return Box::new([[0; 4]; SIDE * SIDE]) };
        let spot = j.spot(x, y, m);
        j.draw(&spot).unwrap_or_else(|| j.plain(&spot))
    }

    /// What there was to see of it before.
    fn plain(j: &Joins, x: i32, y: i32) -> Box<Pixels> {
        j.plain(&j.spot(x, y, material(j, x, y).unwrap()))
    }

    fn material(j: &Joins, x: i32, y: i32) -> Option<Material> {
        j.level.cell(x, y).map(|c| c.material)
    }

    /// The tiles that are looked at any closer, and what they are made of.
    fn closer<'a>(j: &'a Joins) -> impl Iterator<Item = (i32, i32, Material)> + use<'a> {
        cells(j.level).filter_map(|(x, y)| Some((x, y, material(j, x, y)?))).filter(|(x, y, m)| j.may_differ(*x, *y, *m))
    }

    fn strips(j: &Joins) -> Vec<Area> {
        cells(j.level).flat_map(|(x, y)| j.gaps(x, y)).flatten().collect()
    }

    /// One is put in place of the other pixel by pixel, so they have to be the same shape.
    #[test]
    fn rock_and_wood_have_the_same_outline() {
        for b in &BIOMES {
            let [rock, wood] = ["rock", "wood"].map(|m| ART.get(&format!("biomes/{}/terrain_{m}", b.key)));
            for (x, y) in (0..320).flat_map(|y| (0..256).map(move |x| (x * 2, y * 2))) {
                assert_eq!(ART.alpha(&rock, x, y), ART.alpha(&wood, x, y), "{} at {x}, {y}", b.key);
            }
        }
    }

    /// Tiles with the same number share a picture, so nothing it goes by may be left out of that.
    #[test]
    fn a_number_says_all_there_is_to_know() {
        let (mut seen, mut tiles) = (HashMap::new(), 0);
        for l in grounds() {
            let j = Joins::new(&l, &ART);
            for (x, y, m) in closer(&j) {
                let spot = j.spot(x, y, m);
                assert_eq!(*seen.entry(j.number(x, y, m)).or_insert((j.biome, spot)), (j.biome, spot), "level {} at {x}, {y}", l.id);
                tiles += 1;
            }
        }
        assert!(tiles > 1000 && seen.len() * 2 < tiles, "{} kinds of {tiles} tiles", seen.len());
    }

    /// Whatever grows on the ground or hangs from it stays, and so does the shape of all but the ends of rainbows and the
    /// walls under slopes, which were not right.
    #[test]
    fn only_the_ground_itself_changes() {
        let (mut seen, mut made) = (std::collections::HashSet::new(), 0);
        for l in grounds() {
            let j = Joins::new(&l, &ART);
            for (x, y, m) in closer(&j) {
                let spot = j.spot(x, y, m);
                let bow = spot.around.iter().flatten().any(|c| c.material == Material::Rainbow);
                if bow || spot.is_sloping() || !seen.insert(j.number(x, y, m)) {
                    continue;
                }
                let Some(now) = j.draw(&spot) else { continue };
                for ((a, b), at) in now.iter().zip(j.plain(&spot).iter()).zip(all_pixels()) {
                    assert!(a[3] == b[3] && (a == b || j.is_ground(spot.ids(at.1).0, at)), "level {} at {x}, {y}: pixel {at:?}", l.id);
                }
                made += 1;
            }
        }
        assert!(made > 100, "only {made}");
    }

    /// Most tiles are passed over at a glance, so nothing that would change may be among those.
    #[test]
    fn what_is_passed_over_would_not_have_changed() {
        let mut seen = std::collections::HashSet::new();
        for l in grounds() {
            let j = Joins::new(&l, &ART);
            for (x, y) in cells(&l) {
                let Some(m) = material(&j, x, y).filter(|m| !j.may_differ(x, y, *m)) else { continue };
                assert!(!j.is_inside(x, y, m) || l.tile_id(x, y) as u16 == INSIDE && l.hem_id(x, y).is_none(), "level {} at {x}, {y}", l.id);
                if m != Material::Pool && seen.insert(j.number(x, y, m)) {
                    assert!(j.draw(&j.spot(x, y, m)).is_none(), "level {} at {x}, {y}", l.id);
                }
            }
        }
        assert!(seen.len() > 300, "only {}", seen.len());
    }

    #[test]
    fn ground_of_one_kind_is_left_alone() {
        for rows in ["rock 0 10 40 10", "wood 0 10 40 10", "rock 0 10 40 10\nbedrock 5 10 9 5", "rock 0 10 40 10\npool 5 10 4 3", "up45 5 10 3\nrock 8 7 32 3\nrock 0 10 40 10"] {
            for b in ["pinelight", "carnival"] {
                let l = level(b, rows);
                let mut j = Joins::new(&l, &ART);
                for (x, y) in cells(&l) {
                    assert!(j.picture(x, y).is_none(), "{b}, {rows}: {x}, {y}");
                }
                assert_eq!(strips(&j), []);
            }
        }
    }

    /// The line between rock and wood is not straight where the wood grew there, and is where somebody built it.
    #[test]
    fn stones_or_a_trim_lie_between_rock_and_wood() {
        let rows = "rock 0 5 20 15\nwood 20 5 20 15";
        for (biome, stones) in [("pinelight", true), ("dawnspire", false)] {
            let l = level(biome, rows);
            let j = Joins::new(&l, &ART);
            let wood_in = |x: i32| {
                (7..19).flat_map(|y| look(&j, x, y).into_iter().zip(*plain(&j, x, y))).filter(|(a, b)| a != b).count()
            };
            let (left, right) = (wood_in(19), wood_in(20));
            assert!(left > 100 && right > 100, "{biome}: {left} and {right} pixels");
            assert_eq!((wood_in(18), wood_in(21)), (0, 0), "{biome}: it stays near the line");
            // Four tiles on it is the same again, and before that it is not.
            let same = |a: i32, b: i32| look(&j, 20, a) == look(&j, 20, b);
            assert!(same(8, 12));
            assert_eq!(same(8, 9), !stones, "{biome}");
        }
    }

    /// No daylight shows where rubber or cloud touches the ground.
    #[test]
    fn there_is_no_sky_beside_rubber_and_cloud() {
        let mut edges = 0;
        for l in grounds() {
            let j = Joins::new(&l, &ART);
            let soft = |x: i32, y: i32| l.cell(x, y).map(|c| Some(c.material).filter(|m| m.is_soft()));
            let gaps = |x: i32, y: i32| (x - 1..=x).flat_map(|x| (y - 1..=y + 1).map(move |y| (x, y))).flat_map(|(x, y)| j.gaps(x, y)).flatten().collect::<Vec<_>>();
            for (x, y) in cells(&l).filter(|(x, y)| l.cell(*x, *y).is_some()) {
                for (dx, dy) in [(1, 0), (0, 1)] {
                    let (ox, oy) = (x + dx, y + dy);
                    // With ground at both ends of the edge as well, and none of it a slope.
                    let all = (-1..=1).all(|k| {
                        let (kx, ky) = (k * dy, k * dx);
                        [(x + kx, y + ky), (ox + kx, oy + ky)].iter().all(|(x, y)| l.cell(*x, *y).is_some_and(|c| c.slope.is_none()))
                    });
                    if !all || soft(x, y) == soft(ox, oy) {
                        continue;
                    }
                    edges += 1;
                    for (cx, cy, far) in [(x, y, true), (ox, oy, false)] {
                        let (tile, gaps) = (look(&j, cx, cy), gaps(cx, cy));
                        // What hangs from a ceiling leaves more sky than that.
                        let reach = if dy == 1 && far && soft(x, y) == Some(None) { 13 } else { 4 };
                        for (across, deep) in (0..T).flat_map(|a| (0..reach).map(move |d| (a, d))) {
                            let d = if far { T - 1 - deep } else { deep };
                            let (i, down) = if dx == 1 { (d, across) } else { (across, d) };
                            let (px, py) = ((cx * T + i) as f32 * 2.0 + 1.0, (cy * T + down) as f32 * 2.0 + 1.0);
                            let covered = tile[(down * T + i) as usize][3] > 0 || gaps.iter().any(|g| g.has(px, py));
                            assert!(covered, "level {} at {cx}, {cy}: pixel {i}, {down}", l.id);
                        }
                    }
                }
            }
        }
        assert!(edges > 500, "only {edges}");
    }

    /// Nor in the corners, with ground of every kind on three sides of a block of rubber or cloud.
    #[test]
    fn there_is_no_sky_in_corners_either() {
        for (biome, inside) in BIOMES.iter().flat_map(|b| [(b.key, "rubber"), (b.key, "cloud")]) {
            for outside in ["rock", "wood", "bedrock", "rainbow"] {
                let l = level(biome, &format!("{outside} 5 5 9 9\n{inside} 8 8 3 3"));
                let j = Joins::new(&l, &ART);
                let gaps = strips(&j);
                for (cx, cy) in [(8, 8), (11, 8), (8, 11), (11, 11)] {
                    for (i, down) in (-5..5).flat_map(|i| (-5..5).map(move |d| (cx * T + i, cy * T + d))) {
                        let tile = look(&j, i.div_euclid(T), down.div_euclid(T));
                        let covered = tile[(down.rem_euclid(T) * T + i.rem_euclid(T)) as usize][3] > 0;
                        let at = (i as f32 * 2.0 + 1.0, down as f32 * 2.0 + 1.0);
                        assert!(covered || gaps.iter().any(|g| g.has(at.0, at.1)), "{biome}, {inside} in {outside}: {at:?}");
                    }
                }
            }
        }
    }

    /// The strips behind them never stick out into the open air.
    #[test]
    fn nothing_shows_past_the_ends_of_rubber() {
        let l = level("carnival", "rock 0 10 40 10\nrubber 10 5 3 5\nrock 13 5 4 5");
        let gaps = strips(&Joins::new(&l, &ART));
        assert_eq!(gaps.len(), 5 + 3, "to its right and under it");
        for g in gaps {
            assert!(g.y >= 5.0 * TILE + REACH && g.x >= 10.0 * TILE + REACH, "{g:?}");
        }
        // Side by side in the air, with something hanging from the rock.
        let l = level("pinelight", "rock 0 18 40 2\nrubber 10 5 3 5\nrock 13 5 4 5");
        let j = Joins::new(&l, &ART);
        let gaps = strips(&j);
        assert_eq!(gaps.len(), 5);
        // Rock covers all of it that is on its side, but for the uneven edge.
        let foot = look(&j, 13, 9);
        for g in gaps.iter().filter(|g| g.y >= 9.0 * TILE) {
            let last = ((g.y + g.h - 9.0 * TILE) / 2.0) as i32;
            assert!((0..last).all(|down| (3..8).any(|i| foot[(down * T + i) as usize][3] > 0)), "it ends at {last}");
        }
        // Slopes get thinner and thinner, and the strips under them end before they do.
        for (slope, long) in [("up45 10 10 3", 1.0), ("down45 10 7 3", -1.0), ("up26 10 10 3", 2.0), ("down26 10 7 3", -2.0)] {
            let l = level("carnival", &format!("rock 0 10 40 10\n{slope} rubber"));
            let wide = 3.0 * f32::abs(long);
            for g in strips(&Joins::new(&l, &ART)) {
                let foot = if long > 0.0 { g.x - 10.0 * TILE } else { (10.0 + wide) * TILE - g.x - g.w };
                assert!(g.y >= 10.0 * TILE - foot / long.abs(), "{slope}: {g:?}");
            }
        }
    }

    /// In the builder a rainbow can be put anywhere, and there it lies on the rock of that place.
    #[test]
    fn a_rainbow_lies_on_the_rock_of_the_place() {
        for b in &BIOMES {
            let l = level(b.key, "rock 0 10 40 10\nrainbow 10 10 8 10");
            let j = Joins::new(&l, &ART);
            for (x, y) in [(10, 12), (13, 12), (17, 15)] {
                assert!(look(&j, x, y) == look(&j, x - 8, y), "{}: {x}, {y}", b.key);
            }
            let top = look(&j, 13, 10);
            assert!((T..T * 2).all(|i| top[i as usize][0] > 200), "{}: it is still red on top", b.key);
        }
    }

    #[test]
    fn a_rainbow_leaves_nothing_of_itself_in_corners() {
        let l = level("rainbow", "rock 0 10 40 10\nrainbow 5 5 5 15\nrainbow 20 10 5 10");
        let mut j = Joins::new(&l, &ART);
        for (x, i) in [(5, 0..8), (9, T - 8..T)] {
            let (now, rock) = (look(&j, x, 10), plain(&j, if x == 5 { 4 } else { 10 }, 10));
            // The snow goes on to where the wall begins, and the corner is white and not red.
            let top = |p: &Pixels| i.clone().filter(|i| { let c = p[(3 * T + i) as usize]; c[0] > 200 && c[1] > 200 && c[2] > 200 }).count();
            assert!(top(&now) >= 4 && top(&rock) == 8, "{} at {x}", top(&now));
        }
        // On the flat, what grows beside it is rounded off, with the rainbow behind it. The rainbow itself is as long as ever.
        for (x, i) in [(19, T - 1), (25, 0)] {
            let now = look(&j, x, 10);
            assert!(now[(T + i) as usize][0] > 200 && now[(T + i) as usize][1] < 150, "at {x}: {:?}", now[(T + i) as usize]);
        }
        for x in 20..25 {
            assert!(j.picture(x, 10).is_none());
        }
    }

    /// Rubber and cloud have an edge all the way round, also where they slope.
    #[test]
    fn slopes_of_rubber_have_a_whole_frame() {
        let l = level("carnival", "rock 0 10 40 10\nrock 13 7 9 3\nup45 10 10 3 rubber");
        let j = Joins::new(&l, &ART);
        let edge = |x: i32, y: i32, i: i32| look(&j, x, y)[((T - 6) * T + i) as usize];
        // The column at the right is one line from the top to the foot.
        assert!((7..9).all(|y| edge(12, y, T - 4) == edge(12, 9, T - 4)));
        assert_ne!(edge(12, 7, T - 4), plain(&j, 12, 7)[((T - 6) * T + T - 4) as usize]);
    }
}
