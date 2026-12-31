//! A level on the drawing board: tiles and things that can be put down, moved and taken away one at a time.
//!
//! The game plays levels, not plans. [`Plan::to_text`] writes one out as an ordinary `.lvl` file, and the level that is
//! played is read back from that, so what is built, saved and shared can never be three different levels. Things are
//! always written in the same order, because a recorded run only comes out the same on exactly the same level.

use super::super::biome::BIOMES;
use crate::sim::level::{Blow, Cell, Level, MOST_FIREFLIES, Material, Scatter, Slope, TILE};
use crate::sim::tape::Tape;
use crate::sim::{FIRST_RULES, HEARTS, MOST_HEARTS, Outcome, RULES};
use std::cmp::Ordering;
use std::fmt::Write as _;
use std::sync::Arc;

/// The smallest a level may be, which is the screen, and the biggest.
pub const LEAST: (i32, i32) = (30, 17);
pub const MOST: (i32, i32) = (500, 200);
/// And no more things in it than this.
pub const MOST_THINGS: usize = 2000;
/// Plants fall one of this many ways. It is plenty, and small numbers make shorter codes. It is a prime, so that going
/// on by any step comes to all of them.
pub const SEEDS: u32 = 10_007;
/// Letters in a name, in who made it, and on a sign.
pub const NAME_LONG: usize = 32;
pub const BY_LONG: usize = 24;
pub const SIGN_LONG: usize = 120;

/// Their places here are in the numbers of tiles and in share codes, so a new one goes at the end.
pub const MATERIALS: [Material; 7] =
    [Material::Rock, Material::Wood, Material::Pool, Material::Rainbow, Material::Rubber, Material::Bedrock, Material::Cloud];
pub const SLOPES: [Slope; 6] = [Slope::Up45, Slope::Down45, Slope::Up26A, Slope::Up26B, Slope::Down26A, Slope::Down26B];

fn material_word(m: Material) -> &'static str {
    match m {
        Material::Rock => "rock",
        Material::Wood => "wood",
        Material::Pool => "pool",
        Material::Rainbow => "rainbow",
        Material::Rubber => "rubber",
        Material::Bedrock => "bedrock",
        Material::Cloud => "cloud",
    }
}

/// One square of the board, in a byte: 0 is air, and the rest are a material and a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Tile(u8);

impl Tile {
    pub const AIR: Tile = Tile(0);
    pub const ROCK: Tile = Tile(1);
    /// Every number a tile can have is below this.
    pub const KINDS: u8 = 1 + 7 * MATERIALS.len() as u8;

    pub fn new(material: Material, slope: Option<Slope>) -> Self {
        let m = MATERIALS.iter().position(|k| *k == material).unwrap_or(0) as u8;
        // There is no such thing as a sloping pool.
        let s = slope.filter(|_| material != Material::Pool).and_then(|s| SLOPES.iter().position(|k| *k == s)).map_or(0, |i| i as u8 + 1);
        Tile(1 + m * 7 + s)
    }

    pub fn flat(material: Material) -> Self {
        Self::new(material, None)
    }

    /// From its number. Anything that is no tile is air.
    pub fn from_number(n: u8) -> Self {
        Tile(n).cell().map_or(Self::AIR, |c| Self::new(c.material, c.slope))
    }

    pub fn number(self) -> u8 {
        self.0
    }

    pub fn is_air(self) -> bool {
        self.0 == 0
    }

    pub fn cell(self) -> Option<Cell> {
        let n = self.0.checked_sub(1).filter(|_| self.0 < Self::KINDS)?;
        Some(Cell { material: MATERIALS[n as usize / 7], slope: (n % 7).checked_sub(1).map(|i| SLOPES[i as usize]) })
    }

    pub fn material(self) -> Option<Material> {
        self.cell().map(|c| c.material)
    }

    pub fn slope(self) -> Option<Slope> {
        self.cell().and_then(|c| c.slope)
    }

    /// The same material without the slope.
    pub fn plain(self) -> Self {
        self.material().map_or(Self::AIR, Self::flat)
    }

    /// As it would be in a mirror.
    pub fn mirrored(self) -> Self {
        let Some(Cell { material, slope: Some(s) }) = self.cell() else { return self };
        let s = match s {
            Slope::Up45 => Slope::Down45,
            Slope::Down45 => Slope::Up45,
            Slope::Up26A => Slope::Down26B,
            Slope::Up26B => Slope::Down26A,
            Slope::Down26A => Slope::Up26B,
            Slope::Down26B => Slope::Up26A,
        };
        Self::new(material, Some(s))
    }
}

/// Everything that is not a tile. The order is the order they are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Bramble,
    Anemone,
    Shard,
    Spring,
    Crumble,
    Wind,
    Sparkle,
    Speed,
    Bell,
    Chime,
    Swing,
    Balloon,
    Cannon,
    Paper,
    Hint,
    Arrow,
    Prop,
    Eye,
    // Those of the night sky. New ones go at the end, for the ids and codes of levels go by the order.
    Kicker,
    Wire,
    /// By day or by night, which is the way it has.
    Wink,
    Firefly,
    Dark,
}

/// How a thing sits in the level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sits {
    /// With its foot on a floor: `y` is the floor's row, so it fills the tile over that.
    OnFloor,
    /// In the tile `x`, `y`.
    InTile,
    /// The same, but anywhere, not only in whole tiles.
    Anywhere,
    /// All over a rectangle of tiles.
    Over,
}

/// A number that a thing has: what it is called, how far it goes, its step, and what it usually is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Knob {
    pub name: &'static str,
    pub from: f64,
    pub to: f64,
    pub step: f64,
    pub usual: f64,
}

const fn knob(name: &'static str, from: f64, to: f64, step: f64, usual: f64) -> Option<Knob> {
    Some(Knob { name, from, to, step, usual })
}

/// What there is to know about a kind of thing.
#[derive(Debug, Clone, Copy)]
pub struct Nature {
    /// Its word in a `.lvl` file.
    pub word: &'static str,
    pub name: &'static str,
    pub sits: Sits,
    /// Tiles long, if it can be longer than one: how long at first.
    pub long: Option<i32>,
    /// The same for something that is only ever tall.
    pub tall: Option<i32>,
    pub n: Option<Knob>,
    pub m: Option<Knob>,
    /// Whether there is a gold one.
    pub gold: bool,
    /// Whether it says anything about how the level plays, or is only there to look at.
    pub plays: bool,
}

