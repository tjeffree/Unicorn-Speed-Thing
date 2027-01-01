//! How water looks. It is only for show: what holds the unicorn up, and how big its wave is, is in `sim/player/water.rs`.
//!
//! As with the tail, motion and paint are kept apart. All that moves does so in small steps of one length, so it is the same at
//! any frame rate: the surface of each lake in `pond.rs`, the wave and whatever else stands up in `sheet.rs`, drops in
//! `spray.rs`, and weeds and fish in `life.rs`. They disturb each other: hooves tread the surface down, a wave that is let go
//! lifts it, drops leave rings where they land, and weeds lean with what goes by over them. In one level there is a wave of
//! another order, which has `tide.rs` to itself.
//!
//! Then it is painted in whole art pixels of a few flat colours. Everything that is the same all along a lake, such as how it
//! darkens downwards and the light in it, is up to the shader. That only has to be told how high each column is, and columns of
//! one height go to it together.

mod life;
pub(super) mod pond;
pub(super) mod sheet;
pub(super) mod spray;
mod tide;

use super::biome::{BIOMES, of};
use super::view::View;
use crate::engine::canvas::{Area, Body, WATER_LEVEL};
use crate::sim::V2;
use crate::sim::collide::Rect;
use crate::sim::finish::{CORNER, PX};
use crate::sim::level::{Level, TILE};
use crate::sim::player::{BODY_CENTRE_X, GRAVITY, Player, Wet, lift};
use life::Life;
use pond::{Edge, Pond, STEP};
pub use pond::SIDE;
use sheet::{Dab, Easel, Palette, Roller, Sheet, Throw};
use spray::{Landing, Spray};
use std::cell::Cell;
use tide::Tide;

/// The most steps to catch up with after a pause. The rest never happened.
const MOST_STEPS: f32 = 30.0;
/// What is behind everything carries on for so many columns and rows under the ground, whose edges are not straight.
const UNDER: i32 = 3;
/// The sand on the bed goes this many rows down, over whatever grows there, and this many columns under the banks. The shader
/// knows the first as well.
const SAND: i32 = 14;
const ASIDE: i32 = 4;
/// Nobody sees what lives in a lake further away than this, or has to lay it out.
const FAR_OFF: f64 = 1700.0;
const MARGIN: f32 = 120.0;

/// How far ahead of its middle the unicorn pushes its wave.
const AHEAD: f64 = 16.0;
/// How many pixels high a full wave is for every tile that a jump off it rises.
const STANDS: f64 = 14.5;
/// How much of its full size the wave may gain in a second, and how many pixels it may sink, so that it never jumps.
const GROWS: f32 = 3.5;
const SINKS: f32 = 90.0;
/// From one kick of the hooves to the next, in pixels, and from one stroke to the next when it swims, in seconds.
const STRIDE: f64 = 44.0;
const STROKE: f64 = 0.42;
/// For so long it drips after it has been in.
const DRIPS: f64 = 1.1;
/// How far water gives before it lets go, and how fast the hooves go in and out of it in a second, in pixels.
const GIVES: f64 = 14.0;
const DIPS: f64 = 160.0;

struct Lake {
    rect: Rect,
    pond: Pond,
    life: Life,
}

/// Stretches of columns that all look the same: from one, to another, and how.
pub fn alike<T: PartialEq>(from: i32, to: i32, look: impl Fn(i32) -> T) -> impl Iterator<Item = (i32, i32, T)> {
    let mut i = from;
    std::iter::from_fn(move || {
        let (start, what) = (i, (i < to).then(|| look(i))?);
        while i < to && look(i) == what {
            i += 1;
        }
        Some((start, i, what))
    })
}

/// All the water of a level.
#[derive(Default)]
pub struct Waters {
    lakes: Vec<Lake>,
    /// What the rules say, and where the unicorn is drawn and how fast it goes.
    wet: Wet,
    at: V2,
    vel: V2,
    /// How far below where it is the unicorn is drawn, as it begins to go under.
    dip: f64,
    time: f32,
    /// Time that is not yet a whole step.
    rest: f32,
    /// How far it is to the next kick of the hooves, how long to the next stroke, and how wet it still is.
    stride: f64,
    stroke: f64,
    drips: f64,
    /// The wave in front of the unicorn, if it is there, and those that it has let go.
    rollers: Vec<Roller>,
    sheets: Vec<Sheet>,
    /// The one that comes after the unicorn, in a level that has it.
    tide: Option<Tide>,
    spray: Spray,
    landed: Vec<Landing>,
    palette: Palette,
    easel: Easel,
    /// How much of the world was in sight when it was last drawn, from left to right.
    seen: Cell<Option<(f32, f32)>>,
}

impl Waters {
    pub fn new(level: &Level) -> Self {
        let tide = Tide::of(level);
        if level.waters.is_empty() && tide.is_none() {
            return Self::default();
        }
        let mut waters = Self {
            lakes: level.waters.iter().map(|w| w.rect()).map(|r| Lake { pond: Pond::new(&r), life: Life::new(&r), rect: r }).collect(),
            palette: Palette::of(BIOMES[of(level)].water),
            tide,
            ..Self::default()
        };
        waters.lay_out();
        waters
    }

