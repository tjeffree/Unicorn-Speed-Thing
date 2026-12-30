//! Learning a level by trying things. It begins with a run that gets to the goal. Then it goes back to some moment of it,
//! does something else there, such as stabbing the platform overhead and launching off it, and plays on from where that
//! leads. If it is there sooner, that is a habit from now on: whenever it comes past that place, it does that. If not, it
//! is back to the old way. In the same way it drops habits again that are no use any more, and sharpens its timing.
//!
//! Habits belong to places and not to times, so whatever it learns about the beginning of a level does not cost it what it
//! knows about the end.
//!
//! All of it is played by the real rules, so whatever it finds can be done. It knows nothing about the level beforehand and
//! has no clock: the same level and as many tries always come to the same run.

use super::bot::{Bot, Style};
use super::level::Level;
use super::tape::Tape;
use super::{Controls, Event, Outcome, PLAY_RATE, Sim, V2};
use crate::chance;
use std::sync::Arc;

const SECOND: u32 = PLAY_RATE.0 * 60;
/// Ticks between the moments of a run it can go back to.
const EVERY: u32 = 24;
/// It gives up on a first run that takes longer than this.
const LONGEST: u32 = SECOND * 120;
/// A trick has to come off within this time.
const TRICK_MOST: u32 = SECOND * 5 / 4;
/// A try is broken off once it is this far behind the way it is meant to improve on. A launch may take a run-up.
const BEHIND: u32 = SECOND * 3 / 2;
/// How much slower than the best a try may be and still be worth showing.
const WORTH_SHOWING: f64 = 1.3;
/// How near a place counts as there, going by height.
const THERE: f64 = 80.0;

/// A way to the goal.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub tape: Arc<Tape>,
    /// Which is also how long the tape is.
    pub ticks: u32,
    /// What it had got used to doing by then.
    habits: Vec<Habit>,
}

/// What came of a try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Came {
    /// There sooner than ever, by so many ticks, or there at all for the first time.
    Better(u32),
    /// There as well, but no sooner.
    Slower,
    Nothing,
}

/// Something to do when it comes past a place.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Habit {
    at: V2,
    /// Which way it is going then, and which way the trick is done.
    going: bool,
    right: bool,
    trick: usize,
}

/// A moment to go back to.
struct Moment {
    sim: Sim,
    held: Controls,
}

/// How a run went, and by which habits.
struct Played {
    tape: Tape,
    end: Sim,
    habits: Vec<Habit>,
    /// Whether there was a launch in what was new about it.
    launched: bool,
}

impl Played {
    fn is_home(&self) -> bool {
        self.end.outcome == Outcome::Finished
    }
}

pub struct Practice {
    level: Arc<Level>,
    pub best: Option<Run>,
    /// The latest try that did something new and got there, but not as soon.
    pub other: Option<Run>,
    habits: Vec<Habit>,
    /// The run that those habits come to. It may be a little behind the best, whose timing has been sharpened.
    base: Tape,
    base_ticks: u32,
    moments: Vec<Moment>,
    /// How far from the goal it is at each of them at the nearest so far, by the map.
    pace: Vec<f64>,
    /// One that finds its own way, before it has looked at anything.
    finder: Bot,
    seed: u32,
    pub tries: u32,
    /// Tries since it last got better.
    pub since: u32,
}

/// Things to do that running on would not come to, for either direction. `>` is that way and `<` the other.
const TRICKS: [&[&str]; 12] = [
    // Into whatever is overhead, and off along it.
    &[">", "ceiling"],
    &[">", "wait 6", "ceiling"],
    &[">", "kick on", "jump 30", "until stuck", "kick off", "jump off", "wait 1", "kick on", "wait 1", "kick off", "wait 4", "ceiling"],
    // Into the wall ahead, and back off it, or up it.
    &[">", "jump 24", "kick on", "until stuck", "kick off", "<", "wait 1", "kick on", "wait 1", "kick off"],
    &[">", "jump 24", "kick on", "until stuck", "kick off", "jump off", "wait 1", "jump 30", "wait 1"],
    // Back to a wall that has been passed, and off it.
    &["<", "jump 12", "kick on", "until stuck", "kick off", ">", "wait 1", "kick on", "wait 1", "kick off"],
    // Horn out on the way through the air, for whatever is there.
    &[">", "kick on", "until stuck", "kick off", "wait 1", "kick on", "wait 1", "kick off"],
    &[">", "jump 24", "wait 8"],
    &[">", "jump 8", "wait 8"],
    &[">", "wait 24"],
    &[">", "jumpblink"],
    &["blinkdown"],
];

