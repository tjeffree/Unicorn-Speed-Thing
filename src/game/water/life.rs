//! What lives in a lake: weeds that lean with the water, and small fish that keep out of the way.

use super::pond::{Pond, SIDE, STEP, sine};
use crate::chance;
use crate::engine::canvas::{Area, Canvas, Colour};
use crate::sim::V2;
use crate::sim::collide::Rect;
use crate::sim::level::TILE;
use std::f64::consts::TAU;

/// Weeds are no higher than this, in art pixels, and leave this share of the water over them free.
const TALLEST: f32 = 27.0;
const FREE: f32 = 0.34;
/// Fish need this many pixels of water, and there is one for about so many tiles.
const FISHY: f64 = 2.5 * TILE;
const FISH_EVERY: f64 = 3.2;
/// How near somebody may come before they are off, how fast they go then, and how fast as a rule.
const SHY: f64 = 150.0;
const DARTS: f64 = 330.0;
const SWIMS: f64 = 34.0;

/// From the root to the tip.
const WEED: [Colour; 3] = [Colour::hex(0x1C5A50), Colour::hex(0x2E8C64), Colour::hex(0x78C878)];
/// Body and fins.
const FISH: [[Colour; 2]; 3] = [
    [Colour::hex(0xFFB05C), Colour::hex(0xD9703C)],
    [Colour::hex(0xD8EEF2), Colour::hex(0x86AEC4)],
    [Colour::hex(0xFFE27A), Colour::hex(0xC99A48)],
];

#[derive(Debug, Clone)]
struct Weed {
    /// From the left bank.
    x: f32,
    /// In art pixels, and so is how far the water pushes its top over.
    tall: i32,
    lean: f32,
    phase: f32,
    leafy: bool,
}

#[derive(Debug, Clone)]
struct Fish {
    at: V2,
    vel: V2,
    /// How deep it likes to be, and the way it faces.
    home: f64,
    way: f64,
    /// Seconds until it thinks about turning round, and how far its tail has wagged.
    until: f64,
    wag: f64,
    kind: usize,
}

#[derive(Debug, Default, Clone)]
pub struct Life {
    weeds: Vec<Weed>,
    fish: Vec<Fish>,
    /// The weeds as they were last laid out.
    strokes: Vec<(Area, Colour)>,
    seed: u32,
}

impl Life {
    /// The same for the same lake, every time.
    pub fn new(r: &Rect) -> Self {
        let (col, row) = ((r.min.x / TILE) as i32, (r.max.y / TILE) as i32);
        let (wide, deep) = (((r.max.x - r.min.x) / TILE) as i32, r.max.y - r.min.y);
        let mut life = Self { seed: (col * 31 + row) as u32, ..Self::default() };
        let most = (deep as f32 / SIDE * (1.0 - FREE)).min(TALLEST);
        for i in 0..wide {
            // They stand together, with bare sand in between.
            let many = [0, 0, 1, 2, 3, 4][(chance::at(col + i, row, 40) * 5.99) as usize];
            for n in 0..many {
                let d = |k: u32| chance::at(col + i, row, 41 + 8 * n + k);
                let x = (i as f32 + 0.1 + 0.8 * d(0)) * TILE as f32;
                let tall = most * (0.25 + 0.75 * d(1) * d(2).max(0.4));
                life.weeds.push(Weed { x: (x / SIDE).floor() * SIDE, tall: (tall as i32).max(3), lean: 0.0, phase: d(3) * 6.3, leafy: d(4) < 0.45 });
            }
        }
        if deep < FISHY {
            return life;
        }
        for i in 0..(wide as f64 / FISH_EVERY) as i32 {
            let d = |k: u32| chance::at(col + i, row, 90 + k) as f64;
            let at = V2::new(r.min.x + (i as f64 + d(0)) * FISH_EVERY * TILE, r.min.y + deep * (0.34 + 0.44 * d(1)));
            let way = if d(2) < 0.5 { -1.0 } else { 1.0 };
            life.fish.push(Fish { at, vel: V2::ZERO, home: at.y, way, until: 4.0 * d(3), wag: 6.0 * d(4), kind: (d(5) * 2.99) as usize });
        }
        life
    }