    /// Calm again, as at the start of an attempt.
    pub fn restart(&mut self) {
        (self.wet, self.dip, self.stride, self.stroke, self.drips) = (Wet::default(), 0.0, 0.0, 0.0, 0.0);
        self.lakes.iter_mut().for_each(|l| l.pond.settle());
        self.rollers.clear();
        self.sheets.clear();
        self.spray.clear();
    }

    /// Takes in how deep the unicorn is, tick by tick. It sinks in before it goes under, and is never drawn jumping from one depth
    /// to another.
    pub fn feel(&mut self, player: &Player, dt: f64) {
        let wet = player.wet();
        let deep = wet.lake.map_or(0.0, |r| (player.body.pos.y - r.min.y).max(0.0));
        let sunk = ((1.0 - wet.bearing) * GIVES - deep).max(0.0);
        self.dip += (sunk - self.dip).clamp(-DIPS * dt, DIPS * dt);
    }

    pub fn dip(&self) -> f64 {
        self.dip
    }

    /// The lake that has a place in it or not far over it.
    fn lake_at(&mut self, at: V2) -> Option<&mut Lake> {
        self.lakes.iter_mut().find(|l| l.has(at))
    }

    /// Its water, and how far along from the left bank the place is.
    fn pond_at(&mut self, at: V2) -> Option<(&mut Pond, f32)> {
        self.lake_at(at).map(|l| ((at.x - l.rect.min.x) as f32, l)).map(|(x, l)| (&mut l.pond, x))
    }

    fn throw(&mut self, t: Throw) {
        let seed = self.spray.roll(0.0, 1.0) as f32;
        self.sheets.push(Sheet::new(Throw { seed, ..t }));
    }

    /// Something came down on the water or went into it.
    pub fn splashed(&mut self, at: V2, speed: f64, under: bool) {
        let size = (speed / 900.0).clamp(0.12, 1.25);
        let Some((pond, x)) = self.pond_at(at) else { return };
        pond.push(x, 26.0, -620.0 * size as f32);
        for aside in [-52.0, 52.0] {
            pond.push(x + aside, 18.0, 300.0 * size as f32);
        }
        pond.froth(x, 34.0 + 50.0 * size as f32, 1.0);
        // A crown, leaning the way it was going, behind whoever made it and in front.
        let on = self.vel.x * 0.22;
        // The hardest falls make it wider and fuller, and not much higher.
        let (high, wide) = (size.min(0.75) + (size - 0.75).max(0.0) * 0.3, size as f32);
        for (way, back, up, out) in [
            (-1.0, true, 760.0, 110.0),
            (1.0, true, 760.0, 110.0),
            (-1.0, true, 480.0, 40.0),
            (1.0, true, 520.0, 55.0),
            (-1.0, false, 560.0, 190.0),
            (1.0, false, 560.0, 190.0),
            (-1.0, false, 330.0, 290.0),
            (1.0, false, 330.0, 290.0),
        ] {
            if size < 0.35 && up < 540.0 {
                continue;
            }
            let (up, out) = (up * high + 120.0, out * size + 50.0);
            self.throw(Throw {
                from: [at + V2::new(way * 12.0, 6.0), at + V2::new(way * 22.0, 0.0)],
                vel: [V2::new(way * out * 0.3 + on * 0.5, -up * 0.1), V2::new(way * out + on, -up)],
                half: [10.0 + 13.0 * wide, 3.0 + 8.0 * wide * wide.min(1.0)],
                top: at.y,
                lasts: 0.30 + (up * 0.00062) as f32,
                back,
                ..Throw::default()
            });
        }
        for _ in 0..(10.0 + 46.0 * size) as usize {
            let (way, up) = (self.spray.roll(-1.0, 1.0), self.spray.roll(0.25, 1.0));
            let vel = V2::new(way * (90.0 + 260.0 * size) + on, -up * (170.0 + 640.0 * size) * (1.0 - 0.4 * way.abs()));
            self.spray.drop(at + V2::new(way * 22.0, -4.0), vel);
        }
        if !under {
            return;
        }
        // It closes over the hole, and what is left shoots up in the middle.
        self.throw(Throw {
            from: [at + V2::new(0.0, 6.0), at],
            vel: [V2::new(on * 0.2, -40.0), V2::new(on * 0.4, -260.0 - 430.0 * size)],
            half: [9.0, 3.0],
            top: at.y,
            lasts: 0.45 + 0.35 * size as f32,
            wait: 0.20,
            back: true,
            ..Throw::default()
        });
        for _ in 0..12 + (20.0 * size) as usize {
            let (aside, down) = (self.spray.roll(-22.0, 22.0), self.spray.roll(10.0, 50.0));
            let vel = V2::new(aside * 3.0, self.spray.roll(0.0, 420.0 * size));
            self.spray.bubble(at + V2::new(aside, down), vel);
        }
    }