impl Kind {
    pub const ALL: [Kind; 23] = [
        Kind::Bramble,
        Kind::Anemone,
        Kind::Shard,
        Kind::Spring,
        Kind::Crumble,
        Kind::Wind,
        Kind::Sparkle,
        Kind::Speed,
        Kind::Bell,
        Kind::Chime,
        Kind::Swing,
        Kind::Balloon,
        Kind::Cannon,
        Kind::Paper,
        Kind::Hint,
        Kind::Arrow,
        Kind::Prop,
        Kind::Eye,
        Kind::Kicker,
        Kind::Wire,
        Kind::Wink,
        Kind::Firefly,
        Kind::Dark,
    ];

    pub fn nature(self) -> Nature {
        let plain = Nature { word: "", name: "", sits: Sits::InTile, long: None, tall: None, n: None, m: None, gold: false, plays: true };
        match self {
            Kind::Bramble => Nature { word: "bramble", name: "Thorns", sits: Sits::OnFloor, long: Some(1), ..plain },
            Kind::Anemone => Nature { word: "anemone", name: "Shy anemone", sits: Sits::OnFloor, long: Some(1), n: knob("Beat", 0.0, 169.0, 10.0, 0.0), ..plain },
            Kind::Shard => Nature { word: "shard", name: "Falling spike", n: knob("Notices at", 1.0, 12.0, 0.5, 4.0), ..plain },
            Kind::Spring => Nature { word: "spring", name: "Spring", sits: Sits::OnFloor, n: knob("Height", 1.0, 20.0, 0.5, 5.0), ..plain },
            Kind::Crumble => Nature { word: "crumble", name: "Crumbling platform", long: Some(3), ..plain },
            Kind::Wind => Nature { word: "wind", name: "Wind", sits: Sits::Over, long: Some(4), n: knob("Strength", -1.0, 3.0, 0.05, 1.6), ..plain },
            Kind::Sparkle => Nature { word: "sparkle", name: "Sparkle", sits: Sits::Anywhere, ..plain },
            Kind::Speed => Nature { word: "speed", name: "Speed boost", sits: Sits::Anywhere, ..plain },
            Kind::Bell => Nature { word: "bell", name: "Bell", ..plain },
            Kind::Chime => Nature { word: "chime", name: "Chime", long: Some(3), ..plain },
            Kind::Swing => Nature { word: "swing", name: "Lantern", sits: Sits::Anywhere, n: knob("Rope", 2.0, 12.0, 0.5, 5.0), gold: true, ..plain },
            Kind::Balloon => Nature { word: "balloon", name: "Balloon", sits: Sits::Anywhere, n: knob("Height", 1.0, 16.0, 0.5, 3.0), ..plain },
            Kind::Cannon => Nature { word: "cannon", name: "Cannon", n: knob("Angle", 0.0, 355.0, 5.0, 45.0), m: knob("Marker", 0.0, 3.0, 0.1, 0.8), gold: true, ..plain },
            Kind::Paper => Nature { word: "paper", name: "Paper", sits: Sits::Over, long: Some(3), n: knob("Gives way at", 400.0, 2400.0, 50.0, 1000.0), ..plain },
            Kind::Hint => Nature { word: "hint", name: "Sign", sits: Sits::OnFloor, plays: false, ..plain },
            Kind::Arrow => Nature { word: "arrow", name: "Arrow", sits: Sits::OnFloor, plays: false, ..plain },
            Kind::Prop => Nature { word: "prop", name: "Scenery", sits: Sits::OnFloor, plays: false, ..plain },
            Kind::Kicker => Nature { word: "kicker", name: "Kicker", tall: Some(2), ..plain },
            Kind::Wire => Nature { word: "wire", name: "Wire", sits: Sits::Anywhere, n: knob("Across", -80.0, 80.0, 0.5, 10.0), m: knob("Down", -60.0, 60.0, 0.5, 3.0), gold: true, ..plain },
            Kind::Wink => Nature { word: "day", name: "Winking block", sits: Sits::Over, long: Some(3), ..plain },
            Kind::Firefly => Nature { word: "firefly", name: "Firefly", sits: Sits::Anywhere, ..plain },
            Kind::Dark => Nature { word: "dark", name: "The dark", n: knob("Speed", 0.5, 20.0, 0.5, 5.0), ..plain },
            Kind::Eye => Nature { word: "eye", name: "Watchful eye", sits: Sits::Anywhere, n: knob("Size", 0.4, 3.0, 0.1, 1.0), plays: false, ..plain },
        }
    }
}

pub const RIGHT: u8 = 0;
pub const LEFT: u8 = 1;
pub const UP: u8 = 2;
const WAYS: [&str; 3] = ["right", "left", "up"];

/// The way a winking block has that is there by day, and one that is there by night.
pub const DAY: u8 = RIGHT;
pub const NIGHT: u8 = LEFT;

/// Something put down in a level. What the numbers mean goes by its kind: see [`Kind::nature`]. The numbers of a wire are how
/// far its other end is, across and down.
#[derive(Debug, Clone, PartialEq)]
pub struct Thing {
    pub kind: Kind,
    pub x: f64,
    pub y: f64,
    pub w: i32,
    pub h: i32,
    pub n: f64,
    pub m: f64,
    /// Gold, or for scenery, facing the other way.
    pub gold: bool,
    /// Which way wind blows, an arrow points, a kicker throws and the dark goes: [`RIGHT`], [`LEFT`] or [`UP`].
    pub way: u8,
    /// What is on a sign, or which picture scenery is.
    pub words: String,
}

/// To the nearest hundredth, so that a number is the same after being written down and read again.
fn neat(v: f64) -> f64 {
    let v = (v * 100.0).round() / 100.0;
    // There is a minus nought, and it is written differently.
    if v == 0.0 { 0.0 } else { v }
}

/// One line of text, no longer than so many letters. A `#` would begin a comment.
pub fn one_line(text: &str, most: usize) -> String {
    let clean: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).filter(|c| *c != '#').collect();
    let words: Vec<&str> = clean.split_whitespace().collect();
    words.join(" ").chars().take(most).collect::<String>().trim_end().to_string()
}

impl Thing {
    /// A new one, as they usually are.
    pub fn new(kind: Kind, x: f64, y: f64) -> Self {
        let nature = kind.nature();
        let usual = |k: Option<Knob>| k.map_or(0.0, |k| k.usual);
        let mut t = Self {
            kind,
            x,
            y,
            w: nature.long.unwrap_or(1),
            h: nature.tall.unwrap_or(1),
            n: usual(nature.n),
            m: usual(nature.m),
            gold: false,
            way: RIGHT,
            words: String::new(),
        };
        match kind {
            Kind::Wind => t.h = 3,
            // A hoop to fly through.
            Kind::Paper => (t.w, t.h) = (1, 3),
            Kind::Hint => t.words = "Hello!".into(),
            _ => {}
        }
        t
    }

