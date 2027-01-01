//! Springs and kickers. They give under whoever lands on them, shoot past where they belong, and swing in.
//!
//! How far out each is, is worked out once a tick, so it comes out the same at any frame rate. Nothing new is painted: the
//! picture of a long spring is taken apart into its cap, its coil and its foot, and the coil gets as many rows as there is room
//! for, picked evenly from those it has. A kicker is the same, lying on its side. At rest they are the pictures they always
//! were, with the pad where the rules have it.

use crate::engine::canvas::{Area, Colour};
use crate::game::view::View;
use crate::game::water::alike;
use crate::sim::level::{Level, TILE};
use crate::sim::{Event, PLAY_RATE, Sim, V2};

/// An art pixel of these pictures, and how many of those a tile has.
const DOT: f32 = 2.0;
const DOTS: i32 = 32;
/// For so many ticks it gives, before it throws.
const GIVES: u32 = 4;
/// Pushed in, it gets harder and harder to push, and never goes further than this many pixels.
const DEEPEST: f32 = 7.0;
/// Less than this is standing still: how far out, and how fast.
const STILL: (f32, f32) = (0.5, 12.0);

/// The rows of the two pictures of a spring that its coil is in. Over it is the cap, and the foot is under it.
const LONG: (i32, i32) = (15, 36);
const SHORT: (i32, i32) = (32, 36);
const CAP: i32 = 7;
const FOOT: i32 = 4;
/// The columns of a kicker that its coil is in. The wall is before them, and the board and its arrow after them.
const COIL: (i32, i32) = (2, 9);

/// How something swings: how quick it is, how soon it settles, how far it gives, and how fast it sets off.
struct Kind {
    pace: f32,
    settles: f32,
    gives: f32,
    sets_off: f32,
}

const UP: Kind = Kind { pace: 33.0, settles: 0.19, gives: 8.0, sets_off: 1750.0 };
/// A spring that is hit from the side leans as well.
const ASIDE: Kind = Kind { pace: 27.0, settles: 0.20, gives: 0.0, sets_off: 230.0 };
const OUT: Kind = Kind { pace: 36.0, settles: 0.20, gives: 8.0, sets_off: 900.0 };

/// How far something is from where it belongs, in pixels: now, and a tick ago.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Swing {
    out: f32,
    was: f32,
    going: f32,
    /// Ticks for which it still gives.
    gives: u32,
    /// How hard it was hit: 1 is as usual, and less than nothing is the other way.
    hard: f32,
}

impl Swing {
    fn hit(&mut self, hard: f32) {
        (self.gives, self.hard) = (GIVES, hard);
    }

    fn step(&mut self, k: &Kind) {
        self.was = self.out;
        if self.gives > 0 {
            self.gives -= 1;
            self.out += (-k.gives - self.out) * 0.5;
            self.going = k.sets_off * self.hard;
            return;
        }
        if self.out.abs() < STILL.0 && self.going.abs() < STILL.1 {
            return *self = Self { was: self.was, ..Self::default() };
        }
        let h = PLAY_RATE.dt() as f32;
        self.going -= (self.going * 2.0 * k.settles + self.out * k.pace) * k.pace * h;
        self.out += self.going * h;
    }

    /// How many art pixels it is out, `t` of the way from the last tick to this one.
    fn dots(&self, t: f64) -> i32 {
        let out = self.was + (self.out - self.was) * t as f32;
        let out = if out < 0.0 { -DEEPEST * (1.0 - (out / DEEPEST).exp()) } else { out };
        (out / DOT).round() as i32
    }
}

#[derive(Debug, Default)]
pub struct Springs {
    /// How far up each spring is, and how far to the side.
    springs: Vec<(Swing, Swing)>,
    kickers: Vec<Swing>,
}

impl Springs {
    /// None if the level has nothing of the kind.
    pub fn new(level: &Level) -> Option<Self> {
        let any = !level.springs.is_empty() || !level.kickers.is_empty();
        any.then(|| Self::of(level))
    }

