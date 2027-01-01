//! Toxic pools: thick, slow and bubbling. They give under the hooves and hold on in strings.
//!
//! In the rules a pool is as solid as rock, and its top is the line that hooves stand on. So however it heaves, its surface
//! keeps within an art pixel of that line, and only where somebody treads on it does it give more. It is far too thick for
//! waves: whatever is pressed into it stays for a while and then closes over. What it does to the unicorn is another matter.
//! It creeps up the legs as a heart drains, pulls out in strings as they leave, and drips off them for a moment after that.
//!
//! The body of it is the same all the way down and along, so the shader paints that. Here it is only worked out how high each
//! column of art pixels is, and columns of one height go to the shader together.

use crate::engine::canvas::{Area, Colour};
use crate::game::view::View;
use crate::game::water::pond::{SIDE, STEP, sine};
use crate::game::water::sheet::{Easel, Palette, Sheet, Throw};
use crate::game::water::spray::{Landing, Spray};
use crate::sim::finish::{CORNER, PIXELS};
use crate::sim::level::{Level, Material, TILE};
use crate::sim::{Event, Sim, V2};
use std::cell::Cell;
use std::ops::Range;

/// From the surface down.
const INK: Colour = Colour::hex(0x1A0D16);
const PALE: Colour = Colour::hex(0xFF8FA6);
const SKIN: Colour = Colour::hex(0xE5174B);
const BODY: Colour = Colour::hex(0x8E1238);

/// The most steps to catch up with after a pause.
const MOST_STEPS: f32 = 30.0;
/// Art pixels to a tile.
const ACROSS: usize = (TILE / SIDE as f64) as usize;
/// The middle of the unicorn from where the rules say it is.
const MIDDLE: f64 = 19.0;

/// How far under the line it lies by itself, and how much it heaves, in pixels. Both together are an art pixel.
const LIES: f32 = 2.0;
const HEAVES: f32 = 2.0;
/// It never stands higher over the line than this, and never gives more.
const HIGHEST: f32 = 4.0;
const DEEPEST: f32 = 22.0;
/// How soon it closes over again, and how fast a dent spreads, in pixels squared a second.
const CLOSES: f32 = 1.9;
const SPREADS: f32 = 420.0;
/// Less than this is no dent at all.
const FLAT: f32 = 0.4;
/// How far hooves sink in, how wide that is, and how soon.
const GIVES: f32 = 13.0;
const GIVES_OVER: f32 = 30.0;
const SINKS: f32 = 22.0;

/// A bubble comes up for every so many tiles in a second, and takes so many seconds to swell and burst.
const BUBBLES: f32 = 0.16;
const SWELLS: f32 = 0.9;
/// Nobody sees it bubble further away than this.
const FAR_OFF: f64 = 1500.0;
const MARGIN: f32 = 80.0;

/// How high it is up the legs at once, and how much higher by the time a heart goes, in pixels. And how fast it runs off.
const COATS: f32 = 6.0;
const CREEPS: f32 = 18.0;
const RUNS_OFF: f32 = 22.0;
/// How far to both sides of the hooves it stands up.
const HEAPS: f32 = 42.0;
/// How many strings there are when somebody leaves, how long the longest get, and how long they last at all.
const STRINGS: usize = 5;
const MOST_STRINGS: usize = 24;
const STRETCH: (f64, f64) = (52.0, 128.0);
const HOLDS_ON: f32 = 0.5;
/// How long it takes to fall back after it has snapped.
const SLUMPS: f32 = 0.2;
/// Whoever is faster than this only skims over it, and leaves a string for every so many pixels.
const SKIMS: f64 = 700.0;
const SKIM_STRINGS: f64 = 92.0;

/// A stretch of pool with nothing over it.
struct Surface {
    /// Its left end and the line it is at, in pixels.
    left: f32,
    top: f32,
    /// How far down it goes, in rows of art pixels, for each tile.
    beds: Vec<i32>,
    /// How far over or under where it lies each column has been pushed, and the same while that is worked out.
    dent: Vec<f32>,
    next: Vec<f32>,
    /// How many art pixels over the line each column is.
    up: Vec<i16>,
    /// Nobody has touched it for a while.
    flat: bool,
    swellings: Vec<Swelling>,
}

/// A bubble under the skin.
#[derive(Clone, Copy)]
struct Swelling {
    /// From the left end, and half as wide as it is.
    x: f32,
    half: f32,
    age: f32,
}

/// Part of a pool with something on top of it: from one tile to another, in columns and in rows.
struct Buried {
    x: Range<i32>,
    y: Range<i32>,
}

/// It pulls out between the pool and a hoof.
struct Strand {
    root: V2,
    /// Where it holds on, from the middle of the hooves. Once it has snapped, where it was.
    hoof: V2,
    /// So long, in pixels, and it snaps.
    longest: f64,
    half: f32,
    age: f32,
    snapped: Option<f32>,
}