    /// The unicorn jumped off its wave, which is worth so many tiles.
    pub fn launched(&mut self, at: V2, wave: f64, tiles: f64) {
        let size = (wave * tiles / 5.0) as f32;
        let Some((pond, x)) = self.pond_at(at) else { return };
        for (aside, half, by) in [(0.0, 34.0, -520.0), (-70.0, 22.0, 200.0), (70.0, 22.0, 260.0)] {
            pond.push(x + aside, half, by * size);
        }
        pond.froth(x, 90.0, 1.0);
        // The wave goes up with it in tongues, which fan out.
        self.rollers.retain(|r| !r.held);
        let (up, over) = ((2.0 * GRAVITY * tiles * TILE).sqrt(), self.vel.x);
        let from = at + V2::new(self.wet.way * AHEAD, 0.0);
        for (k, lean) in [-0.9f64, 1.0, -0.45, 0.6, 0.05].into_iter().enumerate() {
            let high = (0.94 - 0.42 * lean.abs()) * self.spray.roll(0.88, 1.0);
            self.throw(Throw {
                from: [from + V2::new(lean * 30.0, 6.0), from + V2::new(lean * 24.0, -6.0)],
                vel: [V2::new(over * 0.80 + lean * 30.0, -up * 0.16), V2::new(over * 0.94 + lean * (60.0 + 90.0 * wave), -up * high)],
                half: [((7.0 + 17.0 * wave) * (1.0 - 0.30 * lean.abs())) as f32, (3.0 + 10.0 * wave) as f32],
                top: at.y,
                lasts: ((0.46 + 0.05 * k as f64) * up / 1000.0) as f32,
                back: true,
                ..Throw::default()
            });
        }
        for _ in 0..(12.0 + 56.0 * size.min(1.4)) as usize {
            let (high, aside) = (self.spray.roll(0.3, 1.02), self.spray.roll(-1.0, 1.0));
            let vel = V2::new(over * self.spray.roll(0.7, 1.05) + aside * 150.0, -up * high * (1.0 - 0.35 * aside.abs()));
            self.spray.drop(from + V2::new(aside * 30.0, -4.0), vel);
        }
    }

    /// Moves on by `dt` seconds, to how it looks when the unicorn is drawn at `at`.
    pub fn animate(&mut self, level: &Level, player: &Player, at: V2, dt: f32) {
        if self.lakes.is_empty() && self.tide.is_none() {
            return;
        }
        let was = std::mem::replace(&mut self.wet, *player.wet());
        self.vel = player.body.vel;
        // It is never drawn sliding from one place to another far away, and nor is what it does to the water.
        let from = if at.distance(self.at) < 200.0 { self.at } else { at };
        self.at = at;
        self.hold(&was);
        if was.under && !self.wet.under && self.vel.y < -60.0 {
            self.leave(at);
        }
        let before = self.rest;
        self.rest = (before + dt.max(0.0)).min(STEP * MOST_STEPS);
        let mut done = 0.0;
        while self.rest >= STEP {
            self.rest -= STEP;
            done += STEP;
            self.step(level, from, at, ((done - before) / dt).clamp(0.0, 1.0) as f64);
        }
        // Where the unicorn is drawn, and not where it was at the last step.
        if let Some(r) = self.rollers.iter_mut().find(|r| r.held) {
            place(r, &self.wet, at);
        }
        if done > 0.0 {
            self.lay_out();
        }
    }

    /// Begins a wave, or lets go of it.
    fn hold(&mut self, was: &Wet) {
        let w = &self.wet;
        let grows = w.riding && w.wave > 0.0 && w.wave >= was.wave && (w.way == was.way || was.wave == 0.0);
        for r in self.rollers.iter_mut().filter(|r| r.held && !(grows && r.way == w.way)) {
            (r.held, r.age, r.vel) = (false, 0.0, r.vel.abs().max(240.0) * r.way);
        }
        if let Some(l) = w.lake
            && grows
            && !self.rollers.iter().any(|r| r.held)
        {
            self.rollers.push(Roller::new(V2::new(self.at.x + BODY_CENTRE_X, l.min.y), w.way, self.vel.x));
        }
    }

    /// One step, with the unicorn `share` of the way from where it was at the last frame to where it is now.
    fn step(&mut self, level: &Level, from: V2, to: V2, share: f64) {
        let at = from.lerp(to, share);
        self.time += STEP;
        self.surge(share);
        self.roll(at);
        if self.wet.riding {
            self.gallop(at);
        }
        self.swim(at);
        let (lakes, time) = (&self.lakes, self.time);
        // What a drop ends on.
        let surface = |at: V2| match lakes.iter().find(|l| l.has(at)) {
            Some(l) => (l.rect.min.y - l.pond.over((at.x - l.rect.min.x) as f32, time) as f64, true),
            None => (if level.cell_at(at).is_some() { at.y } else { f64::INFINITY }, false),
        };
        self.spray.step(surface, &mut self.landed);
        for k in 0..self.landed.len() {
            let Landing { at, speed, size } = self.landed[k];
            if let Some((pond, x)) = self.pond_at(at) {
                pond.push(x, 5.0 + 3.0 * size, -(speed as f32 * 0.10).min(70.0) * size);
                pond.froth(x, 10.0, 0.45 * size);
            }
        }
        self.sheets.iter_mut().for_each(Sheet::step);
        self.sheets.retain(|s| !s.is_over());
        for l in &mut self.lakes {
            l.pond.step();
            if at.x > l.rect.min.x - FAR_OFF && at.x < l.rect.max.x + FAR_OFF {
                l.life.step(&l.rect, &l.pond, at + V2::new(BODY_CENTRE_X, 0.0));
            }
        }
    }

