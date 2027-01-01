//! A level being played: feeds input to the simulation tick by tick, and keeps what the simulation
//! does not care about, such as the camera and passing effects.
//!
//! Nothing begins until the player does something. The clock and the whole level wait for the first
//! press or push of a stick, whatever it is, so every attempt starts from the very same moment and
//! nobody can wait for a better one. It has to be made in the level: the press that chose it in a
//! menu does not count, nor does anything still held from the level before. What is held through a
//! restart does, so that running on is off again at once.
//!
//! Time slows as the unicorn is about to touch the goal. That only changes how soon the next tick is
//! played. The clock counts ticks, so it slows down too, and a time comes out exactly the same.

use super::biome::BELLS;
use super::crowd::Crowd;
use super::cushion::{Cushion, caught};
use super::lively::Lively;
use super::save::Audience;
use super::tail::{Pull, Tail, colours};
use super::tent::dashes;
use super::trace::Attempt;
use super::water::Waters;
use crate::engine::audio::Audio;
use crate::engine::input::{Bindings, Hands, Happened, What};
use crate::sim::bot::{Bot, Style};
use crate::sim::level::{Blow, Level, TILE};
use crate::sim::mods::Mods;
use crate::sim::player::{Pose, on_the_mark};
use crate::sim::{Controls, Event, Outcome, PLAY_RATE, Sim, V2, finish};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// If the machine stalls for longer than this, the game slows down rather than playing on unseen.
const MOST_BEHIND: Duration = Duration::from_millis(100);

/// The middle of the body, and a little more sky.
const CAMERA_AT: V2 = V2::new(19.0, -70.0);
const LOOK_AHEAD: f64 = 0.30;
const LOOK_DOWN: f64 = 0.14;
const MOST_LOOK: V2 = V2::new(400.0, 230.0);
/// The carnival's falls are longer, and at full speed there are 0.4 s to see where one ends.
const DIVE_DOWN: f64 = 0.19;
const MOST_DIVE: f64 = 420.0;
const LEAN_SPEED: f64 = 3.5;
/// For this long after being thrown, the camera leans this fast.
const THROWN_FOR: f64 = 0.3;
const LEAN_THROWN: f64 = 10.0;
pub const HALF_SCREEN: V2 = V2::new(960.0, 540.0);

/// Failed attempts remembered for a level, and how many ticks one has to last to be worth it.
const MOST_FAILED: usize = 60;
const SHORTEST: u32 = 60;

/// How many ticks before touching the goal time begins to slow: a fifth of a second. And how slow it
/// gets.
const AHEAD: u32 = 48;
const SLOWEST: f64 = 0.10;

/// Something that plays out and is gone.
#[derive(Debug, Clone)]
pub struct Effect {
    pub what: Passing,
    pub age: f32,
}

#[derive(Debug, Clone)]
pub enum Passing {
    Splat(V2),
    /// The unicorn as it was at the start of a blink, along the way.
    Trail { from: V2, to: V2, pose: Pose, facing: f64 },
    Shards(V2),
    /// Sound going out from a bell.
    Ring(V2),
    /// Of a balloon.
    Burst(V2),
    /// Of paper, white or gold.
    Scraps(V2, bool),
    /// From a cannon pointing at an angle, and where its marker was if it has one.
    Smoke(V2, f64, Option<f64>),
    /// Rubber or a kicker giving, and the way it faces.
    Boing(V2, V2),
    /// Where a firefly was.
    Glint(V2),
}

impl Effect {
    pub(super) fn life(&self) -> f32 {
        match self.what {
            Passing::Splat(_) => 1.05,
            Passing::Trail { .. } => 0.20,
            Passing::Shards(_) => 0.60,
            Passing::Ring(_) => 0.9,
            Passing::Burst(_) => 0.20,
            Passing::Scraps(..) => 1.1,
            Passing::Smoke(..) => 0.8,
            Passing::Boing(..) => 0.35,
            Passing::Glint(_) => 0.5,
        }
    }
}

/// Positions between which a frame is drawn.
#[derive(Debug, Clone, Default)]
struct Seen {
    pos: V2,
    camera: V2,
    shards: Vec<f64>,
    crumbles: Vec<V2>,
}

type Dashes = Vec<[(f32, f32); 2]>;

fn rings_of_light(level: &Level) -> Vec<Dashes> {
    level.swings.iter().map(|s| dashes((s.rope * TILE) as f32)).collect()
}

/// How open each sign or eye of a new version of a level is: as it was, if it was there before. Shutting them all would make
/// them flicker as the level is drawn.
fn still_open<T: PartialEq>(new: &[T], old: &[T], open: &[f32]) -> Vec<f32> {
    new.iter().map(|n| old.iter().zip(open).find(|o| o.0 == n).map_or(0.0, |o| *o.1)).collect()
}

/// What the tail feels when the unicorn is drawn at `at`.
fn pull(sim: &Sim, at: V2) -> Pull {
    let p = &sim.player;
    let spot = p.body.pos / 64.0;
    let mut wind = V2::ZERO;
    for w in &sim.level.winds {
        if w.covers(spot) {
            wind += match w.blow {
                Blow::Right => V2::new(420.0, 0.0),
                Blow::Left => V2::new(-420.0, 0.0),
                Blow::Up => V2::new(0.0, -360.0),
            };
        }
    }
    Pull { at, facing: p.facing, on_floor: p.body.on_floor, wind }
}

/// What a level tells the rest of the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Finished,
    Pause,
}

pub struct Play {
    pub sim: Sim,
    /// The place of this level in the list.
    pub index: usize,
    mods: Mods,
    pub start_hp: i32,
    /// When the next tick starts.
    due: Instant,
    before: Seen,
    after: Seen,
    look: V2,
    /// What makes a catch at speed softer to look at.
    pub(super) cushion: Cushion,
    /// Seconds of leaning fast that are left.
    flown: f64,
    pub effects: Vec<Effect>,
    /// Seconds since arriving at the level, for things that sway and shimmer.
    pub age: f64,
    /// How open each hint and each eye is.
    pub hints: Vec<f32>,
    pub eyes: Vec<f32>,
    pub bot: Option<Bot>,
    /// Ticks spent on attempts that failed since last asked.
    pub lost: u32,
    /// This attempt so far, the latest ones that failed, and how many there have been.
    pub attempt: Attempt,
    pub failed: Vec<Attempt>,
    pub tries: u32,
    /// Nothing has been pressed yet, so nothing has begun.
    pub waiting: bool,
    /// How fast time runs, 1 being as usual, and whether it may slow at the finish.
    pub pace: f64,
    pub slows: bool,
    pub crowd: Crowd,
    /// Bells struck this attempt.
    pub rings: u32,
    pub tail: Tail,
    /// Where the unicorn was when the tail last moved.
    tail_at: Pull,
    /// The ring each lantern catches in, as the ends of dashes round its middle.
    pub rings_of_light: Vec<Dashes>,
    /// What the water looks like, and what else is livelier than its picture.
    pub waters: Waters,
    pub lively: Lively,
    /// The player's health changed since the last frame.
    pub was_hurt: bool,
    pub restarted: bool,
}