#[derive(Default)]
pub struct Pools {
    surfaces: Vec<Surface>,
    buried: Vec<Buried>,
    /// How much of a heart has drained, if somebody is in it, and how fast they came down on it.
    drains: Option<f32>,
    /// Where the unicorn is drawn and how fast it goes, and its picture and the way it faces.
    at: V2,
    vel: V2,
    picture: usize,
    left: bool,
    /// How far up the legs it is, in pixels.
    coat: f32,
    strands: Vec<Strand>,
    /// How far somebody has skimmed since the last string.
    skimmed: f64,
    sheets: Vec<Sheet>,
    spray: Spray,
    landed: Vec<Landing>,
    easel: Easel,
    palette: Palette,
    time: f32,
    rest: f32,
    /// How much of the world was in sight when it was last drawn, from left to right.
    seen: Cell<Option<(f32, f32)>>,
    /// The pool has just been drawn, and so what of it is on the unicorn belongs there too.
    shown: Cell<bool>,
}

impl Pools {
    /// Whether the pools of a level are drawn here, and not along with the rest of its ground.
    pub fn draws(level: &Level) -> bool {
        level.cells().iter().flatten().any(|c| c.material == Material::Pool)
    }

    /// None if the level has nothing of the kind.
    pub fn new(level: &Level) -> Option<Self> {
        Self::draws(level).then(|| Self::of(level))
    }

    fn of(level: &Level) -> Self {
        let pool = |x: i32, y: i32| level.cell(x, y).is_some_and(|c| c.material == Material::Pool);
        let mut all = Self { palette: Palette::of_goo(), ..Self::default() };
        for y in 0..level.h {
            let mut x = 0;
            while x < level.w {
                // Only where one begins, going down.
                let begins = |x: i32| pool(x, y) && !pool(x, y - 1);
                let deep = |x: i32| (y..level.h).take_while(|y| pool(x, *y)).count() as i32;
                let (from, open) = (x, !level.solid(x, y - 1));
                x += 1;
                if !begins(from) {
                    continue;
                }
                if open {
                    while x < level.w && begins(x) && !level.solid(x, y - 1) {
                        x += 1;
                    }
                    all.surfaces.push(Surface::new(from, y, (from..x).map(deep)));
                } else {
                    while x < level.w && begins(x) && level.solid(x, y - 1) && deep(x) == deep(from) {
                        x += 1;
                    }
                    all.buried.push(Buried { x: from..x, y: y..y + deep(from) });
                }
            }
        }
        all.lay_out();
        all
    }

    /// Everything still, as at the start of an attempt.
    pub fn restart(&mut self) {
        for s in &mut self.surfaces {
            s.dent.fill(0.0);
            s.flat = true;
        }
        self.strands.clear();
        self.sheets.clear();
        self.spray.clear();
        (self.drains, self.coat, self.skimmed, self.vel) = (None, 0.0, 0.0, V2::ZERO);
    }

    /// The pool whose surface is at a place, and how far from its left end that is.
    fn under(&mut self, at: V2) -> Option<(&mut Surface, f32)> {
        let (x, y) = (at.x as f32, at.y as f32);
        let s = self.surfaces.iter_mut().find(|s| x >= s.left && x < s.left + s.wide() && (y - s.top).abs() < 12.0)?;
        let along = x - s.left;
        Some((s, along))
    }

    /// Takes in what has just happened, after every tick.
    pub fn feel(&mut self, sim: &Sim) {
        let p = &sim.player;
        // The tick that costs the heart is the last of it.
        let hurt = self.drains.is_some() && sim.events.contains(&Event::Hurt);
        let drains = if hurt { Some(1.0) } else { (p.poisoned() > 0.0).then_some(p.poisoned() as f32) };
        let (was, fell) = (std::mem::replace(&mut self.drains, drains), self.vel.y);
        self.vel = p.body.vel;
        let hooves = p.body.pos + V2::new(MIDDLE, 0.0);
        match (was, drains) {
            (None, Some(_)) => self.trodden(hooves, fell.max(0.0)),
            (Some(_), None) => self.left(hooves),
            _ => {}
        }
    }

