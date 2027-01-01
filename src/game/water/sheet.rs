//! Water that stands up: the wave in front of the unicorn, and whatever is thrown into the air in one piece.
//!
//! Each of them is a ribbon like the tail, a line of points with a width, painted in whole art pixels in a few flat colours.
//! Where the points are comes from a few numbers and a time, so it moves the same at any frame rate. They are painted afresh
//! with every step of the water, on a grid of their own, which then moves along as smoothly as the unicorn does.

use super::pond::{SIDE, STEP, sine};
use crate::engine::canvas::{Area, Canvas, Colour};
use crate::game::view::{ease, mix};
use crate::sim::V2;
use crate::sim::player::GRAVITY;
use glam::Vec2;

/// What an art pixel of moving water can be, from the dark to the light.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default)]
pub enum Dab {
    /// Nobody has been here yet.
    #[default]
    Open,
    /// There is nothing here.
    Bare,
    Deep,
    Mid,
    Clear,
    Light,
    Foam,
}

/// The colours those are in the water of a level.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// What the shader makes the rest of the water out of.
    pub tint: Colour,
    dabs: [Colour; 7],
}

impl Default for Palette {
    fn default() -> Self {
        Self::of(Colour::WHITE)
    }
}

impl Palette {
    /// From the colour of the water. The shader does the same for what does not stand up.
    pub fn of(tint: Colour) -> Self {
        let toward = |r: f32, g: f32, b: f32, by: f32, solid: f32| {
            Colour(tint.0 + (r - tint.0) * by, tint.1 + (g - tint.1) * by, tint.2 + (b - tint.2) * by, solid)
        };
        let none = Colour::WHITE.fade(0.0);
        let dabs = [
            none,
            none,
            tint.times(Colour(0.50, 0.64, 0.78, 0.92)),
            tint.fade(0.90),
            toward(0.50, 0.92, 0.97, 0.45, 0.90),
            toward(0.76, 0.97, 1.0, 0.80, 0.94),
            Colour(0.95, 1.0, 1.0, 1.0),
        ];
        Self { tint, dabs }
    }

    /// Those of toxic pools. Where water foams, they are as bright a red as they get.
    pub fn of_goo() -> Self {
        let none = Colour::WHITE.fade(0.0);
        let [dark, body, pale, skin] = [0x7A0E30, 0x8E1238, 0xFF8FA6, 0xE5174B].map(Colour::hex);
        let dabs = [none, none, dark, body, skin, pale, skin];
        Self { tint: Colour::WHITE, dabs }
    }

    pub fn of_dab(&self, d: Dab) -> Colour {
        self.dabs[d as usize]
    }
}

/// A point along a ribbon: its middle, and from there to its edge.
#[derive(Debug, Clone, Copy, Default)]
struct Spot {
    at: Vec2,
    half: Vec2,
}

/// Where on a ribbon an art pixel is.
struct Place {
    /// How far along, from 0 to 1, and how far across, from -1 to 1.
    s: f32,
    side: f32,
    /// Half as wide as the ribbon is here, in art pixels.
    half: f32,
    /// Its column and row, and whether it is one of every other pixel, like the squares of a chessboard.
    x: i32,
    y: i32,
    odd: bool,
}

/// What is used to paint and then again for the next one.
#[derive(Debug, Default)]
pub struct Easel {
    dabs: Vec<Dab>,
    spots: Vec<Spot>,
}

/// Neighbouring art pixels of one colour.
#[derive(Debug, Clone, Copy)]
struct Stroke {
    x: i32,
    y: i32,
    long: i32,
    dab: Dab,
}

/// A ribbon as painted, around a place that may have moved since.
#[derive(Debug, Default)]
pub struct Painting(Vec<Stroke>);

