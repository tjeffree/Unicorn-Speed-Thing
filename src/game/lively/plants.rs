//! Small plants. They lean away from whoever goes by and swing back, harder the faster it was, and where the wind blows they
//! lean with it, which shows where it begins and which way it goes. Rising air lifts them.
//!
//! A plant is still one picture. When it leans, each row of its art pixels is moved to the side by a whole number of them, the
//! higher up the further, and rows that are moved together are drawn together. So one that stands still is drawn as it always
//! was, in one go. Trees, rocks and things are drawn here too, for everything has to come in the same order as ever, but those
//! never move.
//!
//! What swings is not the plants themselves but the places they stand in, tile by tile, and only where somebody has just been.
//! That is worked out once a tick, so it comes out the same at any frame rate.

use crate::engine::art::Sprite;
use crate::engine::canvas::{Area, Colour};
use crate::game::view::View;
use crate::game::water::alike;
use crate::sim::level::{Blow, Level, TILE};
use crate::sim::player::BODY_CENTRE_X;
use crate::sim::{PLAY_RATE, Sim, V2};

/// An art pixel of these pictures, and how many of their rows are under the ground.
const DOT: f32 = 2.0;
const ROOTS: f32 = 3.0;

/// How quick a plant swings, and how soon it is still again.
const PACE: f64 = 17.0;
const SETTLES: f64 = 0.17;
/// How hard a plant is pushed by somebody passing, for the square of their speed. That way the whole push is greater for
/// somebody faster, though they are past it sooner.
const PUSH: f64 = 0.0120;
/// How far to either side of its middle, and how far under its hooves, the unicorn is felt.
const REACH: f64 = 44.0;
const UNDER: f64 = 52.0;
/// A fall slower than this is not felt by what stands beside it, and for each pixel a second more that is.
const SOFT_LANDING: f64 = 420.0;
const THUD: f64 = 0.34;
const THUD_REACH: f64 = 105.0;
/// However hard it is pushed a plant leans no further than this, in pixels at the top of it.
const FARTHEST: f64 = 32.0;
const STILL: (f64, f64) = (0.3, 1.5);
/// Nobody is ever in this many places at once.
const MOST: usize = 64;

/// How much of a plant's height the wind pushes its top over by, and how much rising air lifts it by.
const BLOWN: f64 = 0.28;
const LIFTED: f64 = 0.24;

/// How easily something bends: 1 for grass, and nothing for what stands firm.
fn give(biome: &str, name: &str) -> f32 {
    match (biome, name) {
        // A bunch of flowers that somebody dropped, and two small clouds.
        ("bigtop", "flower_a") | ("rainbow", "bush_a" | "bush_b") => 0.0,
        // Dry twigs, and then leaves.
        ("dunes", "bush_a" | "bush_b") => 0.55,
        (_, "bush_a" | "bush_b") => 0.35,
        (_, "sunflower") => 0.6,
        (_, "bulb" | "sprout") => 0.7,
        (_, "tuft_a" | "tuft_b" | "flower_a" | "flower_b" | "bells_a" | "bells_b") => 1.0,
        _ => 0.0,
    }
}

/// Something that stands on the ground to be looked at, where it always has.
pub struct Stand {
    picture: Sprite,
    /// Drawn from right to left if it faces the other way.
    area: Area,
    tile: (i32, i32),
    give: f32,
    /// How the wind blows there, if it does.
    wind: Option<Blow>,
}

impl Stand {
    /// `at` is where in the level it stands, in tiles.
    pub fn new(level: &Level, biome: &str, name: &str, picture: Sprite, area: Area, at: (f64, f64)) -> Self {
        // Its middle, somewhat over the ground.
        let wind = level.winds.iter().find(|w| w.covers(V2::new(at.0, at.1 - 0.2))).map(|w| w.blow);
        Self { picture, area, tile: (at.0.floor() as i32, at.1.floor() as i32), give: give(biome, name), wind }
    }

