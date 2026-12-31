//! The runner's map: about how long it is from every tile of a level to the goal, and which way.
//!
//! It is only a guess, and a quick one, because it is worked out afresh whenever somebody draws. It goes backwards from the
//! goal, one tile at a time, and makes going up dear where there is nothing to jump from or to climb. So the way it finds
//! leads along floors, up walls, through floors by blinking, and by way of springs, lanterns and cannons.

use crate::sim::body::BODY;
use crate::sim::level::{Blow, Level, Material, Slope, TILE};
use crate::sim::player::{FALL_GRAVITY, GOLD_SHOT, GRAVITY, Hold, SHOT, pointing, GOLD_WIRE, KICKER};
use crate::sim::{Sim, V2};
use std::sync::Arc;

/// Rows of the map above the top of the level, where there is only air.
const ABOVE: i32 = 6;
/// Distances on the map are in steps of 5 ms.
const STEP: f64 = 0.005;
/// Seconds for a tile across, down and up, for the last bit of the way.
const SECONDS: [f64; 3] = [0.152, 0.06, 0.13];
const FAR: u32 = u32::MAX;

/// What there is in a tile, as far as getting past it goes.
const SHUT: u16 = 1;
const SLOPE: u16 = 2;
/// The tall side of a slope.
const SHUT_LEFT: u16 = 4;
const SHUT_RIGHT: u16 = 8;
/// Somewhere to stand.
const STAND: u16 = 16;
/// Next to a wall the horn sticks to.
const WALL: u16 = 32;
/// Something lifts the unicorn here.
const LIFT: u16 = 64;
const PAPER: u16 = 128;
/// Always, and now and then.
const HURTS: u16 = 256;
const STINGS: u16 = 512;
/// A cannon's shot comes past.
const SHOT_AT: u16 = 1024;
/// The horn does not stick to it.
const SMOOTH: u16 = 2048;
/// Nobody blinks through it, slope or not.
const BEDROCK: u16 = 4096;

/// What one tile away from footing counts as. In light air it is less.
const NEAR: u8 = 8;
/// Steps for a tile across, by how far it is from anything to jump from, and for one up in the same way.
const ACROSS: [u32; 9] = [30, 30, 31, 32, 60, 120, 250, 400, 600];
const UP: [u32; 9] = [24, 24, 24, 25, 28, 90, 500, 1500, 1800];
const UP_WALL: u32 = 28;
const DOWN: u32 = 12;
/// Through something solid. It cannot be done, but it says which way to look if there is no other way.
const THROUGH: u32 = 2400;
const THROUGH_PAPER: u32 = 160;
const HURT: u32 = 400;
const STING: u32 = 40;
const BLINK_UP: u32 = 180;
const BLINK_DOWN: u32 = 140;
/// More than any one move costs.
const RING: usize = 4096;
/// The most a tile costs extra for not having got anybody anywhere.
const MOST_WORN: u16 = 1000;

/// Which way the goal is from everywhere, and about how far.
#[derive(Debug, Clone)]
pub struct Map {
    pub w: i32,
    h: i32,
    goal: Vec<(usize, u32)>,
    /// The tiles from which a bell can be touched.
    bells: Vec<usize>,
    /// With the chimes silent, and while a bell rings. The second is empty if there are none.
    quiet: Layer,
    ringing: Layer,
}

#[derive(Debug, Clone, Default)]
pub struct Layer {
    ground: Option<Arc<Ground>>,
    far: Vec<u32>,
    /// The tile the way goes on to.
    next: Vec<u32>,
    /// What has been added to every tile since, for not getting anywhere there. Empty if nothing has.
    worn: Vec<u16>,
}

/// The tiles of a level, as somebody looking for a way through sees them.
#[derive(Debug)]
struct Ground {
    w: i32,
    h: i32,
    kind: Vec<u16>,
    /// What a tile counts as where the air is light. Empty if it is not anywhere.
    light: Vec<u8>,
    /// How far across from anything to jump from, and how far above, in eighths of a tile.
    across: Vec<u8>,
    above: Vec<u8>,
    /// Where cannons shoot to: the tile, the cannon's, and the time it takes.
    shots: Vec<(u32, u32, u32)>,
}