    /// Moves the waves on by a step.
    fn roll(&mut self, at: V2) {
        let mut rollers = std::mem::take(&mut self.rollers);
        for r in &mut rollers {
            if r.held {
                let push = (self.vel.x - r.vel) * r.way / STEP as f64;
                r.vel = self.vel.x;
                let was = r.size;
                r.size += (self.wet.wave as f32 - r.size).clamp(-GROWS * STEP, GROWS * STEP);
                if r.size >= 0.995 && was < 0.995 {
                    r.glint = 0.0;
                }
                // As high as it is good for a jump.
                let best = (STANDS * lift(r.vel.abs(), 1.0).max(3.0)) as f32;
                r.tall = (r.size.powf(0.85) * best + 3.0).max(r.tall - SINKS * STEP);
                r.step(push as f32);
                place(r, &self.wet, at);
            } else {
                r.step(0.0);
            }
            let Some(l) = self.lake_at(r.at + V2::new(0.0, 1.0)) else {
                r.age += 1.0;
                continue;
            };
            let (x, half, worn, way) = ((r.at.x - l.rect.min.x) as f32, r.half(), r.worn(), r.way as f32);
            l.pond.froth(x + way * half, 16.0, 0.35 + 0.65 * r.size);
            let edge = if r.way > 0.0 { l.rect.max.x } else { l.rect.min.x };
            if !r.held {
                // It lifts the water it goes through, and more and more of it is foam.
                l.pond.push(x, half * 0.8, r.tall * 36.0 * (1.0 - worn) * STEP);
                l.pond.froth(x, half * 1.3, worn.min(0.9));
                if (edge - r.at.x) * r.way < half as f64 * 0.5 && !r.broke {
                    self.burst(V2::new(edge - r.way * 8.0, r.at.y), r.way, (r.tall * (1.0 - worn)) as f64);
                    // It goes under where the burst comes up, so that one becomes the other.
                    (r.broke, r.vel) = (true, 0.0);
                    continue;
                }
            }
            let many = r.curl() * 46.0 + r.size * (8.0 + worn * 90.0);
            if self.spray.roll(0.0, 1.0) as f32 > many * STEP {
                continue;
            }
            // Most go ahead of it, off the lip, and some are torn off the crest and left behind.
            let (from, on) = if worn > 0.0 {
                (r.on(self.spray.roll(0.3, 1.0), self.spray.roll(0.0, 1.0)), self.spray.roll(0.4, 1.2))
            } else if self.spray.roll(0.0, 1.0) < 0.65 {
                (r.on(1.0, 0.0) + V2::new(r.way * 4.0, 0.0), self.spray.roll(1.05, 1.4))
            } else {
                (r.on(0.62, 1.1), self.spray.roll(0.5, 0.85))
            };
            let up = self.spray.roll(20.0, 110.0 + 150.0 * r.size as f64);
            self.spray.drop(from, V2::new(r.vel * on, -up));
        }
        rollers.retain(|r| r.worn() < 1.0);
        self.rollers = rollers;
    }

    /// A wave so high runs into the bank.
    fn burst(&mut self, at: V2, way: f64, tall: f64) {
        let up = (2.0 * GRAVITY * tall * 1.5).sqrt();
        for (out, high, half) in [(-0.10, 1.0, 9.0), (-0.38, 0.72, 7.0)] {
            self.throw(Throw {
                from: [at + V2::new(-way * 14.0, 6.0), at],
                vel: [V2::new(-way * 30.0, -up * 0.15), V2::new(way * up * out, -up * high)],
                half: [half + tall as f32 * 0.12, 4.0],
                top: at.y,
                lasts: 0.35 + tall as f32 * 0.006,
                ..Throw::default()
            });
        }
        for _ in 0..(8.0 + tall * 0.7) as usize {
            let (out, high) = (self.spray.roll(-0.9, 0.35), self.spray.roll(0.3, 1.1));
            self.spray.drop(at + V2::new(-way * 6.0, -4.0), V2::new(way * out * up * 0.6, -high * up));
        }
        if let Some((pond, x)) = self.pond_at(at) {
            pond.push(x, 30.0, tall as f32 * 5.0);
            pond.froth(x, 90.0, 1.0);
        }
    }