    /// Somebody came down on it, at this speed.
    fn trodden(&mut self, at: V2, fell: f64) {
        let hard = (fell / 1100.0).clamp(0.0, 1.2);
        let Some((s, x)) = self.under(at) else { return };
        s.press(x, GIVES_OVER, 4.0 + 12.0 * hard as f32, 1.0);
        for aside in [-58.0, 58.0] {
            s.press(x + aside, 20.0, -6.0 * hard as f32, 1.0);
        }
        let top = s.top as f64;
        let at = V2::new(at.x, top);
        if hard > 0.15 {
            // It is thrown out to both sides, low and thick.
            for way in [-1.0, 1.0] {
                let (up, out) = (150.0 + 300.0 * hard, 70.0 + 120.0 * hard);
                let seed = self.spray.roll(0.0, 1.0) as f32;
                self.sheets.push(Sheet::new(Throw {
                    from: [at + V2::new(way * 14.0, 4.0), at + V2::new(way * 26.0, 0.0)],
                    vel: [V2::new(way * out * 0.3, -up * 0.1), V2::new(way * out + self.vel.x * 0.12, -up)],
                    half: [10.0 + 4.0 * hard as f32, 5.0],
                    top,
                    lasts: 0.28 + 0.16 * hard as f32,
                    seed,
                    ..Throw::default()
                }));
            }
        }
        self.spatter(at, 3 + (9.0 * hard) as usize, 120.0 + 260.0 * hard);
    }

    /// Flecks of it fly up and out.
    fn spatter(&mut self, at: V2, many: usize, up: f64) {
        for _ in 0..many {
            let (aside, high) = (self.spray.roll(-1.0, 1.0), self.spray.roll(0.35, 1.0));
            self.spray.drop(at + V2::new(aside * 20.0, -3.0), V2::new(aside * up * 0.6 + self.vel.x * 0.18, -up * high));
        }
    }

    /// Somebody pulls free of it.
    fn left(&mut self, at: V2) {
        for k in 0..STRINGS {
            let aside = (k as f64 + 0.5) / STRINGS as f64 * 2.0 - 1.0;
            self.string(at, aside);
        }
        let Some((s, _)) = self.under(at) else { return };
        let top = s.top as f64;
        self.spatter(V2::new(at.x, top), 5, 190.0);
    }

    /// A string from the pool to the hooves, which are at `at`. `aside` is from -1 to 1.
    fn string(&mut self, at: V2, aside: f64) {
        let (root, hoof) = (at.x + aside * 21.0 + self.spray.roll(-4.0, 4.0), V2::new(aside * 13.0, -2.0 - self.spray.roll(0.0, 6.0)));
        let longest = self.spray.roll(STRETCH.0, STRETCH.1) * (1.0 - 0.3 * aside.abs());
        let half = self.spray.roll(3.0, 7.5) as f32;
        // Not where there is no pool any more.
        let Some((s, _)) = self.under(V2::new(root, at.y)) else { return };
        let root = V2::new(root, s.top as f64);
        if self.strands.len() < MOST_STRINGS {
            self.strands.push(Strand { root, hoof, longest, half, age: 0.0, snapped: None });
        }
    }

    /// Moves on by `dt` seconds, to how it looks when the unicorn is drawn at `at`.
    pub fn animate(&mut self, sim: &Sim, at: V2, dt: f32) {
        (self.picture, self.left) = (sim.player.picture(), sim.player.facing < 0.0);
        let from = if at.distance(self.at) < 200.0 { self.at } else { at };
        self.at = at;
        let before = self.rest;
        self.rest = (before + dt.max(0.0)).min(STEP * MOST_STEPS);
        let mut done = 0.0;
        while self.rest >= STEP {
            self.rest -= STEP;
            done += STEP;
            self.step(from.lerp(at, ((done - before) / dt).clamp(0.0, 1.0) as f64));
        }
        if done > 0.0 {
            self.lay_out();
        }
    }

