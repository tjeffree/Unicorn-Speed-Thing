//! Levels: the `.lvl` text format, the tile shapes it describes, and which tile picture goes where.
//!
//! Coordinates in `.lvl` files are tiles (64 px). A "floor row" y means the surface you stand on is
//! the top edge of row y. See `docs/LEVELS.md` for the commands.

use super::{FIRST_RULES, HEARTS, MOST_HEARTS, RULES, V2};
use super::collide::{Poly, Rect};
use super::mods::Mods;

pub const TILE: f64 = 64.0;
/// No number in a level is bigger than this, either way.
const FARTHEST: f64 = 10_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Material {
    Rock,
    Wood,
    Pool,
    /// A launch keeps its direction on this, up hill and down.
    Rainbow,
    /// Throws back whatever runs into it. The horn does not stick to it.
    Rubber,
    /// Rock in every way but one: nobody can blink through it.
    Bedrock,
    /// Soft ground. The horn sticks in it on landing, and a launch along it or straight up follows.
    Cloud,
}

impl Material {
    /// Whether it has edges of its own, and so has the ground it stands on.
    pub fn is_soft(self) -> bool {
        matches!(self, Material::Rubber | Material::Cloud)
    }
}

/// The names of what a slope can be made of, as levels spell them.
fn slope_material(word: &str) -> Result<Material, String> {
    Ok(match word {
        "rock" => Material::Rock,
        "wood" => Material::Wood,
        "rainbow" => Material::Rainbow,
        "rubber" => Material::Rubber,
        "bedrock" => Material::Bedrock,
        "cloud" => Material::Cloud,
        _ => return Err("slopes are rock, wood, rainbow, rubber, bedrock or cloud".into()),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slope {
    Up45,
    Down45,
    /// Lower and upper halves of a 26 degree slope, two tiles wide.
    Up26A,
    Up26B,
    Down26A,
    Down26B,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub material: Material,
    pub slope: Option<Slope>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blow {
    Right,
    Left,
    Up,
}

#[derive(Debug, Clone)]
pub struct Wind {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub blow: Blow,
    /// Run speed multiplier with the wind, or gravity multiplier inside an updraft.
    pub strength: f64,
}

impl Wind {
    /// Whether it blows at a spot, in tiles.
    pub fn covers(&self, at: V2) -> bool {
        at.x >= self.x as f64 && at.x < (self.x + self.w) as f64 && at.y >= self.y as f64 && at.y < (self.y + self.h) as f64
    }
}

#[derive(Debug, Clone)]
pub struct Prop {
    pub name: String,
    pub x: f64,
    pub y: i32,
    pub flip: bool,
}

/// A cannon: the tile it is in, and the way it points in degrees. 0 is right and 90 is up.
#[derive(Debug, Clone, Copy)]
pub struct Cannon {
    pub x: i32,
    pub y: i32,
    pub angle: f64,
    /// How long the marker takes from one end of the bar to the other. With 0 there is no bar, and it fires by itself.
    pub seconds: f64,
    /// A gold one fires further.
    pub gold: bool,
}

/// A lantern to swing from: the tile it is in, how many tiles away it catches, and whether it is a gold one, which goes
/// right round.
#[derive(Debug, Clone, Copy)]
pub struct Trapeze {
    pub x: f64,
    pub y: f64,
    pub rope: f64,
    pub gold: bool,
}

/// Paper on a frame, which gives way to this much speed.
#[derive(Debug, Clone, Copy)]
pub struct Paper {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub speed: f64,
}

/// Air before and behind a panel one tile deep: it is as thin as it looks.
const PAPER_INSET: f64 = 22.0;

impl Paper {
    /// More than a plain launch gets through, so it is gold.
    pub fn is_gold(&self) -> bool {
        self.speed > 1200.0
    }

    /// Its place in the middle of its tiles. [`Level::paper_rect`] knows where it really is.
    fn rect(&self) -> Rect {
        let [x, y, w, h] = [self.x, self.y, self.w, self.h].map(|v| v as f64 * TILE);
        let (dx, dy) = (if self.w == 1 { PAPER_INSET } else { 0.0 }, if self.h == 1 && self.w > 1 { PAPER_INSET } else { 0.0 });
        Rect::new(x + dx, y + dy, w - 2.0 * dx, h - 2.0 * dy)
    }
}

/// A spring on a wall, that throws sideways: the column it is in, its highest row, how many tiles long it is, and
/// whether it throws to the left. The wall is behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kicker {
    pub x: i32,
    pub y: i32,
    pub h: i32,
    pub left: bool,
}

/// A wire to slide along by the horn, between the middles of two tiles. A gold one pulls whoever is on it from the first
/// to the second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wire {
    pub from: (f64, f64),
    pub to: (f64, f64),
    pub gold: bool,
}

/// A block that is only there by day, or only by night. Every blink turns one into the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wink {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub night: bool,
}

/// Water to run on: its left column, the row whose top is the surface, and how wide and deep it is. Whoever is slow goes
/// under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Water {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Water {
    pub fn rect(&self) -> Rect {
        let [x, y, w, h] = [self.x, self.y, self.w, self.h].map(|v| v as f64 * TILE);
        Rect::new(x, y, w, h)
    }
}