/// The level with the blocks of this time of day as rock, and without the others.
fn as_it_stands(level: &Level, stand: Stand) -> std::borrow::Cow<'_, Level> {
    if level.winks.is_empty() {
        return std::borrow::Cow::Borrowed(level);
    }
    let mut l = level.clone();
    for w in level.winks.iter().filter(|w| w.night == (stand >> 7 == 1)) {
        l.crumbles.extend((w.y..w.y + w.h).map(|y| (w.x, y, w.w)));
    }
    std::borrow::Cow::Owned(l)
}

impl Ground {
    fn at(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && x < self.w && y >= -ABOVE && y < self.h).then(|| ((y + ABOVE) * self.w + x) as usize)
    }

    fn mark(&mut self, x: i32, y: i32, with: u16) {
        if let Some(i) = self.at(x, y) {
            self.kind[i] |= with;
        }
    }

    /// The tiles of a block, or what is inside the level of it: there is no telling how big somebody may say it is.
    fn block(&self, x: i32, y: i32, w: i32, h: i32) -> impl Iterator<Item = usize> + use<> {
        let (wide, xs, ys) = (self.w, x.max(0)..(x + w).min(self.w), y.max(-ABOVE)..(y + h).min(self.h));
        ys.flat_map(move |y| xs.clone().map(move |x| ((y + ABOVE) * wide + x) as usize))
    }

    fn is(&self, x: i32, y: i32, what: u16) -> bool {
        self.at(x, y).is_some_and(|i| self.kind[i] & what != 0)
    }

    /// Marks the tiles above a spot, up to so many, until something is in the way.
    fn lift(&mut self, x: i32, y: i32, tiles: i32) {
        for i in x - 1..=x + 1 {
            for j in 0..=tiles {
                if self.is(i, y - j, SHUT) {
                    break;
                }
                self.mark(i, y - j, LIFT);
            }
        }
    }

    /// The tiles something flies through that sets off from `at` at speed `v`, with the seconds it takes.
    fn flight(&self, mut at: V2, mut v: V2, mut each: impl FnMut(usize, f64)) {
        let (dt, mut last) = (1.0 / 60.0, None);
        for t in 0..150 {
            let Some(i) = self.at((at.x / TILE).floor() as i32, (at.y / TILE).floor() as i32) else { return };
            if self.kind[i] & SHUT != 0 {
                return;
            }
            if last != Some(i) {
                each(i, t as f64 * dt);
                last = Some(i);
            }
            v.y += GRAVITY * if v.y > 0.0 { FALL_GRAVITY } else { 1.0 } * dt;
            at += v * dt;
        }
    }

    fn new(level: &Level, ringing: bool) -> Self {
        let (w, h) = (level.w, level.h);
        let size = (w * (h + ABOVE)) as usize;
        let mut g = Ground { w, h, kind: vec![0; size], light: Vec::new(), across: Vec::new(), above: Vec::new(), shots: Vec::new() };
        for y in 0..h {
            for x in 0..w {
                let Some(c) = level.cell(x, y) else { continue };
                let mut kind = match c.slope {
                    None => SHUT,
                    Some(Slope::Up45 | Slope::Up26B) => SLOPE | SHUT_RIGHT,
                    Some(Slope::Down45 | Slope::Down26A) => SLOPE | SHUT_LEFT,
                    Some(_) => SLOPE,
                };
                if matches!(c.material, Material::Pool | Material::Rubber) {
                    kind |= SMOOTH;
                }
                if c.material == Material::Bedrock {
                    kind |= BEDROCK;
                }
                g.mark(x, y, kind);
                if y == 0 {
                    (1..=ABOVE).for_each(|k| g.mark(x, -k, SHUT | SMOOTH));
                }
            }
        }
        let platforms = level.crumbles.iter().chain(if ringing { &level.chimes[..] } else { &[] }).map(|p| (p.0, p.1, p.2, 1, SHUT));
        let papers = level.papers.iter().map(|p| (p.x, p.y, p.w, p.h, PAPER));
        let thorns = level.brambles.iter().map(|b| (b.0, b.1 - 1, b.2, 1, HURTS));
        let anemones = level.anemones.iter().map(|a| (a.0, a.1 - 1, a.2, 1, STINGS));
        for (x, y, w, h, what) in platforms.chain(papers).chain(thorns).chain(anemones) {
            g.block(x, y, w, h).for_each(|i| g.kind[i] |= what);
        }
        level.bells.iter().for_each(|(x, y)| g.mark(*x, *y, SHUT));

        for w in level.winds.iter().filter(|w| w.blow == Blow::Up && w.strength < 1.0) {
            let spots = g.block(w.x, w.y, w.w, w.h);
            if w.strength <= 0.05 {
                spots.for_each(|i| g.kind[i] |= LIFT);
            } else {
                // Light air does not carry anybody, but a jump goes further in it.
                g.light.resize(size, NEAR);
                spots.for_each(|i| g.light[i] = (NEAR as f64 * w.strength).ceil() as u8);
            }
        }
        level.springs.iter().for_each(|(x, y, up)| g.lift(*x, y - 1, (up * 1.1) as i32 + 1));
        level.balloons.iter().for_each(|(x, y, up)| g.lift(*x as i32, *y as i32, (up * 1.3) as i32 + 1));
        for y in 0..h {
            for x in 0..w {
                if level.cell(x, y).is_some_and(|c| c.material == Material::Pool) {
                    g.mark(x, y - 1, HURTS);
                }
                if level.cell(x, y).is_some_and(|c| c.material == Material::Rubber) && level.cell(x, y - 1).is_none() {
                    g.lift(x, y - 1, 2);
                }
                if level.cell(x, y).is_some_and(|c| c.material == Material::Cloud) && level.cell(x, y - 1).is_none() {
                    g.lift(x, y - 1, 3);
                }
            }
        }
        // From a lantern it is a long way both ways, and a cannon shoots the way it points.
        let mut arcs = Vec::new();
        for s in &level.swings {
            let at = V2::new(s.x + 0.5, s.y + 0.5) * TILE;
            let (x, y, r) = (s.x as i32, s.y as i32, s.rope as i32);
            let within = |i: &usize| {
                let from = V2::new((*i as i32 % w) as f64, (*i as i32 / w - ABOVE) as f64) - V2::new(s.x, s.y);
                from.length() <= s.rope + 0.1
            };
            arcs.extend(g.block(x - r, y, 2 * r + 1, r + 1).filter(within));
            for side in [-1.0, 1.0] {
                // From the end of a swing, 75 degrees up.
                let from = at + V2::new(side * 0.966, 0.259) * (s.rope * TILE).min(192.0);
                g.flight(from, V2::new(side * 813.0, -813.0), |i, _| arcs.push(i));
            }
        }
        for k in &level.kickers {
            let way = if k.left { -1.0 } else { 1.0 };
            for y in k.y..k.y + k.h {
                g.flight(V2::new(k.x as f64 + 0.5, y as f64 + 0.5) * TILE, V2::new(KICKER.x * way, KICKER.y), |i, _| arcs.push(i));
            }
        }
        for w in &level.wires {
            // Along it, where the body hangs, and off either end. A gold one goes only one way.
            let (from, to) = (V2::new(w.from.0, w.from.1), V2::new(w.to.0, w.to.1));
            let n = ((to - from).length() * 2.0).ceil().max(1.0) as i32;
            for i in 0..=n {
                let at = from.lerp(to, i as f64 / n as f64);
                arcs.extend((0..2).filter_map(|down| g.at((at.x + 0.5) as i32, (at.y + 0.5) as i32 + down)));
            }
            let along = (to - from).normalize();
            for (end, way) in [(to, along), (from, -along)].into_iter().take(if w.gold { 1 } else { 2 }) {
                let fast = if w.gold { GOLD_WIRE } else { 900.0 };
                g.flight((end + V2::new(0.5, 1.4)) * TILE, way * fast, |i, _| arcs.push(i));
            }
        }
        let mut shots = Vec::new();
        for c in &level.cannons {
            let Some(from) = g.at(c.x, c.y) else { continue };
            let at = V2::new(c.x as f64 + 0.5, c.y as f64 + 0.5) * TILE;
            let v = pointing(c.angle) * if c.gold { GOLD_SHOT } else { SHOT };
            g.flight(at, v, |i, t| {
                shots.push((i as u32, from as u32, ((t + 0.15 + c.seconds * 0.5) / STEP) as u32));
                arcs.push(i);
            });
        }
        shots.sort_unstable();
        shots.iter().for_each(|s| g.kind[s.0 as usize] |= SHOT_AT);
        g.shots = shots;
        arcs.into_iter().for_each(|i| g.kind[i] |= LIFT);
        g.find_footing();
        g
    }

    /// Finds everywhere to jump from: the floor, a wall for the horn, or something that lifts. And how far every tile is
    /// from there.
    fn find_footing(&mut self) {
        let w = self.w as usize;
        let mut start: Vec<(u32, u8)> = Vec::new();
        for i in 0..self.kind.len() {
            let k = self.kind[i];
            if k & SHUT != 0 {
                continue;
            }
            let x = i % w;
            let below = self.kind.get(i + w).copied().unwrap_or(0);
            let mut near = u8::MAX;
            if k & LIFT != 0 {
                near = 0;
            }
            if k & HURTS == 0 && (k & SLOPE != 0 || below & SHUT != 0 || below & PAPER != 0) {
                self.kind[i] |= STAND;
                near = 0;
            }
            let wall = |j: usize, side: u16| self.kind[j] & (SHUT | side) != 0 && self.kind[j] & (SMOOTH | PAPER) == 0;
            if x > 0 && wall(i - 1, SHUT_RIGHT) || x + 1 < w && wall(i + 1, SHUT_LEFT) {
                self.kind[i] |= WALL;
                near = near.min(NEAR);
            }
            if near < u8::MAX {
                start.push((i as u32, near));
            }
        }
        // Falling further takes nobody away from it sideways, but nobody who is falling goes up.
        self.across = self.stray(&start, true);
        self.above = self.stray(&start, false);
    }

    /// How far every tile is from the ones in `start`, in eighths of a tile, counting up double.
    fn stray(&self, start: &[(u32, u8)], falling: bool) -> Vec<u8> {
        let w = self.w as usize;
        let mut out = vec![u8::MAX; self.kind.len()];
        let mut queue: Vec<Vec<u32>> = vec![Vec::new(); 11 * NEAR as usize + 1];
        for (i, near) in start {
            out[*i as usize] = *near;
            queue[*near as usize].push(*i);
        }
        for d in 0..9 * NEAR as usize {
            while let Some(i) = queue[d].pop() {
                let i = i as usize;
                if out[i] as usize != d {
                    continue;
                }
                let x = i % w;
                let light = self.light.get(i).copied().unwrap_or(NEAR) as usize;
                let near = [(x > 0, i.wrapping_sub(1), light), (x + 1 < w, i + 1, light), (i >= w, i.wrapping_sub(w), 2 * light), (falling && i + w < out.len(), i + w, 0)];
                for (there, j, by) in near {
                    if there && self.kind[j] & SHUT == 0 && out[j] as usize > d + by {
                        out[j] = (d + by) as u8;
                        queue[d + by].push(j as u32);
                    }
                }
            }
        }
        out
    }

    /// How far it is from everywhere to the places in `from`, which have a little to go themselves; and the tile it goes on
    /// to from there.
    fn measure(&self, from: &[(usize, u32)], worn: &[u16]) -> (Vec<u32>, Vec<u32>) {
        let size = self.kind.len();
        let (mut far, mut next) = (vec![FAR; size], vec![u32::MAX; size]);
        self.spread(from.to_vec(), worn, false, &mut far, &mut next);
        // Wherever there is no way from, look for the thinnest wall.
        let open = |i: usize| self.kind[i] & SHUT == 0;
        if (0..size).any(|i| far[i] == FAR && open(i)) {
            let w = self.w as usize;
            let edge = |i: usize| [i.wrapping_sub(1), i + 1, i.wrapping_sub(w), i + w].iter().any(|j| far.get(*j) == Some(&FAR));
            let from = (0..size).filter(|i| far[*i] != FAR && edge(*i)).map(|i| (i, far[i])).collect();
            self.spread(from, worn, true, &mut far, &mut next);
        }
        // A floor is as near to the goal as what is under it, for a blink goes through. Not one of bedrock: that would have
        // somebody stand right over the goal for good.
        let bars = SHUT | BEDROCK;
        far.iter_mut().zip(&self.kind).filter(|(_, k)| **k & bars == bars).for_each(|(f, _)| *f = FAR);
        (far, next)
    }

    /// Goes on from those places to all the tiles that are nearer to them than to anything before, the nearest first.
    /// Costs are small whole numbers, so instead of sorting there is a list for each, used over and over.
    fn spread(&self, mut from: Vec<(usize, u32)>, worn: &[u16], through: bool, far: &mut [u32], next: &mut [u32]) {
        let w = self.w as usize;
        let mut ring: Vec<Vec<u32>> = vec![Vec::new(); RING];
        let mut waiting = 0;
        from.sort_unstable_by_key(|s| (s.1, s.0));
        let mut start = from.into_iter().peekable();
        let mut now = start.peek().map_or(0, |s| s.1);
        while waiting > 0 || start.peek().is_some() {
            while let Some(&(i, d)) = start.peek() {
                if d >= now + RING as u32 / 2 {
                    if waiting == 0 {
                        now = d;
                    }
                    break;
                }
                if d <= far[i] {
                    far[i] = d;
                    ring[d as usize % RING].push(i as u32);
                    waiting += 1;
                }
                start.next();
            }
            while let Some(b) = ring[now as usize % RING].pop() {
                waiting -= 1;
                let b = b as usize;
                if far[b] != now {
                    continue;
                }
                let more = worn.get(b).copied().unwrap_or(0) as u32;
                let mut relax = |a: usize, cost: u32| {
                    if cost >= THROUGH && !through {
                        return;
                    }
                    let d = now + (cost + more).min(RING as u32 - 1);
                    if d < far[a] {
                        far[a] = d;
                        next[a] = b as u32;
                        ring[d as usize % RING].push(a as u32);
                        waiting += 1;
                    }
                };
                self.ways_to(b, w, &mut relax);
            }
            now += 1;
        }
    }

    /// Every tile somebody could come to this one from, and how long that takes.
    fn ways_to(&self, b: usize, w: usize, relax: &mut impl FnMut(usize, u32)) {
        let kind = &self.kind;
        let k = kind[b];
        let x = b % w;
        let more = if k & HURTS != 0 { HURT } else { 0 } + if k & STINGS != 0 { STING } else { 0 } + if k & PAPER != 0 { THROUGH_PAPER } else { 0 };
        let shut = k & SHUT != 0;
        let (across, up, down) = if shut {
            (THROUGH, THROUGH, THROUGH)
        } else {
            let up = if k & (LIFT | WALL) != 0 { UP_WALL } else { UP[(self.above[b] / NEAR).min(8) as usize] };
            (ACROSS[(self.across[b] / NEAR).min(8) as usize] + more, up + more, DOWN + more)
        };
        let open = |j: usize| kind[j] & SHUT == 0;
        let (above, below) = (b >= w, b + w < kind.len());
        if below {
            let a = b + w;
            relax(a, if k & SLOPE != 0 { THROUGH } else { up });
        }
        if above {
            let a = b - w;
            relax(a, if kind[a] & SLOPE != 0 { THROUGH } else { down });
        }
        for right in [false, true] {
            // Moving right into it, it is from the left.
            if right && x == 0 || !right && x + 1 == w {
                continue;
            }
            let (enters, leaves) = if right { (SHUT_LEFT, SHUT_RIGHT) } else { (SHUT_RIGHT, SHUT_LEFT) };
            let beside = |j: usize| if right { j - 1 } else { j + 1 };
            let a = beside(b);
            let blocked = k & enters != 0 || kind[a] & leaves != 0;
            relax(a, if blocked { THROUGH } else { across });
            if shut {
                continue;
            }
            if below && !blocked && open(a) && kind[a] & SLOPE == 0 && open(a + w) {
                relax(a + w, across.max(up) + 6);
            }
            if above {
                let (via, from) = (b - w, beside(b - w));
                if open(via) && kind[via] & SLOPE == 0 && open(from) && kind[via] & enters == 0 && kind[from] & leaves == 0 {
                    relax(from, across + 2);
                }
            }
        }
        if k & STAND != 0 {
            // Up through the floor to here, and down through a roof. Bedrock is the end of it: whoever stands here is on top
            // of a slope in this tile, and so is whoever sets off from one.
            let bars = |j: usize| kind[j] & BEDROCK != 0;
            let mut under = 1;
            while under <= 4 && b + under * w < kind.len() && !open(b + under * w) && !bars(b + under * w) {
                under += 1;
            }
            while under <= 5 && b + under * w < kind.len() && open(b + under * w) && !bars(b) {
                let from = b + under * w;
                if under <= 4 || self.above[from] <= 4 * NEAR {
                    relax(from, BLINK_UP + if under > 4 { 40 } else { 0 });
                }
                if bars(from) {
                    break;
                }
                under += 1;
            }
            let mut over = 1;
            while over <= 6 && b >= over * w && open(b - over * w) && !bars(b - over * w) {
                over += 1;
            }
            while over <= 6 && b >= over * w && !open(b - over * w) && !bars(b - over * w) {
                over += 1;
            }
            if over <= 6 && b >= over * w && open(b - over * w) && !bars(b - over * w) {
                relax(b - over * w, BLINK_DOWN);
            }
        }
        if k & SHOT_AT != 0 {
            let at = self.shots.partition_point(|s| (s.0 as usize) < b);
            self.shots[at..].iter().take_while(|s| s.0 as usize == b).for_each(|s| relax(s.1 as usize, s.2));
        }
    }
}

