//! Unicorns that run the level while it is being drawn. One sets off every five seconds, by the real rules and with
//! nobody's help, so whoever is drawing sees at once whether a gap can be jumped and a wall climbed. When the level
//! changes under them they carry on from where they are.
//!
//! They are clever enough to see that a gap is too wide, and would only stand there. But most levels have such a gap for
//! as long as they are being drawn, and how far short a jump falls is what whoever is drawing wants to know. So before long
//! they take a run-up and jump anyway.
//!
//! And they learn. While the level stays as it is the way is practised meanwhile (see `coach.rs`), and whoever sets off next
//! goes the best way known by then. Now and then one of them shows something that was tried and is no quicker.

use super::super::play::{Play, Signal};
use super::super::save::clock;
use super::super::trace::Trace;
use super::super::view::Cues;
use super::coach::Coach;
use crate::engine::audio::Audio;
use crate::engine::input::{Bindings, Hands};
use crate::sim::V2;
use crate::sim::bot::{Bot, Style, pays_to_kick_off};
use crate::sim::level::Level;
use crate::sim::practice::Run;
use crate::sim::PLAY_RATE;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

/// Seconds between one and the next.
pub const EVERY: f32 = 5.0;
/// How many seconds before one sets off it is found out how it should begin.
const ASKS_AHEAD: f32 = 0.4;
/// No more than this many at a time, however long the level is.
const MOST: usize = 6;
/// How long the mark stays that shows where one of them ended.
pub const MARKED: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    /// At the goal, in so many ticks.
    Home(u32),
    Lost,
    /// Into a gap that it knew was too wide.
    TooFar,
    /// It could see no way on.
    Stuck,
}

/// Where one of them ended, and how.
#[derive(Debug, Clone, Copy)]
pub struct Mark {
    pub at: V2,
    pub fate: Fate,
    pub age: f32,
}

pub struct Racer {
    pub play: Play,
    pub cues: Cues,
    /// How many tiles from the goal it has been at the nearest, going by columns, and for how many seconds it has not got
    /// any nearer than that.
    nearest: f64,
    waited: f32,
    /// It has jumped without knowing where to.
    leapt: bool,
    /// Whether it goes by what has been learnt.
    pub way: Way,
    /// The level has changed since, so what it learnt may not work any more.
    doubts: bool,
}

/// Which way somebody goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Whichever it finds for itself.
    Own,
    /// The best that is known.
    Best,
    /// Another one, to see.
    Trying,
}

/// A gap wider than this in tiles is out of reach of any gallop.
const WIDE: i32 = 7;
/// How many tiles ahead it may begin, and for how many seconds somebody hesitates in front of it.
const NEAR: i32 = 8;
const HESITATES: f32 = 2.5;
/// Seconds a level has to be left alone before it is worth practising.
const SETTLED: f32 = 0.7;

/// Ticks of difference that are worth a word: less than this nobody can see.
const TELLS: u32 = 15;

fn seconds(ticks: u32) -> String {
    format!("{:.2}", ticks as f32 / PLAY_RATE.hz() as f32)
}

/// Whether there is a gap at least so many tiles wide just ahead, with nothing under it but the way down, and nothing in it
/// that could help.
fn gap_ahead(level: &Level, at: V2, right: bool, wide: i32) -> bool {
    let (x, y) = (((at.x + 19.0) / 64.0).floor() as i32, ((at.y + 8.0) / 64.0).floor() as i32);
    let dir = if right { 1 } else { -1 };
    let inside = |c: i32| c >= 0 && c < level.w;
    let bottomless = |c: i32| inside(c) && (y..level.h).all(|r| level.cell(c, r).is_none());
    let Some(edge) = (0..NEAR).map(|i| x + dir * i).take_while(|c| !level.solid(*c, y - 1)).find(|c| bottomless(*c)) else { return false };
    let across = (0..level.w).map(|i| edge + dir * i).take_while(|c| bottomless(*c)).count() as i32;
    let (from, to) = (edge.min(edge + dir * across), edge.max(edge + dir * across));
    let within = |x: f64, w: i32| x < (to + 1) as f64 && x + w as f64 > (from - 1) as f64;
    let helps = level.swings.iter().any(|s| within(s.x, 1))
        || level.balloons.iter().any(|b| within(b.0, 1))
        || level.cannons.iter().any(|c| within(c.x as f64, 1))
        || level.crumbles.iter().chain(&level.chimes).any(|c| within(c.0 as f64, c.2))
        || level.springs.iter().any(|s| within(s.0 as f64, 1))
        || level.winds.iter().any(|w| within(w.x as f64, w.w));
    across >= wide && !helps
}