impl Play {
    pub fn new(level: Arc<Level>, index: usize, hp: i32, mods: Mods, now: Instant) -> Self {
        let (sim, attempt) = Attempt::begin(&level, hp, &mods, true);
        let mut p = Self {
            attempt,
            waiting: true,
            failed: Vec::new(),
            pace: 1.0,
            slows: true,
            crowd: Crowd::nobody(Audience::Off),
            tries: 1,
            rings: 0,
            tail: Tail::new(&pull(&sim, sim.player.body.pos)),
            tail_at: pull(&sim, sim.player.body.pos),
            sim,
            index,
            mods,
            start_hp: hp,
            due: now,
            before: Seen::default(),
            after: Seen::default(),
            look: V2::ZERO,
            cushion: Cushion::default(),
            flown: 0.0,
            effects: Vec::new(),
            age: 0.0,
            hints: vec![0.0; level.hints.len()],
            eyes: vec![0.0; level.eyes.len()],
            rings_of_light: rings_of_light(&level),
            waters: Waters::new(&level),
            lively: Lively::new(&level),
            bot: None,
            lost: 0,
            was_hurt: false,
            restarted: false,
        };
        p.settle();
        p
    }

    pub fn level(&self) -> &Arc<Level> {
        &self.sim.level
    }

    pub fn autoplay(&mut self, style: Style) {
        self.autoplay_by(Bot::new(&self.sim.level, style));
    }

    pub fn autoplay_by(&mut self, bot: Bot) {
        self.bot = Some(bot);
        self.begin_again();
    }

    /// Everything back to how it starts. Bots start as they always have, a hair above the ground and
    /// without waiting: their scripts, and so the medals, depend on it.
    fn begin_again(&mut self) -> Attempt {
        self.waiting = self.bot.is_none();
        let (sim, fresh) = Attempt::begin(&self.sim.level.clone(), self.start_hp, &self.mods, self.waiting);
        self.sim = sim;
        std::mem::replace(&mut self.attempt, fresh)
    }

    /// A fresh attempt. Everything starts from the same state, so nothing carries over.
    pub fn restart(&mut self) {
        self.lost += self.sim.ticks;
        // Starting over before starting is not another try.
        self.tries += !self.waiting as u32;
        let old = self.begin_again();
        if old.trace.ticks() >= SHORTEST {
            if self.failed.len() == MOST_FAILED {
                self.failed.remove(0);
            }
            self.failed.push(old);
        }
        self.pace = 1.0;
        self.crowd.restart();
        if let Some(b) = &mut self.bot {
            *b = b.again();
        }
        self.effects.clear();
        self.rings = 0;
        (self.look, self.flown) = (V2::ZERO, 0.0);
        self.cushion.restart();
        self.tail_at = pull(&self.sim, self.sim.player.body.pos);
        self.tail.restart(&self.tail_at);
        self.waters.restart();
        self.lively.restart();
        self.restarted = true;
        self.settle();
    }

    /// Puts another version of the level under the unicorn, for the builder. A run goes on from where it is: see
    /// [`Sim::refit`]. If it has not begun yet, the unicorn waits at the start of the new level. The crowd still
    /// watches the old one.
    pub fn refit(&mut self, mut level: Arc<Level>) {
        let old = self.sim.level.clone();
        if self.bot.is_some() && level.ways.len() < old.ways.len() {
            // Only bots look at waypoints, and the cautious one would look for one that is gone.
            Arc::make_mut(&mut level).ways.clone_from(&old.ways);
        }
        self.hints = still_open(&level.hints, &old.hints, &self.hints);
        self.eyes = still_open(&level.eyes, &old.eyes, &self.eyes);
        self.rings_of_light = rings_of_light(&level);
        self.waters = Waters::new(&level);
        self.lively = Lively::new(&level);
        if self.waiting {
            self.sim.level = level;
            self.begin_again();
            let start = pull(&self.sim, self.sim.player.body.pos);
            if start.at != self.tail_at.at {
                self.tail_at = start;
                self.tail.restart(&self.tail_at);
            }
            return self.settle();
        }
        self.sim.refit(level);
        // The unicorn and the camera are on their way between two ticks and stay so. Gadgets are drawn as they are now.
        let new = self.see();
        let size = self.sim.level.size_px();
        for seen in [&mut self.before, &mut self.after] {
            let camera = seen.camera.clamp(HALF_SCREEN, size - HALF_SCREEN);
            *seen = Seen { pos: seen.pos, camera, ..new.clone() };
        }
    }

    /// Forgets the past, so nothing is drawn sliding in from where it used to be.
    fn settle(&mut self) {
        self.after = self.see();
        self.before = self.after.clone();
    }

    fn see(&self) -> Seen {
        let size = self.sim.level.size_px();
        let pos = self.sim.player.body.pos;
        Seen {
            pos: pos + V2::new(0.0, self.waters.dip()),
            camera: (pos + CAMERA_AT + self.look + self.cushion.slip()).clamp(HALF_SCREEN, size - HALF_SCREEN),
            shards: self.sim.gadgets.shards.iter().map(|s| s.fallen).collect(),
            crumbles: self.sim.gadgets.crumbles.iter().map(|c| c.offset).collect(),
        }
    }

    /// Carries on from now, as after a pause.
    pub fn resume(&mut self, now: Instant) {
        self.due = now;
    }

