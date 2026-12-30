//! The end of a story run: the whole of it again, from far away and very fast.
//!
//! All the levels stand side by side as one long world, and the star of each is joined to the start
//! of the next by a rainbow. The unicorn goes exactly where the player went, with their failed
//! attempts running alongside. Then comes a map of the lot, every route drawing itself at once.

use super::biome::{self, BIOMES};
use super::build::plan::is_own;
use super::save::long_clock;
use super::tail::hue;
use super::trace::{Attempt, Take, Trace};
use super::view::{GOLD, INK, MIDDLE, Scenery, backdrop, insides, unicorn};
use crate::engine::art::Art;
use crate::engine::audio::Audio;
use crate::engine::canvas::{Area, Canvas, Colour};
use crate::engine::gfx::{Camera, Quad, SCREEN};
use crate::engine::text::{Align, Style, Type};
use crate::sim::bot::{Bot, Style as BotStyle};
use crate::sim::level::{Level, Material};
use crate::sim::mods::Mods;
use crate::sim::player::Pose;
use crate::sim::{Controls, Outcome, PLAY_RATE};
use std::ops::Range;
use std::sync::Arc;

const TILE: f32 = 64.0;

/// Seconds spent moving back from the unicorn before it sets off.
const INTRO: f32 = 1.5;
/// Seconds a level of ordinary length takes: the first, and the last. Each is quicker than the one
/// before.
const PACE: (f32, f32) = (2.2, 0.95);
/// The most pictures that can be put side by side, which is about 120 MB of them. The story has an eighth of that. Players
/// may make levels as big and as full as they like, and a hundred of those are more than a graphics card will take.
const MOST_PICTURES: usize = 3_000_000;
/// The most rows there are on the map. The story has one to a biome.
const MOST_ROWS: usize = 7;
/// Seconds from a star to the next level, when that is close by. A long way takes longer.
const FLIGHT: f32 = 0.30;
const CLOSE: f32 = 1800.0;
/// Seconds after the last star before the map.
const OUT: f32 = 1.1;
const FADE: f32 = 0.35;
const MAP_RUN: f32 = 5.0;
const MAP_HOLD: f32 = 4.0;

const NEAR: f32 = 0.85;
const FAR: f32 = 0.27;
const FARTHEST: f32 = 0.15;
/// The unicorn is never drawn smaller than this on screen, or it would be lost.
const SMALLEST: f32 = 54.0;
const TRAIL: f32 = 58.0;

/// Standing still for longer than this is skipped.
const PATIENCE: f32 = 0.4;
/// Camera positions worked out for each second.
const CAMERA_RATE: f32 = 60.0;
/// Seconds either side that the camera's movement is smoothed over, three times.
const SMOOTH: f32 = 0.22;

/// The star's sound climbs through these as each biome goes by, in semitones.
const NOTES: [f32; 6] = [0.0, 2.0, 4.0, 7.0, 9.0, 12.0];

type Spot = (f32, f32);