    /// What the hooves do to the water in a step.
    fn gallop(&mut self, at: V2) {
        let (v, mid) = (self.vel.x, at.x + BODY_CENTRE_X);
        let (way, quick) = (if v < 0.0 { -1.0 } else { 1.0 }, (v.abs() / 525.0).min(2.0));
        let Some(top) = self.wet.lake.map(|r| r.min.y) else { return };
        self.stride += v.abs() * STEP as f64;
        let kicks = self.stride >= STRIDE;
        let sinks = 1.0 - self.wet.bearing as f32;
        if let Some((pond, x)) = self.pond_at(V2::new(mid, top)) {
            let (way, quick) = (way as f32, quick as f32);
            pond.push(x, 20.0, -quick.max(sinks) * 420.0 * STEP);
            pond.froth(x - way * 20.0, 14.0, (0.25 + 0.4 * quick).min(1.0));
            // It closes round whoever goes under.
            pond.froth(x, 34.0, sinks);
            if kicks {
                pond.push(x - way * 12.0, 9.0, -quick * 34.0);
                pond.froth(x - way * 14.0, 20.0, 1.0);
            }
        }
        if !kicks {
            return;
        }
        self.stride %= STRIDE;
        // Off the hind hooves, up and back, though all of it is carried along a little.
        for _ in 0..(2.0 + 5.0 * quick) as usize {
            let (up, on) = (self.spray.roll(0.2, 1.0), self.spray.roll(-0.1, 0.5));
            let from = V2::new(mid - way * self.spray.roll(4.0, 20.0), top - 2.0);
            self.spray.drop(from, V2::new(v * on, -up * (150.0 + 210.0 * quick)));
        }
    }

    /// What swimming does to it, and what runs off whoever has got out.
    fn swim(&mut self, at: V2) {
        let (mid, v) = (at + V2::new(BODY_CENTRE_X, 0.0), self.vel.x);
        if !self.wet.under {
            self.drips = (self.drips - STEP as f64).max(0.0);
            if self.spray.roll(0.0, 1.0) < self.drips * 34.0 * STEP as f64 {
                let from = mid + V2::new(self.spray.roll(-15.0, 15.0), self.spray.roll(-30.0, -4.0));
                self.spray.drop(from, self.vel * 0.5);
            }
            return;
        }
        (self.drips, self.stroke) = (DRIPS, self.stroke - STEP as f64);
        let Some(top) = self.wet.lake.map(|r| r.min.y) else { return };
        let (moves, deep) = ((v.abs() / 120.0).min(1.0), at.y - top);
        if self.stroke > 0.0 {
            return;
        }
        // Treading water takes its time.
        self.stroke = STROKE * (2.2 - 1.2 * moves);
        if deep < 64.0
            && let Some((pond, x)) = self.pond_at(mid)
        {
            let way = v.signum() as f32 * moves as f32;
            pond.push(x + way * 24.0, 14.0, 26.0 + 44.0 * moves as f32);
            pond.push(x - way * 14.0, 14.0, -22.0 - 40.0 * moves as f32);
            pond.froth(x + way * 22.0, 12.0, 0.9 * moves as f32);
            pond.froth(x - way * 26.0, 18.0, 0.7 * moves as f32);
        }
        for _ in 0..1 + (2.0 * moves) as usize {
            let from = mid + V2::new(self.spray.roll(-16.0, 16.0), self.spray.roll(-14.0, 0.0));
            self.spray.bubble(from, V2::new(-v * 0.4, 50.0));
        }
    }

    /// It leaps out.
    fn leave(&mut self, at: V2) {
        let Some(top) = self.wet.lake.map(|r| r.min.y) else { return };
        let mid = V2::new(at.x + BODY_CENTRE_X, top);
        let up = self.vel.y.abs().clamp(200.0, 700.0);
        for way in [-1.0, 1.0] {
            self.throw(Throw {
                from: [mid + V2::new(way * 10.0, 6.0), mid + V2::new(way * 16.0, 0.0)],
                vel: [V2::new(way * 20.0, -up * 0.1), V2::new(way * 90.0, -up * 0.75)],
                half: [9.0, 3.0],
                top,
                lasts: 0.45,
                back: way > 0.0,
                ..Throw::default()
            });
        }
        for _ in 0..14 {
            let (aside, high) = (self.spray.roll(-1.0, 1.0), self.spray.roll(0.3, 0.95));
            self.spray.drop(mid + V2::new(aside * 18.0, -4.0), V2::new(aside * 130.0, -up * high));
        }
        if let Some((pond, x)) = self.pond_at(mid) {
            pond.push(x, 24.0, 180.0);
            pond.froth(x, 46.0, 1.0);
        }
    }

    /// Works out how all of it looks after a step. Whatever is out of sight can wait.
    fn lay_out(&mut self) {
        let (left, right) = self.seen.get().unwrap_or((f32::MIN, f32::MAX));
        for l in &mut self.lakes {
            let (min, n) = (l.rect.min.x as f32, l.pond.columns() as f32);
            let (from, to) = ((left - MARGIN - min).max(0.0), (right + MARGIN - min).min(n * SIDE));
            if from < to {
                l.pond.lay_out((from / SIDE) as usize..(to / SIDE) as usize, self.time);
                l.life.lay_out(&l.rect, from, to, self.time);
            }
        }
        self.rollers.iter_mut().for_each(|r| r.paint(&mut self.easel));
        for s in &mut self.sheets {
            // From wherever the surface is right there.
            let lake = self.lakes.iter().find(|l| l.rect.min.y == s.throw.top && l.has(s.throw.from[0]));
            s.paint(&mut self.easel, |x| {
                lake.map_or(0, |l| {
                    let i = ((x - l.rect.min.x) / PX).clamp(0.0, l.pond.columns() as f64 - 1.0);
                    -l.pond.edges[0][i as usize].up as i32
                })
            });
        }
    }

