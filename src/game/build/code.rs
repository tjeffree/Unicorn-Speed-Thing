//! Share codes: a whole level in a line of letters and digits, as short as it will go.
//!
//! A code is `UST`, a letter for the version, four that are a checksum, one for the version of the rules the level is
//! played by, and then the level. The 62 letters are numbers in the order of [`LETTERS`]. The checksum is FNV-1a over the numbers of the
//! version and of all that comes after it, as a number of four letters, the biggest first. Whatever a later version does to the rest, this much stays, so that an old game can
//! still say that a code is too new for it.
//!
//! The level is one number between 0 and 1, and the letters are its digits after the point. An arithmetic coder
//! ([`Coder`]) writes it: there is a range, at first all of it, and every yes or no goes on with a part of that, yes with
//! the lower and no with the upper one. Each part is as big as its answer is likely, so an answer that was foretold takes
//! next to no room, and most are.
//!
//! What foretells them is a [`Model`]. Every question is asked along with a few things that are known already, its
//! contexts, and how often it was yes in each of those before is mixed into one chance ([`Coder::bit`]). Both sides learn
//! as they go, and in the same way, so nothing of it has to be sent. They do not start from nothing either: both have
//! first read [`WORDS`], [`PICTURES`] and [`LESSONS`], in that order.
//!
//! [`level`] is the layout, and is reader and writer in one: each question is given the true answer, which a writer
//! writes down and gives back, and a reader ignores and gives back the one it reads. In short, it is the size, the biome,
//! the tiles column by column, where the start and the goal are, how the plants fell, the name and who made it, the
//! things in their order from [`Plan::tidy`], and the run that finished it. That is as long as the time it took, to the
//! tick, so the time is in every code and can be checked by playing the run again.
//!
//! Anything that changes how one bit comes out makes every older code unreadable: the numbers in here, the order of the
//! questions, the lessons. So a change needs a version of its own, and the old one kept beside it.
//!
//! The letter G is not for a version of this. It begins the code of a group of levels, which [`super::parcel`] reads.
//!
//! There are four versions so far. The second is only for levels with bedrock in them, which the first knows nothing of. It
//! has the same layout and the same lessons, and one question more: for each tile that has to be spelt out, whether it is
//! bedrock ([`new_tile`]). All other levels go on being written in the first, so their codes are what they always were,
//! and games from before there was bedrock can read them.
//!
//! The third is only for levels with another number of hearts than the usual. That is one letter more, between the rules
//! and the level, and the rest is as in the second.
//!
//! The fourth is only for levels with something in them from the night sky: cloud, or any of the kinds of things after the
//! first [`FIRST_KINDS`]. It always has the letter for the hearts, asks whether a tile is cloud where it asks about
//! bedrock, and goes on to the new kinds after the old ones. A game without the night sky ([`HAS_SKY`]) takes no level
//! with anything from it, so until that is released the fourth version may still change.

use super::super::HAS_SKY;
use super::super::biome::{BIOMES, SKY};
use super::plan::{BY_LONG, Finish, Kind, LEAST, MATERIALS, MOST, MOST_THINGS, NAME_LONG, Plan, SIGN_LONG, SLOPES, Thing, Tile};
use crate::sim::level::{Material, Slope};
use crate::sim::{FIRST_RULES, HEARTS, MOST_HEARTS, RULES};
use crate::sim::tape::Tape;
use std::sync::{Arc, OnceLock};

/// What every code starts with, and the version: the first for most levels, and others for those with bedrock and for those
/// with more hearts than usual or fewer.
pub(super) const MARK: &str = "UST";
const VERSION: u8 = 1;
const WITH_BEDROCK: u8 = 2;
const WITH_HEARTS: u8 = 3;
const WITH_SKY: u8 = 4;
/// This in its place says that it is a group: the letter G. No version of a level may ever have this number.
pub(super) const GROUP: u8 = 16;
/// How many of [`MATERIALS`] there were in the first version.
const FIRST_MATERIALS: usize = 5;
/// And how many kinds of things in the first three.
const FIRST_KINDS: usize = 18;
pub(super) const LETTERS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
pub(super) const RADIX: u64 = LETTERS.len() as u64;
/// There is one letter for the rules. By the time that is not enough, there should be a new version of all this.
const _: () = assert!((RULES as u64) < RADIX);
/// Letters in the checksum.
const CHECK: usize = 4;

/// No `.lvl` file is longer than this in bytes, nor more work to read than fifty of the biggest levels.
pub const LONGEST_FILE: usize = 4 << 20;
const MOST_WORK: i64 = 50 * MOST.0 as i64 * MOST.1 as i64;
/// A run with more changes than this is no run by anybody, and is left out.
const MOST_CHANGES: usize = 100_000;

pub(super) const DAMAGED: &str = "That code is damaged. Was all of it copied?";
pub(super) const NEWER: &str = "That code is from a newer version of the game.";
const NEWER_LEVEL: &str = "That level is from a newer version of the game.";
const NOTHING: &str = "There is no level code in that.";
const UNPROVEN: &str = "Whoever made that level has not finished it.";

// ------------------------------------------------------------ chances

/// The natural logarithm. The one in the standard library may differ in its last digit from one computer to the next,
/// and then their codes would too, but sums and products never do.
fn ln(x: f64) -> f64 {
    let bits = x.to_bits();
    let power = (bits >> 52) as i32 - 1023;
    let rest = f64::from_bits(bits & 0xf_ffff_ffff_ffff | 1023 << 52);
    let t = (rest - 1.0) / (rest + 1.0);
    let s = t * t;
    2.0 * t * (1.0 + s * (1.0 / 3.0 + s * (0.2 + s * (1.0 / 7.0 + s * (1.0 / 9.0 + s / 11.0))))) + power as f64 * std::f64::consts::LN_2
}

/// From a chance to where it is on a line on which chances can be added up. Nothing is ever quite certain.
fn stretch(p: f64) -> f64 {
    ln(p / (1.0 - p)).clamp(-8.0, 8.0)
}

/// And back.
fn squash(x: f64) -> f64 {
    // e to the -x, near enough.
    let mut e = 1.0 - x.clamp(-12.0, 12.0) / 1024.0;
    (0..10).for_each(|_| e *= e);
    1.0 / (1.0 + e)
}

fn mix(a: u64, b: u64) -> u64 {
    let v = (a ^ b.wrapping_mul(0x9e37_79b9_7f4a_7c15)).wrapping_mul(0xd6e8_feb8_6659_fd93);
    v ^ v >> 32
}

/// One number for several.
fn all(v: &[i64]) -> u64 {
    v.iter().fold(7, |h, v| mix(h, *v as u64))
}

/// What there is to ask. Each learns by itself, and so does each of its [`PARTS`].
#[derive(Clone, Copy)]
enum Ask {
    Column,
    Guess,
    Material,
    Slope,
    Letter,
    Width,
    Height,
    SpawnX,
    GoalX,
    Seed,
    Another,
    Step,
    Part,
    OnLikely,
    WhichLikely,
    RowStep,
    Way,
    Whole,
    Same,
    Long,
    Tall,
    Gold,
    Usual,
    Knob,
    Hundredths,
    HasRun,
    Settled,
    Change,
    Wait,
    Lean,
    LeanTo,
    Toggle,
    Edges,
    Tail,
    Bedrock,
    Cloud,
}

const ASKS: usize = Ask::Cloud as usize + 1;
const PARTS: usize = 8;
/// Most contexts to a question.
const INPUTS: usize = 6;
/// How well a context is known makes a difference to how far it is trusted.
const TIMES: usize = 6;
const SLOTS: usize = 1 << 17;

/// How often something was yes in one context.
#[derive(Clone, Copy)]
struct Slot {
    key: u32,
    chance: f32,
    times: f32,
}

#[derive(Clone)]
struct Model {
    slots: Vec<Slot>,
    weights: Vec<[f32; INPUTS]>,
}

impl Model {
    fn new() -> Self {
        let slot = Slot { key: 0, chance: 0.5, times: 0.0 };
        Self { slots: vec![slot; SLOTS], weights: vec![[0.2; INPUTS]; ASKS * PARTS * TIMES] }
    }

    /// Where a context is, or a place for it instead of one that is hardly known.
    fn slot(&mut self, h: u64) -> usize {
        let (key, home) = (h as u32, (h >> 32) as usize % SLOTS);
        let near = (0..4).map(|i| home ^ i);
        if let Some(at) = near.clone().find(|i| self.slots[*i].key == key) {
            return at;
        }
        let at = near.min_by(|a, b| self.slots[*a].times.total_cmp(&self.slots[*b].times)).unwrap_or(home);
        self.slots[at] = Slot { key, chance: 0.5, times: 0.0 };
        at
    }

    /// What the lessons said should not outweigh the level at hand.
    fn settle(&mut self) {
        self.slots.iter_mut().for_each(|s| s.times = s.times.min(30.0));
    }
}

/// How many times a context counts at most, and how fast the weights move. Tiles are much the same in every level, and
/// things are not.
fn pace(ask: Ask) -> (f32, f64) {
    match ask {
        Ask::Guess | Ask::Column => (1000.0, 0.005),
        Ask::Letter => (250.0, 0.005),
        _ => (9.0, 0.01),
    }
}

/// Writes answers down as one long number, or reads them back from it. What it keeps is how much of the number is still
/// open, and it settles the next letter as soon as there is no doubt left about that.
struct Coder {
    model: Model,
    writes: bool,
    /// The letters, as numbers.
    letters: Vec<u8>,
    /// Of a writer, the number behind the letters so far. Of a reader, how far into the range its number is.
    low: u64,
    range: u64,
    at: usize,
    /// Whether what was read cannot have been written.
    bad: bool,
    /// Whether there may be bedrock: see [`WITH_BEDROCK`]. And whether there may be anything from the sky: see [`WITH_SKY`].
    bedrock: bool,
    sky: bool,
}

/// The range is between these, which leaves room for chances of 1 in 65,536.
const TOP: u64 = RADIX.pow(10);
const NEXT: u64 = RADIX.pow(9);
/// Letters a reader has to look ahead.
const AHEAD: usize = 10;

impl Coder {
    fn writer(model: Model) -> Self {
        Self { model, writes: true, letters: Vec::new(), low: 0, range: TOP, at: 0, bad: false, bedrock: false, sky: false }
    }

    fn reader(model: Model, letters: Vec<u8>) -> Self {
        let mut c = Self { writes: false, letters, ..Self::writer(model) };
        for _ in 0..AHEAD {
            c.low = c.low * RADIX + c.next();
        }
        c
    }

    /// The next letter. After the last there are noughts, but not for longer than a reader looks ahead.
    fn next(&mut self) -> u64 {
        self.at += 1;
        self.bad |= self.at > self.letters.len() + AHEAD;
        self.letters.get(self.at - 1).map_or(0, |l| *l as u64)
    }