    /// How far its top is over, and how far it is lifted up, both in pixels, if its place has been pushed so far.
    fn bend(&self, pushed: f64, time: f64) -> (f32, f32) {
        let (give, tall) = (self.give as f64, self.picture.h() as f64);
        // Less and less for every bit more.
        let over = pushed / (1.0 + pushed.abs() / FARTHEST);
        let x = self.area.x as f64;
        let (over, lift) = match self.wind {
            None => (over, 0.0),
            Some(Blow::Up) => {
                let flutter = (time * 13.0 + x * 0.7).sin() + 0.6 * (time * 21.0 + x * 1.9).sin();
                (over + flutter * 2.4, tall * LIFTED * (1.0 + 0.35 * (time * 6.0 - x * 0.02).sin()))
            }
            Some(way) => {
                let way = if way == Blow::Left { -1.0 } else { 1.0 };
                // Gusts run through them the way the wind goes.
                let gust = 0.22 * (time * 7.0 - way * x * 0.014).sin() + 0.12 * (time * 17.0 - way * x * 0.05).sin();
                (over + way * tall * BLOWN * (1.0 + gust), 0.0)
            }
        };
        // What leans is a little lower for it.
        ((over * give) as f32, ((lift - over * over / (tall * 2.6)) * give) as f32)
    }

    fn draw(&self, v: &mut View, over: f32, lift: f32) {
        // It may have been drawn from right to left.
        let (left, wide) = (self.area.x.min(self.area.x + self.area.w), self.area.w.abs());
        let room = Area::new(left, self.area.y, wide, self.area.h);
        if !v.sees(if self.give > 0.0 { room.grow(FARTHEST as f32 * 2.0) } else { room }) {
            return;
        }
        let rows = (self.picture.h() / DOT) as i32;
        // How many art pixels each row is moved to the side and up, counting from the top.
        let moved = |row: i32| {
            let up = ((rows - row) as f32 - 0.5 - ROOTS) / (rows as f32 - ROOTS);
            if up <= 0.0 {
                return (0, 0);
            }
            ((over * up * (0.4 + 0.6 * up) / DOT).round() as i32, (lift * up / DOT).round() as i32)
        };
        if moved(0) == (0, 0) {
            return v.canvas.sprite(&self.picture, self.area, Colour::WHITE);
        }
        for (from, to, (aside, up)) in alike(0, rows, moved) {
            // Where those below are not as high up, the last of these is there more than once. Where they are higher, they
            // are in front of it.
            let below = if to < rows { moved(to).1 } else { up };
            let to = (to + up - below).min(rows);
            if to <= from {
                continue;
            }
            let part = self.picture.part(0, (from as f32 * DOT) as u16, self.picture.w() as u16, ((to - from) as f32 * DOT) as u16);
            let y = self.area.y + (from - up) as f32 * DOT;
            v.canvas.sprite(&part, Area { x: self.area.x + aside as f32 * DOT, y, h: (to - from) as f32 * DOT, ..self.area }, Colour::WHITE);
        }
    }
}

/// A tile that plants may stand on and that somebody has been by: how far they lean there, in pixels, now and a tick ago.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    tile: (i32, i32),
    over: f64,
    was: f64,
    going: f64,
}

#[derive(Default)]
pub struct Plants {
    stirred: Vec<Place>,
    /// For the wind, which never stops.
    time: f64,
    /// How fast the unicorn was falling a tick ago, if it was in the air.
    fell: f64,
}

impl Plants {
    /// Everything still, as at the start of an attempt.
    pub fn restart(&mut self) {
        self.stirred.clear();
        self.fell = 0.0;
    }

    fn push(&mut self, tile: (i32, i32), by: f64) {
        if let Some(p) = self.stirred.iter_mut().find(|p| p.tile == tile) {
            p.going += by;
        } else if self.stirred.len() < MOST {
            self.stirred.push(Place { tile, over: 0.0, was: 0.0, going: by });
        }
    }