    /// The lakes in sight, and the first and last column of each that can be seen.
    fn in_sight<'a>(&'a self, v: &View) -> impl Iterator<Item = (&'a Lake, i32, i32)> + use<'a> {
        let (left, right) = (v.corner.0, v.corner.0 + v.span.0);
        let (top, foot) = (v.corner.1, v.corner.1 + v.span.1);
        self.lakes.iter().filter_map(move |l| {
            let (min, max) = (l.rect.min.as_vec2(), l.rect.max.as_vec2());
            let room = ASIDE as f32 * SIDE;
            if min.x - room > right || max.x + room < left || min.y - 64.0 > foot || max.y + 64.0 < top {
                return None;
            }
            let column = |x: f32| ((x - min.x) / SIDE).floor() as i32;
            Some((l, column(left), column(right) + 1))
        })
    }

    /// Draws some columns of a lake, those of equal height together.
    fn body(&self, v: &mut View, l: &Lake, from: i32, to: i32, body: Body) {
        let (edges, rows, aside) = match body {
            Body::Back => (&l.pond.edges[1], UNDER, UNDER),
            _ => (&l.pond.edges[0], SAND, 0),
        };
        let (left, top, n) = (l.rect.min.x as f32, l.rect.min.y as f32, edges.len() as i32);
        let bed = ((l.rect.max.y - l.rect.min.y) as f32 / SIDE) as i32 + rows;
        let (time, tint) = (self.time, self.palette.tint);
        // Between two columns, from a row to the bed, both counted from the level of the lake.
        let mut part = |from: i32, to: i32, row: i32, body: Body| {
            let area = Area::new(left + from as f32 * SIDE, top + row as f32 * SIDE, (to - from) as f32 * SIDE, (bed - row) as f32 * SIDE);
            v.canvas.water(area, [from + ASIDE, WATER_LEVEL + row, to + ASIDE, WATER_LEVEL + bed].map(|v| v as u16), tint, body, time);
        };
        let sand = (from <= 0 && to > -ASIDE, to >= n && from < n + ASIDE);
        let (from, to) = (from.max(-aside), to.min(n + aside));
        let edge = |i: i32| edges[i.clamp(0, n - 1) as usize];
        for (start, end, up) in alike(from, to, |i| edge(i).up) {
            part(start, end, -up as i32, body);
        }
        if body == Body::Front && sand.0 {
            part(-ASIDE, 0, bed - SAND - 4, Body::Sand);
        }
        if body == Body::Front && sand.1 {
            part(n, n + ASIDE, bed - SAND - 4, Body::Sand);
        }
        // And the foam on top of it.
        if l.pond.calm {
            return;
        }
        let foam = self.palette.of_dab(Dab::Foam);
        for (start, end, Edge { up, foam: deep }) in alike(from.max(0), to.min(n), |i| edges[i as usize]).filter(|s| s.2.foam > 0) {
            // Where there is most of it, it stands over the edge.
            let y = top - (up + (deep > 2) as i16) as f32 * SIDE;
            v.canvas.fill(Area::new(left + start as f32 * SIDE, y, (end - start) as f32 * SIDE, deep as f32 * SIDE), foam);
        }
    }

    /// What is behind the unicorn.
    pub fn behind(&self, v: &mut View) {
        if self.lakes.is_empty() && self.tide.is_none() {
            return;
        }
        let (left, right) = (v.corner.0, v.corner.0 + v.span.0);
        self.seen.set(Some((left, right)));
        for (l, from, to) in self.in_sight(v) {
            self.body(v, l, from, to, Body::Back);
            l.life.draw(v.canvas, left, right, self.rest as f64);
        }
        self.stand(v, true);
    }

    /// What is in front of it.
    pub fn in_front(&self, v: &mut View) {
        for (l, from, to) in self.in_sight(v) {
            // What the tide has gone over is gone.
            let (from, to) = self.tide.as_ref().map_or((from, to), |t| t.ahead(l, from, to));
            if from < to {
                self.body(v, l, from, to, Body::Front);
            }
        }
        self.stand(v, false);
        self.spray.draw(v.canvas, &self.palette, self.rest as f64);
        self.washes(v);
    }

    /// What stands up out of the water, behind the unicorn or in front of it.
    fn stand(&self, v: &mut View, back: bool) {
        for s in self.sheets.iter().filter(|s| s.throw.back == back) {
            s.draw(v.canvas, &self.palette, self.rest as f64);
        }
        for r in self.rollers.iter().filter(|r| r.back == back) {
            r.draw(v.canvas, &self.palette, self.rest as f64);
        }
    }
}

impl Lake {
    /// Whether a place is in it or not far over it.
    fn has(&self, at: V2) -> bool {
        at.x >= self.rect.min.x && at.x < self.rect.max.x && at.y > self.rect.min.y - 64.0 && at.y < self.rect.max.y
    }
}