impl Painting {
    /// Paints the ribbon that is laid out on the easel, in pixels, down to a row and no lower. `ink` says what goes where.
    fn ribbon(&mut self, easel: &mut Easel, lowest: i32, ink: impl Fn(&Place) -> Dab) {
        self.0.clear();
        let spots = &mut easel.spots;
        // In art pixels from here on.
        let (mut low, mut high) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
        for s in spots.iter_mut() {
            *s = Spot { at: s.at / SIDE, half: s.half / SIDE };
            let r = s.half.abs() + 1.5;
            (low, high) = (low.min(s.at - r), high.max(s.at + r));
        }
        let (left, top) = (low.x.floor() as i32, low.y.floor() as i32);
        let (wide, tall) = (high.x.ceil() as i32 - left + 1, (high.y.ceil() as i32).min(lowest) - top + 1);
        // Nothing is ever this big. Better no water than no memory.
        if wide < 1 || tall < 1 || wide as i64 * tall as i64 > 1 << 18 {
            return;
        }
        easel.dabs.clear();
        easel.dabs.resize((wide * tall) as usize, Dab::Open);
        let share = 1.0 / (spots.len() - 1) as f32;
        // From the tip to the root, and whoever comes to a pixel first keeps it, so that the lip is in front where it curls over.
        for (k, w) in spots.windows(2).enumerate().rev() {
            let (a, b) = (w[0], w[1]);
            let along = b.at - a.at;
            let long = along.length().max(1e-3);
            let (on, across) = (along / (long * long), Vec2::new(along.y, -along.x) / long);
            // A little over at each end, so that bends have no holes.
            let over = 0.75 / long;
            let (ra, rb) = (a.half.length(), b.half.length());
            let room = across.abs() * ra.max(rb) + 1.0;
            let (lo, hi) = (a.at.min(b.at) - room, a.at.max(b.at) + room);
            for y in (lo.y as i32 - 1).max(top)..=(hi.y as i32).min(top + tall - 1) {
                for x in (lo.x as i32 - 1).max(left)..=(hi.x as i32).min(left + wide - 1) {
                    let dab = &mut easel.dabs[((y - top) * wide + x - left) as usize];
                    if *dab != Dab::Open {
                        continue;
                    }
                    let from = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - a.at;
                    let t = from.dot(on);
                    if t < -over || t > 1.0 + over {
                        continue;
                    }
                    let t = t.clamp(0.0, 1.0);
                    let half = ra + (rb - ra) * t;
                    let side = from.dot(across);
                    // Never thinner than a pixel.
                    if side.abs() <= half.max(0.5) {
                        let side = side / half.max(0.5);
                        *dab = ink(&Place { s: (k as f32 + t) * share, side, half, x, y, odd: (x + y) & 1 == 0 });
                    }
                }
            }
        }
        for (y, row) in easel.dabs.chunks(wide as usize).enumerate() {
            let mut x = 0;
            while x < row.len() {
                // Neighbours of one colour go down in one stroke.
                let long = row[x..].iter().take_while(|d| **d == row[x]).count();
                if row[x] > Dab::Bare {
                    self.0.push(Stroke { x: left + x as i32, y: top + y as i32, long: long as i32, dab: row[x] });
                }
                x += long;
            }
        }
    }

    /// Draws it round a place.
    fn draw(&self, c: &mut Canvas, palette: &Palette, at: V2) {
        let at = at.as_vec2();
        for s in &self.0 {
            let (x, y) = (at.x + s.x as f32 * SIDE, at.y + s.y as f32 * SIDE);
            c.fill(Area::new(x, y, s.long as f32 * SIDE, SIDE), palette.of_dab(s.dab));
        }
    }
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    ease((x - from) / (to - from))
}

/// From 0, the dark side, up. Between two colours is a chequer of both.
fn tone(v: f32, odd: bool) -> Dab {
    match (v + if odd { 0.5 } else { 0.0 }) as i32 {
        ..=0 => Dab::Deep,
        1 => Dab::Mid,
        2 => Dab::Clear,
        3 => Dab::Light,
        _ => Dab::Foam,
    }
}

/// Points of the wave's spine.
const PIECES: usize = 24;
/// A wave lower than this is only foam.
const LEAST: f32 = 11.0;
/// Its foot is so far under the surface.
const ROOTED: f32 = 5.0;

