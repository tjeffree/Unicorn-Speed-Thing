//! The wave as high as a house that comes after the unicorn in the last level of the chapter.
//!
//! In the rules it is the dark of the night sky with another look: a straight line that moves at one speed, and whoever is
//! past it is gone. So its foot and its face are right on that line, and only the lip hangs over it. The paint is all in the
//! shader, for it fills a good part of the screen. What is worked out here is where it goes up and down with the land, how far
//! it has curled over, and what it does to everything ahead of it: lakes draw back and tremble, and spray blows in long before
//! it can be seen.

use super::pond::{Ebb, SIDE, STEP};
use super::{Lake, Waters, alike};
use crate::engine::canvas::{Area, Body, WATER_LEVEL};
use crate::game::view::View;
use crate::sim::V2;
use crate::sim::gadgets::Dark;
use crate::sim::level::{Blow, Level, TILE};
use crate::sim::player::{BODY_CENTRE_X, GRAVITY};

/// How high it stands over the land, in pixels, and how little of that is left where the land rises steeply.
const STANDS: f32 = 530.0;
const LEAST: f32 = 350.0;
/// It feels the land this many tiles behind it and ahead, and rises and sinks with it at these speeds: its back and its foot.
const FEELS: (i32, i32) = (5, 9);
const CLIMBS: f32 = 2.2;
const STEPS_UP: f32 = 9.0;
/// Seconds from one lip that curls over and falls to the next. By the last quarter it falls.
const BREAKS: f32 = 2.7;
const FALLS: f32 = 0.74;
/// The mark that its rows and columns are counted from in the shader, which is the line it kills at and the top of it. So many
/// rows are left over that and under its foot, and so many columns ahead for the lip.
const MARK: f32 = 1024.0;
const OVER: f32 = 26.0;
const BELOW: f32 = 400.0;
const LIP: f32 = 46.0;
/// So many columns behind its front are not all water yet.
const RAGGED: i32 = 14;
/// It can be felt from this far away, in pixels, and so much of the screen from its side is in its shade.
const FELT: f64 = 1900.0;
const SHADE: f32 = 840.0;
/// That goes on for so many rows under the land, and the shader knows how many. Its back is never more than so many rows lower
/// than its top.
const UNDER_LAND: f32 = 64.0;
const BACK: f32 = 50.0;
/// A cliff at least so many pixels high makes it throw up spray.
const CLIFF: f32 = 90.0;
/// Seconds it takes to draw back after it has caught somebody. Meanwhile the level has started over behind it.
const WASHES: f32 = 0.45;

#[derive(Debug)]
pub struct Tide {
    way: Blow,
    /// Where it is, where it was at the last frame, and where it is in the step at hand.
    edge: f64,
    was: f64,
    at: f64,
    /// How far down the top of the land or the water is in each column of tiles, in pixels.
    floors: Vec<f32>,
    /// How far down its top and its foot are.
    crest: f32,
    foot: f32,
    /// And the land that its foot has come to.
    met: f32,
    /// How long its lip has been on its way, as a share of [`BREAKS`].
    cycle: f32,
    /// How long ago it caught somebody.
    wash: Option<f32>,
}

impl Tide {
    /// If that is what comes after the unicorn in this level.
    pub fn of(level: &Level) -> Option<Self> {
        let d = level.dark.filter(|d| d.wave)?;
        let mut before = level.h;
        let floors = (0..level.w).map(|x| {
            // The land from the bottom up, however much is missing from it, and whatever water stands on that.
            let land = (0..level.h).rev().take_while(|y| level.solid(x, *y)).last().unwrap_or(before);
            before = level.waters.iter().filter(|w| x >= w.x && x < w.x + w.w).map(|w| w.y).fold(land, i32::min);
            (before as f64 * TILE) as f32
        });
        let edge = d.from * TILE;
        let mut tide = Self { way: d.way, edge, was: edge, at: edge, floors: floors.collect(), crest: 0.0, foot: 0.0, met: 0.0, cycle: 0.0, wash: None };
        tide.settle();
        Some(tide)
    }