    /// One step, with the unicorn at `at`.
    fn step(&mut self, at: V2) {
        self.time += STEP;
        let hooves = at + V2::new(MIDDLE, 0.0);
        if let Some(drained) = self.drains {
            self.coat += (COATS + CREEPS * drained - self.coat) * (18.0 * STEP).min(1.0);
            let fast = (self.vel.x.abs() / SKIMS).min(1.0) as f32;
            if let Some((s, x)) = self.under(hooves) {
                s.press(x, GIVES_OVER, GIVES * (1.0 + 0.4 * fast), SINKS * (1.0 + fast) * STEP);
            }
            self.skimmed += self.vel.x.abs() * STEP as f64;
            if self.vel.x.abs() > SKIMS && self.skimmed > SKIM_STRINGS {
                self.skimmed = 0.0;
                self.string(hooves, -0.6 * self.vel.x.signum());
                self.spatter(hooves, 3, 230.0);
            }
        } else if self.coat > 0.0 {
            self.coat = (self.coat - RUNS_OFF * STEP).max(0.0);
            if self.spray.roll(0.0, 1.0) < (self.coat * 2.4 * STEP) as f64 {
                let from = hooves + V2::new(self.spray.roll(-13.0, 13.0), -2.0);
                self.spray.drop(from, self.vel * 0.55);
            }
        }
        for k in 0..self.strands.len() {
            let s = &mut self.strands[k];
            s.age += STEP;
            if let Some(since) = &mut s.snapped {
                *since += STEP;
                continue;
            }
            let end = hooves + s.hoof;
            if end.distance(s.root) > s.longest || s.age > HOLDS_ON {
                // From now on it is in two halves.
                (s.snapped, s.hoof) = (Some(0.0), end);
                let middle = s.root.lerp(end, 0.55);
                for _ in 0..2 {
                    let vel = self.vel * self.spray.roll(0.1, 0.45) + V2::new(self.spray.roll(-50.0, 50.0), self.spray.roll(-60.0, 60.0));
                    self.spray.drop(middle, vel);
                }
            }
        }
        self.strands.retain(|s| s.snapped.is_none_or(|t| t < SLUMPS));
        for s in &mut self.surfaces {
            s.step();
            let near = at.x as f32 > s.left - FAR_OFF as f32 && (at.x as f32) < s.left + s.wide() + FAR_OFF as f32;
            if near {
                s.bubble(&mut self.spray);
            }
        }
        let surfaces = &self.surfaces;
        let level = |at: V2| {
            let (x, y) = (at.x as f32, at.y as f32);
            match surfaces.iter().find(|s| x >= s.left && x < s.left + s.wide() && y > s.top - 40.0 && y < s.top + 40.0) {
                Some(s) => (s.top as f64 + 4.0, true),
                None => (f64::INFINITY, false),
            }
        };
        self.spray.step(level, &mut self.landed);
        for k in 0..self.landed.len() {
            let Landing { at, size, .. } = self.landed[k];
            if let Some((s, x)) = self.under(V2::new(at.x, at.y - 4.0)) {
                s.press(x, 6.0, 3.0 * size, 1.0);
            }
        }
        self.sheets.iter_mut().for_each(Sheet::step);
        self.sheets.retain(|s| !s.is_over());
    }

    /// Works out how it looks after a step.
    fn lay_out(&mut self) {
        let (left, right) = self.seen.get().unwrap_or((f32::MIN, f32::MAX));
        for s in &mut self.surfaces {
            s.lay_out(left - MARGIN, right + MARGIN, self.time);
        }
        for s in &mut self.sheets {
            s.paint(&mut self.easel, |_| 1);
        }
    }

    /// Draws them where the ground is. What is on the unicorn comes later: see [`Self::cling`].
    pub fn draw(&self, v: &mut View) {
        let (left, right) = (v.corner.0, v.corner.0 + v.span.0);
        self.seen.set(Some((left, right)));
        self.shown.set(true);
        for b in &self.buried {
            goo(v, [b.x.start, b.y.start, b.x.end, b.y.end].map(|t| t * ACROSS as i32), false, self.time);
        }
        for s in &self.surfaces {
            if s.left < right && s.left + s.wide() > left && s.top - 40.0 < v.corner.1 + v.span.1 {
                s.draw(v, self.time, left, right);
            }
        }
        for s in &self.sheets {
            s.draw(v.canvas, &self.palette, self.rest as f64);
        }
    }

    /// Draws what of it is on the unicorn or flies about, in front of everything.
    pub fn cling(&self, v: &mut View) {
        // In the builder the pools are drawn as they always were.
        if !self.shown.replace(false) {
            return;
        }
        for s in &self.strands {
            self.strand(v, s);
        }
        if self.coat >= 1.0 {
            self.coat(v);
        }
        self.spray.draw(v.canvas, &self.palette, self.rest as f64);
    }

