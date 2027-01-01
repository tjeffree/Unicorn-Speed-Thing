//! Wires, along which the jolt of a horn hooking on runs to both ends and back.
//!
//! In the rules a wire is a straight line, and a calm one is drawn right on it, in whole art pixels. Once something has pulled at
//! it, it is a string: a row of points that are dragged along by their neighbours, at one speed whatever the shape of the wave.
//! It is held at both pegs, and by the horn as long as that slides along it, so right there it never leaves the line. What runs
//! along it comes back from those the other way up, and dies down.

use crate::chance;
use crate::engine::canvas::{Area, Colour};
use crate::game::view::{GOLD, INK, View};
use crate::game::water::pond::{SIDE, STEP};
use crate::sim::level::{Level, TILE};
use crate::sim::player::HANGS_BY;
use crate::sim::{Sim, V2};

const WIRE: Colour = Colour::hex(0xC9D3F0);
/// The upper half of a gold one, which catches the light.
const GLEAM: Colour = Colour::hex(0xFFF0B0);

/// The most steps to catch up with after a pause.
const MOST_STEPS: f32 = 30.0;
/// How fast a jolt runs along a wire, in pixels a second, which is a good deal faster than any unicorn slides. It is worked out
/// in halves of a step. Points that are any nearer to each other than this, a little more than it gets in one of those, would
/// tear the wire to pieces.
const PACE: f32 = 2700.0;
const HALF: f32 = STEP / 2.0;
const APART: f32 = PACE * HALF * 1.15;
/// How much of it is lost in a second, and how much of its sharpest edges goes in half a step.
const DIES: f32 = 2.0;
const SOFTENS: f32 = 0.02;
/// Less than this, in pixels, and it is calm.
const CALM: f32 = 0.35;
/// The most that it gives, and how much for each pixel a second that it is hit with.
const MOST: f32 = 20.0;
const GIVES: f64 = 0.017;
/// How far letting go of it pulls it out, and how far to both sides.
const TWANG: f32 = 14.0;
const TWANGS_OVER: f32 = 96.0;
/// A point that moves this far in half a step shines.
const SHINES: f32 = 1.1;
/// Within this many pixels of the horn it is held.
const HELD: f32 = 14.0;
/// How long the light of having been held takes to go.
const DIMS: f32 = 0.35;
/// How fast the light on a gold wire runs the way it pulls, and how far it is from one arrow to the next.
const RUNS: f32 = 260.0;
const ARROWS: f32 = 72.0;
const MOST_SPARKS: usize = 70;
/// The most art pixels of a wire that are ever in sight.
const SEEN: usize = 640;

struct Line {
    from: V2,
    gold: bool,
    long: f32,
    along: V2,
    /// Square to it, downwards.
    across: V2,
    /// How far each point is from where it belongs, how far it was a step ago, and what comes next.
    at: Vec<f32>,
    was: Vec<f32>,
    next: Vec<f32>,
    calm: bool,
    /// Where it was hooked last, how far the light of that has spread to both sides, and how much of it has gone since.
    hook: f32,
    lit: f32,
    gone: f32,
}

struct Spark {
    at: V2,
    vel: V2,
    left: f32,
    gold: bool,
}

pub struct Wires {
    lines: Vec<Line>,
    sparks: Vec<Spark>,
    /// The wire that the horn is on, how far along, and how fast it goes.
    held: Option<(usize, f32, f32)>,
    /// How fast the unicorn went at the last tick, and where it was drawn in the last frame.
    vel: V2,
    time: f32,
    rest: f32,
    seed: u32,
}

impl Wires {
    /// None if the level has nothing of the kind.
    pub fn new(level: &Level) -> Option<Self> {
        (!level.wires.is_empty()).then(|| Self::of(level))
    }

    fn of(level: &Level) -> Self {
        let middle = |(x, y): (f64, f64)| V2::new(x, y) * TILE + TILE / 2.0;
        let lines = level.wires.iter().map(|w| Line::new(middle(w.from), middle(w.to), w.gold)).collect();
        Self { lines, sparks: Vec::with_capacity(MOST_SPARKS), held: None, vel: V2::ZERO, time: 0.0, rest: 0.0, seed: 1 }
    }

    /// Everything still, as at the start of an attempt.
    pub fn restart(&mut self) {
        self.lines.iter_mut().for_each(Line::settle);
        self.sparks.clear();
        (self.held, self.vel) = (None, V2::ZERO);
    }