fn script(h: &Habit) -> Bot {
    let (on, back) = if h.right { ("right", "left") } else { ("left", "right") };
    Bot::scripted(TRICKS[h.trick].iter().map(|l| match *l {
        ">" => on,
        "<" => back,
        other => other,
    }))
}

impl Practice {
    /// Begins with a run of its own, or with what is left of an old one, if there is one: from where that no longer works,
    /// because the level has been changed since, it finds its own way.
    pub fn new(level: Arc<Level>, old: Option<&Run>) -> Self {
        let mut p = Self {
            finder: Bot::runner(&level, false),
            level,
            best: None,
            other: None,
            habits: Vec::new(),
            base: Tape::default(),
            base_ticks: LONGEST,
            moments: Vec::new(),
            pace: Vec::new(),
            seed: 20_261_229,
            tries: 0,
            since: 0,
        };
        let first = p.on_its_own();
        let again = old.and_then(|t| p.pick_up(t));
        // Whichever is the quicker. One that did not get there is still somewhere to begin.
        let start = match again {
            Some(a) if !first.is_home() || a.end.ticks < first.end.ticks => a,
            _ => first,
        };
        if start.is_home() {
            p.best = Some(Run { ticks: start.end.ticks, tape: Arc::new(start.tape.clone()), habits: start.habits.clone() });
        }
        p.go_by(start);
        p
    }

    fn start(&self) -> Sim {
        let (hearts, mods) = self.level.terms();
        Sim::new(self.level.clone(), PLAY_RATE, hearts, mods)
    }

    fn on_its_own(&self) -> Played {
        let mut sim = self.start();
        let (mut bot, mut tape) = (Bot::new(&self.level, Style::Runner), Tape::default());
        while sim.outcome == Outcome::Playing && sim.ticks < LONGEST && !bot.gave_up() {
            let c = bot.play();
            tape.note(&c);
            sim.step(&c);
            bot.watch(&sim);
        }
        Played { tape, end: sim, habits: Vec::new(), launched: false }
    }

    /// Follows an old run for as long as that goes well, and goes on alone from a little before it does not. Whatever it had
    /// got used to doing further on, it still does.
    fn pick_up(&self, old: &Run) -> Option<Played> {
        let mut sim = self.start();
        let (mut key, mut held) = (0, Controls::default());
        let mut kept = vec![(sim.clone(), held, self.finder.far(&sim))];
        while sim.outcome == Outcome::Playing && sim.ticks < old.ticks {
            let c = old.tape.at(sim.ticks, &mut key);
            held = c.held();
            sim.step(&c);
            if sim.ticks.is_multiple_of(SECOND / 4) {
                kept.push((sim.clone(), held, self.finder.far(&sim)));
            }
        }
        if sim.outcome == Outcome::Finished {
            return Some(Played { tape: old.tape.up_to(sim.ticks), end: sim, habits: old.habits.clone(), launched: false });
        }
        // It got on well until it was as near as it ever came. That is often too late to do anything about it, so it tries
        // from further and further back as well.
        let nearest = (0..kept.len()).min_by(|a, b| kept[*a].2.total_cmp(&kept[*b].2))?;
        let from = [0, 1, 2, 4, 8, 16].into_iter().filter_map(|back| nearest.checked_sub(back));
        let runs = from.filter_map(|i| {
            let (sim, held, _) = kept[i].clone();
            let tape = old.tape.up_to(sim.ticks);
            self.play_on(sim, held, tape, None, &old.habits, LONGEST, false).filter(Played::is_home)
        });
        runs.min_by_key(|r| r.end.ticks).map(|r| Played { habits: old.habits.clone(), ..r })
    }

    /// Takes a run as the one to change from now on, and notes the moments of it.
    fn go_by(&mut self, run: Played) {
        let (mut sim, mut key) = (self.start(), 0);
        self.moments = vec![Moment { sim: sim.clone(), held: Controls::default() }];
        self.pace = vec![self.finder.far(&sim)];
        while sim.outcome == Outcome::Playing && sim.ticks < run.tape.ticks() {
            let c = run.tape.at(sim.ticks, &mut key);
            sim.step(&c);
            if sim.ticks.is_multiple_of(EVERY) && sim.outcome == Outcome::Playing {
                let nearest = self.pace.last().map_or(f64::MAX, |f| f.min(self.finder.far(&sim)));
                self.pace.push(nearest);
                self.moments.push(Moment { sim: sim.clone(), held: c.held() });
            }
        }
        self.base_ticks = if run.is_home() { run.end.ticks } else { LONGEST };
        (self.base, self.habits) = (run.tape, run.habits);
    }