    fn add(&mut self, n: u64) {
        self.low += n;
        if self.low >= TOP {
            self.low -= TOP;
            for l in self.letters.iter_mut().rev() {
                *l = (*l + 1) % RADIX as u8;
                if *l != 0 {
                    break;
                }
            }
        }
    }

    /// Goes on with a part of the range: where it begins, and how much of it there is.
    fn narrow(&mut self, from: u64, range: u64) {
        if self.writes { self.add(from) } else { self.low -= from }
        self.range = range;
        while self.range <= NEXT {
            self.range *= RADIX;
            if self.writes {
                self.letters.push((self.low / NEXT) as u8);
                self.low = self.low % NEXT * RADIX;
            } else {
                self.low = self.low * RADIX + self.next();
            }
        }
    }

    /// The letters of a writer that is done.
    fn finish(mut self) -> Vec<u8> {
        // Any number in the range will do, and there is always one with nothing but noughts after its first letter.
        self.add(NEXT - 1);
        self.letters.push((self.low / NEXT) as u8);
        self.letters
    }

    /// One of so many that are all as likely.
    fn among(&mut self, n: u32, v: u32) -> u32 {
        let part = self.range / n as u64;
        // Nobody writes in what is left over.
        let v = if self.writes { v.min(n - 1) } else { (self.low.min(part * n as u64 - 1) / part) as u32 };
        self.low = if self.writes { self.low } else { self.low.min(part * n as u64 - 1) };
        self.narrow(part * v as u64, part);
        v
    }

    /// Yes or no, foretold from contexts.
    fn bit(&mut self, ask: Ask, part: usize, contexts: &[u64], bit: bool) -> bool {
        let set = ask as usize * PARTS + part;
        let mut found = [(0usize, 0usize, 0.0f64); INPUTS];
        let mut sum = 0.0;
        for (i, c) in contexts.iter().enumerate() {
            let at = self.model.slot(mix(mix(*c, i as u64 + 1), set as u64));
            let s = self.model.slots[at];
            let known = [1.0, 2.0, 4.0, 8.0, 20.0].iter().filter(|n| s.times >= **n).count();
            found[i] = (at, set * TIMES + known, stretch(s.chance as f64));
            sum += found[i].2 * self.model.weights[found[i].1][i] as f64;
        }
        let p = squash(sum);
        let yes = (self.range >> 16) * ((p * 65536.0) as u64).clamp(12, 65524);
        let bit = if self.writes { bit } else { self.low < yes };
        if bit { self.narrow(0, yes) } else { self.narrow(yes, self.range - yes) }
        let truth = if bit { 1.0 } else { 0.0 };
        let (most, rate) = pace(ask);
        for (i, (at, weight, x)) in found.into_iter().take(contexts.len()).enumerate() {
            self.model.weights[weight][i] += (rate * (truth - p) * x) as f32;
            let s = &mut self.model.slots[at];
            s.chance += (truth as f32 - s.chance) / (s.times + 1.3);
            s.times = (s.times + 1.0).min(most);
        }
        bit
    }

    /// The same with two things to go by, each alone and both together.
    fn flag(&mut self, ask: Ask, a: i64, b: i64, bit: bool) -> bool {
        self.bit(ask, 0, &[0, all(&[a]), all(&[b]), all(&[a, b])], bit)
    }

    /// The place of something in a short list: is it this one, or this?
    fn which(&mut self, ask: Ask, a: i64, n: usize, v: usize) -> usize {
        (0..n - 1).find(|i| self.flag(ask, a * 64 + *i as i64, *i as i64, v == *i)).unwrap_or(n - 1)
    }

    /// A number of any size, of which small ones are likelier: first how many digits it has in binary, then those.
    fn number(&mut self, ask: Ask, a: i64, b: i64, v: u32) -> u32 {
        let v = v as u64 + 1;
        let size = v.ilog2() as i64;
        let mut n = 0;
        while n < 32 && self.bit(ask, 0, &[all(&[n]), all(&[n, a]), all(&[n, b]), all(&[n, a, b])], size > n) {
            n += 1;
        }
        let mut got = 1u64;
        for i in (0..n).rev() {
            // The first digits say the most.
            let near = if n <= 4 || i >= n - 2 { got as i64 } else { 0 };
            let bit = self.bit(ask, 1, &[all(&[n, i, near]), all(&[n, i, near, a]), all(&[n, i, near, b])], v >> i & 1 == 1);
            got = got << 1 | bit as u64;
        }
        (got - 1).min(u32::MAX as u64) as u32
    }

    /// The same for one that may be below nought. No further from it than a billion or so.
    fn signed(&mut self, ask: Ask, a: i64, b: i64, v: i32) -> i32 {
        let contexts = [all(&[a]), all(&[b]), all(&[a, b])];
        if self.bit(ask, 2, &contexts, v == 0) {
            return 0;
        }
        let minus = self.bit(ask, 3, &contexts, v < 0);
        let n = self.number(ask, a, b, v.unsigned_abs().saturating_sub(1)).min(1 << 30) as i32 + 1;
        if minus { -n } else { n }
    }

    /// Words that end with a nought. What they are for is as good as a letter before the first.
    fn text(&mut self, what: u8, text: &str, most: usize) -> String {
        let mut got = vec![what];
        let mut from = text.bytes();
        loop {
            match self.letter(&got, from.next().unwrap_or(0)) {
                0 => break,
                // A letter takes four bytes at the most.
                _ if got.len() > most * 4 || self.bad => {
                    self.bad = true;
                    break;
                }
                l => got.push(l),
            }
        }
        String::from_utf8(got.split_off(1)).unwrap_or_else(|_| {
            self.bad = true;
            String::new()
        })
    }

    /// The next letter, going by the last few and by the word so far.
    fn letter(&mut self, before: &[u8], letter: u8) -> u8 {
        let last = |n: usize| before.iter().rev().take(n).fold(n as u64, |h, l| mix(h, *l as u64));
        let lower = |h: u64, l: &u8| mix(h, l.to_ascii_lowercase() as u64);
        let word = before.iter().rev().take_while(|l| l.is_ascii_alphabetic()).fold(8, lower);
        let known = [0, last(1), last(2), last(3), before.iter().rev().take(5).fold(5, lower), word];
        (0..8).rev().fold(1u32, |got, i| {
            let contexts = known.map(|k| mix(k, got as u64));
            got << 1 | self.bit(Ask::Letter, 0, &contexts, letter >> i & 1 == 1) as u32
        }) as u8
    }
}

// ------------------------------------------------------------ tiles

/// Small numbers as they are, and bigger ones roughly.
fn few(n: i32) -> i64 {
    if n < 6 { n as i64 } else { 5 + (n / 3).ilog2() as i64 }
}

/// What a tile most likely is, by those to its left and over it.
fn guess(left: Option<Tile>, up: Option<Tile>, up_left: Option<Tile>, down_left: Option<Tile>) -> Tile {
    let after = |t: Option<Tile>, has: Slope, then: Slope| t.and_then(|t| t.cell()).filter(|c| c.slope == Some(has)).map(|c| Tile::new(c.material, Some(then)));
    let slope = after(left, Slope::Up26A, Slope::Up26B)
        .or_else(|| after(left, Slope::Down26A, Slope::Down26B))
        .or_else(|| after(down_left, Slope::Up45, Slope::Up45))
        .or_else(|| after(down_left, Slope::Up26B, Slope::Up26A))
        .or_else(|| after(up_left, Slope::Down45, Slope::Down45))
        .or_else(|| after(up_left, Slope::Down26B, Slope::Down26A));
    let up = up.unwrap_or(Tile::AIR);
    match (slope, left) {
        (Some(s), _) => s,
        // There is ground under a slope.
        _ if up.slope().is_some() => up.plain(),
        // And air beside one that goes down.
        (_, Some(l)) if up.is_air() && matches!(l.slope(), Some(Slope::Down45 | Slope::Down26B)) => Tile::AIR,
        (_, Some(l)) => l.plain(),
        (_, None) => up,
    }
}

/// How a tile compares with a guess at the one beside it.
fn like(t: Option<Tile>, guess: Tile) -> i64 {
    match t {
        None => 0,
        Some(t) if t == guess => 1,
        Some(t) if t.is_air() => 2,
        Some(t) if t.plain() == guess.plain() => 3,
        Some(_) => 4,
    }
}

/// A tile that was none of the guesses: its material and its shape.
fn new_tile(c: &mut Coder, real: Tile, left: Option<Tile>, up: Option<Tile>, down_left: Option<Tile>) -> Tile {
    let about = |t: Option<Tile>| t.and_then(|t| t.material()).map_or(9, |m| m as i64);
    let m = MATERIALS.iter().position(|m| real.material() == Some(*m)).unwrap_or(0);
    let m = if c.bedrock && c.flag(Ask::Bedrock, about(left), about(up), real.material() == Some(Material::Bedrock)) {
        Material::Bedrock
    } else if c.sky && c.flag(Ask::Cloud, about(left), about(up), real.material() == Some(Material::Cloud)) {
        Material::Cloud
    } else {
        MATERIALS[c.which(Ask::Material, about(left) * 10 + about(up), FIRST_MATERIALS, m.min(FIRST_MATERIALS - 1))]
    };
    if m == Material::Pool {
        return Tile::flat(m);
    }
    let s = SLOPES.iter().position(|s| real.slope() == Some(*s)).map_or(0, |i| i + 1);
    let s = c.which(Ask::Slope, down_left.is_some_and(|t| t.is_air()) as i64, SLOPES.len() + 1, s);
    Tile::new(m, s.checked_sub(1).map(|i| SLOPES[i]))
}