    /// The way it goes: 1 is to the right.
    fn on(&self) -> f64 {
        if self.way == Blow::Left { -1.0 } else { 1.0 }
    }

    /// How far down the land is, so many pixels ahead of it.
    fn floor(&self, ahead: f64) -> f32 {
        let i = ((self.at + self.on() * ahead) / TILE).floor().clamp(0.0, self.floors.len() as f64 - 1.0);
        self.floors[i as usize]
    }

    /// Where its top would like to be, going by the land all round.
    fn height(&self) -> f32 {
        let all = FEELS.0 + FEELS.1 + 1;
        let land = (-FEELS.0..=FEELS.1).map(|i| self.floor(i as f64 * TILE)).sum::<f32>() / all as f32;
        land - STANDS
    }

    /// As if it had always been where it is.
    fn settle(&mut self) {
        (self.was, self.at) = (self.edge, self.edge);
        (self.crest, self.foot, self.met) = (self.height(), self.floor(0.0), self.floor(40.0));
    }

    /// How near it is to a place, from nothing to 1 when it is there.
    fn near(&self, x: f64) -> f64 {
        (1.0 - (x - self.edge) * self.on() / FELT).clamp(0.0, 1.0)
    }

    /// The column of a lake that its front is in.
    fn front(&self, l: &Lake) -> i32 {
        ((self.edge - l.rect.min.x) / SIDE as f64).floor() as i32
    }

    /// Those columns of a lake, from one to another, that are still ahead of it.
    pub fn ahead(&self, l: &Lake, from: i32, to: i32) -> (i32, i32) {
        match self.way {
            Blow::Right => (from.max(self.front(l)), to),
            Blow::Left => (from, to.min(self.front(l) + 1)),
            Blow::Up => (from, to),
        }
    }
}

impl Waters {
    /// What comes after the unicorn, `t` of the way between the last two ticks.
    pub fn chased(&mut self, dark: Option<&Dark>, t: f64) {
        let (Some(tide), Some(d)) = (&mut self.tide, dark) else { return };
        (tide.was, tide.edge) = (tide.edge, d.edge_at(t));
        if (tide.edge - tide.was).abs() > 200.0 {
            tide.settle();
        }
    }

    /// The wave has caught the unicorn.
    pub fn swallowed(&mut self) {
        if let Some(tide) = &mut self.tide {
            tide.wash = Some(0.0);
        }
    }

    /// One step of it, `share` of the way from the last frame to this one.
    pub(super) fn surge(&mut self, share: f64) {
        let Some(mut tide) = self.tide.take() else { return };
        tide.at = tide.was + (tide.edge - tide.was) * share;
        let fell = tide.cycle;
        tide.cycle = (tide.cycle + STEP / BREAKS) % 1.0;
        tide.crest += (tide.height() - tide.crest) * CLIMBS * STEP;
        // Its foot is quick, or it would go through a cliff before it was up it.
        let floor = tide.floor(40.0);
        let cliff = std::mem::replace(&mut tide.met, floor) - floor;
        tide.foot += (floor - tide.foot) * STEPS_UP * STEP;
        tide.crest = tide.crest.min(tide.foot - LEAST);
        tide.wash = tide.wash.map(|w| w + STEP).filter(|w| *w < WASHES);
        if tide.way != Blow::Up && (tide.at - self.at.x).abs() < 2400.0 {
            self.stir(&tide);
            self.spit(&tide, cliff, fell < FALLS && tide.cycle >= FALLS);
        }
        self.tide = Some(tide);
    }