    /// Takes in what has just happened, after every tick.
    pub fn feel(&mut self, sim: &Sim) {
        let slide = sim.player.slide();
        let now = slide.and_then(|s| {
            let i = self.lines.iter().position(|l| l.from.distance_squared(s.from) < 1.0 && (l.end() - s.to).length_squared() < 1.0)?;
            Some((i, s.far as f32, s.speed as f32))
        });
        let (was, hit) = (std::mem::replace(&mut self.held, now), self.vel);
        self.vel = sim.player.body.vel;
        if let Some((i, far, speed)) = was
            && now.is_none_or(|n| n.0 != i)
        {
            // Whoever jumps off kicks it down, and whoever drops off lets it spring up.
            let way = if self.vel.dot(self.lines[i].across) < speed.abs() as f64 * 0.05 { 1.0 } else { -1.0 };
            self.lines[i].let_go(far, way * (TWANG + speed.abs() * 0.003).min(MOST));
        }
        if let Some((i, far, _)) = now
            && was.is_none_or(|w| w.0 != i)
        {
            let square = hit.dot(self.lines[i].across);
            let pull = (square.abs() * GIVES).clamp(6.0, MOST as f64) as f32;
            self.lines[i].catch(far, if square < 0.0 { -pull } else { pull });
        }
    }

    fn roll(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * chance::roll(&mut self.seed)
    }

    /// Moves on by `dt` seconds, to how it looks when the unicorn is drawn at `at`.
    pub fn animate(&mut self, _sim: &Sim, at: V2, dt: f32) {
        let dt = dt.max(0.0);
        self.time += dt;
        // The horn is where it is drawn, which is between two ticks.
        let horn = at + HANGS_BY;
        if let Some((i, far, _)) = &mut self.held {
            let l = &self.lines[*i];
            *far = ((horn - l.from).dot(l.along) as f32).clamp(0.0, l.long);
        }
        self.rest = (self.rest + dt).min(STEP * MOST_STEPS);
        while self.rest >= STEP {
            self.rest -= STEP;
            self.step(horn);
        }
    }

    fn step(&mut self, horn: V2) {
        let held = self.held;
        for (i, l) in self.lines.iter_mut().enumerate() {
            let held = held.filter(|h| h.0 == i).map(|h| h.1);
            l.step(held);
            l.step(held);
        }
        if let Some((i, far, speed)) = held {
            let fast = (speed.abs() / 1600.0).min(1.0);
            // It hums as the horn runs along it, and sparks fly.
            let hum = self.roll(-1.0, 1.0) * 3.2 * fast;
            self.lines[i].pluck(far + speed.signum() * (HELD + APART * 1.5), hum);
            if self.roll(0.0, 1.0) < 62.0 * fast * STEP && self.sparks.len() < MOST_SPARKS {
                let back = self.lines[i].along * -(speed.signum() * fast) as f64;
                let (on, aside, up) = (self.roll(60.0, 420.0) as f64, self.roll(-70.0, 70.0) as f64, self.roll(-130.0, 40.0) as f64);
                let (left, gold) = (self.roll(0.18, 0.46), self.roll(0.0, 1.0) < 0.6);
                self.sparks.push(Spark { at: horn, vel: back * on + V2::new(aside, up), left, gold });
            }
        }
        self.sparks.retain_mut(|s| {
            s.left -= STEP;
            s.vel.y += 900.0 * STEP as f64;
            s.at += s.vel * STEP as f64;
            s.left > 0.0
        });
    }

    /// Draws them, but for their pegs.
    pub fn draw(&self, v: &mut View) {
        for l in &self.lines {
            l.draw(v, self.time);
        }
    }

    /// Draws what flies off the horn, over the pegs.
    pub fn draw_sparks(&self, v: &mut View) {
        for s in &self.sparks {
            let at = (s.at + s.vel * self.rest as f64).as_vec2();
            let side = if s.left < 0.12 { SIDE * 0.5 } else { SIDE };
            v.canvas.fill(Area::centred(at.x, at.y, side, side), if s.gold { GOLD } else { Colour::WHITE });
        }
    }
}