/// Column by column, each from the top down. Most columns are just what one would expect after the last, and that is all
/// there is to say about them. In the others every tile is asked for: is it the guess, or else like the one over it, or
/// the one to its left, or air, or something new?
fn tiles(c: &mut Coder, p: &Plan, out: &mut Plan) {
    let (w, h) = out.size();
    let at = |out: &Plan, x: i32, y: i32| out.has(x, y).then(|| out.tile(x, y));
    // How long each row has been what it is.
    let mut same = vec![0; h as usize];
    // Columns since the last with something new in it, and the row where that was.
    let (mut since, mut row) = (0, 0);
    for x in 0..w {
        if c.bad {
            return;
        }
        let mut usual = true;
        for y in 0..h {
            let t = guess(at(out, x - 1, y), at(out, x, y - 1), at(out, x - 1, y - 1), at(out, x - 1, y + 1));
            usual &= p.tile(x, y) == t;
            out.set(x, y, t);
        }
        let slopes = |x: i32| (0..h).filter(|y| out.tile(x, *y).slope().is_some()).count() as i64;
        let edges = (1..h).filter(|y| out.tile(x - 1, *y) != out.tile(x - 1, *y - 1)).count() as i64;
        let ago = few(since);
        let contexts = [all(&[ago, (x == 0) as i64]), all(&[ago, slopes(x - 1), slopes(x)]), all(&[ago, edges])];
        let usual = c.bit(Ask::Column, 0, &contexts, usual);
        since = if usual { since + 1 } else { 0 };
        // How far down the tile above goes on, and whether there was something new in this column yet.
        let (mut run, mut seen) = (0, false);
        for y in 0..h {
            let (l, u) = (at(out, x - 1, y), at(out, x, y - 1));
            if !usual {
                let (ul, dl) = (at(out, x - 1, y - 1), at(out, x - 1, y + 1));
                let further = [at(out, x - 2, y), at(out, x, y - 2), at(out, x - 1, y - 2), at(out, x - 1, y + 2)];
                let guesses = [guess(l, u, ul, dl), u.unwrap_or(Tile::AIR).plain(), l.unwrap_or(Tile::AIR).plain(), Tile::AIR];
                let mut wrong = 0;
                let right = guesses.into_iter().enumerate().find(|(i, g)| {
                    if guesses[..*i].contains(g) {
                        return false;
                    }
                    let like = |t: Option<Tile>| like(t, *g);
                    let number = |t: Option<Tile>| t.map_or(99, |t| t.number() as i64);
                    let shape = if g.is_air() { 0 } else { 1 + g.slope().map_or(0, |s| s as i64 + 1) };
                    let i = *i as i64;
                    let with = |more: &[i64]| more.iter().fold(all(&[i, shape, like(l), like(u), seen as i64]), |h, v| mix(h, *v as u64));
                    let contexts = [
                        with(&[like(ul), like(dl), like(further[0]), like(further[1]), like(further[2]), like(further[3])]),
                        all(&[i, seen as i64, number(l), number(u), number(ul), number(dl)]),
                        with(&[like(ul), few(same[y as usize])]),
                        with(&[like(ul), few(run)]),
                        with(&[(y - row).signum() as i64, few((y - row).abs())]),
                    ];
                    let part = (i.min(1) as usize * 4) | ((like(l) == like(u)) as usize * 2) | seen as usize;
                    let yes = c.bit(Ask::Guess, part, &contexts, p.tile(x, y) == *g);
                    wrong += !yes as i32;
                    yes
                });
                let t = right.map_or_else(|| new_tile(c, p.tile(x, y), l, u, dl), |(_, g)| g);
                if wrong > 0 {
                    seen = true;
                    row = if Some(t) == u { row } else { y };
                }
                out.set(x, y, t);
            }
            let t = at(out, x, y);
            same[y as usize] = if t == l { same[y as usize] + 1 } else { 0 };
            run = if t == u { run + 1 } else { 0 };
        }
    }
}

fn is_floor(p: &Plan, x: i32, y: i32) -> bool {
    p.tile(x, y).cell().is_some_and(|c| c.slope.is_none() && c.material != Material::Pool) && p.tile(x, y - 1).is_air()
}

/// The rows of a column where something can stand, or where something can hang.
fn likely_rows(p: &Plan, x: i32, hangs: bool) -> Vec<i32> {
    let is_roof = |y: i32| y > 0 && !p.tile(x, y - 1).is_air() && p.tile(x, y).is_air();
    (0..p.size().1).filter(|y| if hangs { is_roof(*y) } else { is_floor(p, x, *y) }).collect()
}

/// A row, which is most likely one of these, and near the last one.
fn row(c: &mut Coder, what: i64, mut likely: Vec<i32>, last: i32, went: i32, y: i32) -> i32 {
    likely.sort_by_key(|v| ((v - last).abs(), *v));
    if !likely.is_empty() && c.flag(Ask::OnLikely, what, 0, likely.contains(&y)) {
        for (i, v) in likely.iter().enumerate() {
            let (left, off) = ((likely.len() - i - 1).min(4) as i64, (v - last).abs().min(3) as i64);
            if left == 0 || c.flag(Ask::WhichLikely, what * 8 + left, off * 8 + i.min(3) as i64, *v == y) {
                return *v;
            }
        }
    }
    last + c.signed(Ask::RowStep, what, went.signum() as i64 * few(went.abs()), y - last)
}

// ------------------------------------------------------------ things

/// What there is to say about a kind of thing. This is not asked of [`Kind::nature`], for codes that are out there have
/// to stay readable when something in there changes.
#[derive(Clone, Copy)]
struct Form {
    /// Whether it hangs, stands, or neither.
    hangs: Option<bool>,
    /// Whether x can be between tiles, and y.
    between: (bool, bool),
    long: bool,
    tall: bool,
    way: bool,
    gold: bool,
    /// What its numbers usually are and their steps, in hundredths.
    n: Option<(i32, i32)>,
    m: Option<(i32, i32)>,
    /// What its words are for, and how many letters there can be.
    words: Option<(u8, usize)>,
}

/// What texts are for.
const NAME: u8 = 1;
const BY: u8 = 2;
const SIGN: u8 = 3;
/// And from here on they are pictures of each biome.
const PICTURE: u8 = 16;

fn form(kind: Kind, biome: usize) -> Form {
    let tile = Form { hangs: None, between: (false, false), long: false, tall: false, way: false, gold: false, n: None, m: None, words: None };
    let stands = Form { hangs: Some(false), ..tile };
    let floats = Form { between: (true, true), ..tile };
    match kind {
        Kind::Bramble => Form { long: true, ..stands },
        Kind::Anemone => Form { long: true, n: Some((0, 1000)), ..stands },
        Kind::Shard => Form { hangs: Some(true), n: Some((400, 50)), ..tile },
        Kind::Spring => Form { n: Some((500, 50)), ..stands },
        Kind::Crumble | Kind::Chime => Form { long: true, ..tile },
        Kind::Wind => Form { long: true, tall: true, way: true, n: Some((160, 5)), ..tile },
        Kind::Sparkle | Kind::Speed => floats,
        Kind::Bell => tile,
        Kind::Swing => Form { gold: true, n: Some((500, 50)), ..floats },
        Kind::Balloon => Form { n: Some((300, 50)), ..floats },
        Kind::Cannon => Form { gold: true, n: Some((4500, 500)), m: Some((80, 10)), ..tile },
        Kind::Paper => Form { long: true, tall: true, n: Some((100_000, 5000)), ..tile },
        Kind::Hint => Form { words: Some((SIGN, SIGN_LONG)), ..stands },
        Kind::Arrow => Form { way: true, ..stands },
        Kind::Prop => Form { between: (true, false), gold: true, words: Some((PICTURE + biome as u8, 24)), ..stands },
        Kind::Eye => Form { n: Some((100, 10)), ..floats },
        Kind::Kicker => Form { tall: true, way: true, ..tile },
        Kind::Wire => Form { gold: true, n: Some((1000, 50)), m: Some((300, 50)), ..floats },
        Kind::Wink => Form { long: true, tall: true, way: true, ..tile },
        Kind::Firefly => floats,
        Kind::Dark => Form { way: true, n: Some((500, 50)), ..tile },
    }
}

/// Numbers in a plan are whole hundredths.
fn hundredths(v: f64) -> i32 {
    (v * 100.0).round() as i32
}

/// A number of a thing: the same as the last one's, or so many steps from what it usually is, or anything.
fn knob(c: &mut Coder, what: i64, about: i64, (usual, step): (i32, i32), last: Option<f64>, v: f64) -> f64 {
    if let Some(l) = last
        && c.flag(Ask::Same, what, about, l == v)
    {
        return l;
    }
    let off = hundredths(v) - usual;
    let on_step = c.flag(Ask::Usual, what, about, off % step == 0);
    let off = if on_step { c.signed(Ask::Knob, what, about, off / step).saturating_mul(step) } else { c.signed(Ask::Hundredths, what, about, off) };
    usual.saturating_add(off) as f64 / 100.0
}

/// Hundredths past a whole tile.
fn part(c: &mut Coder, what: i64, v: i32) -> i32 {
    const USUAL: [i32; 4] = [0, 50, 25, 75];
    let i = USUAL.iter().position(|u| *u == v).unwrap_or(4 + (v % 5 != 0) as usize);
    match c.which(Ask::Part, what, 6, i) {
        4 => c.among(20, v as u32 / 5) as i32 * 5,
        5 => c.among(100, v as u32) as i32,
        i => USUAL[i],
    }
}

fn things(c: &mut Coder, p: &Plan, out: &mut Plan) {
    let (w, h) = out.size();
    let mut from = p.things.iter().peekable();
    let kinds = if c.sky { Kind::ALL.len() } else { FIRST_KINDS };
    for (k, kind) in Kind::ALL.into_iter().enumerate().take(kinds) {
        let f = form(kind, out.biome);
        let k = k as i64;
        let mut last: Option<Thing> = None;
        let (mut step, mut went) = (0, 0i32);
        let mut count = 0;
        // They are in order, so each is no further left than the last.
        while c.flag(Ask::Another, k * 4 + count.min(3), count.min(9), from.peek().is_some_and(|t| t.kind == kind)) {
            let blank = Thing { kind, x: 0.0, y: 0.0, w: 1, h: 1, n: 0.0, m: 0.0, gold: false, way: 0, words: String::new() };
            let t = from.next().unwrap_or(&blank);
            let l = last.as_ref();
            let mut n = blank.clone();
            let (x, y) = (hundredths(t.x), hundredths(t.y));
            let (last_x, last_y) = l.map_or((-1, out.spawn.1), |t| (t.x.floor() as i32, t.y.floor() as i32));
            step = c.number(Ask::Step, k, few(step as i32), (x.div_euclid(100) - last_x) as u32);
            count += 1;
            if c.bad || step > (w - last_x) as u32 || out.things.len() == MOST_THINGS {
                c.bad = true;
                return;
            }
            let new_x = last_x + step as i32;
            n.x = (new_x * 100 + if f.between.0 { part(c, k * 2, x.rem_euclid(100)) } else { 0 }) as f64 / 100.0;
            let likely = f.hangs.map_or(Vec::new(), |hangs| likely_rows(out, new_x.clamp(0, w - 1), hangs));
            let new_y = row(c, k, likely, last_y, went, y.div_euclid(100)).clamp(-1, h);
            went = new_y - last_y;
            n.y = (new_y * 100 + if f.between.1 { part(c, k * 2 + 1, y.rem_euclid(100)) } else { 0 }) as f64 / 100.0;
            if f.way {
                n.way = c.which(Ask::Way, k * 4 + l.map_or(3, |l| l.way as i64), 3, t.way as usize) as u8;
            }
            let way = n.way as i64;
            if f.long {
                // Thorns are often all over the floor of a pit.
                let whole = if f.hangs.is_some() { (new_x..w).take_while(|x| is_floor(out, *x, new_y)).count() as i32 } else { 0 };
                n.w = if whole > 0 && c.flag(Ask::Whole, k, few(whole), t.w == whole) {
                    whole
                } else if let Some(l) = l.filter(|l| c.flag(Ask::Same, k + 100, 0, l.w == t.w)) {
                    l.w
                } else {
                    c.number(Ask::Long, k, way, (t.w - 1) as u32).min(MOST.0 as u32) as i32 + 1
                };
            }
            // Paper is only ever long or tall.
            if f.tall && !(kind == Kind::Paper && n.w > 1) {
                n.h = if let Some(l) = l.filter(|l| c.flag(Ask::Same, k + 200, 0, l.h == t.h)) {
                    l.h
                } else {
                    c.number(Ask::Tall, k, way, (t.h - 1) as u32).min(MOST.1 as u32) as i32 + 1
                };
            }
            if f.gold {
                n.gold = c.flag(Ask::Gold, k, l.map_or(2, |l| l.gold as i64), t.gold);
            }
            let about = way * 2 + n.gold as i64;
            if let Some(usual) = f.n {
                n.n = knob(c, k, about, usual, l.map(|l| l.n), t.n);
            }
            if let Some(usual) = f.m {
                n.m = knob(c, k + 50, about, usual, l.map(|l| l.m), t.m);
            }
            if let Some((what, most)) = f.words {
                n.words = c.text(what, &t.words, most);
            }
            last = Some(n.clone());
            out.things.push(n);
        }
    }
}