    /// Lakes ahead of it are drawn towards it, and tremble the more the nearer it is.
    fn stir(&mut self, tide: &Tide) {
        for l in &mut self.lakes {
            let (near, far) = if tide.on() > 0.0 { (l.rect.min.x, l.rect.max.x) } else { (l.rect.max.x, l.rect.min.x) };
            let felt = tide.near(near) as f32;
            if felt <= 0.0 || (far - tide.at) * tide.on() < 0.0 {
                l.pond.ebb = None;
                continue;
            }
            let local = |x: f64| (x - l.rect.min.x) as f32;
            l.pond.ebb = Some(Ebb { front: local(tide.at), on: tide.on() as f32, keeps: local(self.at.x + BODY_CENTRE_X) });
            if self.spray.roll(0.0, 1.0) as f32 > felt * 0.5 {
                continue;
            }
            let x = tide.at + tide.on() * self.spray.roll(0.0, FELT * 0.8);
            if x > l.rect.min.x && x < l.rect.max.x {
                let near = tide.near(x);
                let by = self.spray.roll(-1.0, 1.0) * 58.0 * near * near;
                l.pond.push(local(x), 7.0, by as f32);
            }
        }
    }

    /// What comes off it: rain from the lip, spray from its foot, and a burst wherever it meets a cliff.
    fn spit(&mut self, tide: &Tide, cliff: f32, falls: bool) {
        let (on, h) = (tide.on(), STEP as f64);
        let (front, crest, foot) = (tide.at, tide.crest as f64, tide.foot as f64);
        if self.spray.roll(0.0, 1.0) < 46.0 * h {
            // Torn off the top, some of it ahead and most of it behind.
            let from = V2::new(front + on * self.spray.roll(-70.0, 60.0), crest + self.spray.roll(0.0, 30.0));
            let vel = V2::new(on * self.spray.roll(150.0, 760.0), -self.spray.roll(60.0, 330.0));
            self.spray.drop(from, vel);
        }
        if self.spray.roll(0.0, 1.0) < 54.0 * h {
            let from = V2::new(front - on * self.spray.roll(0.0, 34.0), foot - self.spray.roll(4.0, 60.0));
            let vel = V2::new(on * self.spray.roll(330.0, 760.0), -self.spray.roll(90.0, 430.0));
            self.spray.drop(from, vel);
        }
        if falls {
            for _ in 0..26 {
                let from = V2::new(front + on * self.spray.roll(0.0, 120.0), crest + self.spray.roll(20.0, 130.0));
                let vel = V2::new(on * self.spray.roll(380.0, 640.0), self.spray.roll(-160.0, 120.0));
                self.spray.drop(from, vel);
            }
        }
        if cliff > CLIFF {
            let up = (2.0 * GRAVITY * (cliff as f64 + 220.0)).sqrt();
            for _ in 0..90 {
                let (out, high) = (self.spray.roll(-0.3, 1.0), self.spray.roll(0.3, 1.0));
                let from = V2::new(front - on * self.spray.roll(0.0, 40.0), foot - self.spray.roll(0.0, cliff as f64));
                self.spray.drop(from, V2::new(on * (480.0 + 260.0 * out), -up * high * (1.0 - 0.3 * out.abs())));
            }
        }
    }

    /// Draws it, over everything but the unicorn.
    pub fn tide(&self, v: &mut View) {
        let Some(tide) = &self.tide else { return };
        if tide.way == Blow::Up {
            return self.rising(v, tide);
        }
        self.mist(v, tide);
        // Its front is ragged under water, and there the lake that it goes into still shows.
        for (l, ..) in self.in_sight(v) {
            let (front, n) = (tide.front(l), l.pond.columns() as i32);
            let (from, to) = if tide.on() > 0.0 { (front - RAGGED, front) } else { (front, front + RAGGED) };
            if to > 0 && from < n {
                self.body(v, l, from.max(0), to.min(n), Body::Front);
            }
        }
        let swell = 9.0 * (self.time * 0.9).sin() + 5.0 * (self.time * 2.1 + 1.0).sin();
        self.wall(v, tide.on() as f32, tide.edge as f32, tide.crest + swell, tide.foot, tide.cycle);
    }