/// What comes after the unicorn: which way it goes, how many tiles a second, and the column or row its edge starts at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dark {
    pub way: Blow,
    pub speed: f64,
    pub from: f64,
    /// It is a wave as high as a house. To the rules that is all the same.
    pub wave: bool,
}

/// The dark starts this many tiles behind the unicorn, if a level does not say.
const DARK_BEHIND: f64 = 12.0;
/// The hunter has to remember which of them it has.
pub const MOST_FIREFLIES: usize = 7;

/// How the plants of a level made in the builder are scattered: which way they fell, and how thick they stand, 1 being
/// as usual.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scatter {
    pub seed: u32,
    pub lush: f64,
}

/// How a waypoint wants to be reached. Only the test bots use these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Walk,
    BlinkUp,
    BlinkDown,
    Climb,
    Leap,
    Spring,
    /// Touch the bell that is over this spot, or in the way.
    Ring,
}

#[derive(Debug, Clone, Default)]
pub struct Level {
    pub id: String,
    pub name: String,
    pub biome: String,
    pub tags: Vec<String>,
    pub w: i32,
    pub h: i32,
    cells: Vec<Option<Cell>>,
    pub spawn: (i32, i32),
    pub goal: (i32, i32),
    /// x, floor row, length.
    pub brambles: Vec<(i32, i32, i32)>,
    pub hints: Vec<(i32, i32, String)>,
    pub arrows: Vec<(i32, i32, String)>,
    pub props: Vec<Prop>,
    /// Low ceilings that are meant to be there.
    pub boosts: Vec<(i32, i32, i32, i32)>,
    pub ways: Vec<(f64, i32, How)>,
    pub fast: Vec<String>,
    pub winds: Vec<Wind>,
    /// x, floor row, height thrown in tiles.
    pub springs: Vec<(i32, i32, f64)>,
    /// x, floor row, length, offset in 60ths of a second.
    pub anemones: Vec<(i32, i32, i32, i32)>,
    pub crumbles: Vec<(i32, i32, i32)>,
    /// x, row under the ceiling, distance that sets it off in tiles.
    pub shards: Vec<(i32, i32, f64)>,
    pub sparkles: Vec<(f64, f64)>,
    pub speeds: Vec<(f64, f64)>,
    /// x, y, scale.
    pub eyes: Vec<(f64, f64, f64)>,
    /// Blocks, by tile.
    pub bells: Vec<(i32, i32)>,
    /// Platforms that are only there while a bell rings: x, floor row, length.
    pub chimes: Vec<(i32, i32, i32)>,
    pub swings: Vec<Trapeze>,
    /// x, y, tiles thrown.
    pub balloons: Vec<(f64, f64, f64)>,
    pub cannons: Vec<Cannon>,
    pub papers: Vec<Paper>,
    pub kickers: Vec<Kicker>,
    pub wires: Vec<Wire>,
    pub winks: Vec<Wink>,
    /// The goal is shut until all of these have been touched.
    pub fireflies: Vec<(f64, f64)>,
    pub dark: Option<Dark>,
    pub waters: Vec<Water>,
    /// Who made it, if it says.
    pub by: String,
    /// How its plants are scattered. The game's own levels do not say, and theirs stay where they have always been.
    pub scatter: Option<Scatter>,
    /// The version of the rules it is played by: see [`super::RULES`].
    pub rules: u32,
    /// The hearts whoever made it gives everybody, which is how hard it is. See [`Level::terms`].
    pub hearts: i32,
    /// That somebody has finished it: in how many ticks, and the id the level had then. The run itself is the fast line.
    pub finished: Option<(u32, String)>,
    /// A number that changes if anything about the level does, so old recordings can be told apart.
    pub mark: u64,
}

/// Which sides of a tile are open, and which inner corners are notched.
pub const TOP: u8 = 1;
pub const RIGHT: u8 = 2;
pub const BOTTOM: u8 = 4;
pub const LEFT: u8 = 8;
const TL: u8 = 16;
const TR: u8 = 32;
const BL: u8 = 64;
const BR: u8 = 128;

/// Open sides and notches to the tile's place in the 8-wide terrain sheet.
#[rustfmt::skip]
const SHAPES: [(u8, u8); 47] = [
    (0, 9), (BL, 5), (BL | BR, 21), (BR, 4), (TL, 13), (TL | BL, 41), (TL | BR, 47), (TL | TR, 20),
    (TL | TR | BL, 52), (TL | TR | BL | BR, 36), (TL | TR | BR, 53), (TR, 12), (TR | BL, 46), (TR | BR, 40),
    (TL | BL | BR, 56), (TR | BL | BR, 57),
    (BOTTOM, 17), (BOTTOM | TL, 49), (BOTTOM | TL | TR, 35), (BOTTOM | TR, 48), (BOTTOM | LEFT, 16),
    (BOTTOM | LEFT | TR, 37),
    (LEFT, 8), (LEFT | BR, 22), (LEFT | TR, 44), (LEFT | TR | BR, 42), (RIGHT, 10), (RIGHT | BL, 23),
    (RIGHT | TL, 45), (RIGHT | TL | BL, 43),
    (RIGHT | BOTTOM, 18), (RIGHT | BOTTOM | TL, 38), (RIGHT | BOTTOM | LEFT, 19), (RIGHT | LEFT, 11),
    (TOP, 1), (TOP | BL, 30), (TOP | BL | BR, 28), (TOP | BR, 31), (TOP | BOTTOM, 25), (TOP | LEFT, 0),
    (TOP | LEFT | BR, 33),
    (TOP | RIGHT, 2), (TOP | RIGHT | BL, 34), (TOP | RIGHT | BOTTOM, 26), (TOP | BOTTOM | LEFT, 24),
    (TOP | RIGHT | BOTTOM | LEFT, 6), (TOP | RIGHT | LEFT, 3),
];