impl Line {
    fn new(from: V2, to: V2, gold: bool) -> Self {
        let long = from.distance(to).max(1.0);
        let along = (to - from) / long;
        let down = V2::new(-along.y, along.x);
        let n = (long as f32 / APART).floor().max(2.0) as usize + 1;
        Self {
            from,
            gold,
            long: long as f32,
            along,
            across: if down.y < 0.0 || down.y == 0.0 && down.x < 0.0 { -down } else { down },
            at: vec![0.0; n],
            was: vec![0.0; n],
            next: vec![0.0; n],
            calm: true,
            hook: 0.0,
            lit: 0.0,
            gone: 1.0,
        }
    }

    fn end(&self) -> V2 {
        self.from + self.along * self.long as f64
    }

    fn settle(&mut self) {
        for v in [&mut self.at, &mut self.was, &mut self.next] {
            v.fill(0.0);
        }
        (self.calm, self.lit, self.gone) = (true, 0.0, 1.0);
    }

    /// How far it is from one point to the next.
    fn apart(&self) -> f32 {
        self.long / (self.at.len() - 1) as f32
    }

    /// The horn hooks on so far along, which pulls it down by so much. That runs off to both sides.
    fn catch(&mut self, far: f32, by: f32) {
        let (apart, last) = (self.apart(), self.at.len() - 1);
        let bump = |off: f32| {
            let t = (off - 34.0) / 38.0;
            by * (1.0 - t * t).max(0.0).powi(2)
        };
        for i in 1..last {
            let off = (i as f32 * apart - far).abs();
            self.at[i] += bump(off);
            // Half a step ago it was that much nearer.
            self.was[i] += bump(off + PACE * HALF);
        }
        (self.calm, self.hook, self.lit, self.gone) = (false, far, 0.0, 0.0);
    }

    /// The horn lets go of it, and that pulls it out into a corner first.
    fn let_go(&mut self, far: f32, by: f32) {
        let (apart, last) = (self.apart(), self.at.len() - 1);
        for i in 1..last {
            // No further than the nearer peg allows.
            let s = i as f32 * apart;
            let room = (self.long - s).min(s) / TWANGS_OVER;
            let out = by * (1.0 - (s - far).abs() / TWANGS_OVER).max(0.0).min(room);
            self.at[i] += out;
            self.was[i] += out;
        }
        self.calm = false;
    }

    /// Moves a point of it by so much, and those beside it by half of that.
    fn pluck(&mut self, far: f32, by: f32) {
        let i = (far / self.apart()).round() as i32;
        for (i, share) in [(i - 1, 0.5), (i, 1.0), (i + 1, 0.5)] {
            if i > 0 && i < self.at.len() as i32 - 1 {
                self.at[i as usize] = (self.at[i as usize] + by * share).clamp(-MOST, MOST);
                self.calm = false;
            }
        }
    }

    /// Half a step, held so far along if it is.
    fn step(&mut self, held: Option<f32>) {
        self.lit = (self.lit + PACE * HALF).min(self.long * 2.0);
        if held.is_none() {
            self.gone = (self.gone + HALF / DIMS).min(1.0);
        }
        if self.calm {
            return;
        }
        let (apart, last) = (self.apart(), self.at.len() - 1);
        let pace = (PACE * HALF / apart).powi(2).min(0.8);
        let keep = (-DIES * HALF).exp();
        let mut most = 0.0f32;
        for i in 1..last {
            let bend = self.at[i - 1] + self.at[i + 1] - 2.0 * self.at[i];
            let bent = self.was[i - 1] + self.was[i + 1] - 2.0 * self.was[i];
            let next = self.at[i] + (self.at[i] - self.was[i]) * keep + pace * bend + SOFTENS * (bend - bent);
            let there = held.is_some_and(|h| (i as f32 * apart - h).abs() < HELD);
            self.next[i] = if there { 0.0 } else { next.clamp(-MOST * 2.0, MOST * 2.0) };
            most = most.max(self.next[i].abs());
        }
        // The last of it goes round: what was becomes room for what comes next.
        std::mem::swap(&mut self.was, &mut self.at);
        std::mem::swap(&mut self.at, &mut self.next);
        if most < CALM && held.is_none() {
            let (lit, gone) = (self.lit, self.gone);
            self.settle();
            (self.lit, self.gone) = (lit, gone);
        }
    }

    /// How far it is from the line at a place along it, and how far that moved in the last step.
    fn off(&self, far: f32) -> (f32, f32) {
        if self.calm {
            return (0.0, 0.0);
        }
        let s = (far / self.apart()).clamp(0.0, (self.at.len() - 1) as f32);
        let (i, t) = ((s as usize).min(self.at.len() - 2), s.fract());
        let between = |v: &[f32]| v[i] + (v[i + 1] - v[i]) * t;
        let at = between(&self.at);
        (at, at - between(&self.was))
    }

