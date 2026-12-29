//! Has the test unicorns learn: while one of them runs, the next one's way is practised, over and over, off to one side.
//!
//! It is never to be noticed by anything but the unicorns getting quicker. So there is one thread for it, which Windows
//! gives nothing until everybody else has had enough, and even then it rests three times as long as it works. It stops
//! altogether when nobody is looking, and once it has not found anything better for a while.

use crate::sim::level::Level;
use crate::sim::practice::{Practice, Run};
use crate::threads;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// For every moment of work, so many of rest.
const RESTS: u32 = 3;
const LONGEST_REST: Duration = Duration::from_millis(400);
/// It has learnt what there is to learn after so many tries in a row that came to nothing. Where it knows no way at all it
/// loses heart sooner.
const ENOUGH: u32 = 900;
const HOPELESS: u32 = 250;
/// Nobody has looked in for this many milliseconds, so nobody is watching.
const UNWATCHED: u32 = 400;

/// What it has found out so far.
#[derive(Debug, Clone, Default)]
pub struct Learnt {
    pub best: Option<Run>,
    /// Something new it tried that got there as well, but not as soon.
    pub other: Option<Run>,
    pub tries: u32,
}

struct Shared {
    stop: AtomicBool,
    /// Milliseconds since it began at which somebody last looked in.
    seen: AtomicU32,
    began: Instant,
    learnt: Mutex<Learnt>,
    done: AtomicBool,
}

pub struct Coach {
    shared: Arc<Shared>,
    learnt: Learnt,
}

impl Drop for Coach {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

impl Coach {
    /// Begins to practise a level. If there is a run from before the level was changed, it goes on from that.
    pub fn new(level: Arc<Level>, old: Option<Run>) -> Self {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            seen: AtomicU32::new(0),
            began: Instant::now(),
            learnt: Mutex::default(),
            done: AtomicBool::new(false),
        });
        let theirs = shared.clone();
        let thread = std::thread::Builder::new().name("coach".into());
        if let Err(e) = thread.spawn(move || practise(&theirs, level, old.as_ref())) {
            log::warn!("nobody learns anything: {e}");
        }
        Self { shared, learnt: Learnt::default() }
    }

    /// What it knows by now. To ask is also to say that somebody is still watching.
    pub fn look(&mut self) -> &Learnt {
        self.shared.seen.store(self.shared.began.elapsed().as_millis() as u32, Ordering::Relaxed);
        // It may have been stopped in the middle of writing it down, so nobody waits for that.
        if let Ok(new) = self.shared.learnt.try_lock()
            && new.tries != self.learnt.tries
        {
            self.learnt = new.clone();
        }
        &self.learnt
    }

    pub fn learnt(&self) -> &Learnt {
        &self.learnt
    }

    /// Whether it has stopped trying.
    pub fn is_done(&self) -> bool {
        self.shared.done.load(Ordering::Relaxed)
    }
}

fn practise(s: &Shared, level: Arc<Level>, old: Option<&Run>) {
    threads::give_way();
    let mut p = Practice::new(level, old);
    let tell = |p: &Practice| {
        if let Ok(mut l) = s.learnt.lock() {
            *l = Learnt { best: p.best.clone(), other: p.other.clone(), tries: p.tries + 1 };
        }
    };
    tell(&p);
    while !s.stop.load(Ordering::Relaxed) {
        if p.since > if p.best.is_some() { ENOUGH } else { HOPELESS } {
            break;
        }
        if s.began.elapsed().as_millis() as u32 > s.seen.load(Ordering::Relaxed).saturating_add(UNWATCHED) {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        let start = Instant::now();
        p.try_one();
        let took = start.elapsed();
        tell(&p);
        std::thread::sleep((took * RESTS).clamp(Duration::from_millis(1), LONGEST_REST));
    }
    s.done.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One where whoever comes for the first time misses a good deal.
    fn level() -> Arc<Level> {
        crate::game::levels().unwrap().into_iter().find(|l| l.id == "07").unwrap()
    }

    #[test]
    fn it_gets_better_while_somebody_watches_and_rests_when_nobody_does() {
        let mut c = Coach::new(level(), None);
        let until = |c: &mut Coach, what: &dyn Fn(&Learnt) -> bool| {
            let began = Instant::now();
            while !what(c.look()) {
                // It gives way to all the other tests, which may take a while.
                assert!(began.elapsed() < Duration::from_secs(240), "it takes for ever: {:?} tries", c.learnt().tries);
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        until(&mut c, &|l| l.best.is_some());
        let first = c.learnt().best.as_ref().unwrap().ticks;
        until(&mut c, &|l| l.best.as_ref().is_some_and(|b| b.ticks < first - 240));
        // Nobody looks for a while. It finishes what it was doing, and no more.
        std::thread::sleep(Duration::from_millis(900));
        let tries = c.shared.learnt.lock().unwrap().tries;
        std::thread::sleep(Duration::from_millis(600));
        assert!(c.shared.learnt.lock().unwrap().tries <= tries + 1);
        let shared = c.shared.clone();
        drop(c);
        let began = Instant::now();
        while !shared.done.load(Ordering::Relaxed) {
            assert!(began.elapsed() < Duration::from_secs(240), "it goes when it is let go of");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// It has all the time in the world, and must leave most of it to others.
    #[test]
    fn it_mostly_rests() {
        let mut p = Practice::new(level(), None);
        let mut share = || {
            let began = Instant::now();
            let mut worked = Duration::ZERO;
            while began.elapsed() < Duration::from_millis(1500) {
                let start = Instant::now();
                p.try_one();
                let took = start.elapsed();
                worked += took;
                std::thread::sleep((took * RESTS).clamp(Duration::from_millis(1), LONGEST_REST));
            }
            worked.as_secs_f64() / began.elapsed().as_secs_f64()
        };
        // A busy computer makes the work look longer and never shorter, so one good look is enough.
        let mut shares = Vec::new();
        while shares.last().is_none_or(|s| *s >= 0.30) {
            assert!(shares.len() < 8, "how much of the time it works: {shares:.2?}");
            shares.push(share());
        }
    }
}