    /// The tiles it covers, as left, top, width and height.
    pub fn area(&self) -> (f64, f64, f64, f64) {
        if self.kind == Kind::Wire {
            return (self.x + self.n.min(0.0), self.y + self.m.min(0.0), self.n.abs() + 1.0, self.m.abs() + 1.0);
        }
        let up = if self.kind.nature().sits == Sits::OnFloor { 1.0 } else { 0.0 };
        let left = if self.kind == Kind::Prop { self.x - 0.5 } else { self.x };
        (left, self.y - up, self.w as f64, self.h as f64)
    }

    pub fn covers(&self, x: f64, y: f64) -> bool {
        if self.kind == Kind::Wire {
            // Near the line itself, and not somewhere in the rectangle round it.
            let (dx, dy) = (x - self.x - 0.5, y - self.y - 0.5);
            let far = ((dx * self.n + dy * self.m) / (self.n * self.n + self.m * self.m).max(0.01)).clamp(0.0, 1.0);
            return (dx - self.n * far).hypot(dy - self.m * far) < 0.55;
        }
        let (l, t, w, h) = self.area();
        x >= l && x < l + w && y >= t && y < t + h
    }

    /// Whether any of it is over a rectangle of tiles.
    pub fn meets(&self, (x, y, w, h): (f64, f64, f64, f64)) -> bool {
        let (l, t, tw, th) = self.area();
        l < x + w && l + tw > x && t < y + h && t + th > y
    }

    /// Everything within its limits, in a level this big. Nothing if it could not be there at all.
    fn tidied(mut self, (w, h): (i32, i32)) -> Option<Self> {
        let nature = self.kind.nature();
        if ![self.x, self.y, self.n, self.m].iter().all(|v| v.is_finite()) {
            return None;
        }
        if nature.sits == Sits::Anywhere || self.kind == Kind::Prop {
            (self.x, self.y) = (neat(self.x), neat(self.y));
        } else {
            (self.x, self.y) = (neat(self.x.floor()), neat(self.y.floor()));
        }
        if self.kind == Kind::Prop {
            self.y = neat(self.y.floor());
        }
        let over = nature.sits == Sits::Over;
        self.w = if nature.long.is_some() { self.w.clamp(1, w) } else { 1 };
        self.h = if over || nature.tall.is_some() { self.h.clamp(1, h) } else { 1 };
        if self.kind == Kind::Paper && self.w > 1 && self.h > 1 {
            // It is a hoop or a drum.
            if self.w > self.h { self.h = 1 } else { self.w = 1 }
        }
        let within = |v: f64, k: Option<Knob>| k.map_or(0.0, |k| neat(v.clamp(k.from, k.to)));
        (self.n, self.m) = (within(self.n, nature.n), within(self.m, nature.m));
        self.gold &= nature.gold || self.kind == Kind::Prop;
        self.way = match self.kind {
            Kind::Wind | Kind::Arrow | Kind::Dark => self.way.min(UP),
            Kind::Kicker | Kind::Wink => self.way.min(LEFT),
            _ => 0,
        };
        match self.kind {
            Kind::Wire => {
                // Both ends are in the level, and far enough apart to be two.
                let (right, foot) = (w as f64 - 1.0, h as f64 - 1.0);
                let far = (neat((self.x + self.n).clamp(0.0, right)), neat((self.y + self.m).clamp(0.0, foot)));
                (self.x, self.y) = (self.x.clamp(0.0, right), self.y.clamp(0.0, foot));
                (self.n, self.m) = (neat(far.0 - self.x), neat(far.1 - self.y));
                if self.n.hypot(self.m) < 1.0 {
                    (self.n, self.m) = (if self.x + 1.0 <= right { 1.0 } else { -1.0 }, 0.0);
                }
            }
            // It reaches from one side of the level to the other, so only one of the two means anything.
            Kind::Dark if self.way == UP => self.x = 0.0,
            Kind::Dark => self.y = 0.0,
            _ => {}
        }
        self.words = match self.kind {
            Kind::Hint => self.words.split('\n').map(|l| one_line(l, SIGN_LONG)).collect::<Vec<_>>().join("\n").chars().take(SIGN_LONG).collect::<String>().trim().into(),
            Kind::Prop => self.words.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(24).collect(),
            _ => String::new(),
        };
        let missing = matches!(self.kind, Kind::Hint | Kind::Prop) && self.words.is_empty();
        let (l, t, tw, th) = self.area();
        let there = l + tw > 0.0 && t + th > 0.0 && l < w as f64 && t < h as f64;
        // What fills whole tiles may not stick out to the left or over the top.
        let starts = nature.sits == Sits::Anywhere || self.kind == Kind::Prop || l >= 0.0 && t >= 0.0;
        if starts && l + tw > w as f64 && nature.long.is_some() {
            self.w = (w as f64 - l) as i32;
        }
        (there && starts && !missing).then_some(self)
    }

    /// Its line in a `.lvl` file.
    fn line(&self) -> String {
        let Self { x, y, w, h, n, m, .. } = self;
        let word = self.kind.nature().word;
        let gold = if self.gold { " gold" } else { "" };
        match self.kind {
            Kind::Bramble | Kind::Crumble | Kind::Chime => format!("{word} {x} {y} {w}"),
            Kind::Anemone => format!("{word} {x} {y} {w} {}", n.round()),
            Kind::Shard | Kind::Spring | Kind::Balloon | Kind::Eye => format!("{word} {x} {y} {n}"),
            Kind::Wind => format!("{word} {x} {y} {w} {h} {} {n}", WAYS[self.way as usize % 3]),
            Kind::Sparkle | Kind::Speed | Kind::Bell | Kind::Firefly => format!("{word} {x} {y}"),
            Kind::Kicker => format!("{word} {x} {y} {} {h}", WAYS[self.way as usize % 2]),
            Kind::Wire => format!("{word} {x} {y} {} {}{gold}", neat(x + n), neat(y + m)),
            Kind::Wink => format!("{} {x} {y} {w} {h}", if self.way == NIGHT { "night" } else { "day" }),
            Kind::Dark => format!("{word} {} {n} {}", WAYS[self.way as usize % 3], if self.way == UP { y } else { x }),
            Kind::Swing => format!("{word} {x} {y} {n}{gold}"),
            Kind::Cannon => format!("{word} {x} {y} {n} {m}{gold}"),
            Kind::Paper => format!("{word} {x} {y} {w} {h} {n}"),
            Kind::Hint => format!("{word} {x} {y} {}", self.words.replace('\n', "\\n")),
            Kind::Arrow => format!("{word} {x} {y} {}", WAYS[self.way as usize % 3]),
            Kind::Prop => format!("{word} {} {x} {y}{}", self.words, if self.gold { " flip" } else { "" }),
        }
    }