// ------------------------------------------------------------ the run

/// What is held is a lean, from 0 to 32 with 16 in the middle, and three bits for down, jump and kick. Three more say
/// which of those have just been pressed or let go. See [`Tape`].
fn run(c: &mut Coder, t: &Tape) -> Option<Tape> {
    let settled = c.flag(Ask::Settled, 0, 0, t.settled);
    let mut keys: Vec<(u32, u16)> = Vec::new();
    let (mut tick, mut held) = (0u32, 16u16);
    // What changed last, and how long before that.
    let (mut last, mut ago) = (0, 0);
    while c.flag(Ask::Change, 0, 0, keys.len() < t.presses()) {
        if c.bad || keys.len() == MOST_CHANGES {
            return None;
        }
        let (at, v) = t.changes().get(keys.len()).copied().unwrap_or_default();
        let holds = |i: u16| held >> i & 1 == 1;
        let now = (held >> 6 & 7) as i64 * 4 + [0, 16, 32].iter().position(|l| *l == held & 63).unwrap_or(3) as i64;
        let wait = c.number(Ask::Wait, now, last, at.saturating_sub(tick));
        tick = tick.checked_add(wait)?;
        let wait = few(wait.min(9999) as i32);
        let lean = held & 63;
        let mut next = held;
        let mut what = c.bit(Ask::Lean, 0, &[all(&[now]), all(&[now, last]), all(&[wait, last]), all(&[last, ago])], v & 63 != lean) as i64;
        if what == 1 {
            let to = [0, 16, 32].iter().position(|l| *l == v & 63).unwrap_or(3);
            let to = match c.which(Ask::LeanTo, last * 64 + lean as i64, 4, to) {
                3 => (lean as i32 + c.signed(Ask::LeanTo, 0, 0, (v & 63) as i32 - lean as i32)) as u16 & 63,
                i => i as u16 * 16,
            };
            next = next & !63 | to;
        }
        for i in 6..9 {
            let contexts = [all(&[now, what]), all(&[now, last, what]), all(&[wait, holds(i) as i64, what]), all(&[last, ago, what])];
            let changes = c.bit(Ask::Toggle, i as usize - 6, &contexts, (v ^ held) >> i & 1 == 1);
            next ^= (changes as u16) << i;
            what = what * 2 + changes as i64;
        }
        // Nearly always those follow from the rest.
        let on = |i: u16| (next & !held) >> i & 1;
        let edges = on(7) | ((held & !next) >> 7 & 1) << 1 | on(8) << 2;
        let edges = if c.flag(Ask::Edges, what, 0, v >> 9 == edges) { edges } else { c.among(8, v as u32 >> 9) as u16 };
        keys.push((tick, next | edges << 9));
        (held, last, ago) = (next, what, wait);
    }
    let len = tick.checked_add(c.number(Ask::Tail, 0, 0, t.ticks().saturating_sub(tick)))?;
    Tape::from_changes(keys, len, settled)
}

// ------------------------------------------------------------ the whole level

/// All there is to a level, in its order. A writer gives back what it wrote, and a reader what it read, whatever `p` is.
fn level(c: &mut Coder, p: &Plan) -> Result<Plan, &'static str> {
    let (w, h) = p.size();
    let w = c.number(Ask::Width, 0, 0, (w - LEAST.0) as u32);
    let h = c.number(Ask::Height, 0, 0, (h - LEAST.1) as u32);
    if c.bad || w > (MOST.0 - LEAST.0) as u32 || h > (MOST.1 - LEAST.1) as u32 {
        return Err(DAMAGED);
    }
    let mut out = Plan::blank(w as i32 + LEAST.0, h as i32 + LEAST.1);
    let (w, h) = out.size();
    out.biome = c.among(16, p.biome as u32) as usize;
    if out.biome >= BIOMES.len() {
        return Err(NEWER);
    }
    tiles(c, p, &mut out);

    let x = c.number(Ask::SpawnX, 0, 0, p.spawn.0 as u32).min(w as u32 - 1) as i32;
    let y = row(c, 40, likely_rows(&out, x, false), h / 2, 0, p.spawn.1);
    out.spawn = (x, y.clamp(0, h));
    let x = w - 1 - c.number(Ask::GoalX, 0, 0, (w - 1 - p.goal.0) as u32).min(w as u32 - 1) as i32;
    let y = row(c, 41, likely_rows(&out, x, false), out.spawn.1, 0, p.goal.1);
    out.goal = (x, y);
    out.scatter.seed = if c.flag(Ask::Seed, 0, 0, p.scatter.seed < 1 << 16) {
        c.number(Ask::Seed, 0, 0, p.scatter.seed)
    } else {
        c.among(1 << 16, p.scatter.seed >> 16) << 16 | c.among(1 << 16, p.scatter.seed & 0xffff)
    };
    out.scatter.lush = knob(c, 42, 0, (100, 25), None, p.scatter.lush);
    out.name = c.text(NAME, &p.name, NAME_LONG);
    out.by = c.text(BY, &p.by, BY_LONG);
    things(c, p, &mut out);
    if c.flag(Ask::HasRun, 0, 0, p.finish.is_some()) {
        let nothing = Tape::default();
        let tape = run(c, p.finish.as_ref().map_or(&nothing, |f| &f.tape)).ok_or(DAMAGED)?;
        // On what is for whoever has all of the code.
        out.finish = Some(Finish { tape: Arc::new(tape), on: String::new() });
    }
    if c.bad { Err(DAMAGED) } else { Ok(out) }
}

/// Every picture of scenery there was in the first version, by biome. Others are only longer to spell.
const PICTURES: [&str; 9] = [
    "bush_a bush_b flower_a flower_b log mushroom pine_a pine_arch pine_b pine_c pine_crown rock_a rock_b split_boulder tuft_a tuft_b",
    "bush_a bush_b horn_a horn_b horn_big horn_big_l ribcage rock_a rock_b tuft_a tuft_b windsock",
    "coral_a coral_b coral_c kelp_a kelp_b rock_a rock_b shell tuft_a tuft_b",
    "bulb bush_a doorway flower_a knot rock_a rock_b tuft_a tuft_b vine_a vine_b",
    "banner column column_broken crystal_a crystal_b crystal_c flower_a rock_a rock_b sun_disc tuft_a tuft_b",
    "barrel bell_frame bush_a bush_b chimney cottage lamp_post lantern pine_a pine_b rock_a rock_b snowman tuft_a tuft_b well",
    "arch bush_a bush_b flower_a flower_b pinwheel pot prism puddle rock_a rock_b sunflower tree_a tree_b tuft_a tuft_b",
    "booth bulb_mast candyfloss funny_mirror gallopers high_striker lost_balloon organ playbill popcorn stake teddy tickets tin_cans tuft_a tuft_b",
    "artists_door clubs costume_trunk drum_stack floodlight flower_a lion_wagon mast megaphone star_ball stool top_hat tub tuft_a tuft_b unicycle weights",
];