/// How things stand in a level where they can change for good: which fireflies have been found, a bit for each, and
/// whether it is night. Everywhere else this is nought.
pub type Stand = u8;

pub fn stand(sim: &Sim) -> Stand {
    let g = &sim.gadgets;
    let found = g.fireflies.iter().enumerate().fold(0, |all, (i, f)| all | (f.got.is_some() as u8) << i);
    found | (g.night as u8) << 7
}

/// How many seconds a firefly that is still to be found is worth, more than any way between two of them takes. So finding
/// one always counts as getting somewhere.
const FIREFLY: f64 = 40.0;

impl Map {
    pub fn new(level: &Level) -> Self {
        Self::of(level, 0)
    }

    /// The map for when things stand like this. While there are fireflies to find they are what it leads to, the nearest
    /// first, and the goal only after that.
    pub fn of(level: &Level, stand: Stand) -> Self {
        let level = &as_it_stands(level, stand);
        let ground = Ground::new(level, false);
        let (gx, gy) = level.goal;
        let left: Vec<_> = level.fireflies.iter().enumerate().filter(|(i, _)| stand >> i & 1 == 0).map(|(_, f)| f).collect();
        let goal: Vec<_> = if left.is_empty() {
            [(0, 1), (0, 2), (1, 1), (1, 2)].iter().filter_map(|(x, y)| Some((ground.at(gx + x, gy - y)?, 0))).collect()
        } else {
            let after = (left.len() as f64 * FIREFLY / STEP) as u32;
            left.iter().filter_map(|(x, y)| Some((ground.at(x.round() as i32, y.round() as i32)?, after))).collect()
        };
        // Any touch of a bell will do.
        let beside = level.bells.iter().flat_map(|(x, y)| [(-1, 0), (1, 0), (0, -1), (0, 1), (0, 2)].map(|(dx, dy)| ground.at(x + dx, y + dy)));
        let bells: Vec<_> = beside.flatten().filter(|i| ground.kind[*i] & SHUT == 0).collect();
        let layer = |g: Ground| Layer { ground: Some(Arc::new(g)), ..Layer::default() };
        let ringing = if bells.is_empty() { Layer::default() } else { layer(Ground::new(level, true)) };
        let mut map = Map { w: level.w, h: level.h, goal, bells, quiet: layer(ground), ringing };
        map.measure();
        map
    }