    /// The one order things are written in.
    fn order(&self, o: &Self) -> Ordering {
        let numbers = |t: &Self| [t.x, t.y, t.w as f64, t.h as f64, t.n, t.m, t.gold as u8 as f64, t.way as f64];
        let by_number = || numbers(self).iter().zip(numbers(o)).map(|(a, b)| a.total_cmp(&b)).find(|c| c.is_ne()).unwrap_or(Ordering::Equal);
        self.kind.cmp(&o.kind).then_with(by_number).then_with(|| self.words.cmp(&o.words))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub name: String,
    pub by: String,
    /// Its place in [`BIOMES`].
    pub biome: usize,
    w: i32,
    h: i32,
    /// Row by row.
    tiles: Vec<Tile>,
    /// Column and floor row, like the goal.
    pub spawn: (i32, i32),
    pub goal: (i32, i32),
    pub things: Vec<Thing>,
    pub scatter: Scatter,
    /// The version of the rules it is played by, which is the one it was begun with. See [`RULES`].
    pub rules: u32,
    /// How many hearts everybody gets, which is how hard it is.
    pub hearts: i32,
    /// Proof that it can be done. It may be out of date until somebody has looked: see [`Plan::cleared`].
    pub finish: Option<Finish>,
}

/// Somebody got to the goal, and this is how. The recording ends on the tick that did it, so its length is the time.
///
/// It is the proof, and not a mark that says there is one. Anybody can read this program, so a mark could be set and a
/// signature forged by whoever cares to. But the rules always come out the same, so every game that is sent a level plays
/// the recording for itself, and presses that get to the goal cannot be made up without finding some that do.
///
/// A level can only be passed on with one of these, and only for the level just as it is. What it looks like does not
/// matter, but whoever changes anything that is played has to finish it again.
#[derive(Debug, Clone, PartialEq)]
pub struct Finish {
    pub tape: Arc<Tape>,
    /// The id of the level it was done on. The version of the rules is in that, too.
    pub on: String,
}

impl Finish {
    pub fn ticks(&self) -> u32 {
        self.tape.ticks()
    }

    /// Whether playing it again gets to the goal, on the very tick it says.
    pub fn holds(&self, level: &Arc<Level>) -> bool {
        let (hearts, mods) = level.terms();
        let end = self.tape.play(level, hearts, &mods, |_| ());
        end.outcome == Outcome::Finished && end.ticks == self.ticks()
    }
}

/// What to tell somebody who wants to pass on a level that is not finished.
pub const UNFINISHED: &str = "Finish it yourself first, and then you can pass it on.";

/// The number that text comes to.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

impl Plan {
    /// Nothing but air.
    pub fn blank(w: i32, h: i32) -> Self {
        let (w, h) = (w.clamp(LEAST.0, MOST.0), h.clamp(LEAST.1, MOST.1));
        Self {
            name: String::new(),
            by: String::new(),
            biome: 0,
            w,
            h,
            tiles: vec![Tile::AIR; (w * h) as usize],
            spawn: (5, h - 4),
            goal: (w - 8, h - 4),
            things: Vec::new(),
            scatter: Scatter { seed: 1, lush: 1.0 },
            rules: RULES,
            hearts: HEARTS,
            finish: None,
        }
    }

    /// Where everybody starts: ground to stand on at either end, and the middle still to be made.
    pub fn fresh() -> Self {
        let mut p = Self::blank(80, 24);
        (p.spawn, p.goal) = ((5, 19), (72, 19));
        for (x, n) in [(0, 14), (66, 14)] {
            p.fill((x, 19, n, 5), Tile::flat(Material::Rock));
        }
        p
    }

    pub fn size(&self) -> (i32, i32) {
        (self.w, self.h)
    }

    pub fn tiles(&self) -> &[Tile] {
        &self.tiles
    }

    pub fn has(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h
    }

    pub fn tile(&self, x: i32, y: i32) -> Tile {
        if self.has(x, y) { self.tiles[(y * self.w + x) as usize] } else { Tile::AIR }
    }

    /// Whether that changed anything.
    pub fn set(&mut self, x: i32, y: i32, t: Tile) -> bool {
        self.has(x, y) && std::mem::replace(&mut self.tiles[(y * self.w + x) as usize], t) != t
    }

    /// Left, top, width and height.
    pub fn fill(&mut self, (x, y, w, h): (i32, i32, i32, i32), t: Tile) -> bool {
        let mut changed = false;
        for j in y.max(0)..(y + h).min(self.h) {
            for i in x.max(0)..(x + w).min(self.w) {
                changed |= self.set(i, j, t);
            }
        }
        changed
    }

    /// Whether something can stand with its foot on this row.
    pub fn is_floor(&self, x: i32, y: i32) -> bool {
        self.tile(x, y).cell().is_some_and(|c| c.slope.is_none() && c.material != Material::Pool) && self.tile(x, y - 1).is_air()
    }

    /// The floor under a spot, going down from this row.
    pub fn floor_below(&self, x: i32, y: i32) -> Option<i32> {
        (y.max(0)..self.h).find(|y| self.is_floor(x, *y))
    }

    /// The thing on top at a spot, in tiles. The smallest wins, or nobody could get at what is inside a wind.
    pub fn thing_at(&self, x: f64, y: f64) -> Option<usize> {
        let big = |t: &Thing| (t.w * t.h) as usize;
        self.things.iter().enumerate().rev().filter(|(_, t)| t.covers(x, y)).min_by_key(|(_, t)| big(t)).map(|(i, _)| i)
    }