/// The words most signs are made of, then typical names, which start with a dash, and typical signs.
const WORDS: &str = r"the and you to a of in is it for on with that this your be are not have from at as all but can will one out up what when who
there their they them then than these those here where how why which while because before after again always never every ever
some any more most many much little few other another only just also even still too very so if or no yes now soon today
go get make take give find look see know think want need use try keep let stop start turn move run walk jump land fall fly climb
hold press push pull hit miss catch throw break open close bring leave stay wait watch listen follow lead win lose save play
back down over under up into onto off through across around between behind beside beyond above below near far away along past
left right top bottom middle side end edge corner inside outside front first last next second third two three four five ten
big small long short high low fast slow quick hard easy soft deep dark light bright hot cold new old good bad best better great
nice fun cool crazy wild secret hidden safe dangerous careful ready sure lucky lost alone little tiny giant double
level world game map path road way bridge tower castle cave tunnel hole pit gap hill mountain valley river lake sea sky cloud
star sun moon rain snow storm wind fire ice water rock stone wood tree leaf flower grass garden forest jungle desert island beach
floor wall roof ceiling ledge platform ground slope ramp step door gate window room house home city town park party circus tent
spring bell balloon cannon lantern paper sparkle speed boost thorns spikes needles poison pool rubber rainbow horn hoof unicorn
time second minute moment day night morning today record score medal gold silver bronze race finish line goal prize gift present
friend enemy boss king queen hero dragon monster ghost witch bean cat dog horse bird fish frog bee bug
don't can't won't you're it's that's there's let's I'm I'll didn't isn't doesn't what's here's we're they're
going coming running jumping falling flying looking waiting watching trying getting making being having something nothing everything
- Brave Hill
- Sleepy Staircase
- Crooked Shortcut
- Hasty Canter
- Wobbly Meadow
- Secret Ravine
- Second Horn
- Polite Gallop
- Thirsty Detour
- Upside-down Teapot
- Reluctant Bridge
- Moonlit Parade
- Borrowed Puddle
- Stubborn Chimney
- Dizzy Orchard
- Quiet Tumble
- Lopsided Postcard
- Ticklish Ladder
- Unlikely Picnic
- Runaway Hoofbeat
- Forgotten Cloud
- Slippery Errand
- Cheerful Lookout
- Spare Sock
- The First Level
- My Level
- Untitled
- Test
- Level 1
- Level 2
- Spring Garden
- Sunny Hills
- Cloud Castle
- Rainbow Bridge
- The Lost Temple
- Crystal Cave
- Bean's Big Adventure
- Unicorn Run
- Speed Run
- Easy Mode
- Too Hard
- Impossible!
- Don't Look Down
- The Floor is Lava
- Leap of Faith
- Wall Jump Tower
- Up and Away
- Into the Deep Dark Forest
- Night Garden
- Desert Storm
- Starlight
- Midnight Carnival
- Bouncy Balloons
- Cannon Fire
- Lantern Light
- Thorn Alley
- The Long Climb
- Down the Rabbit Hole
- Race to the Top
- Home Again
- The End
- The Tower
- Slippery Slope
- The Great Escape
- Hop, Skip and Jump
- Ring the Bells
- Wind in the Willows
- Snow Day
- Mushroom Valley
- Fun House
- Secret Passage
- Final Challenge
Hello!
Welcome to my level!
Good luck!
Well done!
You made it!
Almost there!
Keep going!
Try again
This way!
Not that way...
Go left
Go right
Go up
Look up!
Look out!
Watch out for the spikes!
Watch your step
Be careful here.\nIt is a long way down
Don't fall!
Don't stop!
Don't touch the thorns
Ready? Steady? Go!
Run!
Jump!
Jump now!
Jump over the gap
Jump off the wall
Jump on the spring to go higher
Jump, then jump again to blink
Press {jump} to jump
Hold {jump} to go higher
Hold {kick} to stick to the wall
Press {kick} to stick to the ceiling,\nthen let go to launch
Press {restart} to start again
Use {move} to move
Hold down and press {jump} to drop through the floor
Kick off the wall and jump back
Stick to the roof and launch through the cave
The wind will carry you across
Ride the wind up to the top
Catch the lantern and swing over the pit
Let go when it is green
Pop the balloons with your horn
Hit the bell to open the way
Shoot out of the cannon
Break through the paper at full speed
The platforms fall when you stand on them
There is a secret under the floor
There is a faster way.\nCan you find it?
The short way is hard, the long way is easy
You need a lot of speed for this one
You can do it!
Take a break, you have earned it
Thanks for playing!
Made by me
What are you waiting for?
How did you get here?
Nothing to see here
The goal is just over that hill
Can you beat my time?
One more jump and you are there
If you miss, you have to go back and do it all again";

/// Eight of the game's own levels as they were in the first version, with "Hello!" on every sign and a run in two of them.
/// Each is written as [`level`] does, by what there was to learn from all before it.
const LESSONS: [&str; 8] = [
    "0PaiI4hfaOTivrTBA2ij4FKldfEzK0ivkuydKYl5oOMdWcniWKxmvtrwFjEEz3p6894IrD4RIreoLTGCPPuu7OiLuI7A0kYqpvNgGDAPboBbl12W",
    "8CfH3owiyuFSvyIkRJjaiQv8f92jnnY74cGoqoVXxk013SvkUP2S9IV45bdGfFvS7U3u9NO138ETOKUb2uB2SnjMTyRQPlneiIbWe",
    "5JoYHEhDB7YxnQu3z2qTLebDxMocqqBu3uaphmIeDs6rnH1ngYiEDitzexG8lGayMwMmaXwnnhvPNMz1mkb2bKrQU7pYGTyCEmIoPO0L8hSMdSSV70gACnkuAP6qCXkc2xNxFGPcQiYZ3Bh1dbKDPpxHj4JPumfySjGScuhsZ2ShqxP04yp0l0THSED0",
    "eY2OCuIJPa1rqpVePpCeRK7l9gCGvXEB7E9ArNWVSK8ZJrsaMimjygiAwaq3cQMarY5oj9c1o4uGaZ33GSc2IcZuFhLGe9JIsNZc8aI8nybzMXVjv5tDIkYVPdV4cztSXhpyZHiGuXHdouj5UG",
    "SVuT223RlVm4J2BhQyCeqecIFQTRaYdviNhqE3d2j6KCuzEX6csXQQyp4miUsXkfYYBdkgmmiAN2NALX0EZFIFsKtdIbiFrKR7tep57ZNB9PxLeGVu2EPUVHq26EUM446BSOy9J0bFwRZJYO9yOCgJZPwJOWLF",
    "U6oh3aqlGK4TawAcseHkjoCBVrRf4NPwVCPUhD5voJa1zleMHY7eeZQ8eWCxcDuq6IWrFBFrWVjdN5P4nLCGisrk2xUtRHqIp44ljG4c",
    "IH21aaEzNZaeaxYvYmpjoRsWnd04Fe1DIRClJJcEquYSTp40MFV1a9qggKdaO51rUVURs8WobDkdtZhK0QXAEWQX3wuu7cMbCz8SPSh8QVW7HMBuh2SGDO3XojdRbnyJS1ppFpdPsv",
    "DiLDt1ItAsFtoN3rG8GQRpXCJXtK1nbGvBcJ4o9mKTlxzGRYZ3AsM2V244Acyhx9k4HMNnuUKMt9Tz4ZU0OvhXeCTD8SKKWXZ0dOrcEVMir93BeFXg28hwRCAG7949vhW3ydIJE1wNOMwJ5NYZdIVhf44ANxiheCIZT47WrTP",
];

/// What both sides know before they begin.
fn taught() -> Model {
    static TAUGHT: OnceLock<Model> = OnceLock::new();
    let teach = || {
        // Nobody wants what this writes, only what it learns by it.
        let mut c = Coder::writer(Model::new());
        for line in WORDS.lines() {
            let (what, text) = line.strip_prefix("- ").map_or((SIGN, line), |name| (NAME, name));
            c.text(what, &text.replace("\\n", "\n"), SIGN_LONG);
        }
        for (i, names) in PICTURES.iter().enumerate() {
            for name in names.split(' ') {
                c.text(PICTURE + i as u8, name, 24);
            }
        }
        for lesson in LESSONS {
            let letters = lesson.bytes().filter_map(number_of).collect();
            c = Coder::reader(c.model, letters);
            level(&mut c, &Plan::blank(0, 0)).expect("a lesson is a level");
        }
        c.model.settle();
        c.model
    };
    TAUGHT.get_or_init(teach).clone()
}

// ------------------------------------------------------------ codes

/// A letter's place in [`LETTERS`].
pub(super) fn number_of(letter: u8) -> Option<u8> {
    match letter {
        b'0'..=b'9' => Some(letter - b'0'),
        b'A'..=b'Z' => Some(letter - b'A' + 10),
        b'a'..=b'z' => Some(letter - b'a' + 36),
        _ => None,
    }
}

/// FNV-1a, a number at a time.
fn sum(so_far: u64, n: u8) -> u64 {
    (so_far ^ n as u64).wrapping_mul(0x0100_0000_01b3)
}

const SUM: u64 = 0xcbf2_9ce4_8422_2325;

fn check(sum: u64) -> [u8; CHECK] {
    let sum = sum % RADIX.pow(CHECK as u32);
    std::array::from_fn(|i| (sum / RADIX.pow((CHECK - 1 - i) as u32) % RADIX) as u8)
}

/// A code out of its parts.
pub(super) fn spell(version: u8, body: &[u8]) -> String {
    let check = check(body.iter().fold(sum(SUM, version), |s, n| sum(s, *n)));
    let numbers = std::iter::once(version).chain(check).chain(body.iter().copied());
    MARK.chars().chain(numbers.map(|n| LETTERS[n as usize] as char)).collect()
}

/// The level as a code to pass on, with the time it was finished in and the run that proves it. There is none for a level
/// that whoever made it has not finished.
pub fn share(plan: &Plan) -> Result<String, String> {
    plan.may_be_shared()?;
    if plan.finish.as_ref().is_some_and(|f| f.tape.presses() > MOST_CHANGES) {
        return Err("Your run is too long for a code. Send the file.".into());
    }
    Ok(to_code(plan))
}

/// Whether there is anything in it that the first three versions know nothing of.
fn uses_sky(p: &Plan) -> bool {
    p.tiles().iter().any(|t| t.material() == Some(Material::Cloud)) || p.things.iter().any(|t| Kind::ALL[FIRST_KINDS..].contains(&t.kind))
}

/// Any level as a code.
pub(super) fn to_code(plan: &Plan) -> String {
    let mut p = plan.clone();
    p.tidy();
    p.finish = p.finish.filter(|f| f.tape.presses() <= MOST_CHANGES);
    let bedrock = p.tiles().iter().any(|t| t.material() == Some(Material::Bedrock));
    let sky = uses_sky(&p);
    let hearts = (sky || p.hearts != HEARTS).then_some(p.hearts as u8);
    let version = match (sky, hearts, bedrock) {
        (true, ..) => WITH_SKY,
        (_, Some(_), _) => WITH_HEARTS,
        (_, None, true) => WITH_BEDROCK,
        (_, None, false) => VERSION,
    };
    let mut c = Coder { bedrock: version != VERSION, sky, ..Coder::writer(taught()) };
    // A writer has nothing to complain about.
    let _ = level(&mut c, &p);
    let body: Vec<u8> = std::iter::once(p.rules as u8).chain(hearts).chain(c.finish()).collect();
    spell(version, &body)
}

/// The version and the numbers of the first code in a text. People paste whole messages, and chats break long lines, so
/// anything that is no letter may be in the middle of a code or be the end of it: the checksum says which.
pub(super) fn find(text: &str) -> Result<(u8, Vec<u8>), String> {
    // Enough for the longest there can be, and no text can have us search for ever.
    let mut patience = 4 << 20;
    let mut looks_like_one = false;
    for (start, _) in text.match_indices(MARK) {
        let mut numbers: Vec<u8> = Vec::new();
        let mut so_far = SUM;
        let mut whole = true;
        for b in text[start + MARK.len()..].bytes().chain(*b" ") {
            if patience == 0 {
                break;
            }
            patience -= 1;
            if let Some(n) = number_of(b) {
                // The checksum is not in itself.
                if !(1..=CHECK).contains(&numbers.len()) {
                    so_far = sum(so_far, n);
                }
                numbers.push(n);
                continue;
            }
            looks_like_one |= std::mem::take(&mut whole) && numbers.len() > CHECK;
            if numbers.len() > CHECK + 1 && numbers[1..=CHECK] == check(so_far) {
                let version = numbers[0];
                return Ok((version, numbers.split_off(CHECK + 1)));
            }
        }
    }
    Err(if looks_like_one { DAMAGED } else { NOTHING }.into())
}

/// The level in a code, wherever that is in what was pasted. Whether anybody finished it is for [`read`] to see.
pub(super) fn from_code(text: &str) -> Result<Plan, String> {
    decode(text, HAS_SKY)
}

