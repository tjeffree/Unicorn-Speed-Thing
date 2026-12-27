//! What a run could have been: plays it again and again, each time with one press moved a little
//! earlier or later, and reports the presses that cost the most.
//!
//! A list of ticks falls apart when one press moves, because everything after it then happens in the
//! wrong place. So the presses are first turned into "when the unicorn gets here", or "this long
//! after the last one" where it is not going anywhere. The advice is always true of this very run:
//! the better run it promises has been played.

use super::level::Level;
use super::mods::Mods;
use super::player::Hold;
use super::tape::Tape;
use super::{Controls, Outcome, PLAY_RATE, Sim, V2};
use crate::chance::roll;
use crate::threads::{parallel, spare};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// How far to try moving a press, in ticks of 1/240 of a second.
const MOVES: [i32; 12] = [-40, -28, -18, -11, -6, -3, 3, 6, 11, 18, 28, 40];
/// Advice nobody could follow is no use: this many ticks either side must still save half as much.
const FORGIVING: i32 = 2;
/// Not worth mentioning below this many ticks saved.
const LEAST: u32 = 3;
const MOST_FIXES: usize = 3;
/// A run whose next press is this many ticks overdue is lost, and not played to the end.
const LOST: u32 = 240;

/// What was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Jump,
    Blink,
    Launch,
    /// Letting go of jump.
    LetGo,
    /// Holding the horn out, ready to stick.
    Horn,
    /// Letting go of that.
    HornIn,
    Turn,
}

/// One press worth moving.
#[derive(Debug, Clone)]
pub struct Fix {
    pub press: Press,
    /// When it came, in ticks from the start.
    pub tick: u32,
    /// How many ticks later it should have been; less than zero for sooner.
    pub later: i32,
    /// Ticks saved at the finish.
    pub saved: u32,
    /// The run with that one press moved.
    pub tape: Tape,
}

#[derive(Debug, Clone, Copy)]
enum When {
    /// On getting to a place, going that way at that speed.
    Place { tall: bool, at: f64, speed: f64 },
    /// So many ticks after the press before.
    After(i32),
    /// So many ticks after getting into a cannon, for its marker starts again each time.
    Loaded(i32),
}

/// Ticks spent in a cannon so far.
fn loaded_for(sim: &Sim) -> Option<i32> {
    sim.player.loaded().map(|b| (b.since * PLAY_RATE.hz() as f64).round() as i32)
}

#[derive(Debug, Clone, Copy)]
struct Step {
    /// Where it came, if it is tied to the clock.
    at: Option<V2>,
    held: Controls,
    when: When,
    tick: u32,
    press: Press,
}

impl Step {
    fn moved(self, ticks: i32) -> Self {
        let when = match self.when {
            When::Place { tall, at, speed } => When::Place { tall, at: at + speed * ticks as f64 / PLAY_RATE.hz() as f64, speed },
            When::After(n) => When::After((n + ticks).max(1)),
            When::Loaded(n) => When::Loaded((n + ticks).max(0)),
        };
        Self { when, ..self }
    }
}

/// The presses of a run. With `places` they are tied to where they happened, wherever that makes
/// sense.
fn steps(sim: &Sim, tape: &Tape, places: bool) -> Vec<Step> {
    let mut sim = sim.clone();
    let (mut key, mut was, mut last) = (0, Controls::default(), 0);
    let mut out = Vec::new();
    for tick in 0..tape.ticks() {
        let c = tape.at(tick, &mut key);
        let held = c.held();
        if held != was {
            let p = &sim.player;
            let wait = (tick - last) as i32;
            let v = p.body.vel;
            let tall = v.y.abs() > v.x.abs() * 1.5;
            let (at, speed) = if tall { (p.body.pos.y, v.y) } else { (p.body.pos.x, v.x) };
            let press = if held.jump && !was.jump {
                match p.stuck() {
                    true => Press::Launch,
                    false if p.body.on_floor => Press::Jump,
                    false => Press::Blink,
                }
            } else if held.kick && !was.kick {
                if p.stuck() { Press::Launch } else { Press::Horn }
            } else if was.jump && !held.jump {
                Press::LetGo
            } else if was.kick && !held.kick {
                Press::HornIn
            } else {
                Press::Turn
            };
            // How long a jump is held is a matter of time, not of place.
            let placed = places && speed.abs() > 100.0 && p.hold == Hold::Free && press != Press::LetGo && wait > 6;
            let fires = held.jump && !was.jump || held.kick && !was.kick;
            let when = match loaded_for(&sim).filter(|_| places && fires) {
                Some(n) => When::Loaded(n),
                None if placed => When::Place { tall, at, speed },
                None => When::After(wait),
            };
            out.push(Step { at: (!places).then_some(p.body.pos), held, when, tick, press });
            (was, last) = (held, tick);
        }
        sim.step(&c);
    }
    out
}