/// A wave that is pushed along, or was.
#[derive(Debug, Default)]
pub struct Roller {
    /// The middle of its foot, on the surface.
    pub at: V2,
    pub vel: f64,
    pub way: f64,
    /// How far it has grown, from 0 to 1, and how high that makes it in pixels.
    pub size: f32,
    pub tall: f32,
    /// The unicorn still pushes it.
    pub held: bool,
    /// It has run into the bank, and is gone in a moment.
    pub broke: bool,
    /// Squeezed against the bank, it is behind the unicorn.
    pub back: bool,
    /// Since it was let go.
    pub age: f32,
    /// How far up a flash of light is, which runs up it once it is all it can be.
    pub glint: f32,
    /// How far the water in it has run.
    flow: f32,
    /// How far it leans, on a spring, and how fast that changes.
    lean: f32,
    leaning: f32,
    /// Its spine from the foot to the lip, as it was painted last.
    spine: Vec<Spot>,
    painting: Painting,
}

impl Roller {
    pub fn new(at: V2, way: f64, vel: f64) -> Self {
        Self { at, way, vel, held: true, glint: 9.0, ..Self::default() }
    }

    /// How far it has broken up, from 0 to 1. A big one rolls on for longer by itself.
    pub fn worn(&self) -> f32 {
        if self.held { 0.0 } else { (self.age / (0.45 + 0.75 * self.size)).min(1.0) }
    }

    /// Half as wide as it is at the foot.
    pub fn half(&self) -> f32 {
        self.tall * mix((1.25, 0.56), smooth(0.15, 0.9, self.size))
    }

    /// How far it curls over: at 1 it can get no better.
    pub fn curl(&self) -> f32 {
        smooth(0.55, 1.0, self.size) + 0.5 * self.worn()
    }

    /// A place on it: how far up from the foot, and how far across from the hollow, at -1, to its back.
    pub fn on(&self, s: f64, side: f64) -> V2 {
        let i = (s.clamp(0.0, 1.0) * PIECES as f64) as usize;
        self.at + self.spine.get(i).map_or(V2::ZERO, |p| (p.at + p.half * side as f32).as_dvec2())
    }

    /// One step, with so much of a push.
    pub fn step(&mut self, push: f32) {
        self.flow = (self.flow + STEP * (2.5 + self.vel.abs() as f32 / 95.0)) % 1000.0;
        // It is thrown forward when it is held up, and lies back when it is hurried.
        let to = (-push * 0.0006).clamp(-0.5, 0.5) + if self.held { 0.0 } else { 0.25 };
        self.leaning += ((to - self.lean) * 260.0 - self.leaning * 14.0) * STEP;
        self.lean += self.leaning * STEP;
        self.glint = (self.glint + STEP * 2.6).min(9.0);
        if !self.held {
            self.age += if self.broke { STEP * 5.0 } else { STEP };
            self.vel *= (-1.1 * STEP as f64).exp();
            self.at.x += self.vel * STEP as f64;
        }
    }

    /// Lays its spine out from the foot up. It rises, goes over, and comes down again in front.
    fn lay_out(&mut self) {
        let (curl, worn) = (self.curl(), self.worn());
        let steep = smooth(0.1, 0.8, self.size);
        // It goes under as it breaks.
        let tall = self.tall * (1.0 - 0.9 * worn * worn) * (1.0 + 0.05 * sine(self.flow * 1.9) * self.size);
        let base = self.half() / self.tall.max(1.0);
        let (spread, over) = (mix((1.75, 2.5), curl.min(1.0)), mix((0.45, 4.1), curl.min(1.15)));
        self.spine.clear();
        let (mut at, mut top) = (Vec2::ZERO, 0.1f32);
        for k in 0..=PIECES {
            let s = k as f32 / PIECES as f32;
            let up = mix((2.0, 1.35), steep) - mix((0.9, 0.25), steep) * smooth(0.0, 0.5, s);
            // Whatever the foot does runs up it as a wave.
            let sway = 0.13 * s * sine(self.flow * 1.3 - s * 6.5);
            let (up, on) = (up - over * smooth(0.34, 1.05, s) - self.lean * s * 1.2 + sway).sin_cos();
            let wide = base * (1.0 - s).powf(spread) + 0.085 * (1.0 - s).powf(0.6) + 0.012;
            let half = Vec2::new(-up, -on) * wide;
            self.spine.push(Spot { at, half });
            top = top.max(half.y.abs() - at.y);
            at += Vec2::new(on, -up) * (1.5 / PIECES as f32);
        }
        // So far it was of no particular size, and went to the right.
        let scale = Vec2::new(self.way as f32, 1.0) * (tall / top);
        for s in &mut self.spine {
            *s = Spot { at: s.at * scale + Vec2::new(0.0, ROOTED), half: s.half * scale };
        }
    }