    /// Ticks it took to come this near the goal, the way it goes now.
    fn due(&self, far: f64) -> u32 {
        self.pace.partition_point(|f| *f > far) as u32 * EVERY
    }

    fn roll(&mut self, n: usize) -> usize {
        (chance::roll(&mut self.seed) * n as f32) as usize % n
    }

    /// Plays on from somewhere until it is over or `most` ticks have gone, beginning with one thing if there is one to try,
    /// and then by itself, with the habits it has wherever it comes past their places. If it is in a hurry it is over as
    /// soon as it has fallen too far behind.
    #[allow(clippy::too_many_arguments)]
    fn play_on(&self, mut sim: Sim, mut held: Controls, mut tape: Tape, first: Option<Habit>, habits: &[Habit], most: u32, hurry: bool) -> Option<Played> {
        let mut used = vec![false; habits.len()];
        let (mut kept, mut launched) = (Vec::new(), false);
        let begin = |h: &Habit, sim: &Sim, held: Controls| {
            let mut bot = script(h);
            bot.take_over(held);
            bot.watch_all(sim);
            bot
        };
        let alone = |sim: &Sim, held: Controls| {
            let mut bot = self.finder.clone();
            bot.take_over(held);
            bot.watch(sim);
            bot
        };
        let mut trick = first.map(|h| (begin(&h, &sim, held), h, sim.ticks));
        let mut finder = if trick.is_none() { Some(alone(&sim, held)) } else { None };
        while sim.outcome == Outcome::Playing && sim.ticks < most {
            let before = sim.player.body.pos;
            let bot = match (&mut trick, &mut finder) {
                (Some((bot, ..)), _) => bot,
                (None, Some(bot)) => bot,
                _ => return None,
            };
            let c = bot.play();
            held = c.held();
            tape.note(&c);
            sim.step(&c);
            bot.watch(&sim);
            let gave_up = bot.gave_up();
            if let Some((bot, habit, began)) = &mut trick {
                let trying = kept.is_empty() && first.is_some();
                launched |= trying && sim.events.contains(&Event::Kick);
                let late = sim.ticks > *began + TRICK_MOST;
                if bot.is_over() || late {
                    if late && trying {
                        return None;
                    }
                    if !late {
                        kept.push(*habit);
                    }
                    held = bot.holds();
                    (trick, finder) = (None, Some(alone(&sim, held)));
                }
                continue;
            }
            if gave_up {
                break;
            }
            let now = sim.player.body.pos;
            let past = |h: &Habit| (before.x - h.at.x) * (now.x - h.at.x) <= 0.0 && (now.y - h.at.y).abs() < THERE && (sim.player.body.vel.x >= 0.0) == h.going;
            if let Some(i) = (0..habits.len()).find(|i| !used[*i] && past(&habits[*i])) {
                used[i] = true;
                trick = Some((begin(&habits[i], &sim, held), habits[i], sim.ticks));
                finder = None;
            } else if hurry && sim.ticks.is_multiple_of(SECOND / 4) && sim.ticks > self.due(self.finder.far(&sim)) + BEHIND {
                return None;
            }
        }
        Some(Played { tape, end: sim, habits: kept, launched })
    }

    /// Tries one thing.
    pub fn try_one(&mut self) -> Came {
        self.tries += 1;
        self.since += 1;
        // Timing comes last, when there is little else to find.
        let settled = self.since > 120;
        let got = match self.roll(12) {
            0..=1 if self.best.is_some() => self.nudge(),
            2..=6 if self.best.is_some() && settled => self.nudge(),
            7 if !self.habits.is_empty() => self.drop_one(),
            8 => self.think_again(),
            _ => self.trick(),
        };
        let Some(got) = got.filter(Played::is_home) else { return Came::Nothing };
        let ticks = got.end.ticks;
        let run = Run { ticks, tape: Arc::new(got.tape.clone()), habits: got.habits.clone() };
        let was = self.best.as_ref().map(|b| b.ticks);
        let new = got.launched;
        if ticks < self.base_ticks {
            self.since = 0;
            self.go_by(got);
        }
        if was.is_none_or(|b| ticks < b) {
            (self.best, self.other) = (Some(run), None);
            return Came::Better(was.map_or(0, |b| b - ticks));
        }
        if new {
            self.other = Some(run);
        }
        Came::Slower
    }