impl Racer {
    /// Sees whether what it learnt still works, and finds its own way from here if not.
    fn think_twice(&mut self) {
        self.doubts = false;
        let Some(bot) = self.play.bot.as_ref().filter(|b| b.has_tape() && !b.still_gets_there(&self.play.sim)) else { return };
        let held = bot.holds();
        let mut own = Bot::runner(&self.play.sim.level, false);
        own.take_over(held);
        (self.play.bot, self.way) = (Some(own), Way::Own);
    }

    /// Sees whether it is getting anywhere, and if not, whether it should just jump.
    fn take_heart(&mut self, dt: f32) {
        if self.way != Way::Own {
            return;
        }
        let sim = &self.play.sim;
        let (at, goal) = (sim.player.body.pos, sim.level.goal.0 as f64);
        let far = (goal - at.x / 64.0).abs();
        // Halfway over a gap is nowhere yet.
        if far < self.nearest - 0.5 && sim.player.body.on_floor {
            (self.nearest, self.waited, self.leapt) = (far, 0.0, false);
        }
        self.waited += dt;
        if self.leapt || !sim.player.body.on_floor {
            return;
        }
        let right = goal > at.x / 64.0;
        let gave_up = self.play.bot.as_ref().is_some_and(|b| b.gave_up());
        if gave_up && gap_ahead(&sim.level, at, right, 1) || self.waited > HESITATES && gap_ahead(&sim.level, at, right, WIDE) {
            self.leapt = true;
            self.waited = 0.0;
            self.play.bot = Some(Bot::leap(right));
        }
    }

    /// It has jumped, and against all odds is standing somewhere. So it looks for a way on from there.
    fn look_round(&mut self) {
        if self.leapt && self.waited > 3.0 && self.play.sim.player.body.on_floor {
            self.play.bot = Some(Bot::new(&self.play.sim.level, Style::Runner));
            self.waited = 0.0;
        }
    }
}

pub struct Racers {
    level: Arc<Level>,
    pub on: bool,
    /// Seconds until the next sets off.
    pub next: f32,
    asked: bool,
    /// The first of them set off first.
    pub all: Vec<Racer>,
    pub marks: Vec<Mark>,
    /// Whether it pays to begin with a launch off the wall behind the start: on which level that is known, what is known,
    /// and what is just being found out. It takes a hundredth of a second, which would show, so it is done to one side
    /// before the next sets off.
    kicks: Option<(String, bool)>,
    asking: Option<Receiver<(String, bool)>>,
    /// Who has them learn, for the level as it is.
    coach: Option<Coach>,
    /// The best run there was before the level was last changed.
    old: Option<Run>,
    /// Seconds since that, and since somebody last had second thoughts.
    unchanged: f32,
    since_doubt: f32,
    /// Whether anybody is there to watch.
    pub awake: bool,
    /// The quickest that has been seen on the level as it is, and the time of the last one that tried something.
    record: Option<u32>,
    shown: u32,
    sent: u32,
    /// The way the last one went.
    pub trail: Option<Trace>,
    /// Nobody hears them, and nobody has hold of them.
    audio: Audio,
    hands: Hands,
    bindings: Bindings,
}

impl Racers {
    pub fn new(level: Arc<Level>) -> Self {
        Self {
            level,
            on: false,
            next: 0.0,
            asked: false,
            all: Vec::new(),
            marks: Vec::new(),
            kicks: None,
            asking: None,
            coach: None,
            old: None,
            unchanged: 0.0,
            since_doubt: 0.0,
            awake: true,
            record: None,
            shown: 0,
            sent: 0,
            trail: None,
            audio: Audio::silent(),
            hands: Hands::default(),
            bindings: Bindings::default(),
        }
    }

    /// Has them run, or stops it. Returns which.
    pub fn toggle(&mut self) -> bool {
        self.on = !self.on;
        self.next = 0.0;
        if !self.on {
            self.all.clear();
            (self.trail, self.asked, self.coach, self.record) = (None, false, None, None);
        }
        self.on
    }

    /// Sends one off now.
    pub fn send(&mut self) {
        self.asked = true;
    }

