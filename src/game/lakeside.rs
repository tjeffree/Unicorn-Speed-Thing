//! The Wide Water: six levels on water, open to whoever has finished the story. This is their page, where each of them floats
//! on a lake of its own accord.

use super::app::{Do, Page, TRIAL_HP};
use super::biome::BIOMES;
use super::menu::PALE;
use super::pages::{Chapter, Sheet, backdrop_of, foot, result};
use super::save::{Medal, Records, Which, clock, long_clock};
use super::view::GOLD;
use super::water::{SIDE, alike};
use crate::engine::canvas::{Area, Body, Canvas, Colour, WATER_LEVEL};
use crate::engine::gfx::SCREEN;
use crate::engine::text::{Align, Face, Style};
use crate::sim::level::Level;
use std::sync::Arc;

pub const NAME: &str = "The Wide Water";
pub const COLOUR: Colour = Colour::hex(0x7FDCF2);
/// So many can be played from the start, and every one that is finished opens another.
const AT_FIRST: usize = 2;
/// The place of the page: its number in [`BIOMES`], and where the surface is.
pub const PLACE: usize = 6;
const SURFACE: f32 = 620.0;
const CARD: (f32, f32) = (286.0, 148.0);
const LOCKED: Colour = Colour::hex(0x8294A6);

/// How many of them can be played.
pub fn open(lakes: &[Arc<Level>], records: &Records) -> usize {
    (AT_FIRST + records.finished(lakes)).min(lakes.len())
}

/// A level's number in the chapter, from one.
fn place(id: &str) -> Option<usize> {
    id.strip_prefix('w')?.parse::<usize>().ok().filter(|n| *n > 0)
}

/// The chapter and its colour, if a level is one of it.
pub fn part(id: &str) -> Option<(&'static str, Colour)> {
    place(id).map(|_| (NAME, COLOUR))
}

/// What a level goes by on screen.
pub fn label(id: &str) -> Option<String> {
    place(id).map(|n| format!("W.{n}"))
}

/// How many art pixels the water is under its level at a place, which is less than nothing on a swell.
fn swell(x: f32, time: f32) -> i32 {
    (3.2 * (x * 0.0041 + time * 0.8).sin() + 2.1 * (x * 0.0093 - time * 1.15).sin() + 0.9 * (x * 0.021 + time * 1.9).sin()).round() as i32
}

/// The lake from one side of the screen to the other, columns of equal height together.
fn water(c: &mut Canvas, time: f32, body: Body) {
    let back = body == Body::Back;
    let columns = (SCREEN.0 / SIDE) as i32;
    let bed = ((SCREEN.1 - SURFACE) / SIDE) as i32;
    // The far edge of it is a little higher, and goes its own way.
    let row = |i: i32| if back { swell(i as f32 * SIDE + 260.0, time * 0.9) - 2 } else { swell(i as f32 * SIDE, time) };
    for (from, to, high) in alike(0, columns, row) {
        let area = Area::new(from as f32 * SIDE, SURFACE + high as f32 * SIDE, (to - from) as f32 * SIDE, (bed - high) as f32 * SIDE);
        c.water(area, [from, WATER_LEVEL + high, to, WATER_LEVEL + bed].map(|v| v as u16), BIOMES[PLACE].water, body, time);
    }
}

/// Nothing but the lake, over whatever is behind it.
pub fn view(c: &mut Canvas, time: f32) {
    water(c, time, Body::Back);
    water(c, time, Body::Front);
}