    /// A moment of the run to go back to.
    fn moment(&mut self) -> usize {
        let n = self.moments.len();
        // Without a way to the goal, what matters is where it got stuck.
        if self.best.is_none() { n - 1 - self.roll(n.min(60)) } else { self.roll(n) }
    }

    /// Those of its habits that come after a moment, going by when their places are passed.
    fn after(&self, moment: usize) -> Vec<Habit> {
        let ticks = |h: &Habit| self.moments.iter().position(|m| (m.sim.player.body.pos - h.at).length() < THERE * 1.5).unwrap_or(0);
        self.habits.iter().filter(|h| ticks(h) >= moment).copied().collect()
    }

    fn before(&self, moment: usize) -> Vec<Habit> {
        let after = self.after(moment);
        self.habits.iter().filter(|h| !after.contains(h)).copied().collect()
    }

    /// Goes back to a moment, plays on from there, and puts the habits from before it back in front.
    fn play_from(&self, moment: usize, first: Option<Habit>, habits: &[Habit]) -> Option<Played> {
        let m = &self.moments[moment];
        let limit = self.best.as_ref().map_or(LONGEST, |b| b.ticks);
        // Something new that is only a little slower is worth a look, and may be the way to something better.
        let most = if self.best.is_some() { ((limit as f64 * WORTH_SHOWING) as u32).max(self.base_ticks) } else { LONGEST };
        let mut got = self.play_on(m.sim.clone(), m.held, self.base.up_to(m.sim.ticks), first, habits, most, true)?;
        let mut all = self.before(moment);
        all.append(&mut got.habits);
        got.habits = all;
        Some(got)
    }

    /// Does something else at some moment.
    fn trick(&mut self) -> Option<Played> {
        let i = self.moment();
        let (trick, along) = (self.roll(TRICKS.len()), self.roll(4) > 0);
        let body = &self.moments[i].sim.player.body;
        // Mostly the way the goal is.
        let right = along == (self.level.goal.0 as f64 * 64.0 >= body.pos.x);
        let habit = Habit { at: body.pos, going: body.vel.x >= 0.0, right, trick };
        let near = |h: &Habit| (h.at - habit.at).length() < 96.0;
        let habits: Vec<Habit> = self.after(i).into_iter().filter(|h| !near(h)).collect();
        self.play_from(i, Some(habit), &habits)
    }

    /// Goes past one of the places without doing what it has got used to.
    fn drop_one(&mut self) -> Option<Played> {
        let i = self.roll(self.habits.len());
        let gone = self.habits[i];
        let there = self.moments.iter().position(|m| (m.sim.player.body.pos - gone.at).length() < THERE * 1.5).unwrap_or(0);
        let i = there.saturating_sub(2);
        let habits: Vec<Habit> = self.after(i).into_iter().filter(|h| *h != gone).collect();
        self.play_from(i, None, &habits)
    }

    /// Finds its own way from some moment, without what it had in mind when it was there.
    fn think_again(&mut self) -> Option<Played> {
        let i = self.moment();
        let habits = self.after(i);
        self.play_from(i, None, &habits)
    }

    /// The best run with one press a little sooner or later.
    fn nudge(&mut self) -> Option<Played> {
        let best = self.best.clone()?;
        let mut keys = best.tape.changes().to_vec();
        if keys.is_empty() {
            return None;
        }
        let k = self.roll(keys.len());
        let by = [1, 2, 4, 8, 16, 30][self.roll(6)] * if self.roll(2) == 0 { -1 } else { 1 };
        let from = if k == 0 { 0 } else { keys[k - 1].0 + 1 };
        let to = keys.get(k + 1).map_or(best.ticks - 1, |n| n.0.saturating_sub(1)).max(from);
        let was = keys[k].0;
        keys[k].0 = (was as i64 + by).clamp(from as i64, to as i64) as u32;
        if keys[k].0 == was {
            return None;
        }
        let tape = Tape::from_changes(keys, best.ticks, best.tape.settled)?;
        let (mut sim, mut key) = (self.start(), 0);
        while sim.outcome == Outcome::Playing && sim.ticks < best.ticks {
            sim.step(&tape.at(sim.ticks, &mut key));
        }
        Some(Played { tape: tape.up_to(sim.ticks), end: sim, habits: self.habits.clone(), launched: false })
    }
}