    /// Takes in what has just happened, after every tick.
    pub fn feel(&mut self, sim: &Sim) {
        let (body, h) = (&sim.player.body, PLAY_RATE.dt());
        let (middle, vel) = (body.pos.x + BODY_CENTRE_X, body.vel.x);
        let fell = std::mem::replace(&mut self.fell, if body.on_floor { 0.0 } else { body.vel.y.max(0.0) });
        let thud = if body.on_floor { (fell - SOFT_LANDING).max(0.0) * THUD } else { 0.0 };
        let passing = PUSH * vel * vel.abs();
        if (thud > 0.0 || vel.abs() > 60.0) && !sim.player.wet().under && sim.player.loaded().is_none() {
            let reach = if thud > 0.0 { THUD_REACH } else { REACH } * 1.8;
            let tile = |v: f64| (v / TILE).floor() as i32;
            for y in tile(body.pos.y - 20.0) + 1..=tile(body.pos.y + UNDER * 1.5) {
                let low = (-((y as f64 * TILE - body.pos.y).max(0.0) / UNDER).powi(2)).exp();
                for x in tile(middle - reach)..=tile(middle + reach) {
                    let off = (x as f64 + 0.5) * TILE - middle;
                    let near = |reach: f64| (-(off / reach).powi(2)).exp();
                    let by = passing * near(REACH) * h + thud * near(THUD_REACH) * (off / 20.0).clamp(-1.0, 1.0);
                    if (by * low).abs() > 0.05 && sim.level.is_floor(x, y) {
                        self.push((x, y), by * low);
                    }
                }
            }
        }
        self.step();
    }

    fn step(&mut self) {
        let h = PLAY_RATE.dt();
        self.stirred.retain_mut(|p| {
            p.was = p.over;
            p.going -= (p.going * 2.0 * SETTLES + p.over * PACE) * PACE * h;
            p.over += p.going * h;
            p.over.abs() > STILL.0 || p.going.abs() > STILL.1
        });
    }

    /// Moves the wind on by `dt` seconds.
    pub fn animate(&mut self, _sim: &Sim, _at: V2, dt: f32) {
        self.time += dt.max(0.0) as f64;
    }