    fn of(level: &Level) -> Self {
        Self { springs: vec![Default::default(); level.springs.len()], kickers: vec![Swing::default(); level.kickers.len()] }
    }

    /// Everything still, as at the start of an attempt.
    pub fn restart(&mut self) {
        self.springs.fill(Default::default());
        self.kickers.fill(Swing::default());
    }

    /// Takes in what has just happened, after every tick.
    pub fn feel(&mut self, sim: &Sim) {
        let (g, body) = (&sim.gadgets, &sim.player.body);
        for e in &sim.events {
            match *e {
                // It does not say which, but the unicorn is still on it.
                Event::Spring => {
                    let far = |at: V2| (at + V2::new(TILE / 2.0, 0.0)).distance_squared(sim.player.rect().centre());
                    let on = (0..g.springs.len()).filter(|i| g.springs[*i].squashed()).min_by(|a, b| far(g.springs[*a].at).total_cmp(&far(g.springs[*b].at)));
                    if let Some((up, aside)) = on.and_then(|i| self.springs.get_mut(i)) {
                        up.hit(1.0);
                        aside.hit((body.vel.x / 420.0).clamp(-1.5, 1.5) as f32);
                    }
                }
                Event::Kicked { at, left } => {
                    let on = g.kickers.iter().position(|k| k.left == left && k.pad().centre() == at);
                    if let Some(k) = on.and_then(|i| self.kickers.get_mut(i)) {
                        k.hit(1.0);
                    }
                }
                _ => {}
            }
        }
        for (up, aside) in &mut self.springs {
            up.step(&UP);
            aside.step(&ASIDE);
        }
        self.kickers.iter_mut().for_each(|k| k.step(&OUT));
    }

    /// There is nothing to move on here. It is all done by the tick.
    pub fn animate(&mut self, _sim: &Sim, _at: V2, _dt: f32) {}

    /// Draws one of the springs, which stands at `at`, `t` of the way from the last tick to this one.
    pub fn spring(&self, v: &mut View, i: usize, at: V2, t: f64) {
        let s = v.art.get("shared/spring");
        let (x, foot) = (at.x as f32, at.y as f32 + 4.0);
        let (up, aside) = self.springs.get(i).map_or((0, 0), |(up, aside)| (up.dots(t), aside.dots(t)));
        if (up, aside) == (0, 0) {
            return v.put(&s.frame(0, 2), Area::new(x, foot - s.h(), TILE as f32, s.h()), Colour::WHITE);
        }
        let room = (SHORT.1 - SHORT.0 + up).max(1);
        // While there is hardly any coil to be seen it is the short picture's, or what of it there is room for.
        let (picture, coil) = if up <= 0 { (s.frame(0, 2), (SHORT.1 - room, SHORT.1)) } else { (s.frame(1, 2), LONG) };
        // Some of its rows, so many rows over the foot and so far to the side.
        let mut rows = |from: i32, many: i32, over: i32, aside: i32| {
            let part = picture.part(0, (from * DOT as i32) as u16, TILE as u16, (many * DOT as i32) as u16);
            v.put(&part, Area::new(x + aside as f32 * DOT, foot - (over + many) as f32 * DOT, TILE as f32, many as f32 * DOT), Colour::WHITE);
        };
        rows(LONG.1, FOOT, 0, 0);
        let picked = |k: i32| coil.0 + pick(k, room, coil.1 - coil.0);
        // It leans from the foot up.
        for (from, to, (row, aside)) in alike(0, room, |k| (picked(k) - k, aside * (room - k) / room)) {
            rows(from + row, to - from, FOOT + room - to, aside);
        }
        let cap = if up <= 0 { SHORT.0 } else { LONG.0 } - CAP;
        rows(cap, CAP, FOOT + room, aside);
    }