    /// Puts everything within its limits and in its one order. Every way out of here does it first.
    pub fn tidy(&mut self) {
        let size = (self.w, self.h);
        let things = std::mem::take(&mut self.things);
        self.things = things.into_iter().filter_map(|t| t.tidied(size)).take(MOST_THINGS).collect();
        self.things.sort_by(Thing::order);
        self.things.dedup();
        // There is one dark, and only so many fireflies that anybody can keep them in mind.
        let (mut dark, mut flies) = (0, 0);
        self.things.retain(|t| {
            dark += (t.kind == Kind::Dark) as usize;
            flies += (t.kind == Kind::Firefly) as usize;
            (t.kind != Kind::Dark || dark == 1) && (t.kind != Kind::Firefly || flies <= MOST_FIREFLIES)
        });
        self.name = one_line(&self.name, NAME_LONG);
        self.by = one_line(&self.by, BY_LONG);
        self.biome = self.biome.min(BIOMES.len() - 1);
        self.rules = self.rules.clamp(FIRST_RULES, RULES);
        self.hearts = self.hearts.clamp(1, MOST_HEARTS);
        self.scatter.lush = neat(if self.scatter.lush.is_finite() { self.scatter.lush.clamp(0.0, 4.0) } else { 1.0 });
        // With room for the unicorn over its feet and to its right, and for the goal, which is two tiles wide.
        self.spawn = (self.spawn.0.clamp(0, self.w - 1), self.spawn.1.clamp(1, self.h));
        self.goal = (self.goal.0.clamp(1, self.w - 2), self.goal.1.clamp(2, self.h));
    }