    /// A string, thick where it holds on and thin in the middle.
    fn strand(&self, v: &mut View, s: &Strand) {
        let end = if s.snapped.is_some() { s.hoof } else { self.at + V2::new(MIDDLE, 0.0) + s.hoof };
        let back = s.snapped.map_or(0.0, |t| (t / SLUMPS).min(1.0));
        let (root, whole) = (s.root.as_vec2(), (end - s.root).as_vec2());
        let tight = (whole.length() / s.longest as f32).min(1.0);
        let steps = ((whole.x.abs().max(whole.y.abs()) * 2.0 / SIDE) as i32).clamp(2, 90);
        let mut last = (i32::MAX, i32::MAX);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            // Both halves draw back from where it snapped.
            if (t - 0.55).abs() < back * 0.55 {
                continue;
            }
            // It sags less and less the tighter it is.
            let at = root + whole * t + glam::Vec2::new(0.0, 4.0 * t * (1.0 - t) * 22.0 * (1.0 - tight));
            let waist = (2.0 * t - 1.0) * (2.0 * t - 1.0);
            let half = s.half * (waist + 0.5 * (1.0 - tight)) * (1.0 - 0.6 * tight) * (1.0 - 0.5 * back);
            // On the grid of the pool, and never thinner than one of its pixels.
            let wide = (half * 2.0 / SIDE).round().max(1.0) as i32;
            let (x, y) = ((at.x / SIDE).floor() as i32 - wide / 2, (at.y / SIDE).floor() as i32);
            if (x, y) == last {
                continue;
            }
            last = (x, y);
            let mut dab = |x: i32, wide: i32, c: Colour| v.canvas.fill(Area::new(x as f32 * SIDE, y as f32 * SIDE, wide as f32 * SIDE, SIDE), c);
            dab(x, wide, SKIN);
            if wide > 1 {
                dab(x + wide - 1, 1, BODY);
            }
            if wide > 2 && y % 3 == 0 {
                dab(x, 1, PALE);
            }
        }
    }

    /// The legs are red as far up as it has crept, and while they are in it, it stands up round them.
    fn coat(&self, v: &mut View) {
        let corner = (self.at + CORNER).as_vec2();
        let rows = &PIXELS[self.picture];
        // The lowest row with a hoof in it.
        let foot = (0..16).rev().find(|y| rows[*y] != 0).unwrap_or(15) as i32;
        for y in (0..=foot).rev() {
            let over = (foot - y) as f32 * SIDE;
            if over > self.coat + 5.0 {
                break;
            }
            let row = if self.left { rows[y as usize].reverse_bits() } else { rows[y as usize] };
            let first = row.leading_zeros() as i32;
            for x in (0..16).filter(|x| row >> (15 - x) & 1 == 1) {
                // Its edge is ragged, and runs.
                let edge = self.coat + 3.0 * sine(x as f32 * 2.1 + self.time * 3.0) + 2.0 * sine(x as f32 * 0.9 - self.time * 5.0);
                if over > edge {
                    continue;
                }
                // In shadow where the unicorn is.
                let colour = if x < first + 2 && (x + y) & 1 == 0 { BODY } else if over > edge - SIDE && x % 3 == 1 { PALE } else { SKIN };
                v.canvas.fill(Area::new(corner.x + x as f32 * SIDE, corner.y + y as f32 * SIDE, SIDE, SIDE), colour);
            }
        }
        let Some(drained) = self.drains else { return };
        let Some(s) = self.surfaces.iter().find(|s| (s.top - self.at.y as f32).abs() < 8.0 && (0.0..s.wide()).contains(&(self.at.x as f32 + MIDDLE as f32 - s.left))) else { return };
        // It trails behind whoever wades through it.
        let drags = (self.vel.x as f32 * 0.018).clamp(-12.0, 12.0);
        let middle = self.at.x as f32 + MIDDLE as f32 - s.left;
        let n = s.up.len() as i32;
        for i in ((middle - HEAPS - drags.abs()) / SIDE) as i32..=((middle + HEAPS + drags.abs()) / SIDE) as i32 {
            if !(0..n).contains(&i) {
                continue;
            }
            let x = (i as f32 + 0.5) * SIDE - middle;
            let off = ((x + drags * 0.5) / (HEAPS + drags.abs() * 0.5)).abs();
            if off >= 1.0 {
                continue;
            }
            let heap = (self.coat * 0.7 + 4.0 * drained) * (1.0 + 0.22 * sine(i as f32 * 1.3 + self.time * 6.0)) / SIDE;
            // It rises from wherever the surface is, and it is there from its top down to well into the pool.
            let up = s.up[i as usize] as i32;
            let tall = (up as f32 + (heap - up as f32) * (1.0 - off * off).powf(1.5)).round() as i32;
            if tall <= up {
                continue;
            }
            let (left, line) = (s.left + i as f32 * SIDE, |row: i32| s.top - row as f32 * SIDE);
            v.canvas.fill(Area::new(left, line(tall), SIDE, (tall - up + 3) as f32 * SIDE), SKIN);
            if x.abs() > 15.0 {
                v.canvas.fill(Area::new(left, line(tall), SIDE, SIDE), INK);
                v.canvas.fill(Area::new(left, line(tall - 1), SIDE, SIDE), if i % 5 < 2 { Colour::WHITE } else { PALE });
            } else if i % 4 == 0 {
                v.canvas.fill(Area::new(left, line(tall), SIDE, SIDE), PALE);
            }
        }
    }
}

impl Surface {
    /// From a tile, and how many tiles deep it is at each of those to the right of it.
    fn new(x: i32, y: i32, deep: impl Iterator<Item = i32>) -> Self {
        let beds: Vec<i32> = deep.map(|d| d * ACROSS as i32).collect();
        let n = beds.len() * ACROSS;
        Self {
            left: (x as f64 * TILE) as f32,
            top: (y as f64 * TILE) as f32,
            beds,
            dent: vec![0.0; n],
            next: vec![0.0; n],
            up: vec![0; n],
            flat: true,
            swellings: Vec::new(),
        }
    }

