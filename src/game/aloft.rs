//! Draws what is only up in the night sky: kickers, wires, the blocks of day and of night, fireflies, and the dark.

use super::play::{Passing, Play};
use super::view::{GOLD, INK, TILE, View, dice, mix};
use crate::engine::canvas::{Area, Colour};
use crate::engine::gfx::SCREEN;
use crate::sim::level::Blow;
use crate::sim::player::HANGS_BY;
use crate::sim::{PLAY_RATE, V2, finish};
use std::f32::consts::TAU;

const WIRE: Colour = Colour::hex(0xC9D3F0);
const AMBER: Colour = Colour::hex(0xFFD572);
const INDIGO: Colour = Colour::hex(0x9A9CFF);
const GLOW: Colour = Colour::hex(0xD6FF7A);
/// The dark, the red along the front of it, and what looks out of it.
const PITCH: Colour = Colour::hex(0x0C0716);
const EMBER: Colour = Colour::hex(0x8E1238);
const STARE: Colour = Colour::hex(0xFFB84A);
/// Seconds the blocks of a new day or night shine for, and a firefly takes to catch up.
const DAWN: f32 = 0.22;
const JOINS: f32 = 0.45;

fn spot(p: V2) -> (f32, f32) {
    (p.x as f32, p.y as f32)
}

fn seconds(ticks: u32) -> f32 {
    ticks as f32 / PLAY_RATE.hz() as f32
}