    /// Draws one of the kickers: `at` is its upper left corner, and it is so many tiles long.
    pub fn kicker(&self, v: &mut View, i: usize, (at, tiles, left): (V2, i32, bool), t: f64) {
        let s = v.art.get("shared/kicker");
        let out = self.kickers.get(i).map_or(0, |k| k.dots(t));
        let (x, side) = (at.x as f32, TILE as f32);
        for n in 0..tiles {
            let part = if tiles == 1 { 3 } else if n == 0 { 0 } else if n + 1 == tiles { 2 } else { 1 };
            let (picture, y) = (s.frame(part, 8), at.y as f32 + n as f32 * side);
            // Some of its columns, so many columns from the wall.
            let mut columns = |from: i32, many: i32, off: i32| {
                let (wide, off) = (many as f32 * DOT, off as f32 * DOT);
                let a = Area::new(if left { x + side - off - wide } else { x + off }, y, wide, side);
                if v.sees(a) {
                    let part = picture.part((from * DOT as i32) as u16, 0, wide as u16, side as u16);
                    v.canvas.sprite(&part, a.facing(left), Colour::WHITE);
                }
            };
            if out == 0 {
                columns(0, DOTS, 0);
                continue;
            }
            let room = (COIL.1 - COIL.0 + out).max(1);
            columns(0, COIL.0, 0);
            for (from, to, column) in alike(0, room, |k| COIL.0 + pick(k, room, COIL.1 - COIL.0) - k) {
                columns(from + column, to - from, COIL.0 + from);
            }
            columns(COIL.1, DOTS - COIL.1, COIL.0 + room);
        }
    }
}

