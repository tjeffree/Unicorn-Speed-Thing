//! Draws the carnival's gadgets: lanterns and their ropes, balloons, cannons and paper, and what is left in the
//! air when they have done their work.

use super::play::{Passing, Play};
use super::tail::RAINBOW;
use super::view::{INK, TILE, View, dice, mix};
use crate::engine::canvas::{Area, Colour};
use crate::sim::V2;
use crate::sim::player::{FALL_GRAVITY, GRAVITY, HANGS_BY, SHOT, pointing};
use std::f32::consts::TAU;

const ROPE: Colour = Colour::hex(0xE8C48A);
const LIGHT: Colour = Colour::hex(0xFFE2A0);
const POLE: Colour = Colour::hex(0x8A5A78);
const RUBBER: Colour = Colour::hex(0xFF9FD0);
const AIM: Colour = Colour(1.0, 0.97, 0.86, 1.0);
/// What gold cannons and lanterns are tinted. Then the colour of a good moment, on a cannon's bar, on a rope and along the
/// flight ahead, and of a marker that was somewhere else.
const GILT: Colour = Colour(1.0, 0.80, 0.34, 1.0);
pub const GOOD: Colour = Colour::hex(0x6BE073);
pub const BAD: Colour = Colour::hex(0xFF5A5A);
/// The balloons, in the order of their pictures.
pub const BALLOONS: [Colour; 4] = [Colour::hex(0xFFD04A), Colour::hex(0x6FB4FF), Colour::hex(0x7BE08E), Colour::hex(0xBE95FF)];
/// Spots along the way something is about to fly, from a cannon and from a lantern, and the seconds between them. A
/// jump from a lantern is shown nearly to its end, for how far it goes is what there is to choose.
const AIM_SPOTS: i32 = 11;
const JUMP_SPOTS: i32 = 21;
const AIM_STEP: f64 = 0.055;

fn spot(p: V2) -> (f32, f32) {
    (p.x as f32, p.y as f32)
}

/// The lower half of a ring, as the ends of dashes round its middle.
pub fn dashes(ring: f32) -> Vec<[(f32, f32); 2]> {
    let n = (ring / 13.0) as i32;
    let on = |a: f32| {
        let (s, c) = (TAU * 0.5 * a / n as f32).sin_cos();
        (c * ring, s * ring)
    };
    (0..n).map(|i| [on(i as f32 + 0.25), on(i as f32 + 0.75)]).collect()
}