fn between(a: Spot, b: Spot, t: f32) -> Spot {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// From 0 to 1, starting and ending gently.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Debug, Clone, Copy)]
struct Mark {
    /// Seconds from the start, not counting long waits.
    at: f32,
    /// The middle of the unicorn, in the outro's world.
    spot: Spot,
    pose: Pose,
    left: bool,
    blinked: bool,
}

/// An attempt, placed in the outro's world.
struct Path {
    marks: Vec<Mark>,
    /// The marks that matter to its shape.
    shape: Vec<usize>,
    died: bool,
}

impl Path {
    fn new(trace: &Trace, at: Spot, slack: f32) -> Option<Self> {
        let mut marks: Vec<Mark> = Vec::with_capacity(trace.points.len());
        let (mut time, mut tick, mut still) = (0.0, 0, 0.0);
        for p in &trace.points {
            let spot = (p.x + MIDDLE.0 + at.0, p.y + MIDDLE.1 + at.1);
            let dt = (p.tick - tick) as f32 / PLAY_RATE.hz() as f32;
            tick = p.tick;
            let moved = marks.last().is_none_or(|m| (spot.0 - m.spot.0).hypot(spot.1 - m.spot.1) > 30.0 * dt);
            if moved {
                still = 0.0;
                time += dt;
            } else {
                time += dt.min(f32::max(PATIENCE - still, 0.0));
                still += dt;
            }
            marks.push(Mark { at: time, spot, pose: p.pose, left: p.left, blinked: p.blinked });
        }
        let shape = shape(&marks, slack);
        (marks.len() > 1).then_some(Self { marks, shape, died: trace.died })
    }

    fn first(&self) -> Mark {
        self.marks[0]
    }

    fn last(&self) -> Mark {
        self.marks[self.marks.len() - 1]
    }

    /// Where it is at a time, and the last mark it has passed.
    fn at(&self, time: f32) -> (Mark, usize) {
        let i = self.marks.partition_point(|m| m.at <= time).saturating_sub(1);
        let m = self.marks[i];
        match self.marks.get(i + 1) {
            Some(n) if !n.blinked && n.at > m.at => {
                (Mark { spot: between(m.spot, n.spot, ((time - m.at) / (n.at - m.at)).clamp(0.0, 1.0)), ..m }, i)
            }
            _ => (m, i),
        }
    }

    /// The line behind it at a time, as straight pieces, and whether each one was a blink.
    fn trail(&self, time: f32, mut piece: impl FnMut(Spot, Spot, bool)) {
        let (head, passed) = self.at(time);
        let mut from = self.first().spot;
        for i in self.shape.iter().skip(1) {
            let m = self.marks[*i];
            if *i > passed {
                return piece(from, head.spot, false);
            }
            piece(from, m.spot, m.blinked);
            from = m.spot;
        }
    }
}

/// Leaves out every mark that is within `slack` of the line between its neighbours.
fn shape(marks: &[Mark], slack: f32) -> Vec<usize> {
    if marks.is_empty() {
        return Vec::new();
    }
    let mut keep = vec![false; marks.len()];
    let mut ends = vec![0, marks.len() - 1];
    // A blink is a jump from one place to another, so both of its ends stay.
    ends.extend(marks.iter().enumerate().filter(|m| m.1.blinked && m.0 > 0).flat_map(|m| [m.0 - 1, m.0]));
    ends.sort_unstable();
    ends.iter().for_each(|i| keep[*i] = true);
    let mut todo: Vec<(usize, usize)> = ends.windows(2).map(|w| (w[0], w[1])).collect();
    while let Some((a, b)) = todo.pop() {
        let (from, to) = (marks[a].spot, marks[b].spot);
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let along = (dx * dx + dy * dy).max(1e-6);
        let away = |i: usize| {
            let (x, y) = (marks[i].spot.0 - from.0, marks[i].spot.1 - from.1);
            let t = ((x * dx + y * dy) / along).clamp(0.0, 1.0);
            (x - dx * t).hypot(y - dy * t)
        };
        let furthest = (a + 1..b).map(|i| (away(i), i)).max_by(|p, q| p.0.total_cmp(&q.0));
        if let Some((far, i)) = furthest
            && far > slack
        {
            keep[i] = true;
            todo.extend([(a, i), (i, b)]);
        }
    }
    (0..marks.len()).filter(|i| keep[*i]).collect()
}

/// One level's part of the show.
struct Leg {
    level: Arc<Level>,
    biome: usize,
    at: Spot,
    scenery: Scenery,
    run: Path,
    failed: Vec<Path>,
    tries: u32,
    /// Ticks of the finished attempt, of everything, and of everything before this level.
    split: u64,
    ticks: u64,
    before: u64,
    /// When it is on, in seconds.
    starts: f32,
    lasts: f32,
    /// How long the leap to the next level takes.
    flies: f32,
}

impl Leg {
    fn ends(&self) -> f32 {
        self.starts + self.lasts
    }

    /// The run's own time at a moment of the show.
    fn time(&self, t: f32) -> f32 {
        (t - self.starts) / self.lasts * self.run.last().at
    }

    /// How long ago, in seconds of the show, a failed attempt ended; negative if it is still going.
    fn since(&self, f: &Path, t: f32) -> f32 {
        (self.time(t) - f.last().at) * self.lasts / self.run.last().at
    }

    fn right(&self) -> f32 {
        self.at.0 + self.level.w as f32 * TILE
    }

    /// The run's total so far, in ticks.
    fn total(&self, t: f32) -> u64 {
        let part = ((t - self.starts) / self.lasts).clamp(0.0, 1.0) as f64;
        self.before + (self.ticks as f64 * part).round() as u64
    }
}

/// A biome on the map, or a few of the player's own levels.
struct Row {
    name: String,
    legs: Range<usize>,
    band: Area,
    scale: f32,
    /// Where the world's own corner would be on the map.
    from: Spot,
}

impl Row {
    fn place(&self, p: Spot) -> Spot {
        (self.from.0 + p.0 * self.scale, self.from.1 + p.1 * self.scale)
    }
}

/// Whether there is likely to be room to show all of these levels at once. A tile is a picture, and so is every tile of
/// whatever comes in rows.
pub fn fits<'a>(levels: impl Iterator<Item = &'a Arc<Level>>) -> bool {
    let pictures = |l: &Level| {
        let rows = l.brambles.iter().map(|b| b.2).chain(l.anemones.iter().map(|a| a.2)).chain(l.crumbles.iter().map(|c| c.2)).chain(l.chimes.iter().map(|c| c.2));
        l.w as usize * l.h as usize + rows.map(|n| n.max(0) as usize).sum::<usize>()
    };
    // Half of it is for all that is not counted here, and for the map.
    levels.map(|l| pictures(l)).sum::<usize>() <= MOST_PICTURES / 2
}

pub struct Outro {
    legs: Vec<Leg>,
    /// Where to look, `CAMERA_RATE` times a second.
    track: Vec<Spot>,
    rows: Vec<Row>,
    map: Range<u32>,
    /// To be uploaded before drawing.
    pub quads: Vec<Quad>,
    t: f32,
    /// How long is left to press again and skip the rest.
    asked: f32,
}

impl Outro {
    /// Nothing, if there is nothing to show, or far too much.
    pub fn new(tape: &[Take], levels: &[Arc<Level>], art: &Art, text: &mut Type) -> Option<Self> {
        if !fits(tape.iter().filter_map(|t| levels.get(t.level))) {
            return None;
        }
        let mut quads = Vec::new();
        let mut legs: Vec<Leg> = Vec::new();
        for take in tape {
            let level = levels.get(take.level)?.clone();
            // Walk straight out of one level and into the next.
            let at = legs.last().map_or((0.0, 0.0), |l| (l.right(), l.at.1 + (l.level.goal.1 - level.spawn.1) as f32 * TILE));
            let Some(run) = Path::new(&take.run.trace, at, 5.0) else { continue };
            let mut scenery = Scenery::from_afar(&level, art, text, at, quads.len() as u32);
            quads.append(&mut scenery.quads);
            // Whatever they are made of, it has to go to the graphics card in one piece.
            if quads.len() > MOST_PICTURES {
                return None;
            }
            legs.push(Leg {
                biome: biome::of(&level),
                level,
                at,
                scenery,
                run,
                failed: take.failed.iter().filter_map(|t| Path::new(&t.trace, at, 10.0)).collect(),
                tries: take.tries,
                split: take.split as u64,
                ticks: take.ticks,
                before: legs.last().map_or(0, |l| l.before + l.ticks),
                starts: 0.0,
                lasts: 0.0,
                flies: FLIGHT,
            });
        }
        if legs.is_empty() {
            return None;
        }
        time_them(&mut legs);
        let track = track(&legs);
        let first = quads.len() as u32;
        let rows = draw_map(&legs, art, &mut quads);
        let map = first..quads.len() as u32;
        Some(Self { legs, track, rows, map, quads, t: 0.0, asked: 0.0 })
    }