    /// Makes it bigger on each side by so many tiles: left, top, right and bottom. Or smaller. Whatever was at an edge
    /// carries on to the new one, so that ground stays ground.
    pub fn grow(&mut self, left: i32, top: i32, right: i32, bottom: i32) {
        let size = (self.w + left + right, self.h + top + bottom);
        let (w, h) = (size.0.clamp(LEAST.0, MOST.0), size.1.clamp(LEAST.1, MOST.1));
        // What the limits take away is taken from both sides alike.
        let share = |one: i32, both: i32, got: i32| if both == 0 { one } else { one * got / both };
        let (left, top) = (share(left, left + right, w - self.w), share(top, top + bottom, h - self.h));
        let old = self.clone();
        self.tiles = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w - left, i / w - top);
                if old.has(x, y) { old.tile(x, y) } else { old.tile(x.clamp(0, old.w - 1), y.clamp(0, old.h - 1)).plain() }
            })
            .collect();
        (self.w, self.h) = (w, h);
        self.spawn = (self.spawn.0 + left, self.spawn.1 + top);
        self.goal = (self.goal.0 + left, self.goal.1 + top);
        for t in &mut self.things {
            (t.x, t.y) = (t.x + left as f64, t.y + top as f64);
        }
        self.tidy();
    }

    // ------------------------------------------------------------ as levels

    /// Rectangles of one tile that cover every flat tile between them: left, top, width, height.
    pub fn blocks(&self) -> Vec<((i32, i32, i32, i32), Tile)> {
        let mut done = vec![false; self.tiles.len()];
        let mut out = Vec::new();
        for y in 0..self.h {
            for x in 0..self.w {
                let at = (y * self.w + x) as usize;
                let t = self.tiles[at];
                if done[at] || t.is_air() || t.slope().is_some() {
                    continue;
                }
                let free = |x: i32, y: i32, done: &[bool]| self.tile(x, y) == t && !done[(y * self.w + x) as usize];
                let w = (x..self.w).take_while(|i| free(*i, y, &done)).count() as i32;
                let h = (y..self.h).take_while(|j| (x..x + w).all(|i| free(i, *j, &done))).count() as i32;
                for j in y..y + h {
                    done[(j * self.w + x) as usize..(j * self.w + x + w) as usize].fill(true);
                }
                out.push(((x, y, w, h), t));
            }
        }
        out
    }

    /// What to call it, for it may have no name.
    pub fn title(&self) -> &str {
        if self.name.is_empty() { "Untitled" } else { &self.name }
    }

    /// The lines that say how it plays, and those that say how it looks.
    fn lines(&self) -> (String, String) {
        let mut plan = self.clone();
        plan.tidy();
        let (mut rules, mut looks) = (String::new(), String::new());
        let _ = writeln!(rules, "rules {}\nsize {} {}\nspawn {} {}\ngoal {} {}", plan.rules, plan.w, plan.h, plan.spawn.0, plan.spawn.1, plan.goal.0, plan.goal.1);
        if plan.hearts != HEARTS {
            // Only then, for this is in the id, and the levels from before there was a choice keep theirs.
            let _ = writeln!(rules, "hearts {}", plan.hearts);
        }
        // Slopes a tile at a time, for the gentle ones come in pairs and one of a pair may have gone.
        for y in 0..plan.h {
            for x in 0..plan.w {
                let Some(Cell { material, slope: Some(s) }) = plan.tile(x, y).cell() else { continue };
                let has = |x: i32, s: Slope| plan.tile(x, y) == Tile::new(material, Some(s));
                let word = material_word(material);
                let _ = match s {
                    Slope::Up45 => writeln!(rules, "up45 {x} {} 1 {word} 0", y + 1),
                    Slope::Down45 => writeln!(rules, "down45 {x} {y} 1 {word} 0"),
                    Slope::Up26A if has(x + 1, Slope::Up26B) => writeln!(rules, "up26 {x} {} 1 {word} 0", y + 1),
                    Slope::Down26A if has(x + 1, Slope::Down26B) => writeln!(rules, "down26 {x} {y} 1 {word} 0"),
                    // Written along with the first half.
                    Slope::Up26B if has(x - 1, Slope::Up26A) => Ok(()),
                    Slope::Down26B if has(x - 1, Slope::Down26A) => Ok(()),
                    Slope::Up26A => writeln!(rules, "half {x} {y} up26a {word}"),
                    Slope::Up26B => writeln!(rules, "half {x} {y} up26b {word}"),
                    Slope::Down26A => writeln!(rules, "half {x} {y} down26a {word}"),
                    Slope::Down26B => writeln!(rules, "half {x} {y} down26b {word}"),
                };
            }
        }
        for ((x, y, w, h), t) in plan.blocks() {
            let _ = writeln!(rules, "{} {x} {y} {w} {h}", t.material().map_or("rock", material_word));
        }
        for t in &plan.things {
            let _ = writeln!(if t.kind.nature().plays { &mut rules } else { &mut looks }, "{}", t.line());
        }
        (rules, looks)
    }

    /// It as a `.lvl` file, which is what is kept and what is played.
    pub fn to_text(&self) -> String {
        let (rules, looks) = self.lines();
        let mut plan = Self { tiles: Vec::new(), things: Vec::new(), ..self.clone() };
        plan.tidy_words();
        let mut text = format!("name {}\nbiome {}\ntags homemade\n", plan.title(), BIOMES[plan.biome].key);
        if !plan.by.is_empty() {
            let _ = writeln!(text, "by {}", plan.by);
        }
        let _ = writeln!(text, "scatter {} {}", plan.scatter.seed, plan.scatter.lush);
        text += &rules;
        text += &looks;
        if let Some(f) = &self.finish {
            let _ = write!(text, "finished {} {}\n\n[fast]\ntape {}\n", f.ticks(), f.on, f.tape.to_text());
        }
        text
    }

    fn tidy_words(&mut self) {
        self.name = one_line(&self.name, NAME_LONG);
        self.by = one_line(&self.by, BY_LONG);
        self.biome = self.biome.min(BIOMES.len() - 1);
    }

    /// A name that goes by how it plays. Two levels with the same one are the same but for their looks, so a time or a
    /// recording made on either is good for both, and changing anything that matters starts afresh.
    pub fn id(&self) -> String {
        format!("{OWN}{:016x}", fnv(&self.lines().0))
    }

    /// The level itself.
    pub fn to_level(&self) -> Result<Level, String> {
        Level::parse(&self.id(), &self.to_text())
    }

    /// Any level laid out on the board, even one of the game's own. What only bots look at is left behind.
    pub fn from_level(l: &Level) -> Self {
        let mut p = Self::blank(l.w, l.h);
        p.name.clone_from(&l.name);
        p.by.clone_from(&l.by);
        p.biome = super::super::biome::of(l);
        (p.spawn, p.goal) = (l.spawn, l.goal);
        (p.rules, p.hearts) = (l.rules, l.hearts);
        p.scatter = l.scatter.unwrap_or(Scatter { seed: fnv(&l.name) as u32 % SEEDS, lush: 1.0 });
        for y in 0..p.h {
            for x in 0..p.w {
                p.set(x, y, l.cell(x, y).map_or(Tile::AIR, |c| Tile::new(c.material, c.slope)));
            }
        }
        let new = |kind: Kind, x: f64, y: f64| Thing::new(kind, x, y);
        let at = |kind: Kind, x: i32, y: i32| Thing::new(kind, x as f64, y as f64);
        let t = &mut p.things;
        t.extend(l.brambles.iter().map(|(x, y, n)| Thing { w: *n, ..at(Kind::Bramble, *x, *y) }));
        t.extend(l.anemones.iter().map(|(x, y, n, k)| Thing { w: *n, n: k.rem_euclid(170) as f64, ..at(Kind::Anemone, *x, *y) }));
        t.extend(l.shards.iter().map(|(x, y, n)| Thing { n: *n, ..at(Kind::Shard, *x, *y) }));
        t.extend(l.springs.iter().map(|(x, y, n)| Thing { n: *n, ..at(Kind::Spring, *x, *y) }));
        t.extend(l.crumbles.iter().map(|(x, y, n)| Thing { w: *n, ..at(Kind::Crumble, *x, *y) }));
        t.extend(l.winds.iter().map(|w| Thing { w: w.w, h: w.h, n: w.strength, way: [Blow::Right, Blow::Left, Blow::Up].iter().position(|b| *b == w.blow).unwrap_or(0) as u8, ..at(Kind::Wind, w.x, w.y) }));
        t.extend(l.sparkles.iter().map(|(x, y)| new(Kind::Sparkle, *x, *y)));
        t.extend(l.speeds.iter().map(|(x, y)| new(Kind::Speed, *x, *y)));
        t.extend(l.bells.iter().map(|(x, y)| at(Kind::Bell, *x, *y)));
        t.extend(l.chimes.iter().map(|(x, y, n)| Thing { w: *n, ..at(Kind::Chime, *x, *y) }));
        t.extend(l.swings.iter().map(|s| Thing { n: s.rope, gold: s.gold, ..new(Kind::Swing, s.x, s.y) }));
        t.extend(l.balloons.iter().map(|(x, y, n)| Thing { n: *n, ..new(Kind::Balloon, *x, *y) }));
        t.extend(l.cannons.iter().map(|c| Thing { n: c.angle.rem_euclid(360.0), m: c.seconds, gold: c.gold, ..at(Kind::Cannon, c.x, c.y) }));
        t.extend(l.papers.iter().map(|s| Thing { w: s.w, h: s.h, n: s.speed, ..at(Kind::Paper, s.x, s.y) }));
        t.extend(l.hints.iter().map(|(x, y, s)| Thing { words: s.clone(), ..at(Kind::Hint, *x, *y) }));
        t.extend(l.arrows.iter().map(|(x, y, s)| Thing { way: WAYS.iter().position(|w| w == s).unwrap_or(0) as u8, ..at(Kind::Arrow, *x, *y) }));
        t.extend(l.props.iter().map(|s| Thing { words: s.name.clone(), gold: s.flip, ..new(Kind::Prop, s.x, s.y as f64) }));
        t.extend(l.eyes.iter().map(|(x, y, n)| Thing { n: *n, ..new(Kind::Eye, *x, *y) }));
        t.extend(l.kickers.iter().map(|k| Thing { h: k.h, way: k.left as u8, ..at(Kind::Kicker, k.x, k.y) }));
        t.extend(l.wires.iter().map(|w| Thing { n: neat(w.to.0 - w.from.0), m: neat(w.to.1 - w.from.1), gold: w.gold, ..new(Kind::Wire, w.from.0, w.from.1) }));
        t.extend(l.winks.iter().map(|w| Thing { w: w.w, h: w.h, way: w.night as u8, ..at(Kind::Wink, w.x, w.y) }));
        t.extend(l.fireflies.iter().map(|(x, y)| new(Kind::Firefly, *x, *y)));
        t.extend(l.dark.iter().map(|d| {
            let way = [Blow::Right, Blow::Left, Blow::Up].iter().position(|b| *b == d.way).unwrap_or(0) as u8;
            let (x, y) = if way == UP { (0.0, d.from) } else { (d.from, 0.0) };
            Thing { n: d.speed, way, ..new(Kind::Dark, x, y) }
        }));
        // The game's own lines are played by bots, which do not start quite as people do, and nobody says they finished.
        let tape = l.fast.first().and_then(|f| f.strip_prefix("tape ")).and_then(Tape::from_text).filter(|t| t.settled);
        p.finish = tape.zip(l.finished.clone()).filter(|(t, f)| t.ticks() == f.0).map(|(t, (_, on))| Finish { tape: Arc::new(t), on });
        p.tidy();
        p
    }

    /// From a `.lvl` file, whoever wrote it.
    pub fn from_text(text: &str) -> Result<Self, String> {
        let level = Level::parse("99", text)?;
        if level.w > MOST.0 || level.h > MOST.1 {
            return Err(format!("it is bigger than {} by {} tiles", MOST.0, MOST.1));
        }
        Ok(Self::from_level(&level))
    }

    /// How many ticks it was finished in, if somebody has finished it just as it is now. `level` is made from this plan.
    ///
    /// The recording is played again to see, whatever it says about itself and wherever it came from.
    pub fn cleared(&self, level: &Arc<Level>) -> Option<u32> {
        self.finish.as_ref().filter(|f| f.on == level.id && f.holds(level)).map(Finish::ticks)
    }

    /// Takes a run as the proof that it can be done, if that is what it is. Returns the time in ticks. There is no other
    /// way for a level to become a finished one.
    pub fn finished_by(&mut self, tape: &Tape) -> Option<u32> {
        let level = Arc::new(self.to_level().ok()?);
        let (hearts, mods) = level.terms();
        let end = tape.play(&level, hearts, &mods, |_| ());
        if end.outcome != Outcome::Finished {
            return None;
        }
        // What was held after the goal is no part of it.
        let keys = tape.changes().iter().copied().filter(|k| k.0 < end.ticks).collect();
        let tape = Arc::new(Tape::from_changes(keys, end.ticks, tape.settled)?);
        self.finish = Some(Finish { tape, on: level.id.clone() });
        Some(end.ticks)
    }

    /// The time in ticks, if this may be passed on, or what to say if it may not. Every way out of the game asks here.
    pub fn may_be_shared(&self) -> Result<u32, String> {
        self.cleared(&Arc::new(self.to_level()?)).ok_or_else(|| UNFINISHED.into())
    }
}

