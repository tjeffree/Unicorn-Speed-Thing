//! Where the time went: after a trial, the presses that cost the most, with the run you had and the
//! run you nearly had side by side. The looking is done in `sim::review`, away from the game's own
//! thread.

use super::trace::{Attempt, Trace};
use super::view::{GOLD, INK, MIDDLE, View};
use crate::engine::canvas::Colour;
use crate::engine::gfx::SCREEN;
use crate::sim::PLAY_RATE;
use crate::sim::level::Level;
use crate::sim::mods::Mods;
use crate::sim::review::{Fix, Press, Progress, review};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, channel};

pub const ZOOM: f32 = 0.62;
/// Ticks shown before and after the press, how fast, and the pause before it starts again.
const BEFORE: i64 = 150;
const AFTER: i64 = 340;
const SPEED: f32 = 0.55;
const PAUSE: f32 = 0.7;

pub struct Review {
    level: Arc<Level>,
    yours: Trace,
    pub fixes: Vec<(Fix, Trace)>,
    coming: Option<Receiver<Vec<(Fix, Trace)>>>,
    progress: Arc<Progress>,
    t: f32,
    showing: usize,
}

impl Drop for Review {
    fn drop(&mut self) {
        self.progress.stop.store(true, Ordering::Relaxed);
    }
}

impl Review {
    pub fn new(level: &Arc<Level>, hp: i32, run: &Attempt) -> Self {
        let (tell, coming) = channel();
        let progress = Arc::new(Progress::default());
        let (their_level, tape) = (level.clone(), run.tape.clone());
        let told = progress.clone();
        std::thread::spawn(move || {
            let mods = Mods::default();
            let fixes = review(&their_level, hp, &mods, &tape, &told);
            let shown = fixes.into_iter().map(|f| {
                let trace = Attempt::replay(f.tape.clone(), &their_level, hp, &mods).trace;
                (f, trace)
            });
            let _ = tell.send(shown.collect());
        });
        Self { level: level.clone(), yours: run.trace.clone(), fixes: Vec::new(), coming: Some(coming), progress, t: 0.0, showing: 0 }
    }

    pub fn animate(&mut self, dt: f32) {
        self.t += dt;
        if let Some(fixes) = self.coming.as_ref().and_then(|c| c.try_recv().ok()) {
            (self.fixes, self.coming, self.t) = (fixes, None, 0.0);
        }
    }

    /// How much of the looking is done, or nothing once it all is.
    pub fn progress(&self) -> Option<f32> {
        let of = self.progress.of.load(Ordering::Relaxed).max(1);
        self.coming.as_ref().map(|_| self.progress.done.load(Ordering::Relaxed) as f32 / of as f32)
    }

    /// Chooses which piece of advice to act out.
    pub fn show(&mut self, i: usize) {
        if i != self.showing && i < self.fixes.len() {
            (self.showing, self.t) = (i, 0.0);
        }
    }

    pub fn advice(&self, i: usize) -> (String, String) {
        let f = &self.fixes[i].0;
        let what = match f.press {
            Press::Jump => "Jump",
            Press::Blink => "Blink",
            Press::Launch => "Launch",
            Press::LetGo => "Let go of jump",
            Press::Horn => "Raise your horn",
            Press::HornIn => "Lower your horn",
            Press::Turn => "Turn",
        };
        let ms = f.later.abs() as f64 * 1000.0 / PLAY_RATE.hz() as f64;
        let way = if f.later < 0 { "sooner" } else { "later" };
        (format!("{what} {ms:.0} ms {way}"), format!("-{:.2} s", f.saved as f64 / PLAY_RATE.hz() as f64))
    }

    /// The middle of what to look at.
    pub fn centre(&self) -> (f32, f32) {
        let half = (SCREEN.0 * 0.5 / ZOOM, SCREEN.1 * 0.5 / ZOOM);
        let size = (self.level.w as f32 * 64.0, self.level.h as f32 * 64.0);
        let (from, to) = match self.fixes.get(self.showing) {
            Some((f, _)) => (self.yours.at(f.tick as f64), self.yours.at(f.tick as f64 + AFTER as f64 * 0.6)),
            None => (self.yours.at(self.yours.ticks() as f64), None),
        };
        let from = from.map_or((0.0, 0.0), |p| (p.x, p.y));
        let to = to.map_or(from, |p| (p.x, p.y));
        // A level smaller than the view sits in the middle of it.
        let hold = |v: f32, half: f32, size: f32| if size < half * 2.0 { size * 0.5 } else { v.clamp(half, size - half) };
        (hold((from.0 + to.0) * 0.5, half.0, size.0), hold((from.1 + to.1) * 0.5 - 60.0, half.1, size.1))
    }

    pub fn draw(&self, v: &mut View) {
        let Some((fix, better)) = self.fixes.get(self.showing) else { return };
        let (from, to) = (fix.tick as i64 - BEFORE, fix.tick as i64 + AFTER);
        let whole = (to - from) as f32 / PLAY_RATE.hz() as f32 / SPEED + PAUSE;
        let t = (self.t % whole * SPEED * PLAY_RATE.hz() as f32).min((to - from) as f32);
        let now = from as f64 + t as f64;
        let spot = |trace: &Trace, tick: f64| trace.at(tick.max(0.0)).map_or((0.0, 0.0), |p| (p.x + MIDDLE.0, p.y + MIDDLE.1));
        let mut line = |trace: &Trace, bright: bool| {
            let mut last = spot(trace, from as f64);
            for k in (from..now as i64).step_by(4).skip(1) {
                let here = spot(trace, k as f64);
                // A blink leaves a gap.
                if (here.0 - last.0).hypot(here.1 - last.1) < 90.0 {
                    if bright { v.canvas.rainbow(last, here, 20.0, 1.0) } else { v.canvas.stroke(last, here, 7.0, Colour::WHITE.fade(0.75)) }
                }
                last = here;
            }
        };
        line(&self.yours, false);
        line(better, true);
        let mark = |v: &mut View, at: (f32, f32), c: Colour| {
            v.canvas.oval(at.0, at.1, 19.0, 19.0, INK);
            v.canvas.oval(at.0, at.1, 14.0, 14.0, c);
        };
        if now >= fix.tick as f64 {
            mark(v, spot(&self.yours, fix.tick as f64), Colour::WHITE);
        }
        let press = fix.tick as i64 + fix.later as i64;
        if now >= press as f64 {
            mark(v, spot(better, press as f64), GOLD);
        }
        if let Some(p) = self.yours.at(now.max(0.0)) {
            v.ghost(&p, Colour(0.9, 0.93, 1.0, 0.85));
        }
        if let Some(p) = better.at(now.max(0.0)) {
            v.unicorn(&p);
        }
    }
}