/// A run part way through.
#[derive(Clone)]
struct Moment {
    sim: Sim,
    held: Controls,
    since: i32,
    next: usize,
}

/// Plays on from a moment to the end, giving up at `limit` ticks. Calls `at_step` as each press comes.
fn play(m: Moment, steps: &[Step], limit: u32, tape: Option<&mut Tape>, at_step: impl FnMut(&Moment)) -> Option<Sim> {
    play_unless(m, steps, limit, u32::MAX, tape, at_step)
}

/// The same, giving up too once a press is `late` ticks overdue.
fn play_unless(mut m: Moment, steps: &[Step], limit: u32, late: u32, tape: Option<&mut Tape>, mut at_step: impl FnMut(&Moment)) -> Option<Sim> {
    let mut tape = tape;
    while m.sim.outcome == Outcome::Playing && m.sim.ticks < limit {
        let mut held = m.held;
        if let Some(s) = steps.get(m.next) {
            if m.sim.ticks > s.tick.saturating_add(late) {
                return None;
            }
            let now = match s.when {
                When::Place { tall, at, speed } => {
                    let p = m.sim.player.body.pos;
                    ((if tall { p.y } else { p.x }) - at) * speed >= 0.0
                }
                When::After(n) => m.since >= n,
                When::Loaded(n) => loaded_for(&m.sim).is_some_and(|t| t >= n),
            };
            if now {
                if late < u32::MAX && s.at.is_some_and(|at| m.sim.player.body.pos.distance(at) > 640.0) {
                    return None;
                }
                held = s.held;
                (m.next, m.since) = (m.next + 1, 0);
            }
        }
        let fired = m.since == 0 && m.next > 0;
        let c = held.after(&m.held);
        if let Some(t) = &mut tape {
            t.note(&c);
        }
        m.held = held;
        m.since += 1;
        m.sim.step(&c);
        if fired {
            at_step(&m);
        }
    }
    (m.sim.outcome == Outcome::Finished).then_some(m.sim)
}

/// A run taken apart: its presses, what things were like before each, and how long it took.
struct Course {
    plan: Vec<Step>,
    moments: Vec<Moment>,
    whole: u32,
}

impl Course {
    fn of(level: &Arc<Level>, hp: i32, mods: &Mods, tape: &Tape) -> Option<Self> {
        let start = Moment { sim: tape.start(level, hp, mods), held: Controls::default(), since: 0, next: 0 };
        // Tied to places if that gives the same run, which it nearly always does; else to the clock.
        [true, false].into_iter().find_map(|places| {
            let plan = steps(&start.sim, tape, places);
            let mut moments = vec![start.clone()];
            let end = play(start.clone(), &plan, tape.ticks() + 8, None, |m| moments.push(m.clone()))?;
            let whole = Some(end.ticks).filter(|t| t.abs_diff(tape.ticks()) <= 4)?;
            Some(Self { plan, moments, whole })
        })
    }
}

/// A plan with some presses left out, and the next one no sooner for that.
fn without(plan: &[Step], i: usize, n: usize) -> Vec<Step> {
    let mut out = plan.to_vec();
    out.drain(i..i + n);
    let before = if i == 0 { 0 } else { plan[i - 1].tick };
    if let Some(next) = out.get_mut(i)
        && let When::After(_) = next.when
    {
        next.when = When::After((next.tick.saturating_sub(before) as i32).max(1));
    }
    out
}

/// Leaves out every press a run can do without, if it costs no more than `spare` ticks. A search presses all sorts
/// of things that do nothing, and a line is easier to follow without them.
pub fn tidy(level: &Arc<Level>, hp: i32, mods: &Mods, tape: &Tape, spare: u32) -> Tape {
    let end = tape.play(level, hp, mods, |_| ());
    let (least, most) = (end.hp, end.ticks + spare);
    let mut tape = tape.clone();
    let mut done = usize::MAX;
    while let Some(course) = Course::of(level, hp, mods, &tape) {
        let shorter = (0..course.plan.len().min(done)).rev().find_map(|i| {
            [2, 1].into_iter().filter(|n| i + n <= course.plan.len()).find_map(|n| {
                let plan = without(&course.plan, i, n);
                // What came before is as it was, so try the rest first.
                play(course.moments.get(i).unwrap_or(&course.moments[0]).clone(), &plan, most, None, |_| ()).filter(|end| end.hp >= least)?;
                let mut out = Tape::blank(tape.settled);
                play(course.moments[0].clone(), &plan, most, Some(&mut out), |_| ())?;
                (out != tape).then_some((i, out))
            })
        });
        let Some((i, out)) = shorter else { break };
        // Nothing after this one could go, so there is no need to try those again yet.
        (tape, done) = (out, i + 1);
    }
    tape
}