/// What the ids of levels made in the builder begin with.
pub const OWN: &str = "my";

/// Whether a level was made in the builder.
pub fn is_own(id: &str) -> bool {
    id.starts_with(OWN)
}

/// Tiles to pixels.
pub fn px(v: f64) -> f32 {
    (v * TILE) as f32
}

#[cfg(test)]
mod tests {
    /// Thorns in the way of somebody who runs straight through them.
    #[test]
    fn the_hearts_go_with_the_level() {
        let mut p = Plan::blank(40, 17);
        p.fill((0, 12, 40, 5), Tile::ROCK);
        (p.spawn, p.goal) = ((3, 12), (30, 12));
        p.things.push(Thing { w: 3, ..Thing::new(Kind::Bramble, 12.0, 12.0) });
        let mut tape = Tape::blank(true);
        (0..3000).for_each(|_| tape.note(&crate::sim::Controls { x: 1.0, ..Default::default() }));
        assert!(!p.to_text().contains("hearts"), "the usual number goes without saying");
        let usual = p.id();
        assert!(p.finished_by(&tape).is_some());
        for (hearts, done) in [(1, false), (4, true), (10, true), (5, true)] {
            p.hearts = hearts;
            let level = Arc::new(p.to_level().unwrap());
            assert_eq!((level.hearts, level.terms().1.easy, p.id() == usual), (hearts, false, hearts == 5));
            assert_eq!(p.cleared(&level).is_some(), hearts == 5, "it has to be finished again with {hearts}");
            assert_eq!(p.clone().finished_by(&tape).is_some(), done, "{hearts} hearts");
            assert_eq!(Plan::from_text(&p.to_text()).unwrap().hearts, hearts);
        }
        p.hearts = 99;
        p.tidy();
        assert_eq!(p.hearts, 10);
        for bad in ["0", "11", "-3", "many", ""] {
            assert!(Level::parse("x", &format!("size 40 17\nhearts {bad}")).is_err(), "{bad}");
        }
    }

    use super::*;

    fn all() -> Vec<Arc<Level>> {
        let mut all = crate::game::levels().unwrap();
        all.extend(crate::game::courses().unwrap());
        all.extend(crate::game::stars().unwrap());
        all
    }

    fn cells(l: &Level) -> Vec<Option<Cell>> {
        (0..l.h).flat_map(|y| (0..l.w).map(move |x| (x, y))).map(|(x, y)| l.cell(x, y)).collect()
    }

    #[test]
    fn every_tile_has_a_number_of_its_own() {
        for n in 0..=255 {
            let t = Tile::from_number(n);
            assert!(t.number() < Tile::KINDS && Tile::from_number(t.number()) == t);
            assert_eq!(t.mirrored().mirrored(), t);
            assert_eq!(t.cell().map_or(Tile::AIR, |c| Tile::new(c.material, c.slope)), t);
        }
        // Share codes go by these, so what there was before keeps its number.
        assert_eq!(MATERIALS.map(|m| Tile::flat(m).number()), [1, 8, 15, 22, 29, 36, 43]);
    }

    /// The game's own levels go on to the board and come back as they were.
    #[test]
    fn every_level_survives_the_board() {
        for l in all() {
            let p = Plan::from_level(&l);
            let back = p.to_level().unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(cells(&back), cells(&l), "level {}", l.id);
            assert_eq!((back.w, back.h, back.spawn, back.goal, &back.name, &back.biome), (l.w, l.h, l.spawn, l.goal, &l.name, &l.biome));
            let count = |l: &Level| {
                [l.brambles.len(), l.anemones.len(), l.shards.len(), l.springs.len(), l.crumbles.len(), l.winds.len(), l.sparkles.len(), l.speeds.len(), l.bells.len()]
                    .into_iter()
                    .chain([l.chimes.len(), l.swings.len(), l.balloons.len(), l.cannons.len(), l.papers.len(), l.hints.len(), l.arrows.len(), l.props.len(), l.eyes.len()])
                    .collect::<Vec<_>>()
            };
            assert_eq!(count(&back), count(&l), "level {}", l.id);
            let again = Plan::from_level(&back);
            assert_eq!(again, p, "level {}", l.id);
            assert_eq!(again.to_text(), p.to_text());
        }
    }

    #[test]
    fn half_a_slope_is_kept_as_it_is() {
        let mut p = Plan::fresh();
        let half = |s| Tile::new(Material::Wood, Some(s));
        for (i, s) in SLOPES.into_iter().enumerate() {
            p.set(20 + i as i32 * 3, 10, half(s));
            p.set(20 + i as i32 * 3, 8, Tile::new(Material::Bedrock, Some(s)));
        }
        p.fill((20, 6, 9, 1), Tile::flat(Material::Bedrock));
        p.set(0, 5, half(Slope::Down26A));
        p.set(20, 14, half(Slope::Up26A));
        p.set(21, 14, half(Slope::Up26B));
        let l = p.to_level().unwrap();
        for y in 0..p.h {
            for x in 0..p.w {
                assert_eq!(l.cell(x, y), p.tile(x, y).cell(), "{x},{y}");
            }
        }
    }