    fn map_starts(&self) -> f32 {
        self.legs.last().map_or(0.0, Leg::ends) + OUT
    }

    pub fn lasts(&self) -> f32 {
        self.map_starts() + FADE + MAP_RUN + MAP_HOLD
    }

    /// Someone pressed something. Returns whether they have now asked twice to skip the rest.
    pub fn press(&mut self) -> bool {
        // Whatever finished the last level may still be being pressed.
        if self.t < 0.8 {
            return false;
        }
        let sure = self.asked > 0.0;
        self.asked = 2.5;
        sure
    }

    /// Returns whether it is over.
    pub fn advance(&mut self, dt: f32, audio: &Audio) -> bool {
        let was = self.t;
        self.t += dt;
        self.asked -= dt;
        let now = |at: f32| was < at && at <= self.t;
        for row in &self.rows {
            for (i, leg) in self.legs[row.legs.clone()].iter().enumerate() {
                if now(leg.ends()) {
                    audio.play_home("sfx_goal", NOTES[i % NOTES.len()]);
                }
            }
        }
        if now(self.map_starts() + FADE + MAP_RUN) {
            audio.play_home("sfx_medal", 0.0);
        }
        self.t >= self.lasts()
    }

    pub fn draw(&self, canvas: &mut Canvas, text: &mut Type, art: &Art) -> Camera {
        let into_map = self.t - self.map_starts();
        let camera = if into_map < 0.0 {
            self.draw_world(canvas, text, art)
        } else {
            self.draw_map(canvas, text, art, into_map - FADE);
            Camera::default()
        };
        canvas.in_world(false);
        let dark = [(1.0 + into_map / FADE).min(1.0 - into_map / FADE), 1.0 + (self.t - self.lasts()) / FADE];
        let dark = dark.into_iter().fold(0.0, f32::max);
        if dark > 0.0 {
            canvas.fill(Area::new(0.0, 0.0, SCREEN.0, SCREEN.1), INK.fade(dark.min(1.0)));
        }
        if self.asked > 0.0 {
            let style = Style::new(22.0, Colour::WHITE.fade((self.asked / 0.4).min(1.0))).outlined(2.0);
            text.line(canvas, "Press again to skip", SCREEN.0 - 48.0, SCREEN.1 - 60.0, Align::Right, style);
        }
        camera
    }

    // ------------------------------------------------------------ the chase

    fn zoom(&self, t: f32) -> f32 {
        // Even steps of zoom look even when each is a multiple of the last.
        let to = |a: f32, b: f32, t: f32| a * (b / a).powf(ease(t));
        let end = self.legs.last().map_or(0.0, Leg::ends);
        if t < end { to(NEAR, FAR, (t - 0.4) / (INTRO + 0.5)) } else { to(FAR, FARTHEST, (t - end) / (OUT + FADE)) }
    }

    fn camera(&self, t: f32) -> Camera {
        let at = (t * CAMERA_RATE).clamp(0.0, (self.track.len() - 1) as f32);
        let i = at as usize;
        let c = between(self.track[i], self.track[(i + 1).min(self.track.len() - 1)], at.fract());
        let zoom = self.zoom(t);
        let half = (SCREEN.0 * 0.5 / zoom, SCREEN.1 * 0.5 / zoom);
        // There is nothing to see past either end of the world.
        let end = self.legs.last().map_or(0.0, Leg::right);
        let x = c.0.min(end - half.0).max(half.0);
        // Sky is more to look at than the inside of the ground.
        let up = SCREEN.1 * 0.09 / zoom * ((NEAR / zoom).ln() / (NEAR / FAR).ln()).min(1.0);
        Camera { x: x - half.0, y: c.1 - half.1 - up, zoom, sepia: 0.0 }
    }