    /// One step. `near` is where somebody is who stirs the water.
    pub fn step(&mut self, r: &Rect, pond: &Pond, near: V2) {
        for w in &mut self.weeds {
            let to = if pond.calm { 0.0 } else { pond.drift(w.x) * 0.055 };
            w.lean += (to - w.lean) * 3.0 * STEP;
        }
        let h = STEP as f64;
        for f in &mut self.fish {
            let off = f.at - near;
            f.until -= h;
            if off.length_squared() < SHY * SHY && f.vel.length_squared() < DARTS * DARTS * 0.25 {
                f.way = if off.x < 0.0 { -1.0 } else { 1.0 };
                (f.vel, f.until) = (V2::new(f.way * DARTS, 70.0), 1.2);
            } else if f.until < 0.0 {
                let roll = chance::roll(&mut self.seed) as f64;
                f.until = 1.5 + 4.0 * roll;
                f.way = if roll < 0.35 { -f.way } else { f.way };
            }
            if f.at.x < r.min.x + 40.0 {
                f.way = 1.0;
            } else if f.at.x > r.max.x - 40.0 {
                f.way = -1.0;
            }
            let to = V2::new(f.way * SWIMS, (f.home - f.at.y) * 0.8);
            f.vel += (to - f.vel) * 2.2 * h;
            f.at = (f.at + f.vel * h).clamp(r.min + V2::new(14.0, 40.0), r.max - V2::new(14.0, 20.0));
            f.wag = (f.wag + h * (5.0 + f.vel.length() * 0.06)) % TAU;
        }
    }

    /// Works out how the weeds between two distances from the left bank stand at a time.
    pub fn lay_out(&mut self, r: &Rect, from: f32, to: f32, time: f32) {
        self.strokes.clear();
        let (left, bed) = (r.min.x as f32, r.max.y as f32);
        for w in self.weeds.iter().filter(|w| w.x > from - 60.0 && w.x < to + 60.0) {
            let top = 1.5 * sine(time * 0.9 + w.phase + w.x * 0.011) + 0.8 * sine(time * 1.7 + w.phase * 2.0) + w.lean.clamp(-7.0, 7.0);
            let (tall, roots, tip) = (w.tall, w.tall / 3, w.tall - 2);
            // How far over it is at a height, and what colour. The sway runs up it.
            let look = |k: i32| {
                let s = k as f32 / tall as f32;
                let over = top * s * s.sqrt() + 0.9 * s * sine(time * 1.3 + w.phase - s * 4.5);
                ((over + 100.5) as i32 - 100, (k > roots) as usize + (k >= tip) as usize)
            };
            let spot = |over: i32, from: i32, to: i32| {
                Area::new(left + w.x + over as f32 * SIDE, bed - to as f32 * SIDE, SIDE, (to - from) as f32 * SIDE)
            };
            let (mut start, mut was) = (0, look(0));
            for k in 1..=tall {
                let now = if k < tall { look(k) } else { (i32::MAX, 0) };
                if now != was {
                    self.strokes.push((spot(was.0, start, k), WEED[was.1]));
                    (start, was) = (k, now);
                }
                if w.leafy && k % 3 == 2 && k < tall - 1 {
                    let side = if k % 2 == 0 { 1 } else { -1 };
                    self.strokes.push((spot(now.0 + side, k + 1, k + 2), WEED[1 + (k * 2 > tall) as usize]));
                }
            }
        }
    }

    /// Draws all of them, the fish where they are `ahead` seconds after the last step.
    pub fn draw(&self, c: &mut Canvas, from: f32, to: f32, ahead: f64) {
        for (area, colour) in &self.strokes {
            c.fill(*area, *colour);
        }
        for f in &self.fish {
            let at = (f.at + f.vel * ahead).as_vec2();
            if at.x < from - 40.0 || at.x > to + 40.0 {
                continue;
            }
            let [body, fin] = FISH[f.kind];
            let mut part = |along: f32, down: f32, long: f32, colour: Colour| {
                c.fill(Area::centred(at.x + f.way as f32 * along * SIDE, at.y + down * SIDE, long * SIDE, SIDE), colour);
            };
            // Nose to tail, with a fin on its back, and the tail wags.
            part(0.5, 0.0, 4.0, body);
            part(0.5, 1.0, 2.0, body);
            part(0.0, -1.0, 1.0, fin);
            part(-2.0, 0.0, 1.0, fin);
            part(-3.0, if f.wag < TAU / 2.0 { 1.0 } else { -1.0 }, 1.0, fin);
        }
    }
}