    fn wide(&self) -> f32 {
        self.up.len() as f32 * SIDE
    }

    /// Pushes a stretch of it down to so many pixels under where it lies, `share` of the way there, or up if that is less than
    /// nothing.
    fn press(&mut self, x: f32, half: f32, down: f32, share: f32) {
        let n = self.dent.len() as f32;
        let (from, to) = (((x - half * 2.0) / SIDE).clamp(0.0, n) as usize, ((x + half * 2.0) / SIDE).ceil().clamp(0.0, n) as usize);
        for (i, dent) in self.dent.iter_mut().enumerate().take(to).skip(from) {
            let off = ((i as f32 + 0.5) * SIDE - x) / half;
            let to = -down * (-off * off).exp();
            // What is already further that way is left alone.
            if (to - *dent) * down < 0.0 {
                *dent = (*dent + (to - *dent) * share.min(1.0)).clamp(-DEEPEST, HIGHEST);
            }
        }
        self.flat = false;
    }

    fn step(&mut self) {
        if self.flat {
            return;
        }
        let (spread, last) = (SPREADS / (SIDE * SIDE) * STEP, self.dent.len() - 1);
        let mut most = 0.0f32;
        for i in 0..=last {
            let (here, l, r) = (self.dent[i], self.dent[i.saturating_sub(1)], self.dent[(i + 1).min(last)]);
            self.next[i] = here + (l + r - 2.0 * here) * spread - here * CLOSES * STEP;
            most = most.max(here.abs());
        }
        std::mem::swap(&mut self.dent, &mut self.next);
        if most < FLAT {
            self.dent.fill(0.0);
            self.flat = true;
        }
    }

    /// Bubbles come up, swell, and burst.
    fn bubble(&mut self, spray: &mut Spray) {
        let tiles = self.beds.len() as f32;
        if spray.roll(0.0, 1.0) < (tiles * BUBBLES * STEP) as f64 {
            let (half, room) = (spray.roll(4.0, 11.0) as f32, 12.0);
            self.swellings.push(Swelling { x: spray.roll(room, self.wide() as f64 - room) as f32, half, age: 0.0 });
        }
        for k in (0..self.swellings.len()).rev() {
            let b = &mut self.swellings[k];
            b.age += STEP;
            if b.age < SWELLS {
                continue;
            }
            let b = self.swellings.swap_remove(k);
            // Not so deep that it would show from far off.
            self.press(b.x, b.half, 1.8, 1.0);
            let at = V2::new((self.left + b.x) as f64, self.top as f64 - 2.0);
            for _ in 0..(b.half / 4.0) as usize {
                let vel = V2::new(spray.roll(-45.0, 45.0), -spray.roll(40.0, 120.0));
                spray.drop(at, vel);
            }
        }
    }

    /// How high it is at a column, over the line.
    fn height(&self, i: usize, time: f32) -> f32 {
        let (x, edge) = (i as f32 * SIDE, i.min(self.up.len() - 1 - i) as f32);
        let heaves = HEAVES * (0.62 * sine(x * 0.052 + time * 0.7) + 0.38 * sine(x * 0.117 - time * 1.1 + 1.0));
        let swells: f32 = self.swellings.iter().map(|b| {
            let off = (x + SIDE * 0.5 - b.x) / b.half;
            (1.0 - off * off).max(0.0).sqrt() * 6.5 * (b.age / SWELLS).sqrt()
        }).sum();
        // By the ground beside it there is less and less room to give.
        let dent = self.dent[i].max(-3.0 - 5.0 * edge);
        (heaves - LIES + dent + swells).min(HIGHEST)
    }

    fn lay_out(&mut self, left: f32, right: f32, time: f32) {
        let n = self.up.len() as f32;
        let (from, to) = (((left - self.left) / SIDE).clamp(0.0, n) as usize, ((right - self.left) / SIDE).clamp(0.0, n) as usize);
        for i in from..to {
            self.up[i] = (self.height(i, time) / SIDE + 100.5) as i16 - 100;
        }
    }

    /// Draws the columns in sight, those of one height and depth together.
    fn draw(&self, v: &mut View, time: f32, left: f32, right: f32) {
        let n = self.up.len();
        let to = ((((right - self.left) / SIDE).ceil()).max(0.0) as usize).min(n);
        let mut i = ((left - self.left) / SIDE).max(0.0) as usize;
        while i < to {
            let (start, up, bed) = (i, self.up[i], self.beds[i / ACROSS]);
            while i < to && self.up[i] == up && self.beds[i / ACROSS] == bed {
                i += 1;
            }
            let (left, top) = ((self.left / SIDE) as i32, (self.top / SIDE) as i32);
            goo(v, [left + start as i32, top - up as i32, left + i as i32, top + bed], true, time);
        }
    }
}

