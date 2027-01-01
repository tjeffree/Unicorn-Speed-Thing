//! Drops in the air, and bubbles under water.

use super::pond::{SIDE, STEP};
use super::sheet::{Dab, Palette};
use crate::chance;
use crate::engine::canvas::{Area, Canvas};
use crate::sim::V2;
use crate::sim::player::GRAVITY;

/// There are never more than so many of each. Past that nobody could count them.
const MOST: usize = 420;
const MOST_BUBBLES: usize = 90;
/// How much of its speed a drop loses to the air in a second, and how long it may be a big one, and there at all.
const AIR: f64 = 0.25;
const BIG_FOR: f32 = 0.45;
const LASTS: f32 = 4.0;
/// How fast a bubble rises.
const RISES: f64 = 110.0;

#[derive(Debug, Clone, Copy)]
struct Drop {
    at: V2,
    vel: V2,
    dab: Dab,
    /// Until it breaks up.
    big: bool,
    age: f32,
}

#[derive(Debug, Clone, Copy)]
struct Bubble {
    at: V2,
    vel: V2,
    big: bool,
    /// How far it has swayed from side to side.
    sway: f64,
}

/// Where a drop came down on water, how fast it fell, and how much of a drop it was.
#[derive(Debug, Clone, Copy)]
pub struct Landing {
    pub at: V2,
    pub speed: f64,
    pub size: f32,
}

#[derive(Debug, Default)]
pub struct Spray {
    drops: Vec<Drop>,
    bubbles: Vec<Bubble>,
    seed: u32,
}

impl Spray {
    pub fn clear(&mut self) {
        self.drops.clear();
        self.bubbles.clear();
    }

    /// From one number to another, by chance.
    pub fn roll(&mut self, from: f64, to: f64) -> f64 {
        from + (to - from) * chance::roll(&mut self.seed) as f64
    }

    pub fn drop(&mut self, at: V2, vel: V2) {
        if self.drops.len() < MOST {
            let dab = [Dab::Foam, Dab::Foam, Dab::Light, Dab::Light, Dab::Clear][self.roll(0.0, 4.99) as usize];
            let big = self.roll(0.0, 1.0) < 0.22;
            self.drops.push(Drop { at, vel, dab, big, age: 0.0 });
        }
    }

    pub fn bubble(&mut self, at: V2, vel: V2) {
        if self.bubbles.len() < MOST_BUBBLES {
            let (big, sway) = (self.roll(0.0, 1.0) < 0.3, self.roll(0.0, 6.0));
            self.bubbles.push(Bubble { at, vel, big, sway });
        }
    }

    /// One step. `level` gives how high the surface or the ground is at a place, and whether it is water. Whatever comes down on
    /// water goes to `landed`.
    pub fn step(&mut self, level: impl Fn(V2) -> (f64, bool), landed: &mut Vec<Landing>) {
        landed.clear();
        let h = STEP as f64;
        self.drops.retain_mut(|d| {
            d.age += STEP;
            d.vel = d.vel * (1.0 - AIR * h) + V2::new(0.0, GRAVITY * h);
            d.at += d.vel * h;
            d.big &= d.age < BIG_FOR;
            let (top, wet) = level(d.at);
            if d.at.y < top || wet && d.vel.y < 0.0 {
                return d.age < LASTS;
            }
            if wet {
                landed.push(Landing { at: d.at, speed: d.vel.y, size: if d.big { 1.0 } else { 0.5 } });
            }
            false
        });
        self.bubbles.retain_mut(|b| {
            b.sway = (b.sway + h * 9.0) % std::f64::consts::TAU;
            let up = if b.big { RISES * 1.3 } else { RISES };
            b.vel += (V2::new(0.0, -up) - b.vel) * 5.0 * h;
            b.at += (b.vel + V2::new(b.sway.sin() * 22.0, 0.0)) * h;
            let (top, wet) = level(b.at);
            wet && b.at.y > top + 2.0
        });
    }

    /// Draws them where they are `ahead` seconds after the last step.
    pub fn draw(&self, c: &mut Canvas, palette: &Palette, ahead: f64) {
        let side = |big: bool| if big { SIDE * 1.5 } else { SIDE };
        for b in &self.bubbles {
            let at = (b.at + b.vel * ahead).as_vec2();
            c.fill(Area::centred(at.x, at.y, side(b.big), side(b.big)), palette.of_dab(Dab::Light).fade(0.75));
        }
        for d in &self.drops {
            let (at, vel) = ((d.at + d.vel * ahead).as_vec2(), d.vel.as_vec2().abs());
            // A fast one is a streak, standing or lying.
            let (short, long) = (side(d.big), side(d.big) + (vel.max_element() * 0.006).min(SIDE * 2.0).floor());
            let (w, h) = if vel.y > vel.x { (short, long) } else { (long, short) };
            c.fill(Area::centred(at.x, at.y, w, h), palette.of_dab(d.dab));
        }
    }

    /// How many drops there are.
    #[cfg(test)]
    pub fn many(&self) -> usize {
        self.drops.len()
    }
}