    fn draw_world(&self, canvas: &mut Canvas, text: &mut Type, art: &Art) -> Camera {
        let t = self.t;
        let camera = self.camera(t);
        let (left, right) = (camera.x, camera.x + SCREEN.0 / camera.zoom);
        let now = self.leg_at(t);
        let leg = &self.legs[now];

        canvas.in_world(false);
        let corner = (camera.x * camera.zoom, 500.0 + camera.y * 0.04);
        let into = ((t - leg.starts) / 0.6).clamp(0.0, 1.0);
        let changed = now > 0 && self.legs[now - 1].biome != leg.biome;
        if changed && into < 1.0 {
            backdrop(canvas, art, BIOMES[self.legs[now - 1].biome].key, corner, 1.0);
        }
        backdrop(canvas, art, BIOMES[leg.biome].key, corner, if changed { into } else { 1.0 });

        canvas.in_world(true);
        let seen = |l: &&Leg| l.at.0 < right && l.right() > left;
        for l in self.legs.iter().filter(seen) {
            canvas.fixed(l.scenery.props.clone());
        }
        for l in self.legs.iter().filter(seen) {
            canvas.fixed(l.scenery.tiles(left - l.at.0, right - l.at.0));
            canvas.fixed(l.scenery.things.clone());
        }

        let thin = 3.2 / camera.zoom;
        let on = |a: Spot, b: Spot| a.0.min(b.0) < right + 200.0 && a.0.max(b.0) > left - 200.0;
        for (i, l) in self.legs.iter().enumerate().take(now + 1).filter(|l| l.1.at.0 < right + 9000.0 && l.1.right() > left - 9000.0) {
            for f in &l.failed {
                f.trail(l.time(t), |a, b, blinked| {
                    if on(a, b) {
                        canvas.stroke(a, b, thin, Colour::WHITE.fade(if blinked { 0.2 } else { 0.5 }));
                    }
                });
            }
            self.flight(i, t, |a, b| canvas.rainbow(a, b, TRAIL, 0.75));
            l.run.trail(l.time(t), |a, b, blinked| {
                if on(a, b) {
                    if blinked { canvas.stroke(a, b, thin * 1.5, Colour::WHITE.fade(0.7)) } else { canvas.rainbow(a, b, TRAIL, 1.0) }
                }
            });
        }
        let size = (SMALLEST / camera.zoom).max(TILE);
        for l in self.legs.iter().take(now + 1).filter(seen) {
            for f in &l.failed {
                let over = l.since(f, t);
                if over < 0.0 {
                    put(canvas, art, &f.at(l.time(t)).0, t, size * 0.85, 0.65);
                } else if f.died {
                    // It lands with a bump and stays.
                    let big = 1.0 + (1.0 - over / 0.2).max(0.0) * 1.2;
                    cross(canvas, f.last().spot, 13.0 / camera.zoom * big, 5.0 / camera.zoom);
                }
            }
        }
        put(canvas, art, &self.runner(t), t, size, 1.0);

        canvas.in_world(false);
        self.captions(canvas, text, leg, t);
        camera
    }

    fn captions(&self, canvas: &mut Canvas, text: &mut Type, leg: &Leg, t: f32) {
        let clock = Style::new(58.0, Colour::WHITE).outlined(3.5).even();
        text.line(canvas, &long_clock(leg.total(t)), SCREEN.0 / 2.0, 34.0, Align::Centre, clock);
        let hello = 1.0 - ((t - INTRO) / 0.6).clamp(0.0, 1.0);
        if hello > 0.0 {
            let style = Style::new(40.0, Colour::WHITE.fade(hello)).outlined(3.0);
            text.line(canvas, "And now, all of it again. Faster.", SCREEN.0 / 2.0, 180.0, Align::Centre, style);
        }
        let name = super::carnival::title(&leg.level, "  ");
        text.line(canvas, &name, 48.0, SCREEN.1 - 132.0, Align::Left, Style::new(40.0, BIOMES[leg.biome].accent).outlined(3.0));
        let split = Style::new(28.0, Colour::WHITE).outlined(2.5).even();
        let wide = text.line(canvas, &long_clock(leg.split), 48.0, SCREEN.1 - 76.0, Align::Left, split);
        let (tries, colour) = match leg.tries {
            0 | 1 => ("first try".into(), GOLD),
            n => (format!("{n} tries"), Colour::WHITE.fade(0.8)),
        };
        text.line(canvas, &tries, 48.0 + wide + 28.0, SCREEN.1 - 76.0, Align::Left, Style::new(28.0, colour).outlined(2.5));
    }

    /// The last leg to have started.
    fn leg_at(&self, t: f32) -> usize {
        self.legs.partition_point(|l| l.starts <= t).saturating_sub(1)
    }

    fn runner(&self, t: f32) -> Mark {
        runner(&self.legs, self.leg_at(t), t)
    }

    /// The rainbow from this level's star to the next level, as far as it has got.
    fn flight(&self, i: usize, t: f32, mut piece: impl FnMut(Spot, Spot)) {
        let Some(next) = self.legs.get(i + 1) else { return };
        let leg = &self.legs[i];
        let (a, b) = (leg.run.last().spot, next.run.first().spot);
        let far = ((t - leg.ends()) / leg.flies).clamp(0.0, 1.0);
        const PIECES: usize = 20;
        let step = far / PIECES as f32;
        for k in 0..if far > 0.0 { PIECES } else { 0 } {
            piece(arc(a, b, k as f32 * step), arc(a, b, (k + 1) as f32 * step));
        }
    }

    // ------------------------------------------------------------ the map