impl View<'_> {
    /// Everything that is up there and waiting, and what is coming.
    pub(super) fn aloft(&mut self, play: &Play, time: f32, t: f64) {
        self.kickers(play, t);
        self.winks(play);
        self.wires(play, time, t);
        self.fireflies(play, time, t);
        self.dark(play, time, t);
    }

    fn kickers(&mut self, play: &Play, t: f64) {
        if let Some(s) = &play.lively.springs {
            for (i, k) in play.sim.gadgets.kickers.iter().enumerate() {
                s.kicker(self, i, (k.at, k.tiles, k.left), t);
            }
        }
    }

    fn winks(&mut self, play: &Play) {
        let g = &play.sim.gadgets;
        if g.winks.is_empty() {
            return;
        }
        let s = self.art.get("shared/wink");
        let fresh = (1.0 - seconds(g.since_wink) / DAWN).clamp(0.0, 1.0);
        for w in &g.winks {
            let a = Area::new(w.rect.min.x as f32, w.rect.min.y as f32, (w.rect.max.x - w.rect.min.x) as f32, (w.rect.max.y - w.rect.min.y) as f32);
            if !self.sees(a.grow(8.0)) {
                continue;
            }
            let picture = s.frame(w.night as u16, 2);
            let colour = if w.night { INDIGO } else { AMBER };
            // What is not there now can still be made out, for it is about to be.
            let tint = Colour::WHITE.fade(if w.there { 1.0 } else { 0.10 });
            for x in 0..(a.w / TILE) as i32 {
                for y in 0..(a.h / TILE) as i32 {
                    self.put(&picture, Area::new(a.x + x as f32 * TILE, a.y + y as f32 * TILE, TILE, TILE), tint);
                }
            }
            if w.there {
                self.canvas.outline(a.grow(1.0), 10.0, 7.0, INK);
                self.canvas.outline(a.grow(-1.0), 8.0, 3.0, colour);
                if fresh > 0.0 {
                    self.canvas.fill(a, Colour::WHITE.fade(0.7 * fresh));
                }
            } else {
                self.dashed(a.grow(-2.0), colour.fade(0.55));
                if fresh > 0.0 {
                    self.canvas.outline(a.grow(14.0 * (1.0 - fresh)), 10.0, 3.0, colour.fade(fresh));
                }
            }
        }
    }

    /// A frame of short lines.
    fn dashed(&mut self, a: Area, colour: Colour) {
        for (from, to) in [((a.x, a.y), (a.x + a.w, a.y)), ((a.x, a.y + a.h), (a.x + a.w, a.y + a.h)), ((a.x, a.y), (a.x, a.y + a.h)), ((a.x + a.w, a.y), (a.x + a.w, a.y + a.h))] {
            let long = (to.0 - from.0).hypot(to.1 - from.1);
            let n = (long / 26.0).round().max(1.0);
            for i in 0..n as i32 {
                let at = |f: f32| (from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f);
                self.canvas.stroke(at((i as f32 + 0.22) / n), at((i as f32 + 0.78) / n), 3.0, colour);
            }
        }
    }

    fn wires(&mut self, play: &Play, time: f32, t: f64) {
        let g = &play.sim.gadgets;
        if g.wires.is_empty() {
            return;
        }
        let peg = self.art.get("shared/peg");
        // From further off its art pixels would be too small to see.
        let lively = play.lively.wires.as_ref().filter(|_| self.span.0 < SCREEN.0 * 1.25);
        if let Some(l) = lively {
            l.draw(self);
            for (w, at) in g.wires.iter().flat_map(|w| [(w, w.from), (w, w.to)]) {
                self.centred(&peg.frame(w.gold as u16, 2), at.x as f32, at.y as f32, 1.0, Colour::WHITE);
            }
            return l.draw_sparks(self);
        }
        for w in &g.wires {
            let (a, b) = (spot(w.from), spot(w.to));
            let around = Area::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs());
            if !self.sees(around.grow(24.0)) {
                continue;
            }
            let held = play.sim.player.slide().filter(|s| (s.from, s.to) == (w.from, w.to));
            let colour = if w.gold { GOLD } else { WIRE };
            self.canvas.stroke(a, b, if w.gold { 14.0 } else { 12.0 }, INK);
            self.canvas.stroke(a, b, if w.gold { 7.0 } else { 5.0 }, if held.is_some() { Colour::WHITE } else { colour });
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let long = dx.hypot(dy);
            let way = (dx / long, dy / long);
            if w.gold {
                // Arrows run along it the way it pulls.
                let step = 72.0;
                let run = (time * 260.0).rem_euclid(step);
                for i in 0..(long / step) as i32 {
                    let far = i as f32 * step + run;
                    let (x, y) = (a.0 + way.0 * far, a.1 + way.1 * far);
                    for side in [-1.0, 1.0] {
                        let back = (x - way.0 * 11.0 - way.1 * 9.0 * side, y - way.1 * 11.0 + way.0 * 9.0 * side);
                        self.canvas.stroke((x, y), back, 4.0, Colour::WHITE.fade(0.85));
                    }
                }
            }
            for (x, y) in [a, b] {
                self.centred(&peg.frame(w.gold as u16, 2), x, y, 1.0, Colour::WHITE);
            }
            if let Some(s) = held {
                // Sparks off the horn, the more the faster.
                let (x, y) = spot(play.player_at(t) + HANGS_BY);
                let fast = (s.speed.abs() / 1600.0).min(1.0) as f32;
                let back = -(s.speed.signum() as f32);
                for i in 0..10 {
                    let life = (time * 5.0 + dice(i, 1)).fract();
                    let far = life * mix((30.0, 120.0), dice(i, 2)) * fast;
                    let fall = 60.0 * life * life + (dice(i, 3) - 0.5) * 30.0 * life;
                    let (sx, sy) = (x + way.0 * back * far, y + way.1 * back * far + fall);
                    self.canvas.disc(sx, sy, 3.5 * (1.0 - life) + 0.5, if i % 2 == 0 { GOLD } else { Colour::WHITE });
                }
            }
        }
    }

    fn fireflies(&mut self, play: &Play, time: f32, t: f64) {
        let g = &play.sim.gadgets;
        if g.fireflies.is_empty() {
            return;
        }
        let s = self.art.get("shared/firefly");
        let at = play.player_at(t);
        let mut found = 0;
        for (i, f) in g.fireflies.iter().enumerate() {
            let phase = dice(i, 4) * TAU;
            let frame = s.frame((time * 14.0 + i as f32) as u16 % 4, 4);
            let bob = |much: f32| ((time * 2.3 + phase).sin() * much, (time * 3.1 + phase * 1.7).cos() * much);
            let (hx, hy) = spot(f.at);
            let Some(got) = f.got else {
                let (dx, dy) = bob(5.0);
                self.canvas.disc(hx + dx, hy + dy, 44.0 + 4.0 * (time * 2.0 + phase).sin(), GLOW.fade(0.14));
                self.centred(&frame, hx + dx, hy + dy, 1.0, Colour::WHITE);
                self.points_to((hx, hy));
                continue;
            };
            // They come along behind the tail, one after another.
            found += 1;
            let (tx, ty) = spot(play.tail.at(0.35 + 0.65 * found as f64 / (g.fireflies.len() as f64 + 1.0), at));
            let (dx, dy) = bob(9.0);
            let (tx, ty) = (tx + dx, ty + dy - 10.0);
            let k = (seconds(play.sim.ticks.saturating_sub(got)) / JOINS).min(1.0);
            let k = k * k * (3.0 - 2.0 * k);
            let (x, y) = (hx + (tx - hx) * k, hy + (ty - hy) * k);
            self.canvas.disc(x, y, 20.0, GLOW.fade(0.20));
            self.centred(&frame, x, y, 0.7, Colour::WHITE);
        }
    }

    /// A light at the edge of the screen for a firefly that is beyond it.
    fn points_to(&mut self, (x, y): (f32, f32)) {
        let (left, top, right, foot) = (self.corner.0, self.corner.1, self.corner.0 + self.span.0, self.corner.1 + self.span.1);
        if (left..right).contains(&x) && (top..foot).contains(&y) {
            return;
        }
        let (cx, cy) = (x.clamp(left + 26.0, right - 26.0), y.clamp(top + 26.0, foot - 26.0));
        let far = (x - cx).hypot(y - cy);
        let near = (1.0 - far / 3600.0).clamp(0.25, 1.0);
        self.canvas.disc(cx, cy, 15.0 * near + 5.0, GLOW.fade(0.16));
        self.canvas.disc(cx, cy, 6.0 * near + 2.0, GLOW.fade(0.35 + 0.5 * near));
    }

    /// Over a goal that is still shut: a light for each firefly, and which of them have been found.
    pub(super) fn count_fireflies(&mut self, play: &Play, time: f32) {
        let g = &play.sim.gadgets;
        if g.lit() {
            return;
        }
        let goal = finish::goal(play.level());
        let n = g.fireflies.len();
        let found = g.fireflies.iter().filter(|f| f.got.is_some()).count();
        let (x, y) = ((goal.min.x + goal.max.x) as f32 * 0.5, goal.min.y as f32 - 26.0);
        for i in 0..n {
            let x = x + (i as f32 - (n as f32 - 1.0) * 0.5) * 24.0;
            self.canvas.disc(x, y, 10.0, INK);
            if i < found {
                self.canvas.disc(x, y, 7.0, GLOW);
            } else {
                self.canvas.disc(x, y, 6.0, GLOW.fade(0.10 + 0.08 * (time * 3.0 + i as f32).sin()));
            }
        }
    }

    /// What comes after the unicorn, with a ragged front, and eyes in it.
    fn dark(&mut self, play: &Play, time: f32, t: f64) {
        let Some(d) = play.sim.gadgets.dark else { return };
        if d.wave {
            return play.waters.tide(self);
        }
        let on = if d.way == Blow::Right { 1.0 } else { -1.0f32 };
        let edge = d.edge_at(t) as f32;
        let upright = d.way != Blow::Up;
        let (low, high) = if upright { (self.corner.1, self.span.1) } else { (self.corner.0, self.span.0) };
        let (from, seen) = if upright { (self.corner.0, self.span.0) } else { (self.corner.1, self.span.1) };
        // How far in from the side of the screen it has come. Less than nothing is still outside.
        let deep = if on > 0.0 { edge - from } else { from + seen - edge };
        let strip = |a: f32, b: f32| {
            let (a, b) = (a.min(b), a.max(b));
            if upright { Area::new(a, low - 2.0, b - a, high + 4.0) } else { Area::new(low - 2.0, a, high + 4.0, b - a) }
        };
        let side = if on > 0.0 { from } else { from + seen };
        if deep < 60.0 {
            // Not to be seen yet, but not far off: that side of the screen gets darker.
            let near = (1.0 + deep / 1500.0).clamp(0.0, 1.0);
            for i in 0..6 {
                self.canvas.fill(strip(side, side + on * (i + 1) as f32 * 26.0), PITCH.fade(0.13 * near * near));
            }
        }
        if deep < -120.0 {
            return;
        }
        let s = self.art.get("shared/wisp");
        let step = 58.0;
        let first = (low / step).floor() as i32 - 1;
        for (ahead, size, colour, slow) in [(34.0, 1.35, EMBER, 1.0), (8.0, 1.55, PITCH, 0.7)] {
            for i in first..first + (high / step) as i32 + 4 {
                let n = i.rem_euclid(97) as usize;
                let sway = (time * mix((1.6, 3.4), dice(n, 1)) * slow + dice(n, 2) * TAU).sin();
                let out = edge + on * (ahead - 44.0 + 20.0 * sway + 26.0 * dice(n, 3));
                let along = i as f32 * step + 18.0 * (time * 0.9 + dice(n, 4) * TAU).cos();
                let (x, y) = if upright { (out, along) } else { (along, out) };
                let r = s.w() * size * mix((0.8, 1.15), dice(n, 5));
                if self.sees(Area::centred(x, y, r, r)) {
                    self.canvas.shape(&s, Area::centred(x, y, r, r), colour);
                }
            }
        }
        self.canvas.fill(strip(side - on * 80.0, edge - on * 34.0), PITCH);

        // Pairs of eyes, here and there, that never blink at the same time.
        let (ux, uy) = spot(play.player_at(t));
        for i in (first * 58 / 190 - 1)..(first * 58 / 190 + (high / 190.0) as i32 + 3) {
            let n = i.rem_euclid(89) as usize + 100;
            let back = mix((86.0, 330.0), dice(n, 1));
            let along = i as f32 * 190.0 + 80.0 * dice(n, 2);
            let (x, y) = if upright { (edge - on * back, along) } else { (along, edge - on * back) };
            let lid = if (time * 0.7 + dice(n, 3) * 5.0).rem_euclid(3.4) < 0.14 { 0.12 } else { 1.0 };
            let r = mix((9.0, 17.0), dice(n, 4));
            if !self.sees(Area::centred(x, y, r * 6.0, r * 3.0)) {
                continue;
            }
            let (dx, dy) = (ux - x, uy - y);
            let far = dx.hypot(dy).max(1.0);
            for k in [-1.0f32, 1.0] {
                let ex = x + k * r * 1.35;
                self.canvas.oval(ex, y, r, r * 0.72 * lid, STARE);
                if lid > 0.5 {
                    self.canvas.oval(ex + dx / far * r * 0.4, y + dy / far * r * 0.2, r * 0.22, r * 0.62, PITCH);
                }
            }
        }
    }

    /// Where a firefly was a moment ago.
    pub(super) fn glints(&mut self, play: &Play) {
        for e in &play.effects {
            let Passing::Glint(at) = e.what else { continue };
            let life = (e.age / e.life()).min(1.0);
            let (x, y) = spot(at);
            let r = 20.0 + 70.0 * life;
            self.canvas.outline(Area::centred(x, y, r * 2.0, r * 2.0), r, 5.0 * (1.0 - life) + 1.0, GLOW.fade(1.0 - life));
            for i in 0..8 {
                let (s, c) = (i as f32 / 8.0 * TAU + 0.3).sin_cos();
                let (a, b) = (24.0 + 80.0 * life, 24.0 + 80.0 * life + 22.0 * (1.0 - life));
                self.canvas.stroke((x + c * a, y + s * a), (x + c * b, y + s * b), 4.0 * (1.0 - life) + 1.0, Colour::WHITE.fade(1.0 - life));
            }
        }
    }
}