    /// Whether it is drawing back from whoever it caught. The clock may be running again by then, so the unicorn has to be seen.
    pub fn is_washing(&self) -> bool {
        self.tide.as_ref().is_some_and(|t| t.wash.is_some())
    }

    /// And in front of everything, the last of it as it draws back from whoever it caught.
    pub(super) fn washes(&self, v: &mut View) {
        let Some((tide, age)) = self.tide.as_ref().and_then(|t| Some((t, t.wash?))) else { return };
        let (q, on) = (age / WASHES, tide.on() as f32);
        // Slowly at first, from beyond one side of the screen to beyond the other.
        let gone = 1.15 - 1.4 * (0.35 * q + 0.65 * q * q);
        let edge = v.corner.0 + v.span.0 * if on > 0.0 { gone } else { 1.0 - gone };
        self.wall(v, on, edge, v.corner.1 - 260.0, self.at.y as f32, FALLS);
    }

    /// The wave itself: its front at `edge`, from its top down past its foot and the bottom of the screen.
    fn wall(&self, v: &mut View, on: f32, edge: f32, crest: f32, foot: f32, cycle: f32) {
        let back = if on > 0.0 { edge - v.corner.0 } else { v.corner.0 + v.span.0 - edge };
        if back < -LIP * SIDE {
            return;
        }
        let behind = (back / SIDE).clamp(0.0, MARK - 20.0).ceil() + 2.0;
        let high = ((foot - crest) / SIDE).round().max(40.0);
        let (wide, tall) = ((behind + LIP) * SIDE, (OVER + high + BELOW) * SIDE);
        let area = Area::new(if on > 0.0 { edge - behind * SIDE } else { edge - LIP * SIDE }, crest - OVER * SIDE, wide, tall);
        let art = [MARK - behind, MARK - OVER, MARK + LIP, MARK + high + BELOW].map(|v| v as u16);
        v.canvas.water(area.facing(on < 0.0), art, self.palette.tint.fade(cycle), Body::Tide, self.time);
    }

    /// The shade it throws ahead, and the spray that the wind drives before it.
    fn mist(&self, v: &mut View, tide: &Tide) {
        let on = tide.on() as f32;
        let side = if on > 0.0 { v.corner.0 } else { v.corner.0 + v.span.0 };
        let near = tide.near(side as f64) as f32;
        if near <= 0.0 {
            return;
        }
        // From the side of the screen, or from its front once that has come in.
        let from = if on > 0.0 { side.max(tide.edge as f32) } else { side.min(tide.edge as f32) };
        let column = |x: f32| (x / SIDE).floor().max(0.0);
        let (behind, front, ahead) = (column(side), column(from - on * 9.0 * SIDE), column(from + on * SHADE));
        let top = (v.corner.1 / SIDE).floor().max(0.0);
        let mut part = |a: f32, b: f32, foot: f32, body: Body| {
            if (b - a) * on > 0.0 && foot > top {
                let area = Area::new(a.min(b) * SIDE, top * SIDE, (a - b).abs() * SIDE, (foot - top) * SIDE).facing(on < 0.0);
                v.canvas.water(area, [a, top, b, foot].map(|v| v as u16), self.palette.tint.fade(near), body, self.time);
            }
        };
        // No spray blows through the land, and not much shade falls on what is under it. Behind the wave there is only what
        // can be seen over its back.
        part(front, ahead, (tide.foot / SIDE).ceil() + 3.0 + UNDER_LAND, Body::Mist);
        part(behind, front, (tide.crest / SIDE).ceil() + BACK, Body::Lee);
    }