/// Makes a run quicker by moving presses about at random and keeping what helps, for so many seconds. It
/// never settles for a run that gets hurt more than the one it was given.
pub fn polish(level: &Arc<Level>, hp: i32, mods: &Mods, tape: &Tape, seconds: f64) -> Tape {
    let until = Instant::now() + Duration::from_secs_f64(seconds);
    let end = tape.play(level, hp, mods, |_| ());
    let least = end.hp;
    let best = Mutex::new((end.ticks, tape.clone()));
    let climb = |mut seed: u32| {
        let mut mine = best.lock().expect("nobody panics holding this").clone();
        while Instant::now() < until {
            let Some(course) = Course::of(level, hp, mods, &mine.1) else { return };
            for _ in 0..60 {
                let mut plan = course.plan.clone();
                let mut from = plan.len();
                for _ in 0..1 + (roll(&mut seed) * 3.0) as usize {
                    let i = (roll(&mut seed) * plan.len() as f32) as usize % plan.len();
                    from = from.min(i);
                    let nudge = roll(&mut seed) * 2.0 - 1.0;
                    match (roll(&mut seed) * 24.0) as u32 {
                        // Do without a press, or make one twice.
                        0 if plan.len() > 3 => plan = without(&plan, i, 1),
                        1 => plan.insert(i, Step { when: When::After(1 + (roll(&mut seed) * 40.0) as i32), ..plan[i] }),
                        _ => plan[i] = plan[i].moved((nudge * nudge * nudge * 48.0).round() as i32),
                    }
                }
                let Some(at) = course.moments.get(from) else { continue };
                // The first part is as it was, so only the rest has to be played.
                if play(at.clone(), &plan, course.whole, None, |_| ()).is_none_or(|s| s.hp < least || s.ticks >= mine.0) {
                    continue;
                }
                let mut out = Tape::blank(tape.settled);
                if let Some(end) = play(course.moments[0].clone(), &plan, course.whole, Some(&mut out), |_| ()) {
                    mine = (end.ticks, out);
                    break;
                }
            }
            let mut b = best.lock().expect("nobody panics holding this");
            if mine.0 < b.0 {
                *b = mine.clone();
            } else if roll(&mut seed) < 0.2 {
                mine = b.clone();
            }
        }
    };
    std::thread::scope(|s| (0..spare() as u32).for_each(|t| drop(s.spawn(move || climb(0x9E37_79B9 ^ (t + 1).wrapping_mul(0x85EB_CA6B))))));
    best.into_inner().expect("nobody panics holding this").1
}

/// How a run fares in unsteady hands: every press early or late by about `ms` milliseconds, many times over.
/// Gives the share that finish, and the middling time of those that do, in ticks.
pub fn shake(level: &Arc<Level>, hp: i32, mods: &Mods, tape: &Tape, ms: f64, tries: usize) -> (f64, u32) {
    let Some(course) = Course::of(level, hp, mods, tape) else { return (0.0, 0) };
    let ticks = ms * PLAY_RATE.hz() as f64 / 1000.0;
    let mut times: Vec<u32> = parallel(&vec![(); tries], spare(), |n, _| {
        let mut seed = 0x2545_F491 ^ (n as u32 + 1).wrapping_mul(0xC2B2_AE35);
        let mut hand = || {
            // Near enough to a bell curve.
            let sum: f32 = (0..6).map(|_| roll(&mut seed) - 0.5).sum();
            (sum as f64 * 1.41 * ticks).round() as i32
        };
        let plan: Vec<Step> = course.plan.iter().map(|s| s.moved(hand())).collect();
        play(course.moments[0].clone(), &plan, course.whole * 2, None, |_| ()).map(|s| s.ticks)
    })
    .into_iter()
    .flatten()
    .collect();
    times.sort();
    (times.len() as f64 / tries as f64, times.get(times.len() / 2).copied().unwrap_or(0))
}