/// The same, by a game with the night sky or without it.
fn decode(text: &str, sky: bool) -> Result<Plan, String> {
    let (version, body) = find(text)?;
    let newest = if sky { WITH_SKY } else { WITH_HEARTS };
    if !(VERSION..=newest).contains(&version) {
        return Err(NEWER.into());
    }
    let (rules, body) = body.split_first().ok_or(DAMAGED)?;
    let rules = *rules as u32;
    if rules > RULES {
        return Err(NEWER.into());
    }
    if rules < FIRST_RULES {
        return Err(DAMAGED.into());
    }
    let (hearts, body) = match body.split_first() {
        Some((h, rest)) if version >= WITH_HEARTS => (*h as i32, rest),
        _ => (HEARTS, body),
    };
    if !(1..=MOST_HEARTS).contains(&hearts) {
        return Err(DAMAGED.into());
    }
    let mut c = Coder { bedrock: version != VERSION, sky: version == WITH_SKY, ..Coder::reader(taught(), body.to_vec()) };
    let mut p = level(&mut c, &Plan::blank(0, 0))?;
    if !sky && p.biome >= SKY {
        return Err(NEWER.into());
    }
    (p.rules, p.hearts) = (rules, hearts);
    p.tidy();
    let on = p.id();
    if let Some(f) = &mut p.finish {
        f.on = on;
    }
    Ok(p)
}

/// The level in a code, or else in the text of a `.lvl` file.
///
/// The run in a code is played, here and now, by the rules the level was made with, and has to get to the goal. The game
/// makes no codes of unfinished levels, so any other is somebody's idea of a joke.
pub fn read(text: &str) -> Result<Plan, String> {
    match from_code(text) {
        Ok(p) => proven(&p).map(|()| p),
        Err(_) if text.lines().any(|l| l.trim_start().starts_with("size ")) => from_file(text),
        Err(e) => Err(e),
    }
}

/// Plays the run that came with a level, and says what is wrong if it does not get to the goal.
pub(super) fn proven(p: &Plan) -> Result<(), String> {
    p.may_be_shared().map(|_| ()).map_err(|_| UNPROVEN.into())
}

/// The level in the text of a `.lvl` file, whoever wrote it. Nothing in it may take for ever or need a lot of room.
pub fn from_file(text: &str) -> Result<Plan, String> {
    in_file(text, HAS_SKY)
}