    /// Plays every tick that has fully passed by `now`, giving each one the input that arrived
    /// during it.
    pub fn advance(
        &mut self,
        now: Instant,
        queue: &mut VecDeque<Happened>,
        hands: &mut Hands,
        bindings: &Bindings,
        audio: &mut Audio,
    ) -> Option<Signal> {
        if now.saturating_duration_since(self.due) > MOST_BEHIND {
            self.due = now - MOST_BEHIND;
        }
        while self.due + self.tick() <= now {
            self.due += self.tick();
            while queue.front().is_some_and(|h| h.at <= self.due) {
                let h = queue.pop_front()?;
                hands.feel(h.what, bindings);
                if hands.pause || h.what == What::Focus(false) {
                    hands.pause = false;
                    return Some(Signal::Pause);
                }
            }
            if std::mem::take(&mut hands.restart) {
                audio.play("sfx_restart", 0.0);
                self.restart();
                hands.take();
                continue;
            }
            let mut controls = hands.take();
            if let Some(b) = &mut self.bot {
                controls = b.play();
            }
            if self.waiting && (hands.stale || controls == Controls::default()) {
                continue;
            }
            (self.waiting, hands.stale) = (false, false);
            self.attempt.tape.note(&controls);
            self.sim.step(&controls);
            self.attempt.trace.note(&self.sim);
            if let Some(b) = &mut self.bot {
                b.watch(&self.sim);
            }
            if self.sim.events.iter().any(|e| matches!(e, Event::Bounce { .. } | Event::LetGo(_) | Event::Fire { .. } | Event::Rip(_) | Event::Kicked { .. })) {
                self.flown = THROWN_FOR;
            }
            self.lean(1.0 / PLAY_RATE.hz() as f64);
            self.lively.feel(&self.sim);
            self.notice(audio);
            // Slows at once, and picks up again gently if the goal was missed after all.
            let pace = if self.slows { self.tension(&controls) } else { 1.0 };
            self.pace = pace.min(self.pace + 0.05);
            match self.sim.outcome {
                Outcome::Playing => {}
                Outcome::Finished => return Some(Signal::Finished),
                Outcome::Died => {
                    audio.play_home("sfx_aww", 0.0);
                    self.restart();
                }
            }
        }
        None
    }

    /// How long the next tick lasts for the player.
    fn tick(&self) -> Duration {
        Duration::from_nanos((1e9 / PLAY_RATE.hz() as f64 / self.pace) as u64)
    }

    /// How fast time should run now. It looks ahead with the real rules: only if going on like this
    /// touches the goal does time slow, so a near miss does not.
    fn tension(&self, c: &Controls) -> f64 {
        let p = &self.sim.player.body;
        let goal = finish::goal(&self.sim.level);
        let close = 140.0 + p.vel.length() * AHEAD as f64 / PLAY_RATE.hz() as f64;
        if self.sim.outcome != Outcome::Playing || !goal.grow(close).contains(p.pos) {
            return 1.0;
        }
        let mut sim = self.sim.clone();
        let c = c.held();
        for left in 0..AHEAD {
            sim.step(&c);
            match sim.outcome {
                Outcome::Playing => {}
                Outcome::Finished => return SLOWEST + (1.0 - SLOWEST) * (left as f64 / AHEAD as f64).powf(1.3),
                Outcome::Died => break,
            }
        }
        1.0
    }

    /// The camera leans ahead of fast movement, so there is time to react.
    fn lean(&mut self, dt: f64) {
        let p = &self.sim.player;
        let v = p.body.vel;
        // Nobody looks up when they jump, but being thrown goes a lot higher.
        let up = if p.thrown() || p.wet().lifted { v.y } else { v.y.max(0.0) };
        let (down, most) = if self.level().is_past_story() { (DIVE_DOWN, MOST_DIVE) } else { (LOOK_DOWN, MOST_LOOK.y) };
        let mut to = V2::new((v.x * LOOK_AHEAD).clamp(-MOST_LOOK.x, MOST_LOOK.x), (up * down).clamp(-MOST_LOOK.y, most));
        // Thrown back the other way, there is no time to swing round gently.
        self.flown -= dt;
        let mut quick = if self.flown > 0.0 { LEAN_THROWN } else { LEAN_SPEED };
        if let Some(s) = p.swing() {
            // Round and round goes the unicorn, and the lantern stays put.
            (to, quick) = ((s.at - p.body.pos - CAMERA_AT) * 0.85, LEAN_THROWN);
        } else if let Some(b) = p.loaded() {
            let (s, c) = b.angle.to_radians().sin_cos();
            (to, quick) = (V2::new(c * MOST_LOOK.x, -s * MOST_LOOK.y), LEAN_THROWN * 0.6);
        } else if caught(p) {
            // The launch will most likely go on the same way.
            to = V2::new(self.look.x, 0.0);
        }
        self.cushion.feel(p, dt);
        self.waters.feel(p, dt);
        self.look += (to - self.look) * (1.0 - (-quick * dt).exp());
        let new = self.see();
        self.before = std::mem::replace(&mut self.after, new);
        // Things that jump back to where they started should not be drawn on their way.
        for (b, a) in self.before.crumbles.iter_mut().zip(&self.after.crumbles) {
            if *a == V2::ZERO {
                *b = V2::ZERO;
            }
        }
    }