    /// The level has changed.
    pub fn refit(&mut self, level: Arc<Level>) {
        let same = level.id == self.level.id && level.spawn == self.level.spawn;
        self.level = level;
        if !same {
            // What has been learnt is where the next begin, if it is any good on the new one.
            if let Some(best) = self.coach.take().and_then(|c| c.learnt().best.clone()) {
                self.old = Some(best);
            }
            (self.unchanged, self.record) = (0.0, None);
        }
        for r in &mut self.all {
            r.play.refit(self.level.clone());
            r.doubts |= !same;
            if let Some(b) = &mut r.play.bot {
                b.relearn(&self.level);
            }
            r.cues = Cues::new(&r.play);
        }
    }

    /// Everything has moved, so nobody is where they were. The next sets off at once.
    pub fn start_over(&mut self) {
        self.all.clear();
        self.old = None;
        self.next = 0.0;
    }

    /// Nobody was looking for a while, and nothing happened meanwhile.
    pub fn rest(&mut self, now: Instant) {
        self.all.iter_mut().for_each(|r| r.play.resume(now));
    }

    fn set_off(&mut self, now: Instant) {
        let (hearts, mods) = self.level.terms();
        let mut play = Play::new(self.level.clone(), 0, hearts, mods, now);
        play.slows = false;
        self.sent += 1;
        if let Some((run, way)) = self.learnt_way() {
            play.autoplay_by(Bot::by_tape(run.tape));
            self.all.push(Racer { cues: Cues::new(&play), play, nearest: f64::INFINITY, waited: 0.0, leapt: false, way, doubts: false });
            return;
        }
        let kicks = match &self.kicks {
            Some((id, kicks)) if *id == self.level.id => *kicks,
            _ => pays_to_kick_off(&self.level),
        };
        self.kicks = Some((self.level.id.clone(), kicks));
        play.autoplay_by(Bot::runner(&self.level, kicks));
        self.all.push(Racer { cues: Cues::new(&play), play, nearest: f64::INFINITY, waited: 0.0, leapt: false, way: Way::Own, doubts: false });
    }

    /// The way the next should go, if anything is known: a better one than has been seen, or else, every other time,
    /// something else that was tried.
    fn learnt_way(&mut self) -> Option<(Run, Way)> {
        let known = self.coach.as_mut()?.look().clone();
        let best = known.best?;
        let news = self.record.is_none_or(|r| best.ticks < r);
        if let Some(other) = known.other.filter(|o| !news && self.sent.is_multiple_of(2) && o.ticks != self.shown && o.ticks > best.ticks + TELLS) {
            self.shown = other.ticks;
            return Some((other, Way::Trying));
        }
        Some((best, Way::Best))
    }

    /// How many ways have been tried, and the best time in ticks.
    pub fn learnt(&self) -> Option<(u32, u32)> {
        let l = self.coach.as_ref()?.learnt();
        Some((l.tries, l.best.as_ref()?.ticks))
    }

    /// Has them learn, once the level has been left alone for a moment and as long as somebody is watching.
    fn learn(&mut self, dt: f32) {
        self.unchanged += dt;
        self.since_doubt += dt;
        if self.on && self.awake {
            match &mut self.coach {
                Some(c) => drop(c.look()),
                None if self.unchanged > SETTLED => self.coach = Some(Coach::new(self.level.clone(), self.old.take())),
                None => {}
            }
        }
        // One at a time and not too often, for whoever is drawing changes the level with every stroke.
        if self.since_doubt > 0.12
            && let Some(r) = self.all.iter_mut().find(|r| r.doubts)
        {
            r.think_twice();
            self.since_doubt = 0.0;
        }
    }

    /// Finds out in good time whether the next should kick off.
    fn ask_ahead(&mut self) {
        if let Some(got) = self.asking.as_ref().and_then(|a| a.try_recv().ok()) {
            (self.kicks, self.asking) = (Some(got), None);
        }
        let known = self.kicks.as_ref().is_some_and(|k| k.0 == self.level.id);
        let learnt = self.coach.as_ref().is_some_and(|c| c.learnt().best.is_some());
        if self.on && self.next < ASKS_AHEAD && !known && !learnt && self.asking.is_none() {
            let (tell, asking) = channel();
            let level = self.level.clone();
            std::thread::spawn(move || drop(tell.send((level.id.clone(), pays_to_kick_off(&level)))));
            self.asking = Some(asking);
        }
    }