/// How far a review has got: `done` presses out of `of`. Setting `stop` makes it give up.
#[derive(Debug, Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub of: AtomicUsize,
    pub stop: AtomicBool,
}

/// Looks for the presses that cost a run the most.
pub fn review(level: &Arc<Level>, hp: i32, mods: &Mods, tape: &Tape, progress: &Progress) -> Vec<Fix> {
    let Some(Course { plan, moments, whole }) = Course::of(level, hp, mods, tape) else { return Vec::new() };
    progress.of.store(plan.len(), Ordering::Relaxed);

    let found = parallel(&plan, spare(), |i, step| {
        if progress.stop.load(Ordering::Relaxed) {
            return None;
        }
        let saved = |by: i32| {
            let mut plan = plan.clone();
            plan[i] = step.moved(by);
            let end = play_unless(moments[i].clone(), &plan, whole, LOST, None, |_| ());
            end.map_or(0, |s| whole - s.ticks)
        };
        let best = MOVES.iter().map(|by| (saved(*by), *by)).filter(|b| b.0 >= LEAST).max_by_key(|b| (b.0, -b.1.abs()));
        let fix = best.filter(|(most, by)| saved(by - FORGIVING).min(saved(by + FORGIVING)) * 2 >= *most);
        progress.done.fetch_add(1, Ordering::Relaxed);
        fix.map(|(most, by)| (most, i, by))
    });
    let mut found: Vec<_> = found.into_iter().flatten().collect();
    found.sort_by_key(|f| (std::cmp::Reverse(f.0), f.1));
    let mut fixes: Vec<Fix> = Vec::new();
    for (saved, i, by) in found {
        // Presses close together are usually the same mistake.
        if fixes.len() == MOST_FIXES || fixes.iter().any(|f| f.tick.abs_diff(plan[i].tick) < 90) {
            continue;
        }
        let mut better = plan.clone();
        better[i] = plan[i].moved(by);
        let mut tape = Tape::blank(tape.settled);
        if play(moments[0].clone(), &better, whole, Some(&mut tape), |_| ()).is_some() {
            fixes.push(Fix { press: plan[i].press, tick: plan[i].tick, later: by, saved, tape });
        }
    }
    fixes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::assets;
    use crate::sim::bot::{self, Style};
    use crate::sim::level::id_of;

    fn look(level: &Arc<Level>, tape: &Tape) -> Vec<Fix> {
        review(level, 5, &Mods::default(), tape, &Progress::default())
    }

    /// The fast line of a level, with every press after `from` ticks a little late.
    fn sloppy(level: &Arc<Level>, late: u32) -> Option<Tape> {
        let tape = bot::run(level, Style::Fast, 5, &Mods::default(), 60 * PLAY_RATE.hz(), |_| ()).1;
        let start = Moment { sim: Sim::new(level.clone(), PLAY_RATE, 5, Mods::default()), held: Controls::default(), since: 0, next: 0 };
        let mut plan = steps(&start.sim, &tape, true);
        for (i, s) in plan.iter_mut().enumerate() {
            if s.press == Press::Jump && i % 3 == 0 {
                *s = s.moved(late as i32);
            }
        }
        let mut out = Tape::default();
        play(start, &plan, 60 * PLAY_RATE.hz(), Some(&mut out), |_| ())?;
        Some(out)
    }

    #[test]
    fn it_finds_what_was_late_and_every_promise_is_kept() {
        let mut found = 0;
        for name in ["levels/02_tumblehill.lvl", "levels/07_tailwind.lvl", "levels/10_needle_season.lvl", "levels/13_soft_landing.lvl"] {
            let level = Arc::new(Level::parse(id_of(name), &assets::text(name)).unwrap());
            let Some(tape) = sloppy(&level, 14) else { continue };
            for f in look(&level, &tape) {
                let end = f.tape.play(&level, 5, &Mods::default(), |_| ());
                assert_eq!((end.outcome, end.ticks + f.saved), (Outcome::Finished, tape.ticks()), "level {}", level.id);
                println!("{} {:?} at {} should be {} later: saves {}", level.id, f.press, f.tick, f.later, f.saved);
                found += 1;
            }
        }
        assert!(found >= 3, "only {found} improvements found in four sloppy runs");
    }

    #[test]
    fn a_run_that_never_finished_has_nothing_to_teach() {
        let level = Arc::new(Level::parse("01", &assets::text("levels/01_first_gallop.lvl")).unwrap());
        let mut tape = Tape::default();
        (0..100).for_each(|_| tape.note(&Controls::default()));
        assert!(look(&level, &tape).is_empty());
    }
}