pub fn page(p: Sheet, s: &Chapter) {
    backdrop_of(p, BIOMES[PLACE].key, 0.18);
    p.text.line(p.canvas, NAME, 60.0, 30.0, Align::Left, Style::new(56.0, COLOUR).outlined(3.0));
    let open = open(s.levels, s.records);
    let done = s.records.finished(s.levels);
    let said = if done == s.levels.len() {
        "You have crossed it all".to_string()
    } else if open < s.levels.len() {
        "Finish a level to open another".into()
    } else {
        format!("{done} of {} levels finished", s.levels.len())
    };
    p.text.line(p.canvas, &said, SCREEN.0 - 60.0, 52.0, Align::Right, Style::new(24.0, PALE).face(Face::Strong).outlined(2.0));
    water(p.canvas, s.time, Body::Back);
    let gap = (SCREEN.0 - 120.0 - CARD.0 * s.levels.len() as f32) / (s.levels.len().max(2) - 1) as f32;
    for i in 0..s.levels.len() {
        let x = 60.0 + i as f32 * (CARD.0 + gap);
        // Each goes up and down with the water it is on. Every other one is further out.
        let out = if i % 2 == 0 { 0.0 } else { -14.0 };
        let y = SURFACE + out + swell(x + CARD.0 / 2.0, s.time) as f32 * SIDE - CARD.1 + 22.0;
        level(p, s, i, Area::new(x, y, CARD.0, CARD.1), i < open);
    }
    water(p.canvas, s.time, Body::Front);

    let y = 960.0;
    let mut list = vec![("Back", 180.0, Do::Open(Page::More))];
    if open >= s.levels.len() {
        list.push(("All the Way Across", 380.0, Do::Whole(Which::Lake)));
        if s.runs.lake.is_some() {
            list.push(("Carry on", 260.0, Do::Again(Which::Lake)));
        }
    }
    foot(p, 60.0, y, &list);
    if let Some(d) = s.runs.best(TRIAL_HP, s.levels) {
        let style = Style::new(24.0, GOLD).outlined(2.0).even();
        p.text.line(p.canvas, &format!("Best run all the way across  {}", long_clock(d.ticks)), SCREEN.0 - 60.0, y + 14.0, Align::Right, style);
    }
}

fn level(p: Sheet, s: &Chapter, i: usize, a: Area, there: bool) {
    if !there {
        p.canvas.fill(a, Colour(0.07, 0.13, 0.20, 0.80));
        p.label(a, "?", Style::new(40.0, LOCKED));
        return;
    }
    let level = &s.levels[i];
    p.frame(a, Do::Trial(s.first + i), false);
    let best = s.records.best(&level.id);
    let medals = &s.medals[&level.id];
    let medal = best.and_then(|t| medals.won(t));
    let row = |y: f32, h: f32| Area::new(a.x, a.y + y, a.w, h);
    p.label(row(10.0, 34.0), &level.name, Style::new(20.0, Colour::WHITE));
    p.label(row(48.0, 30.0), &result(best, medal), Style::new(18.0, Medal::colour(medal)).outlined(2.0).even());
    if let Some(m) = medals.next(best) {
        p.label(row(80.0, 26.0), &format!("{}  {}", m.name(), clock(medals.time(m))), Style::new(15.0, PALE).even());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_are_known_by_their_numbers() {
        assert_eq!(["w01", "w06"].map(|i| label(i).unwrap()), ["W.1", "W.6"]);
        assert_eq!(["01", "c01", "s01", "w00", "water", "w"].map(label), [const { None }; 6]);
    }

    #[test]
    fn every_one_that_is_finished_opens_another() {
        let lake = |n: usize| {
            let mut l = Level::default();
            l.id = format!("w{n:02}");
            Arc::new(l)
        };
        let lakes: Vec<Arc<Level>> = (1..=6).map(lake).collect();
        let mut r = Records::default();
        assert_eq!(open(&lakes, &r), 2);
        let mut finish = |n: usize| {
            r.submit(&format!("w{n:02}"), 1000);
            open(&lakes, &r)
        };
        assert_eq!([2, 2, 1, 3, 4, 5, 6].map(&mut finish), [3, 3, 4, 5, 6, 6, 6]);
    }

    /// No card ever goes out of the water or under it, whatever the swell.
    #[test]
    fn they_all_float() {
        for t in 0..2000 {
            for x in (0..1920).step_by(64) {
                assert!(swell(x as f32, t as f32 * 0.05).abs() <= 6);
            }
        }
    }
}