    fn notice(&mut self, audio: &mut Audio) {
        let mut rung = false;
        for e in &self.sim.events {
            let mut effect = |what| self.effects.push(Effect { what, age: 0.0 });
            let (sound, spread) = match *e {
                // Each hop of a chain sounds a little higher than the last.
                Event::Hop(faster) => {
                    self.tail.glint();
                    audio.play_at("sfx_jump", 1.0 + 0.8 * faster as f32);
                    continue;
                }
                Event::Jump if self.sim.events.iter().any(|e| matches!(e, Event::Hop(_) | Event::Crest { .. })) => continue,
                Event::Crest { at, wave, tiles } => {
                    self.waters.launched(at, wave, tiles);
                    self.tail.glint();
                    audio.play_at("sfx_crest", 1.25 - 0.35 * wave as f32);
                    continue;
                }
                Event::Splash { at, speed, under } => {
                    self.waters.splashed(at, speed, under);
                    // The harder it comes down, the deeper.
                    audio.play_at(if under { "sfx_splash" } else { "sfx_skim" }, 1.25 - 0.45 * (speed / 1400.0).min(1.0) as f32);
                    continue;
                }
                Event::Climb => ("sfx_jump", 0.05),
                Event::Jump => ("sfx_jump", 0.05),
                Event::Stick => ("sfx_stick", 0.05),
                Event::Kick => {
                    let v = self.sim.player.body.vel;
                    self.tail.launch(v.length(), v.x == 0.0);
                    self.crowd.launch();
                    // Each step up the ladder of launches is a step up the scale.
                    let step = colours(v.length()) as usize - 1;
                    audio.play_step("sfx_note", step);
                    if std::mem::take(&mut self.tail.gained) {
                        audio.play_home("sfx_sparkle", 0.0);
                    }
                    ("sfx_kick", 0.06)
                }
                Event::Hurt => {
                    self.was_hurt = true;
                    self.crowd.hurt();
                    ("sfx_hurt", 0.05)
                }
                Event::Spring => ("sfx_spring", 0.05),
                Event::Crumble => ("sfx_crumble", 0.08),
                Event::ShardLoose => ("sfx_crumble", 0.1),
                Event::Shatter(at) => {
                    effect(Passing::Shards(at));
                    ("sfx_shatter", 0.08)
                }
                Event::Bounce { at, normal, speed } => {
                    effect(Passing::Boing(at, normal));
                    self.crowd.launch();
                    audio.play_at("sfx_boing", 0.8 + 0.4 * (speed / 1600.0).min(1.0) as f32);
                    continue;
                }
                Event::Hook(_) => ("sfx_hook", 0.05),
                Event::LetGo(_) => ("sfx_letgo", 0.05),
                Event::Pop(at) => {
                    effect(Passing::Burst(at));
                    ("sfx_pop", 0.08)
                }
                Event::Load(_) => ("sfx_load", 0.03),
                Event::Fire { at, angle, marker } => {
                    effect(Passing::Smoke(at, angle, marker));
                    if marker.is_some_and(|m| !on_the_mark(m)) {
                        // More of a pop than a bang.
                        audio.play_at("sfx_boom", 1.7);
                        continue;
                    }
                    ("sfx_boom", 0.05)
                }
                Event::Tear(i) => {
                    let sheet = &self.sim.gadgets.papers[i];
                    // Where the unicorn went through, which may be a long way from its middle.
                    let at = self.sim.player.rect().centre().clamp(sheet.rect.min, sheet.rect.max);
                    effect(Passing::Scraps(at, self.sim.level.papers[i].is_gold()));
                    self.crowd.launch();
                    ("sfx_tear", 0.08)
                }
                Event::Rip(_) => ("sfx_rip", 0.08),
                Event::Kicked { at, left } => {
                    effect(Passing::Boing(at, V2::new(if left { -1.0 } else { 1.0 }, 0.0)));
                    self.crowd.launch();
                    ("sfx_kicker", 0.04)
                }
                Event::Firefly(at) => {
                    effect(Passing::Glint(at));
                    // Each is a step up the scale, and the last one opens the goal.
                    let got = self.sim.gadgets.fireflies.iter().filter(|f| f.got.is_some()).count();
                    audio.play_step("sfx_note", got);
                    if self.sim.gadgets.lit() {
                        audio.play_home("sfx_lit", 0.0);
                    }
                    ("sfx_firefly", 0.03)
                }
                Event::Swallowed => {
                    self.was_hurt = true;
                    self.waters.swallowed();
                    ("sfx_dark", 0.0)
                }
                // Blink coming back has a sound of its own.
                Event::PickUp => continue,
                Event::Laugh => {
                    self.was_hurt = true;
                    ("sfx_spring", 0.05)
                }
                Event::Ring(at) => {
                    effect(Passing::Ring(at));
                    // Bells side by side can be struck together, and that is one note of the tune.
                    if !std::mem::replace(&mut rung, true) {
                        audio.play_home("sfx_bell", BELLS[self.rings as usize % BELLS.len()]);
                        self.rings += 1;
                    }
                    continue;
                }
                Event::Blink { from, to, down, pose, facing } => {
                    effect(Passing::Splat(from - V2::new(0.0, if down { 25.0 } else { 0.0 })));
                    effect(Passing::Trail { from, to, pose, facing });
                    // A blink is a teleport: don't draw the unicorn sliding between the two places.
                    self.before = self.after.clone();
                    self.tail_at.at += to - from;
                    self.crowd.blink();
                    if !self.sim.level.winks.is_empty() {
                        audio.play_at("sfx_wink", if self.sim.gadgets.night { 0.84 } else { 1.0 });
                    }
                    ("sfx_blink", 0.04)
                }
            };
            audio.play(sound, spread);
        }
    }

    /// Moves on things that are only for show, to how they should look when the unicorn is drawn
    /// `t` of the way between the last two ticks. `watching` is how long that takes for the crowd,
    /// who carry on as usual when time slows down.
    pub fn animate(&mut self, dt: f32, watching: f32, t: f64) {
        self.age += dt as f64;
        let to = pull(&self.sim, self.player_at(t));
        self.tail.animate(&self.tail_at, &to, &self.sim.player, dt);
        self.tail_at = to;
        self.waters.chased(self.sim.gadgets.dark.as_ref(), t);
        self.waters.animate(&self.sim.level, &self.sim.player, to.at, dt);
        self.lively.animate(&self.sim, to.at, dt);
        let finished = self.sim.outcome == Outcome::Finished;
        self.crowd.animate(watching, to.at, self.tail.lit(), finished);
        for e in &mut self.effects {
            e.age += dt;
        }
        self.effects.retain(|e| e.age < e.life());
        let at = self.sim.player.body.pos;
        let toward = |v: &mut f32, to: f32, by: f32| *v += (to - *v).clamp(-by, by);
        for ((x, y, _), open) in self.sim.level.hints.iter().zip(&mut self.hints) {
            let near = (at.x - (*x as f64 * 64.0 + 32.0)).abs() < 460.0 && (at.y - *y as f64 * 64.0).abs() < 460.0;
            toward(open, near as i32 as f32, dt * 5.0);
        }
        for ((x, y, scale), open) in self.sim.level.eyes.iter().zip(&mut self.eyes) {
            let near = at.distance(V2::new(*x, *y) * 64.0) < 620.0 * scale;
            toward(open, near as i32 as f32, dt * 3.5);
        }
    }

    /// How far between the last two ticks `now` is.
    pub fn between(&self, now: Instant) -> f64 {
        let t = now.saturating_duration_since(self.due).as_secs_f64() / self.tick().as_secs_f64();
        // The last picture of a run is the very moment it touched the goal.
        t.clamp(0.0, if self.sim.outcome == Outcome::Finished { self.sim.touched } else { 1.0 })
    }

    pub fn player_at(&self, t: f64) -> V2 {
        self.before.pos.lerp(self.after.pos, t)
    }

    /// The middle of the screen.
    pub fn camera_at(&self, t: f64) -> V2 {
        self.before.camera.lerp(self.after.camera, t)
    }

    pub fn shard_at(&self, i: usize, t: f64) -> f64 {
        self.before.shards[i] + (self.after.shards[i] - self.before.shards[i]) * t
    }