    /// The colour of its middle, so far along.
    fn colour(&self, far: f32, moved: f32, time: f32) -> Colour {
        if moved.abs() > SHINES {
            return Colour::WHITE;
        }
        // While it is held all of it is bright, as far as word of that has come, and after that it goes dark here and there.
        let told = (far - self.hook).abs() < self.lit;
        if self.gone < 1.0 && told && chance::at((far / SIDE) as i32, 5, 1) >= self.gone {
            return Colour::WHITE;
        }
        if !self.gold {
            return WIRE;
        }
        let run = ((far - time * RUNS) / ARROWS).rem_euclid(1.0);
        if run > 0.90 { Colour::WHITE } else if run > 0.66 { GLEAM } else { GOLD }
    }

    fn draw(&self, v: &mut View, time: f32) {
        let (a, b) = (self.from.as_vec2(), self.end().as_vec2());
        let (low, high) = (a.min(b), a.max(b));
        let size = high - low;
        if !v.sees(Area::new(low.x, low.y, size.x, size.y).grow(MOST * 2.0 + 24.0)) {
            return;
        }
        // Art pixels are counted off along whichever way it goes further.
        let along = self.along.as_vec2();
        let flat = along.x.abs() >= along.y.abs();
        let pick = |p: glam::Vec2| if flat { (p.x, p.y) } else { (p.y, p.x) };
        let ((from, from_side), (way, way_side)) = (pick(a), pick(along));
        let ((_, out), (start, end)) = (pick(self.across.as_vec2()), (pick(low).0, pick(high).0));
        let (seen, span) = if flat { (v.corner.0, v.span.0) } else { (v.corner.1, v.span.1) };
        let first = (start.max(seen) / SIDE).round() as i32;
        let last = ((end.min(seen + span) / SIDE).round() as i32).min(first + SEEN as i32);
        if first >= last {
            return;
        }
        // A gold one is two art pixels thick inside its dark edges, and any other is one.
        let thick = if self.gold { 2 } else { 1 };
        // The row and the colour of each, which are asked for more than once.
        let mut looks = [(0, WIRE); SEEN];
        for (i, look) in (first..last).zip(&mut looks) {
            let far = ((i as f32 + 0.5) * SIDE - from) / way;
            let (off, moved) = self.off(far);
            // Sideways it has to go a little further than it is off the line, for it is not square to that.
            let side = from_side + way_side * far + off * out.signum() / way.abs();
            let row = (side / SIDE - thick as f32 * 0.5).round() as i32;
            *look = (row, self.colour(far, moved, time));
        }
        let look = |i: i32| looks[(i - first).clamp(0, SEEN as i32 - 1) as usize];
        let mut block = |from: i32, to: i32, row: i32, rows: i32, c: Colour| {
            let (x, y, w, h) = (from as f32 * SIDE, row as f32 * SIDE, (to - from) as f32 * SIDE, rows as f32 * SIDE);
            v.canvas.fill(if flat { Area::new(x, y, w, h) } else { Area::new(y, x, h, w) }, c);
        };
        // Where it is steep a piece reaches as far as the one before it.
        let reach = |before: i32, row: i32| if row > before { ((before + 1).min(row), (row - before - 1).max(0)) } else { (row, (before - row - 1).max(0)) };
        // All of its dark edge first, or each piece would cut into the one before.
        let (mut i, mut before) = (first, look(first).0);
        while i < last {
            let (begun, row) = (i, look(i).0);
            while i < last && look(i).0 == row {
                i += 1;
            }
            block(begun, i, row - 1, thick + 2, INK);
            let (top, more) = reach(before, row);
            if more > 0 {
                block(begun, begun + 1, top - 1, more + thick + 2, INK);
            }
            before = row;
        }
        let (mut i, mut before) = (first, look(first).0);
        while i < last {
            let (begun, now) = (i, look(i));
            while i < last && look(i) == now {
                i += 1;
            }
            block(begun, i, now.0, 1, now.1);
            if self.gold {
                block(begun, i, now.0 + 1, 1, if now.1 == Colour::WHITE { Colour::WHITE } else { GOLD });
            }
            let (top, more) = reach(before, now.0);
            if more > 0 {
                block(begun, begun + 1, top, more + thick, now.1);
            }
            before = now.0;
        }
        if !self.gold {
            return;
        }
        // Arrows run along it, the way it pulls.
        let (run, on) = ((time * RUNS).rem_euclid(ARROWS), if way < 0.0 { -1 } else { 1 });
        for k in 0..(self.long / ARROWS) as i32 {
            let tip = ((from + way * (k as f32 * ARROWS + run)) / SIDE).floor() as i32;
            for back in 0..3 {
                let i = tip - back * on;
                if (first..last).contains(&i) {
                    let (row, colour) = look(i);
                    let colour = if back == 0 && colour == Colour::WHITE { GOLD } else { Colour::WHITE };
                    block(i, i + 1, row - back, 1, colour);
                    block(i, i + 1, row + 1 + back, 1, colour);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::art::ART;
    use crate::engine::canvas::Canvas;
    use crate::engine::gfx::Quad;
    use crate::engine::text::Type;
    use crate::sim::PLAY_RATE;
    use crate::sim::bot::{Bot, Style};
    use crate::sim::mods::Mods;
    use std::sync::Arc;

    const SECOND: u32 = 60 * PLAY_RATE.0;

    fn level(wires: &str) -> Arc<Level> {
        let text = format!("name T\nbiome aurora\nsize 90 60\nspawn 5 20\ngoal 84 50\nrock 0 20 12 40\nrock 12 50 78 10\n{wires}\n[fast]\nright");
        Arc::new(Level::parse("s99", &text).unwrap())
    }

    /// Runs off a ledge on to a wire, slides down it and comes off its end, with a frame for every so many ticks.
    fn film(ticks_a_frame: u32, seconds: u32, mut look: impl FnMut(&Wires, &Sim)) -> Wires {
        let level = level("wire 12 21 50 33");
        let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
        let (mut bot, mut wires) = (Bot::new(&level, Style::Fast), Wires::of(&level));
        for tick in 1..=SECOND * seconds {
            let mut c = bot.play();
            // With the horn out from the start.
            (c.kick, c.kick_pressed) = (true, false);
            sim.step(&c);
            bot.watch(&sim);
            wires.feel(&sim);
            if tick.is_multiple_of(ticks_a_frame) {
                wires.animate(&sim, sim.player.body.pos, ticks_a_frame as f32 / SECOND as f32);
                if tick.is_multiple_of(8) {
                    look(&wires, &sim);
                }
            }
        }
        wires
    }

    fn drawn(w: &Wires) -> Vec<Quad> {
        let (mut canvas, mut text) = (Canvas::default(), Type::default());
        let mut v = View { canvas: &mut canvas, text: &mut text, art: &ART, corner: (0.0, 0.0), span: (1e5, 1e5), far: (0.0, 0.0) };
        w.draw(&mut v);
        canvas.quads
    }

    #[test]
    fn a_calm_wire_is_right_on_its_line() {
        for (x, y) in [(40.0, 30.0), (40.0, 10.0), (20.0, 50.0), (10.0, 40.0), (45.0, 21.0), (25.0, 45.0)] {
            for (gold, thick) in [("", 4.0), (" gold", 8.0)] {
                let w = Wires::of(&level(&format!("wire 20 20.3 {x} {y}{gold}")));
                let (l, quads) = (&w.lines[0], drawn(&w));
                // The dark edge is as thick on both sides, so its middle is the middle of the wire.
                let (mut n, mut covered) = (0, 0.0);
                for q in quads.iter().filter(|q| q.colour[0] < 40) {
                    let (w, h) = (q.right[0] * 2.0, q.down[1] * 2.0);
                    let flat = l.along.x.abs() >= l.along.y.abs();
                    if (if flat { h } else { w }) > thick + 8.5 {
                        continue;
                    }
                    for k in 0..((if flat { w } else { h }) / 4.0) as i32 {
                        let step = k as f32 * 4.0 + 2.0;
                        let at = if flat { (q.centre[0] - q.right[0] + step, q.centre[1]) } else { (q.centre[0], q.centre[1] - q.down[1] + step) };
                        let off = (V2::new(at.0 as f64, at.1 as f64) - l.from).dot(l.across).abs();
                        assert!(off <= 2.05, "{off} from the line to {x},{y}{gold}");
                        n += 1;
                    }
                    covered += if flat { w } else { h };
                }
                let long = (l.end() - l.from).abs().max_element() as f32;
                assert!(n > 10 && (covered - long).abs() < 9.0, "{covered} of {long}");
            }
        }
    }

    #[test]
    fn a_jolt_runs_both_ways_comes_back_and_dies_down() {
        let mut l = Line::new(V2::new(100.0, 100.0), V2::new(2500.0, 700.0), false);
        let middle = l.long / 2.0;
        l.catch(middle, 16.0);
        let most = |l: &Line, from: f32, to: f32| (0..100).map(|i| l.off(from + (to - from) * i as f32 / 99.0).0).fold(0.0f32, |a, b| if b.abs() > a.abs() { b } else { a });
        (0..60).for_each(|_| l.step(Some(middle)));
        let (left, right) = (most(&l, middle - 900.0, middle - 400.0), most(&l, middle + 400.0, middle + 900.0));
        assert!(left > 5.0 && right > 5.0, "{left} and {right} after a quarter of a second");
        assert!(most(&l, middle - 200.0, middle + 200.0).abs() < 2.0, "and it has gone from where it began");
        (0..120).for_each(|_| l.step(Some(middle)));
        assert!(most(&l, 0.0, l.long) < -3.0, "it comes back from the pegs the other way up: {}", most(&l, 0.0, l.long));
        (0..240 * 4).for_each(|_| l.step(None));
        assert!(l.calm && l.at.iter().all(|u| *u == 0.0));
    }

    /// Wherever the horn is, that is where the wire is.
    #[test]
    fn it_never_moves_at_the_horn() {
        let (mut held, mut most) = (0, 0.0f32);
        let end = film(1, 6, |w, s| {
            if let (Some((i, far, _)), Some(slide)) = (w.held, s.player.slide()) {
                assert!((far as f64 - slide.far).abs() < 1.5, "{far} and {}", slide.far);
                assert!(w.lines[i].off(far).0.abs() < 1.0, "{} at the horn", w.lines[i].off(far).0);
                held += 1;
            }
            most = most.max(w.lines[0].at.iter().fold(0.0, |a: f32, b| a.max(b.abs())));
        });
        assert!(held > 20 && most > 5.0, "{held} looks, and {most} pixels at the most");
        assert!(end.held.is_none() && end.lines[0].calm && end.sparks.is_empty(), "and then it is calm again");
    }

    #[test]
    fn it_is_alike_at_any_frame_rate() {
        let shots = |ticks_a_frame: u32| {
            let mut all = Vec::new();
            film(ticks_a_frame, 3, |w, _| all.push(w.lines[0].at.clone()));
            all
        };
        let (fine, coarse) = (shots(1), shots(8));
        let (mut apart, mut n) = (0.0, 0.0);
        for (a, b) in fine.iter().zip(&coarse) {
            apart += a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f32>();
            n += a.len() as f32;
        }
        println!("{} pixels apart", apart / n);
        assert!(fine.len() == coarse.len() && apart / n < 1.0, "{} pixels apart on average", apart / n);
    }

    #[test]
    fn nothing_can_upset_it() {
        let level = level("wire 12 21 50 33\nwire 20 20 20 45 gold\nwire 30 30 31 30");
        let (mut w, sim) = (Wires::of(&level), Sim::new(level.clone(), PLAY_RATE, 5, Mods::default()));
        for (k, dt) in [0.0, 1e-9, 1000.0, 0.3, f32::MIN_POSITIVE, 5.0, 0.004].into_iter().cycle().take(400).enumerate() {
            let i = k % 3;
            let far = w.lines[i].long * (k % 7) as f32 / 6.0;
            w.lines[i].catch(far, MOST);
            w.lines[i].let_go(far, -MOST);
            w.held = (k % 2 == 0).then_some((i, far, 2400.0));
            w.animate(&sim, V2::new(900.0 + k as f64, 1500.0), dt);
            for l in &w.lines {
                assert!(l.at.iter().all(|u| u.abs() <= MOST * 2.0), "after {dt} s");
            }
            assert!(w.sparks.len() <= MOST_SPARKS);
        }
        w.held = None;
        (0..600).for_each(|_| w.animate(&sim, V2::ZERO, 0.1));
        assert!(w.lines.iter().all(|l| l.calm));
    }

    #[test]
    fn there_is_nothing_where_there_are_no_wires() {
        assert!(Wires::new(&level("")).is_none());
        assert!(Wires::new(&level("wire 12 21 50 33")).is_some());
    }
}
