//! Where the unicorn went, kept so that a finished run can be shown again, raced against, and saved.

use crate::sim::level::Level;
use crate::sim::mods::Mods;
use crate::sim::player::Pose;
use crate::sim::tape::Tape;
use crate::sim::{Event, Outcome, Sim, V2};
use std::sync::Arc;

/// Ticks between points: 60 a second is plenty for a picture.
const EVERY: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub tick: u32,
    pub x: f32,
    pub y: f32,
    pub pose: Pose,
    /// Which picture shows it.
    pub picture: u8,
    pub left: bool,
    /// It got here from the point before by blinking.
    pub blinked: bool,
}

/// One attempt at a level.
#[derive(Debug, Clone, Default)]
pub struct Trace {
    pub points: Vec<Point>,
    pub died: bool,
}

impl Trace {
    pub fn new(sim: &Sim) -> Self {
        let mut t = Self::default();
        t.note(sim);
        t
    }

    /// Looks at the tick just played.
    pub fn note(&mut self, sim: &Sim) {
        let p = &sim.player;
        let point = |at: V2, blinked| Point {
            tick: sim.ticks,
            x: at.x as f32,
            y: at.y as f32,
            pose: p.pose(),
            picture: p.picture() as u8,
            left: p.facing < 0.0,
            blinked,
        };
        self.died = sim.outcome == Outcome::Died;
        let blink = sim.events.iter().find_map(|e| if let Event::Blink { from, .. } = e { Some(*from) } else { None });
        if let Some(from) = blink {
            self.points.extend([point(from, false), point(p.body.pos, true)]);
        } else if sim.ticks.is_multiple_of(EVERY) || sim.outcome != Outcome::Playing {
            self.points.push(point(p.body.pos, false));
        }
    }

    /// How long it went on for, in ticks.
    pub fn ticks(&self) -> u32 {
        self.points.last().map_or(0, |p| p.tick)
    }

    /// Where it was at a moment, in ticks: before its first at the start, after its last at the end.
    pub fn at(&self, tick: f64) -> Option<Point> {
        let i = self.points.partition_point(|p| p.tick as f64 <= tick).saturating_sub(1);
        let p = *self.points.get(i)?;
        let Some(n) = self.points.get(i + 1).filter(|n| !n.blinked && n.tick > p.tick) else { return Some(p) };
        let t = ((tick - p.tick as f64) / (n.tick - p.tick) as f64).clamp(0.0, 1.0) as f32;
        Some(Point { x: p.x + (n.x - p.x) * t, y: p.y + (n.y - p.y) * t, ..p })
    }
}

/// An attempt as it is kept: what was pressed, and where that led.
#[derive(Debug, Clone, Default)]
pub struct Attempt {
    pub tape: Tape,
    pub trace: Trace,
}

impl Attempt {
    /// One about to begin, with the unicorn standing on the ground or a hair above it.
    pub fn begin(level: &Arc<Level>, hp: i32, mods: &Mods, settled: bool) -> (Sim, Self) {
        let tape = Tape::blank(settled);
        let sim = tape.start(level, hp, mods);
        let trace = Trace::new(&sim);
        (sim, Self { tape, trace })
    }

    /// Plays a tape to find out where it leads.
    pub fn replay(tape: Tape, level: &Arc<Level>, hp: i32, mods: &Mods) -> Self {
        let mut trace = Trace::default();
        tape.play(level, hp, mods, |s| trace.note(s));
        Self { tape, trace }
    }
}

/// A finished level of a story run: the attempt that made it, and the ones that did not.
#[derive(Debug, Clone, Default)]
pub struct Take {
    /// Its place in the list of levels.
    pub level: usize,
    pub run: Attempt,
    pub failed: Vec<Attempt>,
    /// Ticks the finished attempt took.
    pub split: u32,
    /// Attempts, counting any too short to be worth showing.
    pub tries: u32,
    /// Everything it added to the run's total, in ticks.
    pub ticks: u64,
}