    /// Returns something worth saying, if anything is.
    pub fn animate(&mut self, dt: f32, now: Instant) -> Option<String> {
        self.next -= dt;
        self.learn(dt);
        self.ask_ahead();
        if self.asked || self.on && self.next <= 0.0 {
            (self.asked, self.next) = (false, EVERY);
            if self.all.len() < MOST {
                self.set_off(now);
            }
        }
        self.marks.iter_mut().for_each(|m| m.age += dt);
        self.marks.retain(|m| m.age < MARKED);
        let mut said = None;
        for i in (0..self.all.len()).rev() {
            let r = &mut self.all[i];
            let end = r.play.advance(now, &mut VecDeque::new(), &mut self.hands, &self.bindings, &mut self.audio);
            let t = r.play.between(now);
            r.play.animate(dt, dt, t);
            r.cues.update(&r.play, dt);
            r.play.was_hurt = false;
            r.take_heart(dt);
            r.look_round();
            let fate = if end == Some(Signal::Finished) {
                Fate::Home(r.play.sim.ticks)
            } else if r.play.tries > 1 {
                if r.leapt { Fate::TooFar } else { Fate::Lost }
            } else if r.play.bot.as_ref().is_some_and(|b| b.gave_up()) {
                Fate::Stuck
            } else {
                continue;
            };
            let mut gone = self.all.remove(i);
            // A lost one has begun again already, and what it did is kept with its failures.
            let trace = if matches!(fate, Fate::Lost | Fate::TooFar) { gone.play.failed.pop().map(|a| a.trace) } else { Some(std::mem::take(&mut gone.play.attempt.trace)) };
            let Some(trace) = trace else { continue };
            if let Some(p) = trace.points.last() {
                // Whoever fell out of the level is marked where that can be seen.
                let foot = self.level.h as f64 * 64.0;
                self.marks.push(Mark { at: V2::new(p.x as f64, (p.y as f64).min(foot)), fate, age: 0.0 });
            }
            self.trail = Some(trace);
            said = match fate {
                Fate::Home(ticks) => {
                    let before = self.record;
                    self.record = Some(before.map_or(ticks, |r| r.min(ticks)));
                    match before {
                        None => Some(format!("It made it, in {}", clock(ticks))),
                        Some(r) if ticks + TELLS < r => Some(format!("{}, and that is {} s quicker. It learns.", clock(ticks), seconds(r - ticks))),
                        Some(r) if gone.way == Way::Trying => Some(format!("It tried something else: {} s slower. Back to the old way.", seconds(ticks - r))),
                        // Nobody wants to hear the same every five seconds.
                        _ => said,
                    }
                }
                Fate::Stuck => Some("It cannot see a way on from here.".into()),
                Fate::Lost | Fate::TooFar => said,
            };
        }
        said
    }
}

#[cfg(test)]
mod tests {
    use super::super::plan::{Plan, Tile};
    use super::*;
    use crate::sim::level::Material;
    use std::time::Duration;

    fn level(gap: bool) -> Arc<Level> {
        let mut p = Plan::fresh();
        p.fill((0, 19, 80, 5), Tile::flat(Material::Rock));
        if gap {
            p.fill((20, 19, 30, 5), Tile::AIR);
        }
        Arc::new(p.to_level().unwrap())
    }

    fn run(racers: &mut Racers, now: &mut Instant, seconds: f32) -> Vec<String> {
        let mut said = Vec::new();
        for _ in 0..(seconds * 60.0) as u32 {
            *now += Duration::from_micros(16_667);
            said.extend(racers.animate(1.0 / 60.0, *now));
        }
        said
    }

    #[test]
    fn one_sets_off_every_five_seconds() {
        let (mut r, mut now) = (Racers::new(level(false)), Instant::now());
        assert!(run(&mut r, &mut now, 6.0).is_empty() && r.all.is_empty(), "nobody asked");
        assert!(r.toggle());
        run(&mut r, &mut now, 1.0);
        assert_eq!(r.all.len(), 1);
        run(&mut r, &mut now, 4.5);
        assert_eq!(r.all.len(), 2, "the second is off after five seconds");
        let said = run(&mut r, &mut now, 10.0);
        assert!(said[0].starts_with("It made it"), "{said:?}");
        assert!(matches!(r.marks.last().unwrap().fate, Fate::Home(_)) && r.trail.is_some());
        assert!(!r.toggle() && r.all.is_empty());
    }

