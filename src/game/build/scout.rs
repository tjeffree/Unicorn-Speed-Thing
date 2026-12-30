//! Finds out whether a level can be finished at all. The solver from `sim/hunt.rs` tries every combination of moves, on
//! threads of its own, while the drawing goes on. If there is a way, it is shown. If there is none, everywhere it got
//! to is shown, and where that stops is where the trouble is.

use super::super::save::clock;
use super::super::trace::{Attempt, Trace};
use crate::sim::V2;
use crate::sim::hunt::{Found, Watch, explore_watched};
use crate::sim::level::Level;
use crate::threads;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, channel};

/// Situations to carry on from at a time: few for a first look, and more if that finds nothing.
///
/// A yes is always right, as it comes with a run that gets there. A no is not: looking at only a few it often misses a
/// way over a plain wall, so nobody hears of a no before the second look.
const WIDTHS: [usize; 2] = [60, 400];
/// Gives up on ways longer than this, in 60ths of a second.
const LONGEST: f64 = 60.0 * 150.0;

struct Search {
    watch: Arc<Watch>,
    coming: Receiver<(Option<Found>, Vec<V2>)>,
}

#[derive(Default)]
pub struct Scout {
    search: Option<Search>,
    /// The way it found, and how many ticks that takes.
    pub way: Option<(Trace, u32)>,
    /// Everywhere it got to, if it found none.
    pub spots: Vec<V2>,
}

impl Drop for Scout {
    fn drop(&mut self) {
        self.forget();
    }
}

impl Scout {
    /// Starts looking, or stops. Returns what to say about it.
    pub fn start(&mut self, level: &Arc<Level>) -> &'static str {
        let stopped = self.search.is_some();
        let shown = self.way.is_some() || !self.spots.is_empty();
        self.forget();
        if stopped || shown {
            return if stopped { "Never mind, then." } else { "Put away." };
        }
        let (tell, coming) = channel();
        let watch = Arc::new(Watch::default());
        let (seen, level) = (watch.clone(), level.clone());
        std::thread::spawn(move || {
            // The game and the drawing need some of the machine as well.
            let threads = (threads::all() / 2).clamp(1, 6);
            let mut end = (None, Vec::new());
            for width in WIDTHS {
                end = explore_watched(&level, &level.terms().1, true, LONGEST, width, threads, &seen);
                if end.0.is_some() || seen.stop.load(Ordering::Relaxed) {
                    break;
                }
            }
            let _ = tell.send(end);
        });
        self.search = Some(Search { watch, coming });
        "Looking for a way to the goal. Keep drawing if you like."
    }

    /// Seconds of play it has looked ahead so far, if it is looking.
    pub fn busy(&self) -> Option<f32> {
        self.search.as_ref().map(|s| s.watch.reached.load(Ordering::Relaxed) as f32 / 60.0)
    }

    /// Sees whether it is done. Returns what to say about it.
    pub fn look(&mut self, level: &Arc<Level>) -> Option<String> {
        let (found, spots) = self.search.as_ref()?.coming.try_recv().ok()?;
        self.search = None;
        let Some(f) = found else {
            self.spots = thinned(spots);
            return Some("No way found. The dots are as far as it got.".into());
        };
        let ticks = f.tape.ticks();
        let (hearts, mods) = level.terms();
        self.way = Some((Attempt::replay(f.tape, level, hearts, &mods).trace, ticks));
        Some(format!("There is a way. An expert could do it in {}", clock(ticks)))
    }

    /// Stops looking and puts away what it found, because the level is another one now.
    pub fn forget(&mut self) {
        if let Some(s) = self.search.take() {
            s.watch.stop.store(true, Ordering::Relaxed);
        }
        self.way = None;
        self.spots.clear();
    }
}

/// One spot for each half tile is plenty to look at.
fn thinned(mut spots: Vec<V2>) -> Vec<V2> {
    let place = |p: &V2| ((p.x / 32.0).round() as i64, (p.y / 32.0).round() as i64);
    spots.sort_by_key(place);
    spots.dedup_by_key(|p| place(p));
    spots
}

#[cfg(test)]
mod tests {
    use super::super::plan::{Plan, Tile};
    use super::*;
    use crate::sim::level::Material;
    use std::time::Duration;

    fn answer(p: &Plan) -> (Scout, String) {
        let level = Arc::new(p.to_level().unwrap());
        let mut s = Scout::default();
        s.start(&level);
        for _ in 0..600 {
            if let Some(words) = s.look(&level) {
                return (s, words);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("it never says");
    }

    #[test]
    fn it_tells_what_can_be_done_from_what_cannot() {
        let mut p = Plan::blank(40, 20);
        p.fill((0, 16, 40, 4), Tile::flat(Material::Rock));
        (p.spawn, p.goal) = ((4, 16), (32, 16));
        let (s, words) = answer(&p);
        assert!(words.starts_with("There is a way") && s.way.is_some() && s.busy().is_none(), "{words}");
        // Walled off from top to bottom.
        p.fill((20, 0, 2, 20), Tile::flat(Material::Rubber));
        let (s, words) = answer(&p);
        assert!(words.starts_with("No way found") && s.way.is_none());
        assert!(!s.spots.is_empty() && s.spots.iter().all(|p| p.x < 20.0 * 64.0), "nobody got past the wall");
    }
}