    /// `t` counts from when the routes begin to draw themselves.
    fn draw_map(&self, canvas: &mut Canvas, text: &mut Type, art: &Art, t: f32) {
        canvas.in_world(false);
        canvas.fixed(self.map.clone());
        let done = (t / MAP_RUN).clamp(0.0, 1.0);
        for row in &self.rows {
            let legs = &self.legs[row.legs.clone()];
            let (from, to) = (legs[0].starts, legs[legs.len() - 1].ends());
            let t = from + (to - from) * done;
            let accent = BIOMES[legs[0].biome].accent;
            let begun = || legs.iter().enumerate().filter(|l| l.1.starts <= t);
            // Falls go on below the band; their lines stop at its edge.
            let floor = |p: Spot| (p.0, p.1.min(row.band.y + row.band.h));
            for f in begun().flat_map(|(_, l)| l.failed.iter().map(move |f| (l, f))) {
                let faint = Colour::WHITE.fade(0.3);
                f.1.trail(f.0.time(t), |a, b, _| canvas.stroke(floor(row.place(a)), floor(row.place(b)), 1.6, faint));
            }
            for (_, l) in begun() {
                for f in l.failed.iter().filter(|f| f.died && l.since(f, t) >= 0.0) {
                    let at = row.place(f.last().spot);
                    cross(canvas, (at.0, at.1.min(row.band.y + row.band.h - 6.0)), 4.0, 2.4);
                }
            }
            // All of the dark edge first, or each piece would cut into the one before.
            for edge in [true, false] {
                let mut line = |a: Spot, b: Spot, fade: f32| {
                    let (a, b) = (row.place(a), row.place(b));
                    if edge {
                        return canvas.stroke(a, b, 7.0, INK.fade(0.5 * fade));
                    }
                    let along = ((a.0 + b.0) * 0.5 - row.band.x) / row.band.w;
                    canvas.stroke(a, b, 3.6, hue(along).fade(fade));
                };
                for (i, l) in begun() {
                    if i + 1 < legs.len() {
                        self.flight(row.legs.start + i, t, |a, b| line(a, b, 0.6));
                    }
                    l.run.trail(l.time(t), |a, b, blinked| line(a, b, if blinked { 0.5 } else { 1.0 }));
                }
            }
            let mut head = self.runner(t);
            head.spot = row.place(head.spot);
            put(canvas, art, &head, self.t, 34.0, 1.0);
            let y = row.band.y + 8.0;
            text.line(canvas, &row.name, row.band.x + 14.0, y, Align::Left, Style::new(20.0, accent).outlined(2.5));
            let last = &legs[legs.len() - 1];
            let spent = legs[self.leg_at(t).clamp(row.legs.start, row.legs.end - 1) - row.legs.start].total(t) - legs[0].before;
            let ticks = if done < 1.0 { spent } else { last.before + last.ticks - legs[0].before };
            let style = Style::new(20.0, Colour::WHITE).outlined(2.5).even();
            text.line(canvas, &long_clock(ticks), row.band.x + row.band.w - 14.0, y, Align::Right, style);
        }
        let total = self.legs.last().map_or(0, |l| l.before + l.ticks);
        let shown = if done < 1.0 { (total as f64 * done as f64) as u64 } else { total };
        // The clock lands with a bump.
        let since = t - MAP_RUN;
        let bump = if (0.0..0.25).contains(&since) { 1.0 + 0.18 * (1.0 - since / 0.25) } else { 1.0 };
        let colour = if done < 1.0 { Colour::WHITE } else { GOLD };
        let words = format!("{}  {}", if done < 1.0 { "Your run" } else { "Final time" }, long_clock(shown));
        let size = 46.0 * bump;
        text.line(canvas, &words, SCREEN.0 / 2.0, 50.0 - size * 0.5, Align::Centre, Style::new(size, colour).outlined(3.0).even());
    }
}

/// Gives every level its turn: longer routes get longer, and the pace picks up all the way.
fn time_them(legs: &mut [Leg]) {
    let far = |p: &Path| p.marks.windows(2).map(|w| (w[1].spot.0 - w[0].spot.0).hypot(w[1].spot.1 - w[0].spot.1)).sum::<f32>();
    let lengths: Vec<f32> = legs.iter().map(|l| far(&l.run)).collect();
    let usual = (lengths.iter().sum::<f32>() / lengths.len() as f32).max(1.0);
    let last = (legs.len() - 1).max(1) as f32;
    for i in 1..legs.len() {
        let (a, b) = (legs[i - 1].run.last().spot, legs[i].run.first().spot);
        legs[i - 1].flies = FLIGHT * ((b.0 - a.0).hypot(b.1 - a.1) / CLOSE).sqrt().clamp(1.0, 3.0);
    }
    let mut t = INTRO;
    for (i, (leg, length)) in legs.iter_mut().zip(lengths).enumerate() {
        let pace = PACE.0 * (PACE.1 / PACE.0).powf(i as f32 / last);
        leg.starts = t;
        leg.lasts = pace * (length / usual).sqrt().clamp(0.6, 1.5);
        t = leg.ends() + leg.flies;
    }
}

/// A hop from one place to another.
fn arc(a: Spot, b: Spot, t: f32) -> Spot {
    let (x, y) = between(a, b, t);
    let high = 5.0 * TILE + 0.14 * (b.0 - a.0).hypot(b.1 - a.1);
    (x, y - high * 4.0 * t * (1.0 - t))
}

fn runner(legs: &[Leg], now: usize, t: f32) -> Mark {
    let leg = &legs[now];
    let flown = (t - leg.ends()) / leg.flies;
    match legs.get(now + 1) {
        Some(next) if flown > 0.0 => {
            let (a, b) = (leg.run.last(), next.run.first());
            let pose = if flown < 0.5 { Pose::Jump } else { Pose::Fall };
            Mark { spot: arc(a.spot, b.spot, flown.min(1.0)), pose, left: false, ..a }
        }
        _ => leg.run.at(leg.time(t).max(0.0)).0,
    }
}

/// Follows the unicorn without copying its every twitch.
fn track(legs: &[Leg]) -> Vec<Spot> {
    let end = legs.last().map_or(0.0, Leg::ends) + OUT;
    let mut now = 0;
    let went: Vec<Spot> = (0..=(end * CAMERA_RATE) as usize)
        .map(|i| {
            let t = i as f32 / CAMERA_RATE;
            while legs.get(now + 1).is_some_and(|l| l.starts <= t) {
                now += 1;
            }
            runner(legs, now, t).spot
        })
        .collect();
    let reach = (SMOOTH * CAMERA_RATE) as usize;
    let mut spots = (0..3).fold(went.clone(), |s, _| smooth(&s, reach));
    // However sudden the fall, the unicorn stays in the picture.
    let most = (SCREEN.0 * 0.38 / FAR, SCREEN.1 * 0.26 / FAR);
    for (s, w) in spots.iter_mut().zip(&went) {
        *s = (s.0.clamp(w.0 - most.0, w.0 + most.0), s.1.clamp(w.1 - most.1, w.1 + most.1));
    }
    smooth(&spots, reach / 3)
}