    pub fn paint(&mut self, easel: &mut Easel) {
        self.lay_out();
        if self.tall < LEAST {
            return self.painting.0.clear();
        }
        easel.spots.clear();
        easel.spots.extend_from_slice(&self.spine);
        let (flow, glint, size, worn, way) = (self.flow, self.glint, self.size, self.worn(), self.way as f32);
        let foam_from = mix((1.15, 0.74), self.curl().min(1.0)) - 0.5 * worn;
        self.painting.ribbon(easel, 1, |p| {
            // From the hollow in front to its back.
            let (s, across) = (p.s, p.side * way * 0.5 + 0.5);
            // It tears as it breaks.
            if p.y > 0 && p.odd || worn > 0.0 && sine(s * 17.0 - flow * 1.5) * sine(across * 7.0 + s * 5.0 + flow) > 1.25 - 1.3 * worn {
                return Dab::Bare;
            }
            // Its foot churns, in front most of all.
            if p.y > -4 && s < 0.5 {
                let churn = sine(p.x as f32 * 1.1 + flow * 6.0) + sine(p.x as f32 * 0.47 - flow * 4.0) + p.y as f32 * 1.1;
                if churn > 0.6 + 1.6 * across {
                    return if p.odd { Dab::Light } else { Dab::Foam };
                }
            }
            let near = (s - glint).abs();
            if near < 0.05 || near < 0.09 && p.odd {
                return Dab::Foam;
            }
            // Foam comes in fingers, which run over the lip.
            if s > foam_from - 0.12 {
                let foam = s + 0.07 * sine(across * 9.0 + flow * 2.0) + 0.04 * sine(across * 21.0 - flow * 3.1) - foam_from;
                if foam > 0.05 || foam > 0.0 && p.odd {
                    return if across < 0.22 && foam < 0.16 && !p.odd { Dab::Light } else { Dab::Foam };
                }
            }
            if across > 0.86 && s > 0.3 {
                return Dab::Light;
            }
            // The back of it is in the light and the hollow in the dark, and streaks of both run up it.
            let streak = sine(flow * 2.2 - s * 13.0 + across * 5.0);
            tone((1.1 - size + across * 2.3 + 0.75 * streak + 0.9 * s * size).min(3.2), p.odd)
        });
    }

    /// Draws it `ahead` seconds after the last step.
    pub fn draw(&self, c: &mut Canvas, palette: &Palette, ahead: f64) {
        let gone = if self.held { 0.0 } else { self.vel * ahead };
        self.painting.draw(c, palette, self.at + V2::new(gone, 0.0));
    }

    /// How many art pixels of it there are.
    #[cfg(test)]
    pub fn area(&self) -> i32 {
        self.painting.0.iter().map(|s| s.long).sum()
    }
}

/// How water is thrown into the air in one piece. Every point of it flies by itself, and its tip goes fastest, so it
/// stretches, tears and falls back.
#[derive(Debug, Clone, Copy, Default)]
pub struct Throw {
    /// Where its root and its tip start, and how fast each goes.
    pub from: [V2; 2],
    pub vel: [V2; 2],
    /// Half as wide as it is at the root and the tip.
    pub half: [f32; 2],
    /// Where the surface is.
    pub top: f64,
    /// How long it is there for, and how long before it begins.
    pub lasts: f32,
    pub wait: f32,
    pub seed: f32,
    /// Behind the unicorn.
    pub back: bool,
}