    fn measure(&mut self) {
        let mut from = self.goal.clone();
        if let Some(g) = &self.ringing.ground {
            (self.ringing.far, self.ringing.next) = g.measure(&from, &self.ringing.worn);
            from.extend(self.bells.iter().filter(|i| self.ringing.far[**i] != FAR).map(|i| (*i, self.ringing.far[*i] + 10)));
        }
        if let Some(g) = &self.quiet.ground {
            (self.quiet.far, self.quiet.next) = g.measure(&from, &self.quiet.worn);
        }
    }

    /// The way from this tile turned out not to work: makes the next few tiles of it cost more, and works everything
    /// out again.
    pub fn wear(&mut self, from: usize, ringing: bool, by: u16) {
        let w = self.w as usize;
        let layer = if ringing { &mut self.ringing } else { &mut self.quiet };
        layer.worn.resize(layer.far.len(), 0);
        let mut i = from;
        for _ in 0..3 {
            let Some(n) = layer.next(i) else { break };
            i = n;
            for y in [i.wrapping_sub(w), i, i + w] {
                for x in [y.wrapping_sub(1), y, y.wrapping_add(1)] {
                    if x % w <= i % w + 1 && x % w + 1 >= i % w && let Some(c) = layer.worn.get_mut(x) {
                        *c = (*c + by).min(MOST_WORN);
                    }
                }
            }
        }
        self.measure();
    }