    /// Draws everything that stands about, `t` of the way from the last tick to this one.
    pub fn draw(&self, v: &mut View, stands: &[Stand], t: f64) {
        for s in stands {
            if s.give == 0.0 {
                s.draw(v, 0.0, 0.0);
                continue;
            }
            let pushed = self.stirred.iter().find(|p| p.tile == s.tile).map_or(0.0, |p| p.was + (p.over - p.was) * t);
            let (over, lift) = s.bend(pushed, self.time);
            s.draw(v, over, lift);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::art::ART;
    use crate::engine::canvas::Canvas;
    use crate::engine::audio::Audio;
    use crate::engine::gfx::Quad;
    use crate::engine::input::{Bindings, Hands};
    use crate::engine::text::Type;
    use crate::game::play::Play;
    use crate::game::view::Scenery;
    use crate::sim::bot::{Bot, Style};
    use crate::sim::mods::Mods;
    use std::collections::VecDeque;
    use std::sync::Arc;
    use std::time::Duration;

    fn drawn(p: &Plants, stands: &[Stand], t: f64) -> Vec<Quad> {
        let (mut canvas, mut text) = (Canvas::default(), Type::default());
        canvas.in_world(true);
        p.draw(&mut View { canvas: &mut canvas, text: &mut text, art: &ART, corner: (-1e5, -1e5), span: (1e6, 1e6), far: (0.0, 0.0) }, stands, t);
        canvas.quads
    }

    /// All there is to a quad.
    type Key = ([f32; 2], [f32; 2], [f32; 2], [u16; 4], [u8; 4], u32);

    fn key(q: &Quad) -> Key {
        (q.centre, q.right, q.down, q.uv, q.colour, q.kind)
    }

    /// Flat ground with plenty on it, and a wind over some of it.
    fn meadow(more: &str, script: &str) -> Arc<Level> {
        let text = format!("name T\nbiome pinelight\nsize 90 30\nspawn 5 20\ngoal 85 20\nrock 0 20 90 10\nscatter 3 2\n{more}\n[fast]\n{script}");
        Arc::new(Level::parse("99", &text).unwrap())
    }

    /// Plays a script. `look` sees every tick.
    fn film(level: &Arc<Level>, ticks: u32, mut look: impl FnMut(&Plants, &Sim)) -> Plants {
        let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
        let (mut bot, mut plants) = (Bot::new(level, Style::Fast), Plants::default());
        for _ in 0..ticks {
            sim.step(&bot.play());
            bot.watch(&sim);
            plants.feel(&sim);
            look(&plants, &sim);
        }
        plants
    }

    /// In every level, all that stands there is drawn once, in its old place and its old order, and as one picture each.
    #[test]
    fn while_nothing_moves_all_is_as_it_ever_was() {
        let (mut soft, mut all) = (0, 0);
        for level in crate::game::every_level() {
            let s = Scenery::new(&level, &ART);
            let calm: Vec<Stand> = s.stands.into_iter().map(|s| Stand { wind: None, ..s }).collect();
            let old: Vec<_> = s.quads[s.props.start as usize..s.props.end as usize].iter().map(key).collect();
            assert_eq!(drawn(&Plants::default(), &calm, 1.0).iter().map(key).collect::<Vec<_>>(), old, "level {}", level.id);
            (soft, all) = (soft + calm.iter().filter(|s| s.give > 0.0).count(), all + calm.len());
        }
        println!("{soft} of {all} are soft");
        assert!(soft * 2 > all && soft < all);
    }

    #[test]
    fn they_lean_the_way_somebody_went_and_settle() {
        let most = |script: &str| {
            let level = meadow("rock 24 16 6 2", script);
            let (mut on, mut back) = (0.0f64, 0.0f64);
            let plants = film(&level, 2000, |p, _| {
                for p in p.stirred.iter().filter(|p| p.tile.0 > 40 && p.tile.0 < 46) {
                    (on, back) = (on.max(p.over), back.min(p.over));
                }
            });
            (on, back, plants)
        };
        let (run, back, plants) = most("right\nuntil x>=50\nstop");
        assert!(run > 7.0 && back < -run * 0.3, "over to {run} and back to {back}");
        assert!(plants.stirred.is_empty(), "{:?}", plants.stirred);
        let (launch, _, _) = most("right\nuntil x>=24\nceiling\nuntil x>=60\nstop");
        assert!(launch > run * 1.4, "{launch} after a launch and {run} after a run");
        let (left, _, _) = most("wait 200");
        assert_eq!(left, 0.0);
    }

    #[test]
    fn the_wind_shows_where_it_blows() {
        for (blow, way) in [("right", 1.0), ("left", -1.0)] {
            let level = meadow(&format!("wind 30 10 20 10 {blow} 1.6"), "wait 1");
            let s = Scenery::new(&level, &ART);
            let mut inside = 0;
            for n in 0..200 {
                for p in s.stands.iter().filter(|s| s.give > 0.0) {
                    let (over, lift) = p.bend(0.0, n as f64 * 0.037);
                    if (30..50).contains(&p.tile.0) {
                        assert!(over * way > 1.0 && over.abs() < p.picture.h() * 0.5 && lift <= 0.0, "{over} at {:?}", p.tile);
                        inside += 1;
                    } else {
                        assert_eq!((over, lift), (0.0, 0.0), "no wind at {:?}", p.tile);
                    }
                }
            }
            assert!(inside > 600, "{inside}");
        }
        let level = meadow("wind 30 10 20 10 up 0.3", "wait 1");
        let s = Scenery::new(&level, &ART);
        let rises = s.stands.iter().filter(|s| s.give > 0.9 && s.wind.is_some());
        assert!(rises.clone().count() > 3 && rises.into_iter().all(|s| (0..90).all(|n| s.bend(0.0, n as f64 * 0.05).1 > 1.0)), "rising air lifts them");
    }

    /// The game plays the same ticks however fast it draws, and all of this goes by the tick.
    #[test]
    fn they_are_the_same_at_any_frame_rate() {
        let text = "name T\nbiome pinelight\nsize 90 30\nspawn 5 20\ngoal 85 4\nrock 0 20 90 10\nrock 12 16 5 2\nspring 26 20 5\nrock 50 8 10 12\nkicker 49 17 left 3\nscatter 3 2\n[fast]\nright\nuntil x>=12\nceiling\nwait 900";
        let level = Arc::new(Level::parse("99", text).unwrap());
        let shots = |frames: u32| {
            let start = std::time::Instant::now();
            let mut p = Play::new(level.clone(), 0, 5, Mods::default(), start);
            p.autoplay(Style::Fast);
            let (mut hands, mut audio, mut shots) = (Hands::default(), Audio::silent(), Vec::new());
            // So many frames to a twelfth of a second, which is twenty ticks.
            for n in 1..=frames * 12 * 8 {
                let now = start + Duration::from_secs_f64(n as f64 / (12 * frames) as f64 + 0.0003);
                p.advance(now, &mut VecDeque::new(), &mut hands, &Bindings::default(), &mut audio);
                p.animate(1.0 / (12 * frames) as f32, 0.0, p.between(now));
                if n % frames == 0 {
                    let plants = &p.lively.plants;
                    shots.push((p.sim.ticks, format!("{:?} {:?}", p.lively.springs, plants.stirred), format!("{:?}", p.lively.ground), plants.time));
                }
            }
            shots
        };
        let fine = shots(20);
        assert!(fine.iter().any(|s| s.1.contains("gives: 0, hard: 1")) && fine.iter().any(|s| s.2.contains("Bit {")), "there is something to compare");
        for frames in [1, 2, 5, 12] {
            for (a, b) in fine.iter().zip(&shots(frames)) {
                assert_eq!((a.0, &a.1, &a.2), (b.0, &b.1, &b.2), "{} frames a second", frames * 12);
                assert!((a.3 - b.3).abs() < 1e-3, "the wind blows alike");
            }
        }
    }

    /// A plant that leans has every row it had, its foot where it was, and no hole in it.
    #[test]
    fn a_plant_that_leans_stays_in_one_piece() {
        let level = meadow("", "wait 1");
        let s = Scenery::new(&level, &ART);
        for stand in s.stands.iter().filter(|s| s.give > 0.0) {
            for (over, lift) in [(3.0, 0.0), (-17.0, -4.0), (9.0, 5.0), (0.0, 7.0), (22.0, -9.0)] {
                let (mut canvas, mut text) = (Canvas::default(), Type::default());
                stand.draw(&mut View { canvas: &mut canvas, text: &mut text, art: &ART, corner: (-1e5, -1e5), span: (1e6, 1e6), far: (0.0, 0.0) }, over, lift);
                let spans: Vec<(f32, f32)> = canvas.quads.iter().map(|q| (q.centre[1] - q.down[1], q.centre[1] + q.down[1])).collect();
                assert!(spans.windows(2).all(|w| w[0].1 == w[1].0), "{spans:?}");
                assert_eq!(spans.last().unwrap().1, stand.area.y + stand.area.h, "its foot");
                assert!(canvas.quads.len() < 24);
                assert!(canvas.quads.iter().all(|q| (q.centre[0] - q.right[0].abs() - stand.area.x.min(stand.area.x + stand.area.w)) % DOT == 0.0), "whole art pixels");
            }
        }
    }

    #[test]
    fn nothing_can_upset_them() {
        let (mut plants, mut roll) = (Plants::default(), 5);
        for n in 0..5000 {
            plants.push((n % 90, 20), (crate::chance::roll(&mut roll) as f64 - 0.5) * 4000.0);
            plants.step();
            assert!(plants.stirred.len() <= MOST && plants.stirred.iter().all(|p| p.over.abs() < 900.0), "{:?}", plants.stirred);
        }
        for _ in 0..1000 {
            plants.step();
        }
        assert!(plants.stirred.is_empty());
        let level = meadow("", "wait 1");
        for s in Scenery::new(&level, &ART).stands {
            assert!(s.bend(1e9, 3.0).0 <= FARTHEST as f32 && s.bend(-1e9, 1e7).0 >= -FARTHEST as f32);
        }
    }
}