/// The place in a sheet of the tile with just these sides open and corners notched, which there has to be.
pub const fn place(open: u8) -> u8 {
    let mut i = 0;
    while SHAPES[i].0 != open {
        i += 1;
    }
    SHAPES[i].1
}

impl Slope {
    /// Pictures for the slope tile itself and for the tile under it.
    fn tiles(self) -> (u8, u8) {
        match self {
            Slope::Up45 => (64, 65),
            Slope::Down45 => (66, 67),
            Slope::Up26A => (72, 74),
            Slope::Up26B => (73, 75),
            Slope::Down26A => (76, 78),
            Slope::Down26B => (77, 79),
        }
    }

    /// Distance from the tile's top to the surface at its left and right edges.
    pub fn tops(self) -> (f64, f64) {
        match self {
            Slope::Up45 => (64.0, 0.0),
            Slope::Down45 => (0.0, 64.0),
            Slope::Up26A => (64.0, 32.0),
            Slope::Up26B => (32.0, 0.0),
            Slope::Down26A => (0.0, 32.0),
            Slope::Down26B => (32.0, 64.0),
        }
    }
}

/// The solid part of a tile, as distances from its top edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Profile {
    pub left: f64,
    pub right: f64,
    pub bottom: f64,
}

/// A level's short name, from its file's: `08b_borrowed_starlight.lvl` is 08b.
pub fn id_of(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file).split('_').next().unwrap_or(file)
}

/// A level's short name as people type it: 7 is 07, 8b is 08b, c7 is c07, s7 is s07 and w7 is w07.
pub fn two_digits(id: &str) -> String {
    for set in ["c", "s", "w"] {
        if let Some(n) = id.strip_prefix(set) {
            return format!("{set}{}", two_digits(n));
        }
    }
    let digits = id.trim_end_matches(char::is_alphabetic).len();
    if digits < 2 { format!("0{id}") } else { id.into() }
}

impl Level {
    pub fn parse(id: &str, text: &str) -> Result<Self, String> {
        let mut level = Level { id: id.into(), rules: RULES, hearts: HEARTS, mark: 0xcbf2_9ce4_8422_2325, ..Default::default() };
        let mut fast = false;
        for (n, raw) in text.lines().enumerate() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if !fast && !["hint", "way", "finished"].iter().any(|w| line.starts_with(w)) {
                // FNV-1a.
                level.mark = line.bytes().chain([10]).fold(level.mark, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
            }
            if line == "[fast]" {
                fast = true;
            } else if fast {
                level.fast.push(line.into());
            } else {
                let (op, rest) = line.split_once(' ').unwrap_or((line, ""));
                level.command(op, rest.trim()).map_err(|e| format!("level {id}, line {}: '{line}': {e}", n + 1))?;
            }
        }
        if level.w == 0 {
            return Err(format!("level {id}: no size"));
        }
        Ok(level)
    }