    /// If it comes from below it is only the sea, rising.
    fn rising(&self, v: &mut View, tide: &Tide) {
        let (left, foot) = ((v.corner.0 / SIDE).floor() * SIDE, v.corner.1 + v.span.1);
        if tide.edge as f32 > foot + 40.0 {
            return;
        }
        let (columns, tint) = ((v.span.0 / SIDE) as i32 + 2, self.palette.tint);
        let rows = ((foot - tide.edge as f32) / SIDE).max(0.0).ceil() as i32 + 12;
        let up = |i: i32| ((super::pond::slow(left + i as f32 * SIDE, self.time) + 3.0) / SIDE).round() as i32;
        for (start, end, row) in alike(0, columns, up) {
            let (x, y) = (left + start as f32 * SIDE, tide.edge as f32 - row as f32 * SIDE);
            let area = Area::new(x, y, (end - start) as f32 * SIDE, (rows + row) as f32 * SIDE);
            let art = [start, WATER_LEVEL - row, end, WATER_LEVEL + rows].map(|v| v as u16);
            // Twice, for it is a lot of water.
            v.canvas.water(area, art, tint, Body::Back, self.time);
            v.canvas.water(area, art, tint, Body::Back, self.time);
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
    use crate::sim::{PLAY_RATE, Sim};
    use crate::sim::mods::Mods;
    use crate::sim::{Controls, Event};
    use std::sync::Arc;

    fn level(comes: &str) -> Arc<Level> {
        let text = format!("biome rainbow\nsize 120 46\nspawn 40 34\ngoal 110 20\n{comes}\nrock 0 34 30 12\nwater 30 34 50 3\nrock 30 37 50 9\nrock 80 28 40 18\n[fast]\nright");
        Arc::new(Level::parse("99", &text).unwrap())
    }

    /// Everybody stands still while it comes, with a frame for every so many ticks.
    fn watch(comes: &str, ticks_a_frame: u32, seconds: f32, mut look: impl FnMut(&Waters, &Sim)) -> Waters {
        let level = level(comes);
        let (mut sim, mut water) = (Sim::new(level.clone(), PLAY_RATE, 5, Mods::default()), Waters::new(&level));
        for tick in 1..=(seconds * PLAY_RATE.hz() as f32) as u32 {
            sim.step(&Controls::default());
            if sim.events.contains(&Event::Swallowed) {
                water.swallowed();
                water.restart();
                sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
            }
            if tick.is_multiple_of(ticks_a_frame) {
                water.chased(sim.gadgets.dark.as_ref(), 1.0);
                water.animate(&level, &sim.player, sim.player.body.pos, ticks_a_frame as f32 / PLAY_RATE.hz() as f32);
                look(&water, &sim);
            }
        }
        water
    }

    /// What is drawn of one part of it, seen from a corner.
    fn drawn(w: &Waters, body: Body, corner: (f32, f32)) -> Vec<Quad> {
        let (mut canvas, mut text) = (Canvas::default(), Type::default());
        let mut v = View { canvas: &mut canvas, text: &mut text, art: &ART, corner, span: (1920.0, 1080.0), far: (0.0, 0.0) };
        w.tide(&mut v);
        w.in_front(&mut v);
        canvas.quads.into_iter().filter(|q| q.kind >> 8 & 0xff == body as u32 && q.kind & 0xff == crate::engine::gfx::WATER).collect()
    }

    #[test]
    fn only_a_tide_is_a_wave() {
        for (comes, wave) in [("", false), ("dark right 7 5", false), ("tide right 7 5", true), ("tide left 7 90", true), ("tide up 2 50", true)] {
            assert_eq!(Waters::new(&level(comes)).tide.is_some(), wave, "{comes}");
        }
    }

    /// The line it kills at is where its face is drawn, whichever way it comes.
    #[test]
    fn its_front_is_where_it_kills() {
        for (comes, on) in [("tide right 7 20", 1.0), ("tide left 7 70", -1.0)] {
            let mut seen = 0;
            watch(comes, 6, 1.2, |w, s| {
                let edge = s.gadgets.dark.unwrap().edge as f32;
                for q in drawn(w, Body::Tide, (edge - 900.0, 1500.0)) {
                    // As far along the quad as the mark is between its ends.
                    let share = (MARK - q.uv[0] as f32) / (q.uv[2] as f32 - q.uv[0] as f32);
                    let x = q.centre[0] + q.right[0] * (share * 2.0 - 1.0);
                    assert!((x - edge).abs() < 0.1 && q.right[0] * on > 0.0, "{comes}: {x} and not {edge}");
                    seen += 1;
                }
            });
            assert!(seen > 20, "{comes}: {seen}");
        }
    }

    #[test]
    fn it_is_alike_at_any_frame_rate() {
        let shots = |ticks_a_frame| {
            let mut all = Vec::new();
            watch("tide right 9 -2", ticks_a_frame, 4.0, |w, s| {
                if s.ticks.is_multiple_of(24) {
                    let t = w.tide.as_ref().unwrap();
                    all.push([t.crest, t.foot, t.cycle * 100.0]);
                }
            });
            all
        };
        let (fine, coarse) = (shots(1), shots(8));
        assert!(fine.len() == coarse.len() && fine.len() > 30);
        for (a, b) in fine.iter().zip(&coarse) {
            assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 8.0), "{a:?} and {b:?}");
        }
    }