/// The same, by a game with the night sky or without it.
fn in_file(text: &str, sky: bool) -> Result<Plan, String> {
    // Some editors put a mark in front that nobody sees.
    let text = text.trim_start_matches('\u{feff}');
    let too_big = || Err("That level is too big.".to_string());
    if text.len() > LONGEST_FILE {
        return too_big();
    }
    // About how many tiles there are to go over. A thing counts as a hundred.
    let mut work = 0;
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().take(6).collect();
        let n = |i: usize, usual: i64| words.get(i).map_or(usual, |w| w.parse().unwrap_or(0)).clamp(0, 1 << 20);
        work += match words.first().copied().unwrap_or("") {
            "size" if n(1, 0) > MOST.0 as i64 || n(2, 0) > MOST.1 as i64 => return too_big(),
            "size" => n(1, 0) * n(2, 0),
            "rock" | "wood" | "pool" | "rainbow" | "rubber" | "bedrock" | "cloud" | "cut" | "day" | "night" => n(3, 0) * n(4, 0),
            "up26" | "down26" | "up45" | "down45" => n(3, 0) * (1 + n(5, MOST.1 as i64)),
            _ => 100,
        };
        if work > MOST_WORK {
            return too_big();
        }
    }
    let plan = Plan::from_text(text).map_err(|e| {
        log::warn!("{e}");
        "That level cannot be read."
    })?;
    if !sky && (uses_sky(&plan) || plan.biome >= SKY) { Err(NEWER_LEVEL.into()) } else { Ok(plan) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::build::plan::RIGHT;
    use crate::sim::bot::{self, Style};
    use crate::sim::level::Level;
    use crate::sim::mods::Mods;
    use crate::threads;

    fn levels() -> Vec<Arc<Level>> {
        let mut all = crate::game::levels().unwrap();
        all.extend(crate::game::courses().unwrap());
        all
    }

    fn tidy(p: &Plan) -> Plan {
        let mut p = p.clone();
        p.tidy();
        p
    }

    /// That somebody finished this one, whether or not it is true.
    fn claim(p: &Plan, tape: Option<Tape>) -> Option<Finish> {
        tape.map(|t| Finish { tape: Arc::new(t), on: p.id() })
    }

    /// There and back, with the run if it has one. Returns the code.
    fn there_and_back(p: &Plan) -> String {
        let code = to_code(p);
        assert!(code.starts_with(MARK) && code.bytes().all(|b| b.is_ascii_alphanumeric()));
        let mut back = decode(&code, true).unwrap_or_else(|e| panic!("{}: {e}", p.name));
        assert_eq!(back, tidy(p), "{}", p.name);
        assert_eq!(back.id(), p.id());
        back.finish = None;
        assert_eq!(decode(&to_code(&back), true), Ok(back));
        code
    }

    /// Any numbers will do, as long as they are the same every time.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, n: usize) -> usize {
            self.0 = mix(self.0, 1);
            (self.0 >> 20) as usize % n
        }
    }

    /// Anything at all, inside the limits and out.
    fn wild(seed: u64) -> Plan {
        let mut d = Dice(seed);
        let mut p = Plan::blank(20 + d.roll(100) as i32, 10 + d.roll(60) as i32);
        let (w, h) = p.size();
        let kinds = [1, 4, Tile::KINDS as usize][d.roll(3)];
        for i in 0..w * h {
            if d.roll(3) > 0 {
                p.set(i % w, i / w, Tile::from_number(d.roll(kinds) as u8));
            }
        }
        let words = ["", "Hello!", "Ünï\u{1f984}cörn", "\u{4f60}\u{597d}\n\u{4e16}\u{754c}", "a\\nb # c", "tuft_a", "column_broken", "zz9_", "\u{202e}\u{200b}x"];
        for _ in 0..d.roll(120) {
            let kind = Kind::ALL[d.roll(Kind::ALL.len())];
            let mut some = |n: usize| [d.roll(n) as f64, d.roll(n) as f64 + 0.5, d.roll(n * 100) as f64 / 100.0, -(d.roll(300) as f64 + 1.0) / 100.0][d.roll(4)];
            let (x, y, n, m) = (some(w as usize), some(h as usize), some(400), some(4));
            let thing = Thing { w: d.roll(9) as i32 - 1, h: d.roll(9) as i32 - 1, n, m, gold: d.roll(2) == 0, way: d.roll(4) as u8, words: words[d.roll(words.len())].into(), ..Thing::new(kind, x, y) };
            p.things.push(thing);
        }
        (p.name, p.by) = (words[d.roll(words.len())].into(), words[d.roll(words.len())].into());
        p.biome = d.roll(12);
        p.spawn = (d.roll(w as usize) as i32, d.roll(h as usize) as i32);
        p.goal = (d.roll(w as usize) as i32, d.roll(h as usize) as i32);
        p.scatter.seed = [1, 77, 65_535, 65_536, u32::MAX, d.roll(1 << 32) as u32][d.roll(6)];
        p.scatter.lush = [1.0, 0.0, 0.25, 2.0, 3.33, 9.0, f64::NAN][d.roll(7)];
        if d.roll(2) == 0 {
            let mut at = 0;
            let mut key = |_| {
                at += d.roll(90) as u32;
                (at, d.roll(1 << 12) as u16)
            };
            let keys: Vec<(u32, u16)> = (0..50).map(&mut key).collect();
            p.finish = claim(&p, Tape::from_changes(keys, at + 1, d.roll(2) == 0));
        }
        p
    }

    /// The game's own levels. `cargo test --lib codes_are_short -- --nocapture` shows how long each comes out.
    #[test]
    fn codes_are_short_and_say_it_all() {
        let start = std::time::Instant::now();
        taught();
        println!("learning takes {:?}", start.elapsed());
        let all = levels();
        let rows = threads::parallel(&all, threads::spare(), |_, l| {
            let mut p = Plan::from_level(l);
            p.finish = None;
            let plain = there_and_back(&p);
            // The builder's own seeds are small, and this one is not.
            p.scatter.seed = 1;
            let small = there_and_back(&p);
            let (_, tape) = bot::run(l, Style::Fast, 5, &Mods::default(), 60 * 240, |_| ());
            p.finish = claim(&p, Tape::from_changes(tape.changes().to_vec(), tape.ticks(), true));
            let run = p.to_text().len() - Plan::from_text(&p.to_text()).map_or(0, |mut q| (q.finish = None, q.to_text().len()).1);
            (p.size(), p.to_text().len() - run, plain.len(), small.len(), there_and_back(&p).len(), tape.presses())
        });
        println!("level                          tiles     .lvl   code   with a small seed   and a run   changes in it");
        for (l, ((w, h), text, plain, small, run, presses)) in all.iter().zip(&rows) {
            println!("{:4} {:22} {:>9} {text:8} {plain:6} {small:19} {run:11} {presses:15}", l.id, l.name, format!("{w}x{h}"));
        }
        let mut lengths: Vec<usize> = rows.iter().map(|r| r.3).collect();
        lengths.sort();
        let average = |v: Vec<usize>| v.iter().sum::<usize>() as f64 / v.len() as f64;
        let runs = average(rows.iter().map(|r| r.4 - r.3).collect());
        println!("average {:.0}, median {}, longest {}, and a run adds {runs:.0}", average(lengths.clone()), lengths[lengths.len() / 2], lengths[lengths.len() - 1]);
        assert!(average(lengths.clone()) < 170.0 && lengths[lengths.len() - 1] < 520);
    }

    #[test]
    fn anything_comes_back_as_it_was() {
        let blank = there_and_back(&Plan::blank(30, 17));
        let fresh = there_and_back(&Plan::fresh());
        println!("nothing: {blank}\nwhat everybody starts with: {fresh}");
        assert!(blank.len() < 30 && fresh.len() < 40);
        let mut big = Plan::blank(MOST.0, MOST.1);
        big.fill((0, 150, MOST.0, 50), Tile::flat(Material::Rock));
        assert!(there_and_back(&big).len() < 60);
        let seeds: Vec<u64> = (0..400).collect();
        threads::parallel(&seeds, threads::spare(), |_, seed| there_and_back(&wild(*seed)).len());
    }

    /// The worst there can be: tiles without any sense in the biggest level, and as many things as fit.
    #[test]
    fn the_biggest_mess_comes_back_too() {
        let mut d = Dice(3);
        let mut p = Plan::blank(MOST.0, MOST.1);
        for i in 0..MOST.0 * MOST.1 {
            p.set(i % MOST.0, i / MOST.0, Tile::from_number(d.roll(Tile::KINDS as usize) as u8));
        }
        for i in 0..MOST_THINGS + 5 {
            let kind = if i < 200 { Kind::Hint } else { Kind::ALL[d.roll(Kind::ALL.len())] };
            let words = (0..SIGN_LONG).map(|_| char::from_u32(0x4e00 + d.roll(20_000) as u32).unwrap()).collect();
            p.things.push(Thing { words, ..Thing::new(kind, (i % 500) as f64, (i % 199 + 1) as f64) });
        }
        let start = std::time::Instant::now();
        let code = there_and_back(&p);
        println!("{} letters, there and back twice in {:?}", code.len(), start.elapsed());
    }

    /// Every kind of thing with everything there is to choose about it, on its steps and off them.
    #[test]
    fn every_choice_about_a_thing_is_kept() {
        for kind in Kind::ALL {
            let nature = kind.nature();
            let mut p = Plan::fresh();
            for i in 0..200 {
                let of = |k: Option<super::super::plan::Knob>| k.map_or(0.0, |k| if i % 7 == 6 { k.from + i as f64 * 0.013 } else { k.from + (i as f64 * k.step) % (k.to - k.from) });
                let (x, y) = (i as f64 * 0.37, 3.0 + (i * 7 % 16) as f64 + if i % 3 == 0 { 0.5 } else { 0.0 });
                let words = if kind == Kind::Prop { format!("thing_{}", i % 5) } else { format!("Sign\n{i}") };
                p.things.push(Thing { w: 1 + i % 4, h: 1 + i % 3, n: of(nature.n), m: of(nature.m), gold: i % 2 == 0, way: i as u8 % 3, words, ..Thing::new(kind, x, y) });
            }
            let least = match kind {
                Kind::Dark => 1,
                Kind::Firefly => 7,
                _ => 21,
            };
            assert!(tidy(&p).things.len() >= least, "{kind:?}");
            there_and_back(&p);
        }
        assert!(BIOMES.len() <= 16, "a code has room for sixteen");
    }

    #[test]
    fn runs_come_back_to_the_tick() {
        let mut p = Plan::fresh();
        p.fill((0, 19, 80, 5), Tile::flat(Material::Rock));
        let mut tape = Tape::blank(true);
        // A stick on its way over, then a tap within one tick, then all the way.
        let lean = |i: i32| crate::sim::Controls { x: (i / 5).min(16) as f64 / 16.0, jump_pressed: i == 90, jump_released: i == 90, ..Default::default() };
        (0..3000).for_each(|i| tape.note(&lean(i)));
        assert!(share(&p).is_err(), "there is no code before it is finished");
        let ticks = p.finished_by(&tape).expect("nothing is in the way");
        let code = share(&p).unwrap();
        let back = read(&code).unwrap();
        assert_eq!((&back.finish, back.may_be_shared()), (&p.finish, Ok(ticks)));
        // Whoever makes a code of an unfinished level some other way gets nowhere with it, nor with a time they made up.
        let mut other = p.clone();
        other.set(40, 18, Tile::flat(Material::Rock));
        assert!(share(&other).is_err());
        assert_eq!(read(&to_code(&other)), Err(UNPROVEN.into()));
        assert_eq!(read(&to_code(&Plan::fresh())), Err(UNPROVEN.into()));
        let mut quick = p.clone();
        quick.finish = claim(&p, Tape::from_changes(Vec::new(), 100, true));
        assert_eq!(read(&to_code(&quick)), Err(UNPROVEN.into()));
        // To say it goes by other rules helps nobody: this game knows them, or it does not.
        let body: Vec<u8> = code.bytes().skip(MARK.len() + 1 + CHECK).filter_map(number_of).collect();
        let by = |rules: u32| read(&spell(VERSION, &[&[rules as u8], &body[1..]].concat())).err();
        assert_eq!([by(RULES), by(RULES + 1), by(FIRST_RULES - 1)], [None, Some(NEWER.to_string()), Some(DAMAGED.to_string())]);
        // One that nobody can have made is left out rather than cut short.
        let keys = (0..MOST_CHANGES as u32 + 1).map(|i| (i, i as u16 & 63)).collect();
        p.finish = claim(&p, Tape::from_changes(keys, 1 << 19, true));
        assert!(p.finish.is_some() && from_code(&to_code(&p)).unwrap().finish.is_none());
    }

    #[test]
    fn codes_are_found_in_whatever_was_pasted() {
        let p = wild(5);
        let code = to_code(&p);
        let (a, b) = code.split_at(40);
        let lines: Vec<&str> = code.as_bytes().chunks(31).map(|c| std::str::from_utf8(c).unwrap()).collect();
        for text in [
            code.clone(),
            format!("  {code}\r\n"),
            format!("I JUST made this, you MUST try it: \"{code}\". Tell me what you think!"),
            format!("<{code}>"),
            format!("```\n{code}\n```"),
            format!("**{code}**"),
            format!("level:{code}"),
            format!("{a} {b}"),
            format!("{a}\n{b} is mine"),
            format!("> {}", lines.join("\n> ")),
            lines.join("\u{200b}"),
            lines.join("-\r\n   "),
            format!("USTabcdefgh is broken, but\n{code}"),
            format!("\u{1f984}UST\u{1f984}{code}\u{1f984}"),
        ] {
            assert_eq!(decode(&text, true).as_ref(), Ok(&tidy(&p)), "{text}");
            assert_eq!(decode(&text, true).as_ref(), Ok(&tidy(&p)), "{text}");
        }
        for text in ["", " ", "hello", "UST", "JUST", "UST UST UST", "\u{1f984}"] {
            assert_eq!(from_code(text), Err(NOTHING.into()), "{text}");
        }
        let start = std::time::Instant::now();
        for text in ["UST".repeat(1 << 20), "USTa ".repeat(1 << 20), format!("UST{}", "a b".repeat(1 << 20))] {
            assert!(from_code(&text).is_err());
        }
        assert!(start.elapsed().as_secs() < 20, "somebody can keep us busy for {:?}", start.elapsed());
    }

    #[test]
    fn damaged_codes_are_told_from_good_ones() {
        let code = to_code(&wild(8));
        let damaged = |text: &str| {
            let e = from_code(text).err();
            // Another U before a whole code does no harm.
            assert!(text.contains(&code) || e.as_deref() == Some(DAMAGED) || e.as_deref() == Some(NOTHING), "{e:?}: {text}");
        };
        let places: Vec<usize> = (0..code.len()).collect();
        threads::parallel(&places, threads::spare(), |_, at| {
            damaged(&code[..*at]);
            damaged(&format!("{}{}", &code[..*at], &code[at + 1..]));
            for l in LETTERS.iter().filter(|l| **l != code.as_bytes()[*at]) {
                damaged(&format!("{}{}{}", &code[..*at], *l as char, &code[at + 1..]));
                damaged(&format!("{}{}{}", &code[..*at], *l as char, &code[*at..]));
            }
        });
        assert_eq!(from_code(&format!("{code}a")), Err(DAMAGED.into()));
        // A checksum that is right says that somebody meant it.
        let (version, body) = find(&code).unwrap();
        assert_eq!(spell(version, &body), code);
        assert_eq!(from_code(&spell(WITH_SKY + 1, &body)), Err(NEWER.into()));
        assert_eq!(from_code(&spell(61, &[1, 2, 3])), Err(NEWER.into()));
    }

    /// Codes that are damaged but whose checksum is right, so that all of this gets to the reader.
    #[test]
    fn no_code_can_do_any_harm() {
        let good: Vec<Vec<u8>> = (0..4).map(|i| to_code(&wild(20 + i)).bytes().skip(MARK.len() + 1 + CHECK).filter_map(number_of).collect()).collect();
        let seeds: Vec<u64> = (0..3000).collect();
        let start = std::time::Instant::now();
        let read = threads::parallel(&seeds, threads::spare(), |_, seed| {
            let mut d = Dice(*seed);
            let mut body = good[d.roll(good.len())].clone();
            match seed % 4 {
                0 => body = (0..d.roll(600)).map(|_| d.roll(62) as u8).collect(),
                1 => body.truncate(d.roll(body.len())),
                2 => (0..=d.roll(3)).for_each(|_| {
                    let at = d.roll(body.len());
                    body[at] = d.roll(62) as u8;
                }),
                // The same letter over and over is what it takes to be foretold ever better.
                _ => {
                    let l = d.roll(62) as u8;
                    let from = d.roll(body.len());
                    body[from..].fill(l);
                    body.extend(std::iter::repeat_n(l, d.roll(3000)));
                }
            }
            let Ok(p) = decode(&spell([VERSION, WITH_BEDROCK, WITH_HEARTS, WITH_SKY][d.roll(4)], &body), true) else { return 0 };
            let (w, h) = p.size();
            assert!((LEAST.0..=MOST.0).contains(&w) && (LEAST.1..=MOST.1).contains(&h) && p.things.len() <= MOST_THINGS);
            assert!(p == tidy(&p) && p.to_level().is_ok());
            assert_eq!(decode(&to_code(&p), true), Ok(p));
            1
        });
        println!("{} of {} were levels, in {:?}", read.iter().sum::<i32>(), read.len(), start.elapsed());
    }

    /// Codes are out there for good. If this fails, what the version stands for has changed, and it needs a new one.
    #[test]
    fn old_codes_can_still_be_read() {
        let mut p = golden();
        assert_eq!(from_code(GOLDEN).as_ref(), Ok(&tidy(&p)), "it is now {}", to_code(&p));
        assert_eq!(to_code(&p), GOLDEN);
        // And with a roof of bedrock, a step of it and a slope.
        let bedrock = |s| Tile::new(Material::Bedrock, s);
        p.fill((32, 6, 9, 1), bedrock(None));
        p.fill((44, 11, 2, 1), bedrock(None));
        p.set(46, 11, bedrock(Some(Slope::Down45)));
        p.finish = claim(&p, p.finish.as_ref().map(|f| (*f.tape).clone()));
        assert_eq!(from_code(GOLDEN_BEDROCK).as_ref(), Ok(&tidy(&p)), "it is now {}", to_code(&p));
        assert_eq!(to_code(&p), GOLDEN_BEDROCK);
        // And with one heart.
        p.hearts = 1;
        p.finish = claim(&p, p.finish.as_ref().map(|f| (*f.tape).clone()));
        assert_eq!(from_code(GOLDEN_HEARTS).as_ref(), Ok(&tidy(&p)), "it is now {}", to_code(&p));
        assert_eq!(to_code(&p), GOLDEN_HEARTS);
    }

    /// Whatever is from the sky comes through, and nothing else has a code of the fourth version.
    #[test]
    fn only_levels_with_something_from_the_sky_have_codes_of_the_fourth_version() {
        let bare = || {
            let mut p = golden();
            p.finish = None;
            p
        };
        assert_eq!(find(&to_code(&bare())).unwrap().0, VERSION);
        let mut all = bare();
        for (i, kind) in Kind::ALL.into_iter().enumerate().skip(FIRST_KINDS) {
            let mut p = bare();
            for k in 0..3 {
                let t = Thing { way: k as u8 % 2, gold: k == 1, h: 1 + k, ..Thing::new(kind, 8.0 + 3.0 * k as f64 + i as f64, 4.0 + k as f64) };
                p.things.push(t.clone());
                all.things.push(t);
            }
            assert_eq!(find(&there_and_back(&p)).unwrap().0, WITH_SKY, "{kind:?}");
        }
        let mut p = bare();
        p.fill((34, 6, 5, 2), Tile::flat(Material::Cloud));
        p.set(39, 6, Tile::new(Material::Cloud, Some(Slope::Down45)));
        assert_eq!(find(&there_and_back(&p)).unwrap().0, WITH_SKY);
        all.fill((34, 6, 5, 2), Tile::flat(Material::Cloud));
        all.fill((44, 11, 2, 1), Tile::flat(Material::Bedrock));
        for hearts in [HEARTS, 1, 10] {
            all.hearts = hearts;
            assert_eq!(find(&there_and_back(&all)).unwrap().0, WITH_SKY);
        }
        // And every level that is up there.
        for l in crate::game::stars().unwrap() {
            let mut p = Plan::from_level(&l);
            p.finish = None;
            let code = there_and_back(&p);
            assert!(code.len() < 1500, "{} takes {} letters", l.id, code.len());
        }
    }

    /// Codes and files alike. Everything else is read as it always was.
    #[test]
    fn a_game_without_the_sky_takes_nothing_from_it() {
        let refused = |p: &Plan, what: &str| {
            assert_eq!(decode(&to_code(p), false), Err(NEWER.into()), "{what}");
            assert_eq!(in_file(&p.to_text(), false), Err(NEWER_LEVEL.into()), "{what}");
            assert!(decode(&to_code(p), true).is_ok() && in_file(&p.to_text(), true).is_ok(), "{what}");
        };
        for kind in Kind::ALL.into_iter().skip(FIRST_KINDS) {
            let mut p = golden();
            p.things.push(Thing::new(kind, 9.0, 6.0));
            refused(&p, kind.nature().name);
        }
        let mut p = golden();
        p.fill((34, 6, 5, 2), Tile::flat(Material::Cloud));
        refused(&p, "cloud");
        for (b, biome) in BIOMES.iter().enumerate() {
            let mut p = golden();
            p.biome = b;
            if b >= SKY {
                refused(&p, biome.name);
                continue;
            }
            for code in [to_code(&p), GOLDEN.into(), GOLDEN_BEDROCK.into(), GOLDEN_HEARTS.into()] {
                assert_eq!(decode(&code, false), decode(&code, true));
                assert!(decode(&code, false).is_ok(), "{}", biome.name);
            }
            assert!(in_file(&p.to_text(), false).is_ok(), "{}", biome.name);
        }
    }

    /// Hearts cost a letter or two, and only the levels that have another number of them.
    #[test]
    fn only_levels_with_other_hearts_have_codes_of_the_third_version() {
        for bedrock in [false, true] {
            let mut p = golden();
            if bedrock {
                p.fill((32, 6, 9, 1), Tile::flat(Material::Bedrock));
            }
            p.finish = None;
            let usual = to_code(&p);
            assert_eq!(find(&usual).unwrap().0, if bedrock { WITH_BEDROCK } else { VERSION });
            for hearts in (1..=MOST_HEARTS).filter(|h| *h != HEARTS) {
                p.hearts = hearts;
                let code = there_and_back(&p);
                assert_eq!(find(&code).unwrap().0, WITH_HEARTS);
                assert!(code.len() <= usual.len() + 4, "{} letters instead of {}", code.len(), usual.len());
            }
        }
        let (_, body) = find(GOLDEN_HEARTS).unwrap();
        for bad in [0, MOST_HEARTS as u8 + 1, 61] {
            assert_eq!(from_code(&spell(WITH_HEARTS, &[&body[..1], &[bad], &body[2..]].concat())), Err(DAMAGED.into()));
        }
        assert_eq!(from_code(&spell(WITH_HEARTS, &body[..1])), Err(DAMAGED.into()));
    }

    /// Bedrock costs next to nothing, and only the levels that have any.
    #[test]
    fn only_levels_with_bedrock_have_codes_of_the_second_version() {
        let all = levels();
        let rows = threads::parallel(&all, threads::spare(), |_, l| {
            let mut p = Plan::from_level(l);
            (p.finish, p.scatter.seed) = (None, 1);
            let code = there_and_back(&p);
            assert_eq!(find(&code).unwrap().0, VERSION, "level {}", l.id);
            let rock = Tile::flat(Material::Rock);
            let (small, _) = p.blocks().into_iter().filter(|b| b.1 == rock).min_by_key(|b| b.0.2 * b.0.3)?;
            let mut one = p.clone();
            one.fill(small, Tile::flat(Material::Bedrock));
            // All that was rock, slopes and all.
            let mut every = p.clone();
            let (w, h) = p.size();
            for (x, y) in (0..w).flat_map(|x| (0..h).map(move |y| (x, y))) {
                let t = p.tile(x, y);
                if t.material() == Some(Material::Rock) {
                    every.set(x, y, Tile::new(Material::Bedrock, t.slope()));
                }
            }
            let [one, every] = [one, every].map(|p| there_and_back(&p));
            assert!([&one, &every].iter().all(|c| find(c).unwrap().0 == WITH_BEDROCK), "level {}", l.id);
            Some([code.len(), one.len(), every.len()])
        });
        let rows: Vec<[usize; 3]> = rows.into_iter().flatten().collect();
        let average = |i: usize| rows.iter().map(|r| r[i]).sum::<usize>() as f64 / rows.len() as f64;
        println!("{} levels: {:.1} letters, {:.1} with one block of bedrock, {:.1} if all rock is", rows.len(), average(0), average(1), average(2));
        assert!(rows.len() > 50 && average(1) < average(0) + 5.0 && average(2) < average(0) + 5.0);
    }

    /// A bit of everything there was in the first version.
    fn golden() -> Plan {
        let mut p = Plan::blank(64, 24);
        (p.name, p.by, p.biome, p.spawn, p.goal) = ("For Ever".into(), "Bean".into(), 7, (4, 18), (58, 12));
        (p.scatter.seed, p.scatter.lush) = (42, 1.5);
        p.fill((0, 18, 30, 6), Tile::flat(Material::Rock));
        p.fill((40, 12, 24, 12), Tile::flat(Material::Wood));
        p.fill((30, 21, 10, 3), Tile::flat(Material::Pool));
        p.fill((20, 8, 6, 1), Tile::flat(Material::Rubber));
        (0..3).for_each(|i| {
            p.set(20 + i, 17 - i, Tile::new(Material::Rock, Some(Slope::Up45)));
            p.fill((20 + i, 18 - i, 1, i), Tile::flat(Material::Rainbow));
        });
        for (i, kind) in Kind::ALL.into_iter().enumerate().take(FIRST_KINDS) {
            p.things.push(Thing { gold: i % 2 == 0, way: i as u8 % 3, ..Thing::new(kind, 5.0 + i as f64 * 2.0, 12.0) });
            p.things.push(Thing { w: 2, words: "tuft_a".into(), way: RIGHT, ..Thing::new(kind, 6.25 + i as f64, 18.0) });
        }
        let keys = vec![(0, 32), (100, 32 | 1 << 7 | 1 << 9), (131, 32 | 1 << 10), (300, 32 | 1 << 8 | 1 << 11)];
        // By the rules there were when it was made, whatever they are by now.
        (p.rules, p.finish) = (8, None);
        p.finish = claim(&p, Tape::from_changes(keys, 777, true));
        p
    }

    const GOLDEN: &str = "UST1SBhk8p40EmnegX1JL95tzPv7QkrtqWbuX85WgX6CWMzzgdqhCIwVRS0g7Q7CLD6boDDgtvI5VxNXvdTVWcg00lyINJNW6cAPqh5GUgFRsqitxLcog1jc7PXbb0vpU9z5Zj8636a";

    const GOLDEN_BEDROCK: &str = "UST2eY1P8p40F3jYkJjufl7QM5ZbnljRNhUZJ0cnp7c7KLY5of6lTTLriHAJspI8rs8Pncn3xF4TYAJkkC66GFVHdPHNPvP64EcU3HmwbD92saOAknJb5VTQKtd1Lnvq4bQjl6vRerN5NsDrI0WiW";

    const GOLDEN_HEARTS: &str = "UST3vqTp81p40F3jYkJjufl7QM5ZbnljRNhUZJ0cnp7c7KLY5of6lTTLriHAJspI8rs8Pncn3xF4TYAJkkC66GFVHdPHNPvP64EcU3HmwbD92saOAknJb5VTQKtd1Lnvq4bQjl6vRerN5NsDrI0WiW";

    #[test]
    fn files_are_read_as_well_but_not_at_any_price() {
        let p = golden();
        assert_eq!(read(&format!("\u{feff}{}", p.to_text().replace('\n', "\r\n"))).as_ref(), Ok(&Plan::from_text(&p.to_text()).unwrap()));
        let start = std::time::Instant::now();
        let head = "size 500 200\nspawn 5 5\ngoal 9 9\n";
        for text in [
            "size 4096 4096".into(),
            "size 40".into(),
            "size 99999999999999999999 1".into(),
            "size -5 -5\nrock 0 0 5 5".into(),
            format!("{head}{}", "rock 0 0 500 200\n".repeat(100_000)),
            format!("{head}{}", "bedrock 0 0 500 200\n".repeat(100_000)),
            format!("{head}{}", "up45 0 199 199\n".repeat(100_000)),
            "size 500 200\n".repeat(100_000),
            format!("{head}{}", "bell 5 5\n".repeat(200_000)),
            format!("{head}nonsense 5"),
            format!("{head}{}", "#".repeat(LONGEST_FILE)),
        ] {
            assert!(read(&text).is_err_and(|e| e == "That level is too big." || e == "That level cannot be read."), "{}", &text[..text.len().min(80)]);
        }
        assert!(start.elapsed().as_secs() < 20, "somebody can keep us busy for {:?}", start.elapsed());
        let messy = Plan::from_text(&wild(12).to_text()).unwrap();
        assert_eq!(in_file(&messy.to_text(), true), Ok(messy));
    }
}