    fn command(&mut self, op: &str, rest: &str) -> Result<(), String> {
        let a: Vec<&str> = rest.split_whitespace().collect();
        let text = |i: usize| a.get(i).copied().ok_or_else(|| "something is missing".to_string());
        // Levels are passed around, so nothing in one may be so big that it takes for ever, nor be no number at all.
        let sensible = |v: f64| if v.abs() <= FARTHEST { Ok(()) } else { Err("that number is not sensible".to_string()) };
        let int = |i: usize| text(i)?.parse::<i32>().map_err(|e| e.to_string()).and_then(|v| sensible(v as f64).map(|()| v));
        let num = |i: usize| text(i)?.parse::<f64>().map_err(|e| e.to_string()).and_then(|v| sensible(v).map(|()| v));
        let num_or = |i: usize, d: f64| if a.len() > i { num(i) } else { Ok(d) };
        match op {
            "name" => self.name = rest.into(),
            "biome" => self.biome = rest.into(),
            "by" => self.by = rest.into(),
            "finished" => {
                let whole = |i: usize| text(i)?.parse::<u32>().map_err(|e| e.to_string());
                self.finished = Some((whole(0)?, text(1)?.chars().take(40).collect()));
            }
            "rules" => {
                self.rules = text(0)?.parse().map_err(|_| "a version is a whole number")?;
                if self.rules > RULES {
                    return Err("it was made with a newer version of the game".into());
                }
                if self.rules < FIRST_RULES {
                    return Err("there are no levels that old".into());
                }
            }
            "hearts" => {
                self.hearts = int(0)?;
                if !(1..=MOST_HEARTS).contains(&self.hearts) {
                    return Err(format!("there are 1 to {MOST_HEARTS} hearts"));
                }
            }
            "scatter" => {
                let seed = text(0)?.parse().map_err(|_| "a seed is a whole number")?;
                self.scatter = Some(Scatter { seed, lush: num_or(1, 1.0)?.clamp(0.0, 4.0) });
            }
            "tags" => self.tags = a.iter().map(|s| s.to_string()).collect(),
            "size" => {
                (self.w, self.h) = (int(0)?, int(1)?);
                if !(1..=4096).contains(&self.w) || !(1..=4096).contains(&self.h) {
                    return Err("that size is not sensible".into());
                }
                self.cells = vec![None; (self.w * self.h) as usize];
            }
            "spawn" => self.spawn = (int(0)?, int(1)?),
            "goal" => self.goal = (int(0)?, int(1)?),
            "rock" => self.fill(int(0)?, int(1)?, int(2)?, int(3)?, Material::Rock)?,
            "wood" => self.fill(int(0)?, int(1)?, int(2)?, int(3)?, Material::Wood)?,
            "pool" => self.fill(int(0)?, int(1)?, int(2)?, int(3)?, Material::Pool)?,
            "rainbow" => self.fill(int(0)?, int(1)?, int(2)?, int(3)?, Material::Rainbow)?,
            "rubber" => self.fill(int(0)?, int(1)?, int(2)?, int(3)?, Material::Rubber)?,
            "bedrock" => self.fill(int(0)?, int(1)?, int(2)?, int(3)?, Material::Bedrock)?,
            "cloud" => self.fill(int(0)?, int(1)?, int(2)?, int(3)?, Material::Cloud)?,
            "cut" => self.cut(int(0)?, int(1)?, int(2)?, int(3)?),
            "up26" | "down26" | "up45" | "down45" => {
                let material = slope_material(a.get(3).copied().unwrap_or("rock"))?;
                // Solid all the way down, unless it says how thick.
                let thick = if a.len() > 4 { int(4)? } else { self.h };
                self.slope(op, int(0)?, int(1)?, int(2)?, material, thick)?;
            }
            // One half of a gentle slope by itself, with nothing under it.
            "half" => {
                let slope = match text(2)? {
                    "up26a" => Slope::Up26A,
                    "up26b" => Slope::Up26B,
                    "down26a" => Slope::Down26A,
                    "down26b" => Slope::Down26B,
                    _ => return Err("halves are up26a, up26b, down26a and down26b".into()),
                };
                let material = slope_material(text(3)?)?;
                self.put(int(0)?, int(1)?, Cell { material, slope: Some(slope) })?;
            }
            "bramble" => self.brambles.push((int(0)?, int(1)?, int(2)?)),
            "hint" => {
                let text = rest.splitn(3, ' ').nth(2).ok_or("no text")?;
                self.hints.push((int(0)?, int(1)?, text.replace("\\n", "\n")));
            }
            "arrow" => self.arrows.push((int(0)?, int(1)?, text(2)?.into())),
            "prop" => {
                let flip = a[3.min(a.len())..].contains(&"flip");
                self.props.push(Prop { name: text(0)?.into(), x: num(1)?, y: int(2)?, flip });
            }
            "boost" => self.boosts.push((int(0)?, int(1)?, int(2)?, int(3)?)),
            "way" => {
                let how = match a.get(2).copied() {
                    None => How::Walk,
                    Some("blinkup") => How::BlinkUp,
                    Some("blinkdown") => How::BlinkDown,
                    Some("climb") => How::Climb,
                    Some("leap") => How::Leap,
                    Some("spring") => How::Spring,
                    Some("ring") => How::Ring,
                    Some(_) => return Err("unknown waypoint action".into()),
                };
                self.ways.push((num(0)?, int(1)?, how));
            }
            "wind" => {
                let blow = match text(4)? {
                    "right" => Blow::Right,
                    "left" => Blow::Left,
                    "up" => Blow::Up,
                    _ => return Err("wind blows right, left or up".into()),
                };
                let strength = num_or(5, if blow == Blow::Up { -0.35 } else { 1.6 })?;
                self.winds.push(Wind { x: int(0)?, y: int(1)?, w: int(2)?, h: int(3)?, blow, strength });
            }
            "spring" => self.springs.push((int(0)?, int(1)?, num_or(2, 5.0)?)),
            "anemone" => {
                let offset = if a.len() > 3 { int(3)? } else { 0 };
                self.anemones.push((int(0)?, int(1)?, int(2)?, offset));
            }
            "crumble" => self.crumbles.push((int(0)?, int(1)?, int(2)?)),
            "shard" => self.shards.push((int(0)?, int(1)?, num_or(2, 4.0)?)),
            "sparkle" => self.sparkles.push((num(0)?, num(1)?)),
            "speed" => self.speeds.push((num(0)?, num(1)?)),
            "bell" => self.bells.push((int(0)?, int(1)?)),
            "chime" => self.chimes.push((int(0)?, int(1)?, int(2)?)),
            "swing" => {
                let gold = match a.get(3) {
                    None => false,
                    Some(w) if *w == "gold" => true,
                    _ => return Err("a lantern is gold or it is not".into()),
                };
                self.swings.push(Trapeze { x: num(0)?, y: num(1)?, rope: num_or(2, 5.0)?, gold });
            }
            "balloon" => self.balloons.push((num(0)?, num(1)?, num_or(2, 3.0)?)),
            "cannon" => {
                let gold = match a.get(4) {
                    None => false,
                    Some(w) if *w == "gold" => true,
                    _ => return Err("a cannon is gold or it is not".into()),
                };
                self.cannons.push(Cannon { x: int(0)?, y: int(1)?, angle: num(2)?, seconds: num_or(3, 0.0)?, gold });
            }
            "paper" => self.papers.push(Paper { x: int(0)?, y: int(1)?, w: int(2)?, h: int(3)?, speed: num_or(4, 1000.0)? }),
            "eye" => self.eyes.push((num(0)?, num(1)?, num_or(2, 1.0)?)),
            "kicker" => {
                let left = match text(2)? {
                    "right" => false,
                    "left" => true,
                    _ => return Err("a kicker throws right or left".into()),
                };
                let h = if a.len() > 3 { int(3)? } else { 2 };
                if h < 1 {
                    return Err("a kicker is a tile long at the least".into());
                }
                self.kickers.push(Kicker { x: int(0)?, y: int(1)?, h, left });
            }
            "wire" => {
                let gold = match a.get(4) {
                    None => false,
                    Some(w) if *w == "gold" => true,
                    _ => return Err("a wire is gold or it is not".into()),
                };
                let w = Wire { from: (num(0)?, num(1)?), to: (num(2)?, num(3)?), gold };
                if V2::new(w.to.0 - w.from.0, w.to.1 - w.from.1).length() < 1.0 {
                    return Err("a wire is a tile long at the least".into());
                }
                self.wires.push(w);
            }
            "day" | "night" => {
                let w = Wink { x: int(0)?, y: int(1)?, w: int(2)?, h: int(3)?, night: op == "night" };
                if w.w < 1 || w.h < 1 {
                    return Err("a block is a tile big at the least".into());
                }
                self.winks.push(w);
            }
            "water" => {
                let w = Water { x: int(0)?, y: int(1)?, w: int(2)?, h: int(3)? };
                if w.w < 1 || w.h < 1 {
                    return Err("water is a tile wide and deep at the least".into());
                }
                self.waters.push(w);
            }
            "firefly" => self.fireflies.push((num(0)?, num(1)?)),
            "dark" | "tide" => {
                let way = match text(0)? {
                    "right" => Blow::Right,
                    "left" => Blow::Left,
                    "up" => Blow::Up,
                    _ => return Err("the dark goes right, left or up".into()),
                };
                let behind = match way {
                    Blow::Right => self.spawn.0 as f64 - DARK_BEHIND,
                    Blow::Left => self.spawn.0 as f64 + DARK_BEHIND,
                    Blow::Up => self.spawn.1 as f64 + DARK_BEHIND,
                };
                self.dark = Some(Dark { way, speed: num(1)?, from: num_or(2, behind)?, wave: op == "tide" });
            }
            _ => return Err("unknown command".into()),
        }
        Ok(())
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && x < self.w && y < self.h).then(|| (y * self.w + x) as usize)
    }

    fn put(&mut self, x: i32, y: i32, cell: Cell) -> Result<(), String> {
        let i = self.index(x, y).ok_or_else(|| format!("tile {x},{y} is outside the level"))?;
        self.cells[i] = Some(cell);
        Ok(())
    }

    pub fn cut(&mut self, x: i32, y: i32, w: i32, h: i32) {
        for j in y.max(0)..(y + h).min(self.h) {
            for i in x.max(0)..(x + w).min(self.w) {
                if let Some(k) = self.index(i, j) {
                    self.cells[k] = None;
                }
            }
        }
    }

    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, material: Material) -> Result<(), String> {
        for j in y..y + h {
            for i in x..x + w {
                self.put(i, j, Cell { material, slope: None })?;
            }
        }
        Ok(())
    }

    fn slope(&mut self, op: &str, x: i32, y: i32, n: i32, material: Material, thick: i32) -> Result<(), String> {
        let kinds: &[Slope] = match op {
            "up45" => &[Slope::Up45],
            "down45" => &[Slope::Down45],
            "up26" => &[Slope::Up26A, Slope::Up26B],
            _ => &[Slope::Down26A, Slope::Down26B],
        };
        for i in 0..n {
            let row = if op.starts_with("up") { y - 1 - i } else { y + i };
            for (k, kind) in kinds.iter().enumerate() {
                let cx = x + i * kinds.len() as i32 + k as i32;
                self.put(cx, row, Cell { material, slope: Some(*kind) })?;
                self.fill(cx, row + 1, 1, thick.min(self.h - row - 1), material)?;
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ queries

    pub fn cell(&self, x: i32, y: i32) -> Option<Cell> {
        self.index(x, y).and_then(|i| self.cells[i])
    }

    /// All of them, row by row from the top.
    pub fn cells(&self) -> &[Option<Cell>] {
        &self.cells
    }

    /// The same, but past the edges the outermost ones carry on.
    pub fn nearest(&self, x: i32, y: i32) -> Option<Cell> {
        self.cell(x.clamp(0, self.w - 1), y.clamp(0, self.h - 1))
    }

    /// The same level, going by this version of the rules.
    pub fn by_rules(&self, rules: u32) -> Self {
        Self { rules, ..self.clone() }
    }

    /// Where a sheet of paper is. Since version 9 of the rules, one that is let into a floor reaches up to where the floor does, as
    /// it always looked. Before that it was lower, and whoever ran over it was stopped dead by the edge at the far end.
    pub fn paper_rect(&self, p: &Paper) -> Rect {
        let floor = |x: i32| self.solid(x, p.y) && self.slope_at(x, p.y).is_none() && !self.solid(x, p.y - 1);
        let let_in = self.rules >= 9 && p.w > 1 && p.h == 1 && (floor(p.x - 1) || floor(p.x + p.w));
        let mut rect = p.rect();
        if let_in {
            rect.min.y -= PAPER_INSET;
        }
        rect
    }

    pub fn cell_at(&self, p: V2) -> Option<Cell> {
        self.cell((p.x / TILE).floor() as i32, (p.y / TILE).floor() as i32)
    }

    /// Terrain at this tile, for choosing pictures. Past the sides and bottom counts as solid, past
    /// the top as open.
    pub fn solid(&self, x: i32, y: i32) -> bool {
        y >= 0 && self.cell(x.clamp(0, self.w - 1), y.min(self.h - 1)).is_some()
    }

    pub fn slope_at(&self, x: i32, y: i32) -> Option<Slope> {
        self.cell(x, y).and_then(|c| c.slope)
    }

    /// A flat tile with open space above.
    pub fn is_floor(&self, x: i32, y: i32) -> bool {
        self.cell(x, y).is_some_and(|c| c.slope.is_none() && c.material != Material::Pool) && !self.solid(x, y - 1)
    }

    /// Free tiles above floor row y, up to 12.
    pub fn headroom(&self, x: i32, y: i32) -> i32 {
        (1..=12).find(|k| self.solid(x, y - k)).map_or(12, |k| k - 1)
    }

    /// Tiles from the top of row y down to the next floor.
    pub fn drop_below(&self, x: i32, y: i32) -> Option<i32> {
        (1..self.h - y).find(|k| self.cell(x, y + k).is_some())
    }

    pub fn size_px(&self) -> V2 {
        V2::new(self.w as f64 * TILE, self.h as f64 * TILE)
    }

    pub fn spawn_px(&self) -> V2 {
        V2::new(self.spawn.0 as f64 * TILE + 10.0, self.spawn.1 as f64 * TILE - 1.0)
    }

    /// What everybody sets off with when they play it by itself: its hearts, and the usual rules however many those are.
    /// Whatever plays one of the players' own levels, or a recording of it, goes by this.
    pub fn terms(&self) -> (i32, Mods) {
        (self.hearts.max(1), Mods::default())
    }

    /// The same level, begun from somewhere else.
    pub fn begun_at(&self, spawn: (i32, i32)) -> Self {
        Self { spawn, ..self.clone() }
    }

    /// Falling below this height ends the attempt.
    pub fn kill_y(&self) -> f64 {
        self.h as f64 * TILE + 160.0
    }

    /// Open sides and notched corners of an ordinary tile.
    fn openings(&self, x: i32, y: i32) -> u8 {
        let s = |dx: i32, dy: i32| y + dy < 0 || self.solid(x + dx, y + dy) && self.apart(x + dx, y + dy) == self.apart(x, y);
        let (t, b) = (s(0, -1), s(0, 1));
        // A slope only closes off the side its tall end touches.
        let l = s(-1, 0) && matches!(self.slope_at(x - 1, y), None | Some(Slope::Up45 | Slope::Up26B));
        let r = s(1, 0) && matches!(self.slope_at(x + 1, y), None | Some(Slope::Down45 | Slope::Down26A));
        let mut o = 0;
        for (closed, bit) in [(t, TOP), (r, RIGHT), (b, BOTTOM), (l, LEFT)] {
            if !closed {
                o |= bit;
            }
        }
        for (side, end, corner, bit) in
            [(t, l, s(-1, -1), TL), (t, r, s(1, -1), TR), (b, l, s(-1, 1), BL), (b, r, s(1, 1), BR)]
        {
            if side && end && !corner {
                o |= bit;
            }
        }
        o
    }

    /// Rubber has edges of its own, and so has the ground it stands on. The same goes for cloud.
    fn apart(&self, x: i32, y: i32) -> Option<Material> {
        self.nearest(x, y).map(|c| c.material).filter(|m| m.is_soft())
    }

    /// Whether nobody can blink through this tile. Over the top of the level it goes by the top row, as [`Self::profile`]
    /// does.
    pub fn is_bedrock(&self, x: i32, y: i32) -> bool {
        self.cell(x, y.max(0)).is_some_and(|c| c.material == Material::Bedrock)
    }

    /// The slope that stands on this tile and is drawn as one with it.
    fn slope_over(&self, x: i32, y: i32) -> Option<Slope> {
        self.slope_at(x, y - 1).filter(|_| self.apart(x, y - 1) == self.apart(x, y))
    }

    /// This tile's picture: its place in the 8-wide sheet of its material.
    pub fn tile_id(&self, x: i32, y: i32) -> u8 {
        let Some(c) = self.cell(x, y) else { return 0 };
        if c.material == Material::Pool {
            return self.solid(x, y - 1) as u8;
        }
        if let Some(k) = c.slope {
            return k.tiles().0;
        }
        if let Some(k) = self.slope_over(x, y) {
            return k.tiles().1;
        }
        let o = self.openings(x, y);
        SHAPES.iter().find(|s| s.0 == o).map_or(9, |s| s.1)
    }

    /// A tile right under a slope has a picture of its own, which expects more ground below. If there is none, this is
    /// the picture whose lower half finishes it off.
    pub fn hem_id(&self, x: i32, y: i32) -> Option<u8> {
        if self.cell(x, y)?.slope.is_some() || self.slope_over(x, y).is_none() {
            return None;
        }
        let o = self.openings(x, y) & (RIGHT | BOTTOM | LEFT);
        SHAPES.iter().find(|s| s.0 == o && o & BOTTOM != 0).map(|s| s.1)
    }

    /// The solid part of a tile. Terrain that touches the top of the level carries on up for ever, so
    /// there is no running along the roof.
    pub fn profile(&self, x: i32, y: i32) -> Option<Profile> {
        let full = Profile { left: 0.0, right: 0.0, bottom: TILE };
        if y < 0 {
            return self.cell(x, 0).map(|_| full);
        }
        let c = self.cell(x, y)?;
        if c.material == Material::Pool || self.slope_at(x, y - 1).is_some() && c.slope.is_none() {
            return Some(full);
        }
        if let Some(k) = c.slope {
            let (left, right) = k.tops();
            return Some(Profile { left, right, bottom: TILE });
        }
        // Undersides stop 2 px inside the tile, as they always have in this game: ceilings are
        // reached a touch later than the picture suggests.
        let open_below = !self.solid(x, y + 1);
        Some(if open_below { Profile { bottom: TILE - 2.0, ..full } } else { full })
    }

    pub fn poly(&self, x: i32, y: i32) -> Option<Poly> {
        let p = self.profile(x, y)?;
        let (l, t) = (x as f64 * TILE, y as f64 * TILE);
        let (r, b) = (l + TILE, t + p.bottom);
        let v = V2::new;
        Some(if p.left >= p.bottom {
            Poly::new(&[v(l, b), v(r, t + p.right), v(r, b)])
        } else if p.right >= p.bottom {
            Poly::new(&[v(l, t + p.left), v(r, b), v(l, b)])
        } else {
            let pts = [v(l, t + p.left), v(r, t + p.right), v(r, b), v(l, b)];
            if p.left == p.right { Poly::upright(pts) } else { Poly::new(&pts) }
        })
    }

    /// Whether it belongs to the carnival and not to the story.
    pub fn is_course(&self) -> bool {
        self.id.starts_with('c')
    }

    /// Whether it is one of the stars of the night sky.
    pub fn is_star(&self) -> bool {
        self.id.starts_with('s')
    }

    /// Whether it is one of the chapter on water.
    pub fn is_lake(&self) -> bool {
        self.id.starts_with('w')
    }

    /// The story's levels have waypoints for a cautious bot, and say where their low ceilings are. The rest are made for
    /// launching.
    pub fn is_past_story(&self) -> bool {
        self.is_course() || self.is_star() || self.is_lake()
    }

    // ------------------------------------------------------------ checks

    /// Mistakes that would spoil a level: things floating, blocked spawns, accidental boosters.
    pub fn problems(&self) -> Vec<String> {
        let mut bad = Vec::new();
        if self.name.is_empty() || self.tags.is_empty() {
            bad.push("name and tags are required".into());
        }
        if (self.h as f64) * TILE < 1080.0 || (self.w as f64) * TILE < 1920.0 {
            bad.push("level is smaller than the screen".into());
        }
        for (what, (x, y)) in [("spawn", self.spawn), ("goal", self.goal)] {
            if !self.is_floor(x, y) || !self.is_floor(x + 1, y) {
                bad.push(format!("{what} at {x},{y} is not standing on flat floor"));
            }
            if self.headroom(x, y) < 3 {
                bad.push(format!("{what} has less than 3 tiles of headroom"));
            }
        }
        let thorns = self.brambles.iter().copied().chain(self.anemones.iter().map(|a| (a.0, a.1, a.2)));
        for (x, y, n) in thorns {
            if (x..x + n).any(|i| !self.is_floor(i, y)) {
                bad.push(format!("thorns at {x},{y} are not on flat floor"));
            }
            for (what, (sx, sy)) in [("spawn", self.spawn), ("goal", self.goal)] {
                if y == sy && x < sx + 5 && x + n > sx - 3 {
                    bad.push(format!("{what} is within 3 tiles of thorns"));
                }
            }
        }
        for (x, y, _) in &self.springs {
            if !self.is_floor(*x, *y) {
                bad.push(format!("spring at {x},{y} is not on flat floor"));
            }
        }
        for (x, y, _) in &self.shards {
            if !self.solid(*x, y - 1) || self.solid(*x, *y) || self.drop_below(*x, *y).is_none() {
                bad.push(format!("shard at {x},{y} needs a ceiling above and a floor below"));
            }
        }
        for (x, y, n) in &self.crumbles {
            if (*x..x + n).any(|i| self.solid(i, *y)) {
                bad.push(format!("crumble platform at {x},{y} overlaps terrain"));
            }
        }
        for (x, y) in &self.bells {
            if self.solid(*x, *y) {
                bad.push(format!("bell at {x},{y} is inside terrain"));
            }
        }
        for (x, y, n) in &self.chimes {
            if (*x..x + n).any(|i| self.solid(i, *y)) {
                bad.push(format!("chime at {x},{y} overlaps terrain"));
            }
        }
        if self.bells.is_empty() != self.chimes.is_empty() {
            bad.push("bells and chimes need each other".into());
        }
        for (x, y) in self.sparkles.iter().chain(&self.speeds) {
            if self.solid(*x as i32, *y as i32) {
                bad.push(format!("pick-up at {x},{y} is inside terrain"));
            }
        }
        let signs = self.hints.iter().chain(&self.arrows);
        for (x, y, _) in signs {
            if !self.is_floor(*x, *y) {
                bad.push(format!("sign at {x},{y} is not on flat floor"));
            }
        }
        for p in &self.props {
            if !self.solid(p.x as i32, p.y) {
                bad.push(format!("prop {} at {},{} is floating", p.name, p.x, p.y));
            }
        }
        // Any ceiling 3 tiles or lower lets the player kick to 2.5x speed, so none may be accidental.
        for y in 0..self.h {
            for x in 0..self.w {
                let room = self.headroom(x, y);
                let meant = |b: &(i32, i32, i32, i32)| (b.0..b.0 + b.2).contains(&x) && (b.1..b.1 + b.3).contains(&(y - 1));
                if !self.is_past_story() && self.is_floor(x, y) && (1..=3).contains(&room) && !self.boosts.iter().any(meant) {
                    bad.push(format!("undeclared low ceiling over {x},{y} ({room} tiles)"));
                }
            }
        }
        let gadgets = self.swings.iter().map(|s| ("lantern", s.x, s.y)).chain(self.balloons.iter().map(|b| ("balloon", b.0, b.1)));
        for (what, x, y) in gadgets.chain(self.cannons.iter().map(|c| ("cannon", c.x as f64, c.y as f64))) {
            if self.cell_at(V2::new(x + 0.5, y + 0.5) * TILE).is_some() {
                bad.push(format!("{what} at {x},{y} is inside terrain"));
            }
        }
        for p in &self.papers {
            if (p.x..p.x + p.w).any(|x| (p.y..p.y + p.h).any(|y| self.solid(x, y))) {
                bad.push(format!("paper at {},{} overlaps terrain", p.x, p.y));
            }
        }
        for k in &self.kickers {
            let back = if k.left { k.x + 1 } else { k.x - 1 };
            if (k.y..k.y + k.h).any(|y| self.solid(k.x, y) || !self.solid(back, y)) {
                bad.push(format!("kicker at {},{} needs air to be in and a wall behind it", k.x, k.y));
            }
        }
        for (i, w) in self.winks.iter().enumerate() {
            if (w.x..w.x + w.w).any(|x| (w.y..w.y + w.h).any(|y| self.solid(x, y))) {
                bad.push(format!("block at {},{} overlaps terrain", w.x, w.y));
            }
            let over = |o: &Wink| o.night == w.night && o.x < w.x + w.w && o.x + o.w > w.x && o.y < w.y + w.h && o.y + o.h > w.y;
            if self.winks[..i].iter().any(over) {
                bad.push(format!("block at {},{} overlaps another", w.x, w.y));
            }
        }
        for w in &self.waters {
            if (w.x..w.x + w.w).any(|x| (w.y..w.y + w.h).any(|y| self.solid(x, y)) || !self.solid(x, w.y + w.h)) {
                bad.push(format!("water at {},{} overlaps terrain or has no bed", w.x, w.y));
            }
        }
        for (x, y) in &self.fireflies {
            if self.cell_at(V2::new(x + 0.5, y + 0.5) * TILE).is_some() {
                bad.push(format!("firefly at {x},{y} is inside terrain"));
            }
        }
        if self.fireflies.len() > MOST_FIREFLIES {
            bad.push(format!("there are more than {MOST_FIREFLIES} fireflies"));
        }
        // The cautious bot does not know the tricks of the carnival and the sky.
        if self.ways.is_empty() && !self.is_past_story() || self.fast.is_empty() {
            bad.push("no waypoints or no fast line".into());
        }
        bad
    }
}