    #[test]
    fn halves_at_the_very_edges_do_not_fall_off() {
        let mut p = Plan::fresh();
        let half = |s| Tile::new(Material::Rock, Some(s));
        p.set(0, 5, half(Slope::Up26B));
        p.set(0, 7, half(Slope::Down26B));
        p.set(p.w - 1, 5, half(Slope::Up26A));
        p.set(p.w - 1, 7, half(Slope::Down26A));
        let l = p.to_level().unwrap();
        for (x, y) in [(0, 5), (0, 7), (p.w - 1, 5), (p.w - 1, 7)] {
            assert_eq!(l.cell(x, y), p.tile(x, y).cell(), "{x},{y}");
        }
    }

    #[test]
    fn growing_carries_the_ground_on_and_moves_everything_along() {
        let mut p = Plan::fresh();
        p.things.push(Thing::new(Kind::Spring, 10.0, 19.0));
        let was = p.clone();
        p.grow(3, 2, 5, 1);
        assert_eq!(p.size(), (88, 27));
        assert_eq!((p.spawn, p.goal), ((8, 21), (75, 21)));
        assert_eq!((p.things[0].x, p.things[0].y), (13.0, 21.0));
        assert!((0..17).all(|x| (21..27).all(|y| !p.tile(x, y).is_air())), "the ground reaches the new edges");
        assert!((0..88).all(|x| p.tile(x, 0).is_air()));
        p.grow(-3, -2, -5, -1);
        assert_eq!(p, was);
        p.grow(0, 0, -1000, -1000);
        assert_eq!(p.size(), LEAST);
        assert!(p.goal.0 <= LEAST.0 - 2 && p.spawn.1 <= LEAST.1);
        p.grow(0, 0, 9000, 9000);
        assert_eq!(p.size(), MOST);
    }

    #[test]
    fn looks_do_not_change_which_level_it_is_but_a_single_tile_does() {
        let p = Plan::fresh();
        let mut q = p.clone();
        (q.name, q.by, q.biome, q.scatter.seed) = ("Other".into(), "Me".into(), 3, 99);
        q.things.push(Thing::new(Kind::Hint, 8.0, 19.0));
        assert_eq!(p.id(), q.id());
        q.set(30, 12, Tile::flat(Material::Wood));
        assert_ne!(p.id(), q.id());
        assert!(is_own(&p.id()) && !p.to_level().unwrap().is_course());
    }

    #[test]
    fn nothing_out_of_bounds_gets_through() {
        let mut p = Plan::fresh();
        let wild = [f64::NAN, f64::INFINITY, -1e9, 1e9, -0.5, 0.0, 41.7];
        for kind in Kind::ALL {
            for v in wild {
                for w in [-5, 0, 1, 9000] {
                    p.things.push(Thing { w, h: w, n: v, m: v, gold: true, way: 200, words: "a # b\n\0c".into(), ..Thing::new(kind, v, 12.0) });
                    p.things.push(Thing { w, h: w, n: 1.0, way: 200, words: "é\\n#".into(), ..Thing::new(kind, 12.0, v) });
                }
            }
        }
        (p.name, p.by, p.biome) = ("  a\nb # c  ".into(), "x".repeat(400), 900);
        (p.spawn, p.goal) = ((-9, 900), (900, -9));
        let l = p.to_level().unwrap();
        assert!(!l.crumbles.is_empty() && l.name == "a b c");
        let once = Plan::from_level(&l);
        assert_eq!(Plan::from_text(&once.to_text()).unwrap(), once);
    }

    #[test]
    fn minus_nought_is_nought() {
        let at = |x: f64| {
            let mut p = Plan::fresh();
            p.things.push(Thing::new(Kind::Bell, x, 5.0));
            p.id()
        };
        assert_eq!(at(-0.0), at(0.0));
    }

    #[test]
    fn a_run_is_kept_with_the_level_and_checked_against_it() {
        let mut p = Plan::fresh();
        p.fill((0, 19, 80, 5), Tile::flat(Material::Rock));
        let mut tape = Tape::blank(true);
        (0..3000).for_each(|_| tape.note(&crate::sim::Controls { x: 1.0, ..Default::default() }));
        assert_eq!(p.may_be_shared(), Err(UNFINISHED.into()));
        let ticks = p.finished_by(&tape).expect("nothing is in the way");
        assert!(ticks < 3000 && p.finish.as_ref().unwrap().ticks() == ticks, "the run ends at the goal");
        assert_eq!(p.may_be_shared(), Ok(ticks));
        assert!(p.to_text().contains(&format!("\nfinished {ticks} my")), "the time is there to be read");
        let back = Plan::from_text(&p.to_text()).unwrap();
        assert_eq!((back.finish.as_ref(), back.may_be_shared()), (p.finish.as_ref(), Ok(ticks)));

        // Looks do not matter.
        (p.name, p.biome, p.scatter.seed) = ("Other".into(), 4, 9);
        p.things.push(Thing::new(Kind::Hint, 8.0, 19.0));
        assert_eq!(p.may_be_shared(), Ok(ticks));
        // Anything that is played does, even where the run never goes.
        let done = p.clone();
        p.set(40, 2, Tile::flat(Material::Rock));
        assert_eq!(p.may_be_shared(), Err(UNFINISHED.into()));
        assert_eq!(p.finished_by(&tape), Some(ticks));
        p.set(40, 18, Tile::flat(Material::Rock));
        assert_eq!(p.finished_by(&tape), None, "there is a block in the way now");

        // Nobody can say they were quicker, or were there at all.
        let claim = |ticks: u32| {
            let mut p = done.clone();
            let f = p.finish.as_mut().unwrap();
            f.tape = Arc::new(Tape::from_changes(f.tape.changes().to_vec(), ticks, true).unwrap());
            p.may_be_shared()
        };
        assert_eq!(claim(ticks), Ok(ticks));
        assert!(claim(ticks - 1).is_err() && claim(ticks + 1).is_err());
        // The same ground by other rules is another level.
        let text = |rules: u32| done.to_text().replace(&format!("rules {RULES}\n"), &format!("rules {rules}\n"));
        assert_eq!(Plan::from_text(&text(RULES)).unwrap().may_be_shared(), Ok(ticks));
        assert!(Plan::from_text(&text(RULES + 1)).unwrap_err().contains("a newer version of the game"));
        assert!(Plan::from_text(&text(FIRST_RULES - 1)).is_err());
    }
}