    /// What anybody who is still drawing wants to see: how far short it falls.
    #[test]
    fn a_gap_too_wide_is_jumped_as_far_as_it_goes() {
        for right in [true, false] {
            let mut p = Plan::fresh();
            if !right {
                (p.spawn, p.goal) = ((74, 19), (6, 19));
            }
            let (mut r, mut now) = (Racers::new(Arc::new(p.to_level().unwrap())), Instant::now());
            r.send();
            run(&mut r, &mut now, 9.0);
            assert!(r.all.is_empty() && r.marks.last().is_some_and(|m| m.fate == Fate::TooFar), "to the right: {right}");
            // The ground ends at 14 and begins again at 66. It left right at the edge, and got as far as a gallop goes.
            let xs = || r.trail.as_ref().unwrap().points.iter().filter(|p| p.y < 19.0 * 64.0).map(|p| p.x / 64.0);
            let far = if right { xs().fold(0.0, f32::max) - 14.0 } else { 66.0 - xs().fold(99.0, f32::min) };
            assert!((3.5..8.0).contains(&far), "it got {far} tiles over the gap");
        }
    }

    /// Where there is something to wait for, or another way round, nobody jumps to their death.
    #[test]
    fn nobody_leaps_where_there_is_a_way() {
        let levels = crate::game::levels().unwrap();
        let ids = ["02", "05", "11", "16", "20", "23", "23b", "26", "30", "31", "34", "42"];
        let some: Vec<_> = levels.iter().filter(|l| ids.contains(&l.id.as_str())).collect();
        assert_eq!(some.len(), ids.len());
        crate::threads::parallel(&some, crate::threads::spare(), |_, l| {
            let (mut r, mut now) = (Racers::new((*l).clone()), Instant::now());
            r.send();
            for _ in 0..60 {
                run(&mut r, &mut now, 1.0);
                assert!(r.all.iter().all(|r| !r.leapt), "level {}", l.id);
                if r.all.is_empty() {
                    break;
                }
            }
            assert!(matches!(r.marks.last().map(|m| m.fate), Some(Fate::Home(_))), "level {}: {:?}", l.id, r.marks.last());
        });
    }

    /// On its first go it runs past a good deal of what there is to launch off, and before long it does not.
    #[test]
    fn they_get_quicker_and_keep_what_they_know_when_something_changes() {
        let build = |more: bool| {
            let level = crate::game::levels().unwrap().into_iter().find(|l| l.id == "07").unwrap();
            let mut p = Plan::from_level(&level);
            if more {
                // Somewhere in the sky, where nobody goes.
                p.set(100, 0, Tile::flat(Material::Rock));
            }
            Arc::new(p.to_level().unwrap())
        };
        let (mut r, mut now) = (Racers::new(build(false)), Instant::now());
        r.toggle();
        // Real time has to go by as well, for they practise in it.
        let mut watch = |r: &mut Racers, enough: &dyn Fn(&Racers) -> bool| {
            let began = Instant::now();
            let mut said = Vec::new();
            while !enough(r) {
                assert!(began.elapsed() < Duration::from_secs(240), "nothing is learnt: {:?}, {said:?}", r.learnt());
                said.extend(run(r, &mut now, 0.25));
                std::thread::sleep(Duration::from_millis(12));
            }
            said
        };
        watch(&mut r, &|r| r.record.is_some());
        let first = r.record.unwrap();
        let said = watch(&mut r, &|r| r.record.is_some_and(|t| t < first - 240));
        assert!(said.iter().any(|s| s.contains("quicker")), "{said:?}");
        let best = r.record.unwrap();
        // What they know still works, so they do not begin all over again.
        r.refit(build(true));
        assert!(r.record.is_none() && r.old.is_some());
        watch(&mut r, &|r| r.learnt().is_some());
        let again = r.learnt().unwrap().1;
        assert!(again <= best, "{first} at first, {best} at best, and {again} right after the change");
        // Nobody is looking, so nobody practises, and to stop it is to stop it.
        r.toggle();
        assert!(r.coach.is_none() && r.all.is_empty());
    }

    #[test]
    fn they_carry_on_when_the_ground_changes() {
        let (mut r, mut now) = (Racers::new(level(true)), Instant::now());
        r.send();
        run(&mut r, &mut now, 1.0);
        let at = r.all[0].play.sim.player.body.pos;
        r.refit(level(false));
        assert_eq!(r.all[0].play.sim.player.body.pos, at);
        run(&mut r, &mut now, 12.0);
        assert!(matches!(r.marks.last().map(|m| m.fate), Some(Fate::Home(_)) | None) && r.all.is_empty(), "the gap was filled in just in time");
    }
}