/// Puts the wave where it belongs when the unicorn is at `at`, on the same grid of art pixels. It does not go over the bank,
/// and once there is no room for it in front of the unicorn it goes behind.
fn place(r: &mut Roller, wet: &Wet, at: V2) {
    let half = r.half() as f64;
    let off = BODY_CENTRE_X + r.way * (AHEAD + half) - CORNER.x;
    let free = at.x + CORNER.x + (off / PX).round() * PX;
    r.at.x = match wet.lake {
        Some(l) if r.way > 0.0 => free.min(l.max.x - half),
        Some(l) => free.max(l.min.x + half),
        None => free,
    };
    r.back = (free - r.at.x).abs() > 8.0;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::art::ART;
    use crate::engine::assets;
    use crate::engine::canvas::Canvas;
    use crate::engine::text::Type;
    use crate::sim::bot::{Bot, Style};
    use crate::sim::mods::Mods;
    use crate::sim::{Event, PLAY_RATE, Sim};
    use std::sync::Arc;

    const SECOND: u32 = 60 * PLAY_RATE.0;

    fn lake(script: &str) -> Arc<Level> {
        let text = format!(
            "name T\nbiome dunes\nsize 90 26\nspawn 5 17\ngoal 84 17\nrock 0 17 12 9\nwater 12 17 40 5\nrock 12 22 40 4\nrock 52 17 38 9\n[fast]\n{script}"
        );
        Arc::new(Level::parse("99", &text).unwrap())
    }

    /// Plays a script and shows its water, a frame for every so many ticks. `look` sees each tick that both have a frame for.
    fn film(script: &str, ticks_a_frame: u32, seconds: u32, mut look: impl FnMut(&Waters, &Sim)) -> (Waters, Sim) {
        let level = lake(script);
        let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
        let (mut bot, mut water) = (Bot::new(&level, Style::Fast), Waters::new(&level));
        while sim.ticks < SECOND * seconds {
            sim.step(&bot.play());
            bot.watch(&sim);
            for e in &sim.events {
                match *e {
                    Event::Crest { at, wave, tiles } => water.launched(at, wave, tiles),
                    Event::Splash { at, speed, under } => water.splashed(at, speed, under),
                    _ => {}
                }
            }
            if sim.ticks.is_multiple_of(ticks_a_frame) {
                water.animate(&level, &sim.player, sim.player.body.pos, ticks_a_frame as f32 / SECOND as f32);
                if sim.ticks.is_multiple_of(8) {
                    look(&water, &sim);
                }
            }
        }
        (water, sim)
    }

    fn held(w: &Waters) -> Option<&Roller> {
        w.rollers.iter().find(|r| r.held)
    }

    fn quads(w: &Waters) -> usize {
        let (mut canvas, mut text) = (Canvas::default(), Type::default());
        let mut v = View { canvas: &mut canvas, text: &mut text, art: &ART, corner: (700.0, 500.0), span: (1920.0, 1080.0), far: (0.0, 0.0) };
        w.behind(&mut v);
        w.in_front(&mut v);
        canvas.quads.len()
    }

    /// Wherever the picture ends, and above all where it ends just short of a lake that has been stirred up.
    #[test]
    fn it_can_be_seen_from_anywhere() {
        let (water, _) = film("right\nuntil x>=30\njump 40", 1, 5, |_, _| {});
        assert!(!water.lakes[0].pond.calm);
        let (left, right) = (12.0 * TILE as f32, 52.0 * TILE as f32);
        for by in -40..=40 {
            for corner in [left - 1920.0 + by as f32, right + by as f32, left + by as f32, right - 1920.0 + by as f32] {
                let (mut canvas, mut text) = (Canvas::default(), Type::default());
                let mut v = View { canvas: &mut canvas, text: &mut text, art: &ART, corner: (corner, 500.0), span: (1920.0, 1080.0), far: (0.0, 0.0) };
                water.behind(&mut v);
                water.in_front(&mut v);
            }
        }
    }

    #[test]
    fn it_settles_when_it_is_left_alone() {
        // It jumps off its wave, lands on the water, runs ashore and stands still.
        let mut stirred = 0.0f32;
        let (water, sim) = film("right\nuntil x>=30\njump 40\nuntil x>=56\nstop", 1, 22, |w, _| stirred = stirred.max(w.lakes[0].pond.stir()));
        assert!(stirred > 12.0, "first there is something to settle: {stirred}");
        assert!(sim.player.body.pos.x > 56.0 * TILE && water.lakes[0].pond.calm);
        assert!(water.rollers.is_empty() && water.sheets.is_empty() && water.spray.many() == 0);
        // Though calm is not the same as still.
        let heights: Vec<i16> = water.lakes[0].pond.edges[0].iter().map(|e| e.up).collect();
        assert!(heights.iter().any(|h| *h != heights[0]) && heights.iter().all(|h| h.abs() <= 2), "{heights:?}");
    }

    #[test]
    fn it_is_alike_at_any_frame_rate() {
        for script in ["right\nuntil x>=30\njump 40", "right\nuntil x>=34\nleft", "right\nuntil x>=30\nstop"] {
            let shots = |ticks_a_frame: u32| {
                let mut all = Vec::new();
                film(script, ticks_a_frame, 7, |w, _| {
                    let pond = &w.lakes[0].pond;
                    let heights: Vec<f32> = (0..40).map(|x| pond.over((x as f64 * TILE) as f32, w.time)).collect();
                    all.push((heights, w.rollers.first().map_or(0.0, |r| r.tall * (1.0 - r.worn()))));
                });
                all
            };
            let (fine, coarse) = (shots(1), shots(8));
            assert_eq!(fine.len(), coarse.len());
            let (mut apart, mut n) = (0.0, 0.0);
            for (a, b) in fine.iter().zip(&coarse) {
                assert!((a.1 - b.1).abs() < 8.0, "{script}: waves of {} and {}", a.1, b.1);
                apart += a.0.iter().zip(&b.0).map(|(a, b)| (a - b).abs()).sum::<f32>();
                n += a.0.len() as f32;
            }
            println!("{script:?}: {:.2} pixels apart", apart / n);
            assert!(apart / n < 1.0, "{script}: {} pixels apart on average", apart / n);
        }
    }

    #[test]
    fn nothing_can_upset_it() {
        let (mut water, sim) = film("right", 4, 3, |_, _| ());
        let (level, player, at) = (&sim.level, &sim.player, sim.player.body.pos);
        for (k, dt) in [0.0, 1e-9, 1000.0, 0.3, f32::MIN_POSITIVE, 0.0, 5.0, 0.004].into_iter().cycle().take(400).enumerate() {
            let there = at + V2::new((k % 7) as f64 * 300.0, (k % 3) as f64 * 90.0);
            water.splashed(there, 4000.0, true);
            water.launched(there, 1.0, 8.0);
            water.animate(level, player, there, dt);
            let pond = &water.lakes[0].pond;
            assert!(pond.stir().is_finite() && (0..40).all(|x| pond.over(x as f32 * 64.0, water.time).abs() < 64.0), "after {dt} s");
            assert!(water.sheets.len() < 5000 && water.spray.many() < 1000);
        }
        // A while later it is as if none of that had been, though the unicorn still runs and throws up as much as it always does.
        let most = |w: &mut Waters| {
            (0..400).for_each(|_| w.animate(level, player, at, 1.0));
            let drops = (0..200).map(|_| {
                w.animate(level, player, at, 1.0);
                w.spray.many()
            });
            drops.max().unwrap()
        };
        let (mut other, _) = film("right", 4, 3, |_, _| ());
        let (usual, now) = (most(&mut other), most(&mut water));
        println!("{now} drops where there are usually {usual}");
        assert!(water.sheets.is_empty() && now < usual * 3 / 2, "{now} drops where there are usually {usual}");
    }

    /// It grows with the way run, curls over when it is full, and is never in front of the unicorn itself.
    #[test]
    fn a_full_wave_is_easily_told_from_a_small_one() {
        let (mut small, mut full) = (0, 0);
        film("right", 1, 6, |w, s| {
            let Some(r) = held(w) else { return };
            let wave = s.player.wet().wave;
            if (0.3..0.4).contains(&wave) {
                small = small.max(r.area());
                assert!(r.curl() == 0.0, "{}", r.curl());
            } else if r.size == 1.0 && !r.back {
                full = if full == 0 { r.area() } else { full.min(r.area()) };
                assert!(r.curl() == 1.0 && (56.0..80.0).contains(&r.tall), "{}", r.tall);
                assert!(r.at.x - r.half() as f64 >= s.player.body.pos.x + BODY_CENTRE_X + 12.0, "it hides the unicorn");
            }
        });
        println!("{small} pixels and then {full}");
        assert!(small > 20 && full > small * 4, "{small} pixels and then {full}");
    }

    #[test]
    fn a_wave_that_is_let_go_rolls_on_and_breaks() {
        let (mut from, mut to, mut most) = (None, 0.0f64, 0.0f32);
        let (water, _) = film("right\nuntil x>=32\nleft\nwait 60\nright", 1, 9, |w, s| {
            if let Some(r) = w.rollers.iter().find(|r| !r.held && r.way > 0.0 && s.player.body.pos.x < 40.0 * TILE) {
                from = from.or(Some(r.at.x));
                (to, most) = (to.max(r.at.x), most.max(r.worn()));
            }
        });
        let on = to - from.expect("it never let go");
        assert!(on > 1.5 * TILE && most > 0.9, "{on} pixels, and broken {most}");
        assert!(water.rollers.len() <= 1);
    }

    #[test]
    fn levels_without_water_pay_nothing_for_it() {
        let level = Level::parse("01", &assets::text("levels/01_first_gallop.lvl")).unwrap();
        let mut water = Waters::new(&level);
        let player = Player::new(V2::ZERO, PLAY_RATE, Mods::default());
        (0..10).for_each(|_| water.animate(&level, &player, V2::ZERO, 0.1));
        assert!(water.lakes.capacity() == 0 && water.time == 0.0);
        assert_eq!(quads(&water), 0);
    }

    /// Columns of one height are drawn together, and so are art pixels of one colour.
    #[test]
    fn a_lake_is_not_many_quads() {
        let calm = quads(&Waters::new(&lake("")));
        let (mut most, mut all, mut n) = (0, 0, 0);
        film("right\nuntil x>=34\njump 40", 8, 6, |w, _| {
            let quads = quads(w);
            (most, all, n) = (most.max(quads), all + quads, n + 1);
        });
        println!("{calm} when calm, {} on average, {most} at the most", all / n);
        assert!(calm < 700 && all / n < 1300 && most < 2600, "{calm}, {}, {most}", all / n);
    }
}