    /// It is as high over a plateau as over the water before it.
    #[test]
    fn it_goes_up_and_down_with_the_land() {
        let mut shots = Vec::new();
        watch("tide right 18 -4", 2, 6.5, |w, s| {
            let t = w.tide.as_ref().unwrap();
            if s.ticks > 2 {
                shots.push((t.edge / TILE, t.crest, t.foot));
            }
        });
        let over = |from: f64, to: f64| shots.iter().filter(|s| s.0 > from && s.0 < to).map(|s| (s.1, s.2)).collect::<Vec<_>>();
        assert!(over(10.0, 34.0).iter().all(|s| (s.1 - 34.0 * 64.0).abs() < 2.0 && (s.1 - s.0 - STANDS).abs() < 2.0));
        assert!(shots.iter().all(|s| s.2 - s.1 >= LEAST - 1.0));
    }

    #[test]
    fn whoever_is_caught_sees_it_draw_back_and_not_for_long() {
        let (mut washed, mut caught) = (0, 0);
        watch("tide right 12 34", 1, 3.0, |w, s| {
            caught += (s.ticks == 0) as i32;
            if let Some(age) = w.tide.as_ref().unwrap().wash {
                washed += 1;
                assert!(s.ticks as f32 <= WASHES * PLAY_RATE.hz() as f32 + 4.0, "{}", s.ticks);
                let (seen, both) = (drawn(w, Body::Tide, (0.0, 1500.0)).len(), 1 + (s.gadgets.dark.unwrap().edge > -LIP as f64 * 4.0) as usize);
                // At the very last it has gone out of the picture.
                assert!(seen == both || age > WASHES * 0.9 && seen + 1 == both, "{seen} of {both} at {age}");
            }
        });
        assert!(caught > 0 && washed > 100, "{caught} {washed}");
    }

    /// Lakes ahead of it draw back, and those behind are gone.
    #[test]
    fn lakes_fear_it() {
        let low = |w: &Waters, x: usize| w.lakes[0].pond.edges[0][x].up;
        let (mut before, mut front) = (None, None);
        watch("tide right 8 24", 1, 1.0, |w, s| {
            before = before.or(Some(low(w, 4)));
            let edge = s.gadgets.dark.unwrap().edge;
            if edge > 31.0 * TILE {
                front = front.or(Some(low(w, ((edge - 30.0 * TILE) / 4.0) as usize + 4)));
                let first = drawn(w, Body::Front, (20.0 * 64.0, 1500.0)).iter().map(|q| q.centre[0] - q.right[0]).fold(f32::MAX, f32::min);
                assert!(first > edge as f32 - (RAGGED + 2) as f32 * SIDE, "{first} with the front at {edge}");
            }
        });
        assert!(front.unwrap() < before.unwrap() - 4, "{front:?} where it was {before:?}");
    }
}