/// Which of `of` rows goes in the nth place where there is room for `room` of them: the first, the last, and evenly between.
fn pick(n: i32, room: i32, of: i32) -> i32 {
    if room == of { n } else { (n * (of - 1) * 2 + room - 1) / (2 * (room - 1).max(1)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::art::ART;
    use crate::engine::canvas::Canvas;
    use crate::engine::gfx::Quad;
    use crate::engine::text::Type;
    use crate::sim::bot::{Bot, Style};
    use crate::sim::mods::Mods;
    use std::sync::Arc;

    fn level() -> Arc<Level> {
        let text = "name T\nbiome dunes\nsize 60 30\nspawn 4 20\ngoal 58 5\nrock 0 20 60 10\nspring 10 20 4\nspring 53 5 4\nrock 50 5 10 15\nkicker 49 17 left 3\nkicker 2 4 right 1\nrock 0 0 2 20\n[fast]\nright\nwait 900";
        Arc::new(Level::parse("99", text).unwrap())
    }

    fn drawn(draw: impl FnOnce(&mut View)) -> Vec<Quad> {
        let (mut canvas, mut text) = (Canvas::default(), Type::default());
        draw(&mut View { canvas: &mut canvas, text: &mut text, art: &ART, corner: (0.0, 0.0), span: (3840.0, 1920.0), far: (0.0, 0.0) });
        canvas.quads
    }

    fn same(a: &[Quad], b: &[Quad]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a.centre, a.right, a.down, a.uv, a.colour, a.kind) == (b.centre, b.right, b.down, b.uv, b.colour, b.kind))
    }

    /// Runs over the first spring, which throws it past, and then into the kicker. `look` sees every tick.
    fn run(mut look: impl FnMut(&Springs, &Sim)) {
        let level = level();
        let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
        let (mut bot, mut springs) = (Bot::new(&level, Style::Fast), Springs::of(&level));
        for _ in 0..2400 {
            sim.step(&bot.play());
            bot.watch(&sim);
            springs.feel(&sim);
            look(&springs, &sim);
        }
    }

    #[test]
    fn at_rest_they_are_the_pictures_they_always_were() {
        let (level, springs) = (level(), Springs::of(&level()));
        let (spring, kicker) = (ART.get("shared/spring").frame(0, 2), ART.get("shared/kicker"));
        for (i, (x, y, _)) in level.springs.iter().enumerate() {
            let at = V2::new(*x as f64, *y as f64) * TILE;
            let old = drawn(|v| v.centred(&spring, at.x as f32 + 32.0, at.y as f32 - 36.0, 1.0, Colour::WHITE));
            assert!(same(&drawn(|v| springs.spring(v, i, at, 0.5)), &old) && old.len() == 1);
        }
        for (i, k) in level.kickers.iter().enumerate() {
            let at = V2::new(k.x as f64, k.y as f64) * TILE;
            let parts: &[u16] = if k.h == 1 { &[3] } else { &[0, 1, 2] };
            let old = drawn(|v| {
                for (n, part) in parts.iter().enumerate() {
                    let a = Area::new(at.x as f32, at.y as f32 + n as f32 * 64.0, 64.0, 64.0);
                    v.put(&kicker.frame(*part, 8), a.facing(k.left), Colour::WHITE);
                }
            });
            assert!(same(&drawn(|v| springs.kicker(v, i, (at, k.h, k.left), 0.5)), &old) && old.len() == parts.len());
        }
    }

    /// Only what was hit moves. It gives, goes well past where it belongs, and is soon back.
    #[test]
    fn they_swing_when_they_are_hit_and_settle() {
        let (mut up, mut out, mut first) = (Vec::new(), Vec::new(), None);
        run(|s, sim| {
            if let Some(e) = sim.events.iter().find(|e| matches!(e, Event::Spring | Event::Kicked { .. })) {
                let log = if *e == Event::Spring { &mut up } else { &mut out };
                if log.is_empty() {
                    first = Some(*e);
                }
            }
            match first {
                Some(Event::Spring) if up.len() < 240 => up.push(s.springs[0].0.dots(1.0)),
                Some(Event::Kicked { .. }) if out.len() < 240 => out.push(s.kickers[0].dots(1.0)),
                _ => {}
            }
            assert!(s.springs[1] == Default::default() && s.kickers[1] == Swing::default(), "nobody came near these");
        });
        for (what, log, least, most) in [("spring", up, 14, 22), ("kicker", out, 6, 12)] {
            assert_eq!(log.len(), 240, "{what}: it was hit");
            let top = *log.iter().max().unwrap();
            assert!(log[..6].iter().any(|d| *d < -1), "{what} gives: {log:?}");
            assert!((least..=most).contains(&top), "{what}: {top}");
            assert!(log[8..40].iter().filter(|d| **d < 0).count() < 24, "{what} is not flat for long");
            assert!(log[130..].iter().all(|d| d.abs() <= 1) && log[200..].iter().all(|d| *d == 0), "{what} has settled: {log:?}");
        }
    }

    #[test]
    fn nothing_can_upset_them() {
        let (level, mut roll) = (level(), 7);
        let mut springs = Springs::of(&level);
        for _ in 0..4000 {
            for (up, aside) in &mut springs.springs {
                if crate::chance::roll(&mut roll) < 0.2 {
                    up.hit(1.0);
                    aside.hit(1.5);
                }
                up.step(&UP);
                aside.step(&ASIDE);
                assert!((-4..40).contains(&up.dots(0.3)) && aside.dots(0.3).abs() < 12, "{up:?} {aside:?}");
            }
            assert!(drawn(|v| springs.spring(v, 0, V2::new(640.0, 640.0), 0.7)).len() < 60);
        }
        springs.restart();
        assert!(springs.springs.iter().all(|s| *s == Default::default()));
    }

    /// Every row of a coil goes somewhere in order, whatever room there is, and with all of it they are just as they are.
    #[test]
    fn rows_are_picked_evenly() {
        for room in 1..60 {
            let rows: Vec<i32> = (0..room).map(|n| pick(n, room, 21)).collect();
            assert!(rows.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] <= 20 / (room - 1).max(1) + 1), "{rows:?}");
            assert!(rows[0] == 0 && (room == 1 || rows[room as usize - 1] == 20));
        }
        assert!((0..21).all(|n| pick(n, 21, 21) == n));
    }
}