impl View<'_> {
    /// Everything that stands about waiting for the unicorn.
    pub(super) fn carnival(&mut self, play: &Play, time: f32, t: f64) {
        let g = &play.sim.gadgets;
        if g.balloons.is_empty() && g.lanterns.is_empty() && g.cannons.is_empty() && g.papers.is_empty() {
            return;
        }
        let p = &play.sim.player;
        let horn = play.player_at(t) + HANGS_BY;

        let s = self.art.get("shared/balloon");
        for b in g.balloons.iter().filter(|b| b.there()) {
            let (x, y) = spot(b.at);
            if !self.sees(Area::new(x - 32.0, y - 33.0, 64.0, 86.0)) {
                continue;
            }
            let kind = balloon_kind(b.at);
            let bob = (time * 1.9 + dice(kind, x as u32) * TAU).sin() * 3.0;
            // The string hangs below, so the balloon itself is where it is touched.
            self.put(&s.frame(kind as u16, 4), Area::new(x - 32.0, y - 30.0 + bob, 64.0, 80.0), Colour::WHITE);
        }

        let s = self.art.get("shared/trapeze");
        for (l, ring_of_light) in g.lanterns.iter().zip(&play.rings_of_light) {
            let (x, y) = spot(l.at);
            let ring = l.ring as f32;
            if !self.sees(Area::centred(x, y, ring * 2.0, ring * 2.0)) {
                continue;
            }
            let held = p.swing().filter(|w| w.at == l.at);
            if let Some(w) = held {
                let to = spot(horn);
                let colour = if w.ripe() { GOOD } else if w.gold { GILT } else { ROPE };
                self.canvas.stroke((x, y), to, if w.ripe() { 10.0 } else { 7.0 }, INK);
                self.canvas.stroke((x, y), to, if w.ripe() { 6.0 } else { 3.0 }, colour);
                self.aim(horn, w.leaves(), JUMP_SPOTS, if w.ripe() { GOOD } else { AIM });
            } else if l.waiting {
                // Where it catches: level with it and below. The nearer the unicorn, the plainer.
                let near = 1.0 - ((horn - l.at).length() as f32 / (ring * 3.0)).min(1.0);
                for [a, b] in ring_of_light {
                    self.canvas.stroke((x + a.0, y + a.1), (x + b.0, y + b.1), 4.0, LIGHT.fade(0.22 + 0.55 * near));
                    if l.gold {
                        // It takes you right round.
                        self.canvas.stroke((x + a.0, y - a.1), (x + b.0, y - b.1), 4.0, GILT.fade(0.10 + 0.25 * near));
                    }
                }
            }
            let glow = 0.10 + 0.05 * (time * 2.3 + x).sin() + if held.is_some() { 0.10 } else { 0.0 };
            self.canvas.disc(x, y, 58.0, LIGHT.fade(glow));
            self.centred(&s.frame(held.is_some() as u16, 2), x, y, 1.0, if l.gold { GILT } else { Colour::WHITE });
        }

        let (barrel, base) = (self.art.get("shared/cannon"), self.art.get("shared/cannon_base"));
        for k in &g.cannons {
            let (x, y) = spot(k.what.at);
            if !self.sees(Area::centred(x, y, 260.0, 260.0)) {
                continue;
            }
            let loaded = p.loaded().filter(|b| b.at == k.what.at);
            let way = pointing(k.what.angle);
            if let Some(b) = loaded {
                self.aim(k.what.at + way * 70.0, way * b.power(), AIM_SPOTS, if b.ready() { GOOD } else { AIM });
            }
            self.pole(play, k.what.at);
            // It jumps back as it fires.
            let kick = play.effects.iter().find_map(|e| matches!(e.what, Passing::Smoke(at, ..) if at == k.what.at).then_some(e.age));
            let back = kick.map_or(0.0, |age| (1.0 - age / 0.25).max(0.0) * 16.0) as f64;
            // Its turning point is 24 px behind the middle of the picture.
            let middle = spot(k.what.at + way * (24.0 - back));
            let up = (way.y as f32, -way.x as f32);
            self.canvas.turned(&barrel, middle.0, middle.1, 1.0, up, if k.what.speed > SHOT { GILT } else { Colour::WHITE });
            self.centred(&base, x, y + 12.0, 1.0, Colour::WHITE);
        }

        for (sheet, place) in g.papers.iter().zip(&play.level().papers) {
            let (left, top) = (place.x as f32 * TILE, place.y as f32 * TILE);
            // With room for the rips.
            if !self.sees(Area::new(left, top, place.w as f32 * TILE, place.h as f32 * TILE).grow(20.0)) {
                continue;
            }
            let s = self.art.get(match (sheet.flat, place.is_gold()) {
                (false, false) => "shared/paper",
                (false, true) => "shared/paper_gold",
                (true, false) => "shared/paper_flat",
                (true, true) => "shared/paper_flat_gold",
            });
            // It lights up for somebody who would get through.
            let ready = !sheet.torn && sheet.hit(p.body.vel) >= sheet.speed - 1.0;
            let long = if sheet.flat { place.w } else { place.h };
            for i in 0..long {
                let along = i as f32 * TILE;
                let a = if sheet.flat { Area::new(left + along, top, TILE, TILE) } else { Area::new(left, top + along, TILE, TILE) };
                if !self.sees(a) {
                    continue;
                }
                let part = if long == 1 { 3 } else if i == 0 { 0 } else if i + 1 == long { 2 } else { 1 };
                let picture = s.frame(part + 4 * sheet.torn as u16, 8);
                self.canvas.sprite(&picture, a, Colour::WHITE);
                if ready {
                    self.canvas.shape(&picture, a, LIGHT.fade(0.30 + 0.12 * (time * 14.0).sin()));
                }
            }
            if !sheet.torn {
                let middle = V2::new(place.x as f64 + place.w as f64 / 2.0, place.y as f64 + place.h as f64 / 2.0) * TILE as f64;
                self.rips(middle, sheet.rips, sheet.flat);
            }
        }
    }

    /// What holds up a cannon that stands on nothing: a pole, too thin to be taken for ground.
    fn pole(&mut self, play: &Play, at: V2) {
        let (cx, cy) = ((at.x as f32 / TILE) as i32, (at.y as f32 / TILE) as i32);
        let level = play.level();
        if (cx - 1..=cx + 1).any(|x| level.solid(x, cy + 1)) {
            return;
        }
        let Some(down) = level.drop_below(cx, cy) else { return };
        let ((x, y), foot) = (spot(at), (cy + down) as f32 * TILE);
        self.canvas.stroke((x, y + 30.0), (x, foot), 16.0, INK);
        self.canvas.stroke((x, y + 30.0), (x, foot), 9.0, POLE);
        for i in 0..(foot - y) as i32 / 64 {
            let y = y + 52.0 + i as f32 * 64.0;
            if !self.sees(Area::centred(x, y + 5.0, 20.0, 24.0)) {
                continue;
            }
            self.canvas.stroke((x - 4.0, y + 10.0), (x + 4.0, y), 6.0, ROPE);
        }
        self.canvas.stroke((x - 22.0, foot - 5.0), (x + 22.0, foot - 5.0), 11.0, INK);
        self.canvas.stroke((x - 19.0, foot - 5.0), (x + 19.0, foot - 5.0), 5.0, POLE);
    }

    /// The first moments of a flight, so that angles can be learnt.
    fn aim(&mut self, from: V2, v: V2, spots: i32, colour: Colour) {
        // Falling is heavier than rising.
        let top = (-v.y / GRAVITY).max(0.0);
        let down = |t: f64| {
            let (up, fall) = (t.min(top), (t - top).max(0.0));
            v.y * up + GRAVITY * up * up * 0.5 + v.y.max(0.0) * fall + GRAVITY * FALL_GRAVITY * fall * fall * 0.5
        };
        for i in 1..=spots {
            let t = i as f64 * AIM_STEP;
            let at = spot(from + V2::new(v.x * t, down(t)));
            let fade = 1.0 - 0.7 * i as f32 / spots as f32;
            self.canvas.disc(at.0, at.1, 7.5, INK.fade(fade * 0.8));
            self.canvas.disc(at.0, at.1, 5.0, colour.fade(fade));
        }
    }

    fn rips(&mut self, at: V2, n: u32, flat: bool) {
        for i in 0..n as i32 {
            let off = (i as f32 * 2.0 - 1.0) * 20.0;
            let (x, y) = spot(at);
            let line: [(f32, f32); 4] = [(-4.0, -26.0), (5.0, -9.0), (-5.0, 7.0), (4.0, 25.0)];
            for w in line.windows(2) {
                let place = |p: (f32, f32)| if flat { (x + off + p.1, y + p.0) } else { (x + p.0, y + off + p.1) };
                self.canvas.stroke(place(w[0]), place(w[1]), 4.0, INK.fade(0.85));
            }
        }
    }

    /// What is left hanging in the air.
    pub(super) fn litter(&mut self, play: &Play) {
        for e in &play.effects {
            let life = (e.age / e.life()).min(1.0);
            match e.what {
                Passing::Burst(at) => {
                    let s = self.art.get("shared/balloon_pop").frame((life * 3.0).min(2.0) as u16, 3);
                    let (x, y) = spot(at);
                    self.centred(&s, x, y, 1.0, BALLOONS[balloon_kind(at)].fade(1.0 - life * 0.5));
                }
                Passing::Scraps(at, gold) => {
                    let s = self.art.get("shared/confetti");
                    for i in 0..26 {
                        let angle = dice(i, 1) * TAU;
                        let speed = mix((60.0, 520.0), dice(i, 2));
                        let slow = (1.0 - (-3.0 * e.age).exp()) / 3.0;
                        let x = at.x as f32 + angle.cos() * speed * slow * 1.4;
                        let y = at.y as f32 + mix((-90.0, 90.0), dice(i, 3)) + angle.sin() * speed * slow + 210.0 * e.age * e.age;
                        let flutter = (e.age * mix((9.0, 17.0), dice(i, 4)) + i as f32) as u16;
                        let colour = if gold { [LIGHT, Colour::hex(0xE9B94A), Colour::WHITE][i % 3] } else { [Colour::WHITE, Colour::hex(0xEFE6D2), RAINBOW[i % 7]][i % 3] };
                        self.put(&s.frame(flutter % 8, 8), Area::centred(x, y, 12.0, 12.0), colour.fade(1.0 - life * life));
                    }
                }
                Passing::Smoke(at, angle, _) => {
                    let mouth = spot(at + pointing(angle) * 92.0);
                    if e.age < 0.06 {
                        self.canvas.disc(mouth.0, mouth.1, 44.0, LIGHT.fade(0.9));
                    }
                    for i in 0..12 {
                        let far = mix((10.0, 150.0), dice(i, 1)) * (1.0 - (-4.5 * e.age).exp());
                        let turn = angle.to_radians() as f32 + mix((-0.7, 0.7), dice(i, 2));
                        let (x, y) = (mouth.0 + turn.cos() * far, mouth.1 - turn.sin() * far - 26.0 * e.age);
                        let size = mix((9.0, 22.0), dice(i, 3)) * (0.6 + life);
                        self.canvas.disc(x, y, size, Colour(0.86, 0.84, 0.92, 0.5 * (1.0 - life)));
                    }
                }
                Passing::Boing(at, normal) => {
                    // A dent running out along the surface.
                    let (along, out) = (V2::new(-normal.y, normal.x), normal);
                    let far = 26.0 + 130.0 * life as f64;
                    for side in [-1.0, 1.0] {
                        let a = spot(at + along * side * far + out * 3.0);
                        let b = spot(at + along * side * (far + 26.0) + out * 16.0);
                        self.canvas.stroke(a, b, 7.0 * (1.0 - life) + 1.0, Colour::WHITE.fade(0.9 * (1.0 - life)));
                    }
                    let (x, y) = spot(at + out * 8.0);
                    let r = 16.0 + 52.0 * life;
                    self.canvas.outline(Area::centred(x, y, r * 2.0, r * 2.0), r, 5.0, RUBBER.fade(0.9 * (1.0 - life)));
                }
                _ => {}
            }
        }
    }
}

/// Which of the four pictures a balloon is. Neighbours differ.
fn balloon_kind(at: V2) -> usize {
    ((at.x / 64.0) as usize + (at.y / 64.0) as usize * 3) % 4
}