/// Draws a block of it between two corners, in art pixels of the world.
fn goo(v: &mut View, at: [i32; 4], open: bool, time: f32) {
    let [x, y, right, foot] = at.map(|v| v as f32 * SIDE);
    let area = Area::new(x, y, right - x, foot - y);
    if v.sees(area) {
        v.canvas.goo(area, at.map(|v| v.max(0) as u16), open, time);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::art::ART;
    use crate::engine::canvas::Canvas;
    use crate::engine::gfx::{GOO, Quad};
    use crate::engine::text::Type;
    use crate::game::view::Scenery;
    use crate::sim::PLAY_RATE;
    use crate::sim::bot::{Bot, Style};
    use crate::sim::mods::Mods;
    use std::sync::Arc;

    const SECOND: u32 = 60 * PLAY_RATE.0;
    /// One tile wide, in steps, under rock, over nothing, and a wide one.
    const SHAPES: &str = "pool 20 17 30 5\nrock 30 15 2 2\npool 52 17 1 3\npool 54 17 2 2\npool 56 17 2 4\npool 58 19 3 2\npool 62 10 4 1";

    fn level(more: &str, script: &str) -> Arc<Level> {
        let text = format!("name T\nbiome tangle\nsize 90 26\nspawn 12 17\ngoal 84 17\nrock 0 17 90 9\n{more}\n[fast]\n{script}");
        Arc::new(Level::parse("99", &text).unwrap())
    }

    /// Plays a script, with a frame for every so many ticks.
    fn film(script: &str, ticks_a_frame: u32, seconds: u32, mut look: impl FnMut(&Pools, &Sim)) -> Pools {
        let level = level(SHAPES, script);
        let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
        let (mut bot, mut pools) = (Bot::new(&level, Style::Fast), Pools::of(&level));
        for tick in 1..=SECOND * seconds {
            sim.step(&bot.play());
            bot.watch(&sim);
            pools.feel(&sim);
            if tick.is_multiple_of(ticks_a_frame) {
                pools.animate(&sim, sim.player.body.pos, ticks_a_frame as f32 / SECOND as f32);
                if tick.is_multiple_of(8) {
                    look(&pools, &sim);
                }
            }
        }
        pools
    }

    /// The one that the scripts go over first.
    fn first(p: &Pools) -> &Surface {
        p.surfaces.iter().find(|s| s.left == 20.0 * 64.0).unwrap()
    }

    fn drawn(p: &Pools, cling: bool) -> Vec<Quad> {
        let (mut canvas, mut text) = (Canvas::default(), Type::default());
        let mut v = View { canvas: &mut canvas, text: &mut text, art: &ART, corner: (0.0, 0.0), span: (1e5, 1e5), far: (0.0, 0.0) };
        if cling { p.cling(&mut v) } else { p.draw(&mut v) }
        canvas.quads
    }

    #[test]
    fn at_rest_it_keeps_to_its_line_but_never_keeps_still() {
        let mut looks = std::collections::HashSet::new();
        film("stop\nwait 9000", 2, 20, |p, _| {
            for s in &p.surfaces {
                assert!(s.up.iter().all(|up| (-1..=1).contains(up)), "{:?}", s.up);
            }
            looks.insert(first(p).up.clone());
        });
        assert!(looks.len() > 100, "{} looks", looks.len());
    }

    /// Every tile of every pool is painted once, and nothing else is, in the game's own levels and whatever the shape.
    #[test]
    fn no_tile_is_forgotten() {
        let mut all: Vec<Arc<Level>> = crate::game::levels().unwrap();
        all.push(level(SHAPES, ""));
        let mut n = 0;
        for level in all.iter().filter(|l| Pools::draws(l)) {
            let mut pools = Pools::of(level);
            pools.surfaces.iter_mut().for_each(|s| s.up.fill(0));
            let quads = drawn(&pools, false);
            assert!(quads.iter().all(|q| q.kind & 0xff == GOO));
            for (x, y) in (0..level.w).flat_map(|x| (0..level.h).map(move |y| (x, y))) {
                let pool = level.cell(x, y).is_some_and(|c| c.material == Material::Pool);
                for (dx, dy) in [(2.0, 2.0), (62.0, 2.0), (2.0, 62.0), (30.0, 34.0), (62.0, 62.0)] {
                    let (px, py) = (x as f32 * 64.0 + dx, y as f32 * 64.0 + dy);
                    let over = quads.iter().filter(|q| (px - q.centre[0]).abs() < q.right[0] && (py - q.centre[1]).abs() < q.down[1]).count();
                    assert_eq!(over, pool as usize, "level {}: at {x},{y}", level.id);
                }
                n += pool as i32;
            }
        }
        assert!(n > 800, "only {n} tiles of pool");
    }

    /// What is played leaves the pools out of the scenery, and what is built or seen from afar does not.
    #[test]
    fn the_scenery_has_them_unless_they_are_drawn_here() {
        let count = |s: &Scenery| s.quads.len();
        let (with, without) = (level(SHAPES, ""), level("", ""));
        let tiles = with.cells().iter().flatten().filter(|c| c.material == Material::Pool).count();
        let apart = count(&Scenery::new(&with, &ART)) - count(&Scenery::for_play(&with, &ART));
        assert_eq!(apart, tiles);
        assert_eq!(count(&Scenery::new(&without, &ART)), count(&Scenery::for_play(&without, &ART)));
        assert!(Pools::new(&without).is_none() && Pools::new(&with).is_some());
    }

    /// It gives where it is trodden on and nowhere else, creeps up as the heart drains, holds on, and then it is all over.
    #[test]
    fn it_gives_holds_on_and_closes_over() {
        let (mut deepest, mut coat, mut strings) = (0, 0.0f32, 0);
        film("right\nuntil x>=23\njump 30\nwait 400", 1, 4, |p, s| {
            let s0 = first(p);
            let hooves = ((s.player.body.pos.x + MIDDLE) as f32 - s0.left) / SIDE;
            for (i, up) in s0.up.iter().enumerate() {
                // It never stands up by itself, and it gives no sooner than somebody is there.
                assert!(*up <= 1 && (*up >= -1 || (i as f32) < hooves + 25.0), "{up} at {i} with the hooves at {hooves}");
                deepest = deepest.min(*up);
            }
            if p.drains.is_some_and(|d| d > 0.8) {
                coat = coat.max(p.coat);
            }
            strings = strings.max(p.strands.len());
        });
        assert!(deepest <= -2 && coat > 15.0 && strings >= STRINGS, "{deepest}, {coat} and {strings} strings");
        let after = film("right\nuntil x>=23\nleft\nuntil x<=16\nstop\nwait 4000", 1, 14, |_, _| ());
        assert!(first(&after).dent.iter().all(|d| d.abs() < 2.0) && after.strands.is_empty() && after.coat == 0.0);
    }

    #[test]
    fn it_is_alike_at_any_frame_rate() {
        let shots = |ticks_a_frame: u32| {
            let mut all = Vec::new();
            film("right", ticks_a_frame, 4, |p, _| all.push((first(p).dent.clone(), p.coat)));
            all
        };
        let (fine, coarse) = (shots(1), shots(8));
        let (mut apart, mut n) = (0.0, 0.0);
        for (a, b) in fine.iter().zip(&coarse) {
            assert!((a.1 - b.1).abs() < 8.0, "{} and {}", a.1, b.1);
            apart += a.0.iter().zip(&b.0).map(|(a, b)| (a - b).abs()).sum::<f32>();
            n += a.0.len() as f32;
        }
        println!("{} pixels apart", apart / n);
        assert!(fine.len() == coarse.len() && fine.iter().any(|f| f.1 > 10.0) && apart / n < 0.5, "{} pixels apart on average", apart / n);
    }

    #[test]
    fn nothing_can_upset_it() {
        let level = level(SHAPES, "");
        let (mut pools, sim) = (Pools::of(&level), Sim::new(level.clone(), PLAY_RATE, 5, Mods::default()));
        for (k, dt) in [0.0, 1e-9, 1000.0, 0.3, f32::MIN_POSITIVE, 5.0, 0.004].into_iter().cycle().take(300).enumerate() {
            let at = V2::new(1200.0 + (k % 9) as f64 * 250.0, 17.0 * 64.0);
            (pools.vel, pools.drains) = (V2::new(3000.0, 4000.0), (k % 3 > 0).then_some(1.0));
            pools.trodden(at, 1e5);
            pools.left(at);
            pools.animate(&sim, at, dt);
            for s in &pools.surfaces {
                assert!(s.dent.iter().all(|d| (-DEEPEST..=HIGHEST).contains(d)) && s.up.iter().all(|u| (-7..=1).contains(u)), "{:?}", s.up);
            }
            assert!(pools.strands.len() <= MOST_STRINGS && pools.spray.many() < 1000);
        }
    }

    /// The builder draws the unicorn but not these, and then nothing of them is on it.
    #[test]
    fn nothing_sticks_to_the_unicorn_where_the_pool_is_not_drawn() {
        let mut seen = 0;
        film("right", 2, 3, |p, _| {
            assert!(drawn(p, true).is_empty());
            drawn(p, false);
            seen += drawn(p, true).len();
        });
        assert!(seen > 100);
    }
}