    pub fn crumble_at(&self, i: usize, t: f64) -> V2 {
        self.before.crumbles[i].lerp(self.after.crumbles[i], t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::assets;
    use crate::engine::input::KeyCode;

    fn play(now: Instant) -> Play {
        let level = Level::parse("01", &assets::text("levels/01_first_gallop.lvl")).unwrap();
        Play::new(Arc::new(level), 0, 5, Mods::default(), now)
    }

    fn key(at: Instant, k: KeyCode, down: bool) -> Happened {
        Happened { at, what: What::Key(k, down) }
    }

    /// The point of the whole input design: a run comes out the same however fast frames are drawn.
    #[test]
    fn frame_rate_changes_nothing() {
        let run = |frames_a_second: f64| {
            let start = Instant::now();
            let ms = |t: u64| start + Duration::from_micros(t * 1000 + 300);
            let mut p = play(start);
            let mut inputs: VecDeque<Happened> = [
                key(ms(50), KeyCode::KeyD, true),
                key(ms(903), KeyCode::Space, true),
                key(ms(1101), KeyCode::Space, false),
                key(ms(1500), KeyCode::Space, true),
                key(ms(1502), KeyCode::Space, false),
                key(ms(2203), KeyCode::KeyD, false),
            ]
            .into();
            let (mut hands, mut audio, mut queue) = (Hands::default(), Audio::silent(), VecDeque::new());
            let mut frame = 0;
            while p.sim.ticks < 700 {
                frame += 1;
                let now = start + Duration::from_secs_f64(frame as f64 / frames_a_second);
                while inputs.front().is_some_and(|h| h.at <= now) {
                    queue.extend(inputs.pop_front());
                }
                p.advance(now, &mut queue, &mut hands, &Bindings::default(), &mut audio);
            }
            // Fast frames may stop a tick or two later than slow ones, so compare at one tick.
            (p.sim.ticks, p.sim.player.body.pos)
        };
        let smooth = run(240.0);
        assert_eq!(smooth.0, 700);
        for fps in [1000.0, 2411.0] {
            assert_eq!(run(fps), smooth, "{fps} frames a second");
        }
        // 30 frames a second plays eight ticks a frame, and still gets there exactly.
        let (ticks, slow) = run(30.0);
        assert!(ticks >= 700 && slow.x.is_finite());
    }

    #[test]
    fn slow_frames_put_presses_in_the_right_tick() {
        // One long frame against many short ones, over the same 90 ms.
        let path = |step: u64| {
            let start = Instant::now();
            let mut p = play(start);
            let (mut hands, mut audio) = (Hands::default(), Audio::silent());
            let mut inputs: VecDeque<Happened> =
                [key(start + Duration::from_millis(20), KeyCode::KeyD, true), key(start + Duration::from_millis(61), KeyCode::Space, true)].into();
            let mut queue = VecDeque::new();
            for t in (step..=90).step_by(step as usize) {
                let now = start + Duration::from_millis(t);
                while inputs.front().is_some_and(|h| h.at <= now) {
                    queue.extend(inputs.pop_front());
                }
                p.advance(now, &mut queue, &mut hands, &Bindings::default(), &mut audio);
            }
            (p.sim.ticks, p.sim.player.body.pos, p.sim.player.body.vel)
        };
        assert_eq!(path(90), path(1));
    }

    #[test]
    fn restarting_is_instant_and_leaves_nothing_behind() {
        let start = Instant::now();
        let mut p = play(start);
        let (mut hands, mut audio) = (Hands::default(), Audio::silent());
        let fresh = p.sim.player.body.pos;
        let mut queue: VecDeque<Happened> = [key(start + Duration::from_millis(1), KeyCode::KeyD, true)].into();
        for t in 1..60 {
            p.advance(start + Duration::from_millis(t * 16), &mut queue, &mut hands, &Bindings::default(), &mut audio);
        }
        assert!(p.sim.player.body.pos.x > fresh.x + 200.0);
        let played = p.sim.ticks;
        p.restart();
        assert_eq!((p.sim.ticks, p.sim.player.body.pos, p.lost), (0, fresh, played));
        assert_eq!(p.player_at(0.0), fresh, "not drawn sliding back");
    }

    /// Slowing down at the finish is only for the eyes: every tick is the same, and so is the time.
    #[test]
    fn time_slows_at_the_goal_and_the_clock_does_not_mind() {
        let run = |slows: bool| {
            let start = Instant::now();
            let mut p = play(start);
            p.autoplay(Style::Fast);
            p.slows = slows;
            let (mut path, mut slowest, mut frames) = (Vec::new(), 1.0f64, 0);
            let mut done = None;
            while done.is_none() && frames < 60_000 {
                frames += 1;
                let now = start + Duration::from_micros(frames * 1000);
                done = p.advance(now, &mut VecDeque::new(), &mut Hands::default(), &Bindings::default(), &mut Audio::silent());
                slowest = slowest.min(p.pace);
                path.push(p.sim.player.body.pos);
            }
            assert_eq!(done, Some(Signal::Finished));
            path.dedup();
            (p.sim.ticks, path, slowest, frames)
        };
        let (plain, slow) = (run(false), run(true));
        assert_eq!((plain.0, &plain.1), (slow.0, &slow.1), "the same run, tick for tick");
        assert!(plain.2 == 1.0 && slow.2 < 0.15, "{} {}", plain.2, slow.2);
        let longer = slow.3 - plain.3;
        assert!((300..700).contains(&longer), "{longer} ms of suspense");
    }

    #[test]
    fn a_long_stall_slows_the_game_instead_of_playing_on_unseen() {
        let start = Instant::now();
        let mut p = play(start);
        let mut queue = [key(start, KeyCode::KeyD, true)].into();
        p.advance(start + Duration::from_secs(5), &mut queue, &mut Hands::default(), &Bindings::default(), &mut Audio::silent());
        assert!((1..=24).contains(&p.sim.ticks), "{}", p.sim.ticks);
    }

    /// The clock starts with the first thing the player does, whatever that is, and nothing in the
    /// level moves before then.
    #[test]
    fn everything_waits_for_the_first_press() {
        let level = Arc::new(Level::parse("16", &assets::text("levels/16_shy_anemones.lvl")).unwrap());
        for (first, moves) in [(KeyCode::KeyD, true), (KeyCode::KeyA, true), (KeyCode::Space, true), (KeyCode::ShiftLeft, false), (KeyCode::ArrowDown, false)] {
            let start = Instant::now();
            let mut p = Play::new(level.clone(), 0, 5, Mods::default(), start);
            let (mut hands, mut audio, mut queue) = (Hands::default(), Audio::silent(), VecDeque::new());
            let mut now = start;
            let mut run = |p: &mut Play, ms: u64, queue: &mut VecDeque<Happened>| {
                for _ in 0..ms {
                    now += Duration::from_millis(1);
                    p.advance(now, queue, &mut hands, &Bindings::default(), &mut audio);
                }
                now
            };
            let spawn = p.sim.player.body.pos;
            let at = run(&mut p, 3700, &mut queue);
            assert_eq!((p.sim.ticks, p.sim.player.body.pos), (0, spawn), "nothing has happened yet");
            assert!(p.sim.player.body.on_floor && p.sim.gadgets.anemones.iter().all(|a| a.frame == 0));
            // Being impatient is not a try.
            queue.push_back(key(at, KeyCode::KeyR, true));
            queue.push_back(key(at, KeyCode::KeyR, false));
            let at = run(&mut p, 300, &mut queue);
            assert_eq!((p.sim.ticks, p.tries, p.lost), (0, 1, 0));
            queue.push_back(key(at, first, true));
            run(&mut p, 250, &mut queue);
            assert!((59..=61).contains(&p.sim.ticks), "{first:?}: a quarter of a second, not {}", p.sim.ticks);
            assert_eq!(p.sim.player.body.pos != spawn, moves, "{first:?}");
            // A jump first of all is a jump, from the ground.
            assert_eq!(first == KeyCode::Space, p.sim.player.body.pos.y < spawn.y - 40.0);
            // And it can be played back exactly.
            let again = p.attempt.tape.play(&level, 5, &Mods::default(), |_| ());
            assert_eq!((again.ticks, again.player.body.pos, again.player.body.vel), (p.sim.ticks, p.sim.player.body.pos, p.sim.player.body.vel));
        }
    }

    // ------------------------------------------------------------ changing the level under a run

    /// One of everything, on columns added at the far right, where nobody goes. They are read before the rest, so that
    /// every gadget of the level itself has another number than before.
    const ELSEWHERE: &str = "\
        rock W 10 12 4\nwood W 5 3 1\nbramble W 10 2\nanemone W 10 2 30\nshard W 6\nspring W 10\ncrumble W 3 2\nwind W 2 3 3 up\n\
        sparkle W 8\nspeed W 8\nbell W 7\nchime W 4 2\nswing W 8\nballoon W 8\ncannon W 8 45 0.8\npaper W 6 1 2\neye W 8\nhint W 10 Hello!\n";

    fn with_more_elsewhere(id: &str, text: &str) -> Level {
        let size = text.lines().find(|l| l.starts_with("size")).unwrap();
        let [w, h] = [1, 2].map(|i| size.split_whitespace().nth(i).unwrap().parse::<i32>().unwrap());
        // `W` is in the middle of the new columns.
        let more: String = ELSEWHERE.lines().map(|l| l.trim().replacen(" W ", &format!(" {} ", w + 6), 1) + "\n").collect();
        Level::parse(id, &text.replacen(size, &format!("size {} {h}\n{more}", w + 20), 1)).unwrap()
    }

    fn every_level() -> Vec<(&'static str, String)> {
        let names = ["levels/", "courses/"].into_iter().flat_map(assets::names).filter(|n| n.ends_with(".lvl"));
        names.map(|n| (crate::sim::level::id_of(n), assets::text(n).to_string())).collect()
    }

    /// Something is drawn or rubbed out at the far end of the level on every single tick, and the run is the same to the
    /// last digit: nothing catches twice, no paper mends, no chime goes and every platform falls on time.
    #[test]
    fn drawing_elsewhere_makes_no_difference_to_a_run() {
        let one = |_: usize, (id, text): &(&str, String)| {
            let level = Arc::new(Level::parse(id, text).unwrap());
            let versions = [level.clone(), Arc::new(with_more_elsewhere(id, text))];
            let mut plain = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
            let (mut drawn, mut bot) = (plain.clone(), Bot::new(&level, Style::Fast));
            let mut seen = [0; 7];
            while plain.outcome == Outcome::Playing && plain.ticks < 240 * 90 {
                let c = bot.play();
                drawn.refit(versions[plain.ticks as usize % 2].clone());
                plain.step(&c);
                drawn.step(&c);
                bot.watch(&plain);
                let state = |s: &Sim| (s.player.body.pos, s.player.body.vel, s.player.hold, s.hp, s.outcome, s.ticks);
                assert_eq!(state(&plain), state(&drawn), "level {id}");
                if plain.ticks % 2 == 1 {
                    // Just now it was the level itself, so everything has its usual number.
                    assert_eq!(plain.events, drawn.events, "level {id}, tick {}", plain.ticks);
                    let things = |s: &Sim| {
                        let g = &s.gadgets;
                        let falling: Vec<_> = g.crumbles.iter().map(|c| (c.offset, c.alpha)).collect();
                        let shards: Vec<_> = g.shards.iter().map(|s| (s.fallen, s.shake, s.broken)).collect();
                        let on: Vec<_> = s.solids.iter().map(|s| (s.rect, s.on)).collect();
                        (falling, shards, on, g.anemones.iter().map(|a| a.frame).collect::<Vec<_>>(), g.springs.iter().map(|s| s.squashed()).collect::<Vec<_>>())
                    };
                    assert_eq!(things(&plain), things(&drawn), "level {id}, tick {}", plain.ticks);
                }
                for e in &plain.events {
                    let kind = match e {
                        Event::Fire { .. } => 0,
                        Event::LetGo(_) => 1,
                        Event::Tear(_) => 2,
                        Event::Crumble => 3,
                        Event::Shatter(_) => 4,
                        Event::Pop(_) => 5,
                        _ => continue,
                    };
                    seen[kind] += 1;
                }
                let feet = plain.player.rect().shift(V2::new(0.0, 4.0));
                let on_it = |c: &crate::sim::gadgets::Chime| c.there && crate::sim::collide::Rect::new(c.at.x, c.at.y, c.tiles as f64 * TILE, 40.0).overlaps(&feet);
                seen[6] += plain.gadgets.chimes.iter().any(on_it) as i32;
            }
            seen
        };
        let seen = crate::threads::parallel(&every_level(), 4, one);
        let all: Vec<i32> = (0..7).map(|k| seen.iter().map(|s| s[k]).sum()).collect();
        println!("shots, jumps from lanterns, paper, platforms, spikes, balloons and ticks on chimes: {all:?}");
        assert!(all.iter().all(|n| *n >= 10), "too little of something: {all:?}");
    }

    /// Flat ground, and whatever else is asked for.
    fn board(rows: &str) -> Arc<Level> {
        Arc::new(Level::parse("99", &format!("name x\nbiome dunes\nsize 60 20\nspawn 5 16\ngoal 55 16\nrock 0 16 60 4\n{rows}")).unwrap())
    }

    fn step(sim: &mut Sim, x: f64, ticks: u32) -> Vec<Event> {
        let go = |_| {
            sim.step(&Controls { x, ..Controls::default() });
            sim.events.clone()
        };
        (0..ticks).flat_map(go).collect()
    }

    #[test]
    fn only_what_is_changed_starts_afresh() {
        let spikes = "rock 0 5 20 2\nshard 7 7 5\nshard 9 7 5\ncrumble 30 9 2\n";
        let mut sim = Sim::new(board(spikes), PLAY_RATE, 5, Mods::default());
        step(&mut sim, 0.0, 170);
        let was = sim.gadgets.shards.clone();
        assert!(was.iter().all(|s| s.fallen > 100.0 && !s.broken));
        // The second is changed, and there is a new one before them both.
        sim.refit(board("rock 0 5 20 2\nshard 2 7 1\nshard 7 7 5\nshard 9 7 4.5\ncrumble 30 9 2\n"));
        let now: Vec<f64> = sim.gadgets.shards.iter().map(|s| s.fallen).collect();
        assert_eq!(now, [0.0, was[0].fallen, 0.0]);
        // With the ground raised under it, it falls no further than that.
        sim.refit(board(&format!("{spikes}rock 7 13 1 3")));
        step(&mut sim, 0.0, 60);
        let first = &sim.gadgets.shards[0];
        assert!(first.broken && first.fallen < 6.0 * TILE - 80.0 + 24.0, "{first:?}");
    }

    /// One that opens never does so around somebody, so one that is open already must not forget that it is.
    #[test]
    fn an_open_anemone_stays_open_for_somebody_right_beside_it() {
        let mut sim = Sim::new(board("anemone 8 16 2"), PLAY_RATE, 5, Mods::default());
        step(&mut sim, 0.0, 420);
        assert_eq!(sim.gadgets.anemones[0].frame / 2, 1, "it is open");
        // Its thorns begin a little inside its tile.
        sim.player.body.pos.x = 8.0 * TILE - 41.0 + 6.0;
        sim.refit(board("anemone 3 16 1\nanemone 8 16 2"));
        assert_eq!(step(&mut sim, 1.0, 30).iter().filter(|e| **e == Event::Hurt).count(), 1);
    }

    #[test]
    fn it_hangs_on_for_as_long_as_there_is_something_to_hang_from() {
        // Off a high ledge into a lantern's ring.
        let lantern = |rows: &str| board(&format!("rock 0 6 10 10\nspawn 5 6\n{rows}"));
        let ring = "swing 14 6 5\n";
        let mut sim = Sim::new(lantern(ring), PLAY_RATE, 5, Mods::default());
        while sim.player.swing().is_none() {
            step(&mut sim, 1.0, 1);
            assert!(sim.ticks < 1000 && sim.outcome == Outcome::Playing);
        }
        sim.refit(lantern("swing 3 3 4\nswing 14 6 5\n"));
        assert!(sim.player.swing().is_some());
        // With a shorter rope it is another lantern, but one that has caught it already.
        sim.refit(lantern("swing 14 6 4\n"));
        assert!(sim.player.swing().is_some());
        sim.step(&Controls { x: 1.0, jump: true, jump_pressed: true, ..Controls::default() });
        assert!(sim.player.swing().is_none() && sim.events.iter().any(|e| matches!(e, Event::LetGo(_))));
        let after = step(&mut sim, 1.0, 20);
        assert!(!after.iter().any(|e| matches!(e, Event::Hook(_))), "caught twice: {after:?}");

        let mut sim = Sim::new(lantern(ring), PLAY_RATE, 5, Mods::default());
        while sim.player.swing().is_none() {
            step(&mut sim, 1.0, 1);
        }
        let v = sim.player.body.vel;
        sim.refit(lantern(""));
        assert!(!sim.player.stuck() && sim.player.body.vel == v, "it flies on as it was going");
        step(&mut sim, 0.0, 200);
        assert!(sim.player.body.on_floor);
    }

    #[test]
    fn a_cannon_turned_under_it_fires_the_new_way_and_catches_once() {
        let mut sim = Sim::new(board("cannon 9 15 45 1"), PLAY_RATE, 5, Mods::default());
        step(&mut sim, 1.0, 200);
        assert!(sim.player.loaded().is_some());
        let since = sim.player.loaded().unwrap().since;
        sim.refit(board("cannon 9 15 90 1 gold"));
        assert!(sim.player.loaded().is_some_and(|b| b.angle == 90.0 && b.since == since));
        let press = Controls { jump: true, jump_pressed: true, ..Controls::default() };
        sim.step(&press);
        assert!(!sim.player.stuck() && sim.player.body.vel.x == 0.0 && sim.player.body.vel.y < -900.0);
        // Drawing goes on as it leaves.
        let mut loads = 0;
        for i in 0..20 {
            sim.refit(board(&format!("cannon 9 15 90 1 gold\nrock {} 3 1 1", 40 + i)));
            loads += step(&mut sim, 0.0, 1).iter().filter(|e| matches!(e, Event::Load(_))).count();
        }
        assert_eq!(loads, 0);
        // It comes down into the barrel again, and then that is taken away.
        step(&mut sim, 0.0, 900);
        assert!(sim.player.loaded().is_some());
        sim.refit(board(""));
        assert!(!sim.player.stuck());
        step(&mut sim, 0.0, 60);
        assert!(sim.player.body.on_floor);
    }

    /// Without a bell nothing would tell the chimes to stop.
    #[test]
    fn chimes_fall_silent_when_the_last_bell_is_taken_away() {
        let mut sim = Sim::new(board("bell 8 15\nchime 20 10 3"), PLAY_RATE, 5, Mods::default());
        step(&mut sim, 1.0, 120);
        assert!(sim.gadgets.chimes[0].there && sim.gadgets.ringing() > 0.0);
        sim.refit(board("bell 8 15\nchime 20 10 3\nchime 30 10 3"));
        step(&mut sim, 0.0, 1);
        assert!(sim.gadgets.chimes.iter().all(|c| c.there), "the new one hears the bell as well");
        sim.refit(board("chime 20 10 3"));
        step(&mut sim, 0.0, 1);
        assert!(!sim.gadgets.chimes[0].there && sim.solids.iter().filter(|s| s.on).count() == 2);
    }

    #[test]
    fn the_goal_moves_with_the_level() {
        let mut sim = Sim::new(board(""), PLAY_RATE, 5, Mods::default());
        step(&mut sim, 1.0, 100);
        assert_eq!(sim.outcome, Outcome::Playing);
        let mut nearer = (*board("")).clone();
        nearer.goal = ((sim.player.body.pos.x / TILE) as i32 + 4, 16);
        sim.refit(Arc::new(nearer));
        step(&mut sim, 1.0, 100);
        assert_eq!(sim.outcome, Outcome::Finished);
    }

    /// Before the first press nothing has begun, so the unicorn simply stands at the start of whatever is there now.
    #[test]
    fn a_level_changed_before_the_run_begins_is_a_new_level() {
        let now = Instant::now();
        let mut p = Play::new(board(""), 0, 5, Mods::default(), now);
        let mut other = (*board("rock 8 13 4 3")).clone();
        other.spawn = (9, 13);
        p.refit(Arc::new(other.clone()));
        let fresh = Play::new(Arc::new(other), 0, 5, Mods::default(), now);
        assert!(p.waiting && p.sim.ticks == 0 && p.sim.player.body.on_floor);
        assert_eq!(p.sim.player.body.pos, fresh.sim.player.body.pos);
        assert_eq!((p.player_at(0.0), p.camera_at(0.0)), (fresh.player_at(0.0), fresh.camera_at(0.0)));
        // After a restart it is the new one as well.
        p.restart();
        assert_eq!(p.sim.player.body.pos, fresh.sim.player.body.pos);
    }

    /// Everything a frame asks for, by every number there is.
    fn look(p: &Play) {
        let g = &p.sim.gadgets;
        for t in [0.0, 0.4, 1.0] {
            assert!(p.player_at(t).is_finite() && p.camera_at(t).is_finite());
            assert!((0..g.shards.len()).all(|i| p.shard_at(i, t).is_finite()));
            assert!((0..g.crumbles.len()).all(|i| p.crumble_at(i, t).is_finite()));
        }
        let level = p.level();
        assert_eq!((p.hints.len(), p.eyes.len(), p.rings_of_light.len()), (level.hints.len(), level.eyes.len(), g.lanterns.len()));
        assert_eq!((level.papers.len(), level.shards.len(), level.crumbles.len()), (g.papers.len(), g.shards.len(), g.crumbles.len()));
    }

    /// Plays on for so many ticks, a frame to every three of them.
    fn play_on(p: &mut Play, now: &mut Instant, ticks: u32, hands: &mut Hands, queue: &mut VecDeque<Happened>) {
        for _ in 0..ticks.div_ceil(3) {
            *now += Duration::from_micros(12_500);
            p.advance(*now, queue, hands, &Bindings::default(), &mut Audio::silent());
            let t = p.between(*now);
            p.animate(0.0125, 0.0125, t);
            look(p);
        }
    }

    /// Tiles and gadgets come and go under a bot, and in the end most of the level does.
    #[test]
    fn a_run_goes_on_whatever_is_drawn_under_it() {
        for file in ["levels/28_shardfall.lvl", "levels/36_carillon.lvl", "courses/c16_the_greatest_show.lvl"] {
            let text = assets::text(file).to_string();
            let level = Arc::new(Level::parse("99", &text).unwrap());
            for style in [Style::Fast, Style::Safe(32.0)] {
                if level.ways.is_empty() && style != Style::Fast {
                    continue;
                }
                let mut now = Instant::now();
                let mut p = Play::new(level.clone(), 0, 5, Mods::default(), now);
                p.autoplay(style);
                let (mut hands, mut queue) = (Hands::default(), VecDeque::new());
                play_on(&mut p, &mut now, 300, &mut hands, &mut queue);
                let at = p.sim.player.body.pos / TILE;
                let script = text.find("[fast]").unwrap();
                let and = |more: String| Arc::new(Level::parse("99", &format!("{}{more}\n{}", &text[..script], &text[script..])).unwrap());
                let (x, y) = ((at.x as i32).clamp(3, level.w - 4), (at.y as i32).clamp(3, level.h - 4));
                // Rock over the unicorn, and then nothing anywhere near it.
                p.refit(and(format!("rock {} {} 6 6", x - 3, y - 3)));
                play_on(&mut p, &mut now, 300, &mut hands, &mut queue);
                p.refit(and(format!("cut {} 0 7 {}", x - 3, level.h)));
                play_on(&mut p, &mut now, 300, &mut hands, &mut queue);
                // More of everything, and then nothing but tiles.
                p.refit(Arc::new(with_more_elsewhere("99", &text)));
                play_on(&mut p, &mut now, 300, &mut hands, &mut queue);
                p.refit(board(""));
                assert_eq!(p.level().w, 60);
                play_on(&mut p, &mut now, 300, &mut hands, &mut queue);
                p.refit(level.clone());
                play_on(&mut p, &mut now, 300, &mut hands, &mut queue);
                // The smallest there may be.
                p.refit(Arc::new(Level::parse("99", "size 30 17\nspawn 3 14\ngoal 25 14\nrock 0 14 30 3").unwrap()));
                play_on(&mut p, &mut now, 300, &mut hands, &mut queue);
            }
        }
    }

    /// From any level to any other in the middle of anything, with keys pressed at random.
    #[test]
    fn any_level_can_turn_into_any_other() {
        let levels: Vec<Arc<Level>> = every_level().iter().map(|(id, text)| Arc::new(Level::parse(id, text).unwrap())).collect();
        let keys = [KeyCode::KeyD, KeyCode::KeyD, KeyCode::Space, KeyCode::ShiftLeft, KeyCode::KeyA, KeyCode::ArrowDown];
        crate::threads::parallel(&[1u32, 2, 3, 4], 4, |_, seed| {
            let mut seed = *seed;
            let mut pick = |n: usize| (crate::chance::roll(&mut seed) * n as f32) as usize % n;
            let mut now = Instant::now();
            let mut p = Play::new(levels[0].clone(), 0, 5, Mods::default(), now);
            let (mut hands, mut queue) = (Hands::default(), VecDeque::new());
            for n in 0..400 {
                if n % 50 == 0 && n > 0 {
                    p.restart();
                }
                p.refit(levels[pick(levels.len())].clone());
                look(&p);
                // Somewhere in it, and not only where it was.
                if n % 3 == 0 {
                    p.sim.player.body.pos = V2::new(pick(p.level().w as usize + 10) as f64, pick(p.level().h as usize + 3) as f64) * TILE;
                }
                for _ in 0..3 {
                    queue.push_back(key(now, keys[pick(keys.len())], pick(3) > 0));
                    play_on(&mut p, &mut now, 12, &mut hands, &mut queue);
                }
            }
        });
    }
}