/// Each spot becomes the average of those within `reach` of it.
fn smooth(spots: &[Spot], reach: usize) -> Vec<Spot> {
    let around = |i: usize| {
        let near = &spots[i.saturating_sub(reach)..(i + reach + 1).min(spots.len())];
        let sum = near.iter().fold((0.0f64, 0.0f64), |a, p| (a.0 + p.0 as f64, a.1 + p.1 as f64));
        ((sum.0 / near.len() as f64) as f32, (sum.1 / near.len() as f64) as f32)
    };
    (0..spots.len()).map(around).collect()
}

/// The unicorn, `size` across, keeping its feet (or the horn it hangs by) where they were.
fn put(canvas: &mut Canvas, art: &Art, m: &Mark, time: f32, size: f32, fade: f32) {
    let s = unicorn(art, m.pose, time * 3.0);
    let grown = (size - TILE).max(0.0) * 0.5;
    let y = if m.pose == Pose::Ceiling { m.spot.1 + grown } else { m.spot.1 - grown };
    let a = Area::centred(m.spot.0, y, size, size).facing(m.left);
    if fade < 1.0 { canvas.shape(&s, a, Colour::WHITE.fade(fade)) } else { canvas.sprite(&s, a, Colour::WHITE) }
}

/// Where an attempt ended badly.
fn cross(canvas: &mut Canvas, at: Spot, reach: f32, thick: f32) {
    for (thick, colour) in [(thick * 1.9, INK.fade(0.6)), (thick, Colour::hex(0xFF5C72))] {
        for way in [-1.0, 1.0] {
            canvas.stroke((at.0 - reach, at.1 - reach * way), (at.0 + reach, at.1 + reach * way), thick, colour);
        }
    }
}

/// Draws the ground of the whole world small, a row to a biome, and says where the rows are.
fn draw_map(legs: &[Leg], art: &Art, quads: &mut Vec<Quad>) -> Vec<Row> {
    const TOP: f32 = 104.0;
    const GAP: f32 = 10.0;
    const SIDE: f32 = 40.0;
    let mut end = 0;
    let spans = legs.chunk_by(|a, b| a.biome == b.biome).map(|mine| {
        end += mine.len();
        end - mine.len()..end
    });
    let mut spans: Vec<Range<usize>> = spans.collect();
    if spans.len() > MOST_ROWS {
        // Biomes as they come, one after the other, so they cannot have a row each.
        let each = legs.len().div_ceil(MOST_ROWS);
        spans = (0..legs.len()).step_by(each).map(|a| a..(a + each).min(legs.len())).collect();
    }
    let high = (SCREEN.1 - TOP - 14.0) / spans.len() as f32 - GAP;
    let mut c = Canvas::default();
    c.fill(Area::new(0.0, 0.0, SCREEN.0, SCREEN.1), INK);
    let mut rows = Vec::new();
    for (n, span) in spans.into_iter().enumerate() {
        let mine = &legs[span.clone()];
        let band = Area::new(SIDE, TOP + n as f32 * (high + GAP), SCREEN.0 - 2.0 * SIDE, high);
        let (left, right) = (mine[0].at.0, mine[mine.len() - 1].right());
        // Only what the routes use has to fit: a level's empty sky does not.
        let ys = || mine.iter().flat_map(|l| l.run.marks.iter().map(|m| m.spot.1));
        let (top, bottom) = (ys().fold(f32::MAX, f32::min) - 3.0 * TILE, ys().fold(f32::MIN, f32::max) + 3.0 * TILE);
        let scale = (band.w / (right - left)).min((high - 34.0) / (bottom - top));
        let from = (
            band.x + (band.w - (right - left) * scale) * 0.5 - left * scale,
            band.y + 28.0 + (high - 34.0 - (bottom - top) * scale) * 0.5 - top * scale,
        );
        let (first, last) = (&mine[0].level, &mine[mine.len() - 1].level);
        let name = match is_own(&first.id) {
            true if mine.len() > 1 => format!("{} to {}", first.name, last.name),
            true => first.name.clone(),
            false => BIOMES[mine[0].biome].name.into(),
        };
        let row = Row { name, legs: span, band, scale, from };
        let key = BIOMES[mine[0].biome].key;
        // A sky that runs from blue to peach averages out to grey, so then take its brighter half.
        let whole = art.get(&format!("biomes/{key}/sky"));
        let (w, half) = (whole.w() as u16, whole.h() as u16 / 2);
        let bright = |c: &Colour| c.0.max(c.1).max(c.2) - c.0.min(c.1).min(c.2);
        let halves = [whole.part(0, 0, w, half), whole.part(0, half, w, half)].map(|s| art.average(&s));
        let all = art.average(&whole);
        let sky = if bright(&all) > 0.06 { all } else { halves.into_iter().max_by(|a, b| bright(a).total_cmp(&bright(b))).unwrap_or(all) };
        c.fill(band, sky);
        let mut inside = insides(art, key);
        // The first and last levels' ground carries on to the edges.
        for (i, l) in mine.iter().enumerate() {
            if i > 0 && l.biome != mine[i - 1].biome {
                inside = insides(art, BIOMES[l.biome].key);
            }
            for (m, x, y, w, h) in blocks(&l.level) {
                let edge = |x: i32, y: f32| row.place((l.at.0 + x as f32 * TILE, l.at.1 + y * TILE));
                let (mut a, mut b) = (edge(x, y as f32), edge(x + w, (y + h) as f32));
                if y == 0 {
                    a.1 = band.y;
                }
                if y + h == l.level.h {
                    b.1 = band.y + band.h;
                }
                if i == 0 && x == 0 {
                    a.0 = band.x;
                }
                if i + 1 == mine.len() && x + w == l.level.w {
                    b.0 = band.x + band.w;
                }
                let (y0, y1) = (a.1.clamp(band.y, band.y + band.h), b.1.clamp(band.y, band.y + band.h));
                if y1 > y0 {
                    c.fill(Area::new(a.0, y0, b.0 - a.0, y1 - y0), inside[m as usize]);
                }
            }
        }
        rows.push(row);
    }
    quads.append(&mut c.quads);
    rows
}