/// Points along one of those, and how many rows under the level of the lake it can begin.
const LINKS: usize = 30;
const DEEPEST: i32 = 12;

#[derive(Debug)]
pub struct Sheet {
    pub throw: Throw,
    age: f32,
    painting: Painting,
}

impl Sheet {
    pub fn new(throw: Throw) -> Self {
        Self { age: -throw.wait, throw, painting: Painting::default() }
    }

    pub fn is_over(&self) -> bool {
        self.age >= self.throw.lasts
    }

    pub fn step(&mut self) {
        self.age += STEP;
    }

    /// `surface` gives the row of art pixels that the water begins at under a place.
    pub fn paint(&mut self, easel: &mut Easel, surface: impl Fn(f64) -> i32) {
        self.painting.0.clear();
        if self.age < 0.0 {
            return;
        }
        let (t, age, seed) = (&self.throw, self.age, self.throw.seed * 40.0);
        let worn = (age / t.lasts).min(1.0);
        let root = self.root();
        let fall = GRAVITY as f32 * 0.5 * age * age;
        let whole = smooth(0.0, 0.05, age) * (1.0 - 0.45 * worn);
        easel.spots.clear();
        for k in 0..=LINKS {
            let q = k as f64 / LINKS as f64;
            let part = t.from[0].lerp(t.from[1], q) + t.vel[0].lerp(t.vel[1], q) * age as f64;
            easel.spots.push(Spot { at: (part - root).as_vec2() + Vec2::new(0.0, fall), half: Vec2::ZERO });
        }
        for k in 0..=LINKS {
            let q = k as f32 / LINKS as f32;
            let along = easel.spots[(k + 1).min(LINKS)].at - easel.spots[k.saturating_sub(1)].at;
            let way = along.normalize_or(Vec2::NEG_Y);
            // It gathers into beads as it stretches, and then there is nothing left between them.
            let beads = sine(q * 31.0 + seed - age * 6.0) + 0.7 * sine(q * 53.0 - seed * 1.7 - age * 4.0);
            // And its tip is round.
            let tip = ((q - 0.84).max(0.0) / 0.16).min(1.0);
            let wide = mix((t.half[0], t.half[1]), q.powf(0.7)) * whole * (1.0 + beads * (0.16 + 1.3 * worn * (0.35 + q))) * (1.0 - tip * tip).sqrt();
            easel.spots[k].half = Vec2::new(way.y, -way.x) * wide.max(0.0);
        }
        self.painting.ribbon(easel, DEEPEST, |p| {
            if p.y > -4 && p.y > surface(root.x + (p.x as f64 + 0.5) * SIDE as f64) {
                return Dab::Bare;
            }
            let (q, side) = (p.s, p.side);
            // It is eaten away from its edges.
            let tear = sine(q * 19.0 + seed - age * 5.0) * sine(side * 3.0 + q * 11.0 - seed + age * 3.0) * (0.35 + 0.85 * side.abs());
            if p.half < 0.45 || tear > 1.4 - 1.7 * worn || worn > 0.6 && side.abs() > 1.6 - worn {
                return Dab::Bare;
            }
            // Foam on the tip of it, and down both sides.
            let foam = q + 0.12 * sine(side * 6.0 + seed + age * 9.0) + 0.3 * worn;
            if foam > 0.86 || foam > 0.78 && p.odd || side.abs() > 0.8 && q > 0.35 {
                return Dab::Foam;
            }
            let streak = sine(q * 7.0 - age * 15.0 + side * 2.2 + seed);
            tone(1.4 + 1.1 * streak + 0.9 * side, p.odd)
        });
    }

    /// The place it is painted round: on the surface, above its root.
    fn root(&self) -> V2 {
        V2::new(self.throw.from[0].x + self.throw.vel[0].x * self.age as f64, self.throw.top)
    }

    /// Draws it `ahead` seconds after the last step.
    pub fn draw(&self, c: &mut Canvas, palette: &Palette, ahead: f64) {
        self.painting.draw(c, palette, self.root() + V2::new(self.throw.vel[0].x * ahead, 0.0));
    }
}