    /// Whether there are chimes to walk on now, and for long enough to matter.
    pub fn rings(&self, sim: &Sim) -> bool {
        !self.ringing.far.is_empty() && sim.gadgets.ringing() > 15.0
    }

    /// About how many seconds it is from there to the goal, and the tile the way goes on from.
    pub fn look(&self, sim: &Sim) -> (f64, usize, &Layer) {
        let layer = if self.rings(sim) { &self.ringing } else { &self.quiet };
        let at = (sim.player.body.pos + BODY.centre()) / TILE - 0.5;
        let (x0, y0) = (at.x.floor(), at.y.floor());
        let [across, down, up] = SECONDS;
        let mut best = (f64::MAX, 0);
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let x = ((x0 + dx) as i32).clamp(0, self.w - 1);
            let y = ((y0 + dy) as i32).clamp(-ABOVE, self.h - 1);
            let i = ((y + ABOVE) * self.w + x) as usize;
            if layer.far[i] == FAR {
                continue;
            }
            let (ox, oy) = ((x as f64 - at.x).abs(), y as f64 - at.y);
            let d = layer.far[i] as f64 * STEP + (ox * across).max(if oy > 0.0 { oy * down } else { -oy * up });
            if d < best.0 {
                best = (d, i);
            }
        }
        (best.0, best.1, layer)
    }

    /// The same for somebody who may be flying, and gets some of the way for nothing.
    pub fn far(&self, sim: &Sim) -> (f64, usize) {
        let (mut far, mut tile, layer) = self.look(sim);
        let Some(ground) = layer.ground.as_ref().filter(|_| sim.player.hold == Hold::Free && !sim.player.body.on_floor) else { return (far, tile) };
        let (start, v) = (sim.player.body.pos + BODY.centre(), sim.player.body.vel);
        for k in 1..=10 {
            let t = k as f64 * 0.1;
            let up = (-v.y / GRAVITY).clamp(0.0, t);
            let down = t - up;
            let fall = if up > 0.0 { 0.0 } else { v.y };
            let y = v.y.min(0.0) * up + 0.5 * GRAVITY * up * up + fall * down + 0.5 * FALL_GRAVITY * GRAVITY * down * down;
            let at = ((start + V2::new(v.x * t, y)) / TILE).floor();
            let Some(i) = ground.at(at.x as i32, at.y as i32).filter(|i| ground.kind[*i] & SHUT == 0) else { break };
            let left = t + layer.far[i] as f64 * STEP;
            if layer.far[i] != FAR && left < far {
                (far, tile) = (left, i);
            }
        }
        (far, tile)
    }
}

impl Layer {
    /// The tile the way goes on to from this one.
    pub fn next(&self, i: usize) -> Option<usize> {
        self.next.get(i).filter(|n| **n != u32::MAX).map(|n| *n as usize)
    }
}