/// The level's ground as few big blocks: material, x, y, width, height.
fn blocks(level: &Level) -> Vec<(Material, i32, i32, i32, i32)> {
    let mut done = Vec::new();
    let mut open: Vec<(Material, i32, i32, i32, i32)> = Vec::new();
    for x in 0..=level.w {
        let mut column: Vec<(Material, i32, i32)> = Vec::new();
        for y in 0..level.h {
            let Some(cell) = level.cell(x, y) else { continue };
            match column.last_mut() {
                Some(c) if c.0 == cell.material && c.1 + c.2 == y => c.2 += 1,
                _ => column.push((cell.material, y, 1)),
            }
        }
        open.retain_mut(|b| {
            let carries_on = column.iter().position(|c| *c == (b.0, b.2, b.4));
            match carries_on {
                Some(i) => {
                    column.swap_remove(i);
                    b.3 += 1;
                }
                None => done.push(*b),
            }
            carries_on.is_some()
        });
        open.extend(column.into_iter().map(|(m, y, h)| (m, x, y, 1, h)));
    }
    done
}

/// A run made up by the bots, stumbles and all, for looking at the outro without playing for it.
pub fn rehearse(levels: &[Arc<Level>], which: std::ops::Range<usize>) -> Vec<Take> {
    let play = |level: &Arc<Level>, gives_up: Option<u32>| {
        let (mut sim, mut kept) = Attempt::begin(level, 1, &Mods::default(), false);
        let mut bot = Bot::new(level, BotStyle::Fast);
        while sim.outcome == Outcome::Playing && sim.ticks < gives_up.map_or(60, |t| t + 4) * PLAY_RATE.hz() {
            let mut c = bot.play();
            if gives_up.is_some_and(|t| sim.ticks > t * PLAY_RATE.hz()) {
                c = Controls { x: 1.0, ..Controls::default() };
            }
            kept.tape.note(&c);
            sim.step(&c);
            bot.watch(&sim);
            kept.trace.note(&sim);
        }
        kept
    };
    std::thread::scope(|s| {
        let all: Vec<_> = levels[which.clone()]
            .iter()
            .zip(which)
            .map(|(level, i)| {
                s.spawn(move || {
                    let run = play(level, None);
                    let failed: Vec<Attempt> = (0..i as u32 * 7 % 5).map(|k| play(level, Some(1 + k * 2))).collect();
                    let ticks = failed.iter().chain([&run]).map(|t| t.trace.ticks() as u64).sum();
                    Take { level: i, split: run.trace.ticks(), run, tries: failed.len() as u32 + 1, failed, ticks }
                })
            })
            .collect();
        all.into_iter().map(|t| t.join().expect("the bots play every level in the tests")).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::levels;
    use crate::game::trace::Point;

    #[test]
    fn the_show_follows_the_whole_run() {
        let (levels, art) = (levels().unwrap(), Art::load());
        let tape = rehearse(&levels, 0..levels.len());
        let mut o = Outro::new(&tape, &levels, &art, &mut Type::default()).unwrap();
        assert_eq!((o.legs.len(), o.rows.len()), (45, 7));
        assert!((60.0..95.0).contains(&o.lasts()), "{} seconds", o.lasts());

        // It starts where the player started, ends at every star, and its clock ends on the total.
        for (i, l) in o.legs.iter().enumerate() {
            let near = |a: Spot, b: (i32, i32)| {
                let b = (l.at.0 + b.0 as f32 * TILE, l.at.1 + b.1 as f32 * TILE);
                (a.0 - b.0).hypot(a.1 - b.1) < 4.0 * TILE
            };
            let (from, to) = (o.runner(l.starts).spot, o.runner(l.ends() + 0.002).spot);
            assert!(near(from, l.level.spawn) && near(to, l.level.goal), "level {} ({i}): {from:?} to {to:?}, at {:?}, died {}", l.level.id, l.at, l.run.died);
        }
        let total: u64 = tape.iter().map(|t| t.ticks).sum();
        let last = o.legs.last().unwrap();
        assert_eq!(last.total(last.ends()), total);

        // The unicorn never leaves the picture, and the camera never jerks.
        let mut last: Option<Camera> = None;
        for i in 0..(o.map_starts() * 120.0) as usize {
            let t = i as f32 / 120.0;
            let (c, r) = (o.camera(t), o.runner(t).spot);
            let (x, y) = ((r.0 - c.x) * c.zoom, (r.1 - c.y) * c.zoom);
            assert!((40.0..1880.0).contains(&x) && (60.0..1020.0).contains(&y), "out of sight at {t}: {x}, {y}");
            if let Some(l) = last.filter(|_| t > INTRO + 1.0) {
                assert!(((c.x - l.x) * c.zoom).hypot((c.y - l.y) * c.zoom) < 60.0, "a jump at {t}");
            }
            last = Some(c);
        }
        // Every route fits in its band on the map.
        for row in &o.rows {
            for l in &o.legs[row.legs.clone()] {
                for p in l.run.marks.iter().map(|m| row.place(m.spot)) {
                    assert!(row.band.has(p.0, p.1), "{p:?} is not in {:?}", row.band);
                }
            }
        }

        // It ends by itself, or when asked twice.
        let audio = Audio::silent();
        assert!(!o.press(), "too soon to mean it");
        assert!(!o.advance(1.0, &audio) && !o.press() && o.press());
        let steps = (0..).take_while(|_| !o.advance(0.1, &audio)).count();
        assert!((steps as f32 * 0.1 + 1.0 - o.lasts()).abs() < 0.3);
    }

    /// Players put any levels together, in any order, so every one may be in another biome than the last.
    #[test]
    fn a_mixed_bag_of_own_levels_fits_on_the_map() {
        let (story, art) = (levels().unwrap(), Art::load());
        let own = |i: usize| {
            let mut l = (*story[i * 7 % 45]).clone();
            (l.id, l.name) = (format!("my{i:016x}"), format!("Level {i}"));
            Arc::new(l)
        };
        for n in [1, 2, 40] {
            let levels: Vec<_> = (0..n).map(own).collect();
            let o = Outro::new(&rehearse(&levels, 0..n), &levels, &art, &mut Type::default()).unwrap();
            assert!(o.rows.len() == n.min(MOST_ROWS), "{} rows for {n}", o.rows.len());
            assert_eq!(o.rows.iter().map(|r| r.legs.len()).sum::<usize>(), n);
            assert!(o.rows[0].name.starts_with("Level 0"));
            for row in &o.rows {
                assert!(row.band.h > 100.0 && row.scale > 0.0 && row.band.y + row.band.h < SCREEN.1);
                for p in o.legs[row.legs.clone()].iter().flat_map(|l| &l.run.marks).map(|m| row.place(m.spot)) {
                    assert!(row.band.has(p.0, p.1), "{p:?} is not in {:?}", row.band);
                }
            }
        }
    }

    #[test]
    fn only_so_much_is_shown_at_once() {
        let mut big = (*levels().unwrap()[0]).clone();
        (big.w, big.h) = (500, 200);
        let big = Arc::new(big);
        assert!(fits(vec![&big; 14].into_iter()) && !fits(vec![&big; 16].into_iter()));
        let art = Art::load();
        let takes = vec![Take::default(); 16];
        assert!(Outro::new(&takes, &[big], &art, &mut Type::default()).is_none());
        // Not much ground, but as many thorns as there can be, all on top of each other.
        let mut full = (*levels().unwrap()[0]).clone();
        let (_, row, _) = full.brambles.first().copied().unwrap_or((0, full.goal.1, 1));
        full.brambles = vec![(0, row, 500); 2000];
        let full = Arc::new(full);
        assert!(fits([&full].into_iter()) && !fits([&full, &full].into_iter()));
        // Signs are not counted, for who would put two thousand long ones in a level?
        let mut wordy = (*levels().unwrap()[0]).clone();
        wordy.hints = vec![(wordy.goal.0, wordy.goal.1, "W".repeat(120)); 2000];
        let wordy = vec![Arc::new(wordy)];
        let takes: Vec<Take> = (0..30).flat_map(|_| rehearse(&wordy, 0..1)).collect();
        assert!(fits(takes.iter().map(|t| &wordy[t.level])));
        let shown = Outro::new(&takes, &wordy, &art, &mut Type::default());
        assert!(shown.is_none_or(|o| o.quads.len() <= MOST_PICTURES + MOST_PICTURES / 2));
    }

    #[test]
    fn waiting_about_is_cut_short_and_blinks_stay_whole() {
        let p = |tick, x, y, blinked| Point { tick, x, y, pose: Pose::Idle, picture: 0, left: false, blinked };
        let mut points = vec![p(0, 0.0, 0.0, false)];
        points.extend((1..=600).map(|i| p(i * 4, 0.0, 0.0, false)));
        points.extend((1..=60).map(|i| p(2400 + i * 4, i as f32 * 6.0, 0.0, false)));
        points.push(p(2640, 370.0, -300.0, true));
        let path = Path::new(&Trace { points, died: false }, (0.0, 0.0), 1.0).unwrap();
        assert!((path.last().at - 1.4).abs() < 0.05, "ten idle seconds became {}", path.last().at - 1.0);
        assert_eq!(path.shape.len(), 3, "a straight line and a blink: {:?}", path.shape);
        let mut pieces = Vec::new();
        path.trail(9.0, |a, b, blinked| pieces.push((a, b, blinked)));
        assert_eq!(pieces.iter().map(|p| p.2).collect::<Vec<_>>(), [false, true]);
        assert!(Outro::new(&[], &[], &Art::load(), &mut Type::default()).is_none());
    }

    #[test]
    fn blocks_cover_the_ground_once() {
        for level in levels().unwrap() {
            let mut seen = std::collections::HashSet::new();
            for (m, x, y, w, h) in blocks(&level) {
                for (cx, cy) in (x..x + w).flat_map(|cx| (y..y + h).map(move |cy| (cx, cy))) {
                    assert!(seen.insert((cx, cy)) && level.cell(cx, cy).is_some_and(|c| c.material == m));
                }
            }
            let all = (0..level.w).flat_map(|x| (0..level.h).map(move |y| (x, y))).filter(|c| level.cell(c.0, c.1).is_some());
            assert_eq!(seen.len(), all.count());
        }
    }
}
