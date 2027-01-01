//! The game's rules, with no knowledge of windows, clocks or graphics.
//!
//! [`Sim`] is one attempt at one level. It advances in fixed ticks and depends on nothing but the
//! level, the story choice and the [`Controls`] it is given, so a run can be repeated exactly.

pub mod body;
pub mod bot;
pub mod collide;
pub mod finish;
pub mod gadgets;
pub mod hunt;
pub mod level;
pub mod maths;
pub mod mods;
pub mod player;
pub mod practice;
pub mod review;
pub mod runner;
pub mod tape;

use collide::{Collider, Rect, Solid, Space};
use gadgets::Gadgets;
use level::{Level, TILE};
use mods::Mods;
use player::{Hold, Loaded, Player, Pose, Rate};
use std::sync::Arc;

pub type V2 = glam::DVec2;

/// The version of the rules. It goes up whenever they change in a way that could make a recorded run come out differently.
///
/// The game's own levels always go by the newest. A level that a player has made goes by the ones it was made with, for
/// ever: it was tried and finished with those, and the run that proves it only comes out right by them. Every level says
/// which in [`Level::rules`], and wherever something moves the level is at hand. So nothing in here is ever simply
/// changed. The old way stays, beside the new one:
///
/// ```text
/// let jump = if level.rules >= 10 { -660.0 } else { -650.0 };
/// ```
///
/// Then this goes up, and `tests/made_with.rs`, which has runs from every version, says whether they all still hold.
///
/// - 9: a tap of the horn launches a player at once, and after a launch up a wall, keeping the horn out takes them as high as
///   keeping jump held. See [`tape::Tape::start`]. Paper that is let into a floor lies level with it: see [`Level::paper_rect`].
pub const RULES: u32 = 9;
/// The oldest there are levels of. It never goes up.
pub const FIRST_RULES: u32 = 8;
/// Hearts on a level that does not say how many. They are a rule like any other: a run may have been hurt four times.
pub const HEARTS: i32 = 5;
/// The most there are. In the story that is the easiest difficulty, and its levels are kinder on it, too: see
/// [`mods::Mods::easy`]. On a level that a player has made they are hearts and nothing else.
pub const MOST_HEARTS: i32 = 10;

/// The rate the game is played at: 240 ticks a second.
pub const PLAY_RATE: Rate = Rate(4);

/// What the player is asking for during one tick.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Controls {
    /// Left is -1, right is 1.
    pub x: f64,
    pub down: bool,
    pub jump: bool,
    pub kick: bool,
    /// These are true only on the tick it happened.
    pub jump_pressed: bool,
    pub jump_released: bool,
    pub kick_pressed: bool,
}

impl Controls {
    /// Only what is held, without what happened on this very tick.
    pub fn held(self) -> Self {
        Self { jump_pressed: false, jump_released: false, kick_pressed: false, ..self }
    }

    /// The same with what happened on this tick, going by what was held on the one before.
    pub fn after(self, was: &Self) -> Self {
        Self {
            jump_pressed: self.jump && !was.jump,
            jump_released: !self.jump && was.jump,
            kick_pressed: self.kick && !was.kick,
            ..self
        }
    }
}

/// Things worth hearing or seeing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Jump,
    /// That jump was one of a chain of small ones uphill, and this is the extra speed built up so far, as a share of
    /// the usual.
    Hop(f64),
    Stick,
    Kick,
    Hurt,
    Spring,
    Crumble,
    ShardLoose,
    Shatter(V2),
    PickUp,
    /// A bell was struck.
    Ring(V2),
    /// The first hurt of an attempt, laughed off.
    Laugh,
    Blink { from: V2, to: V2, down: bool, pose: Pose, facing: f64 },
    /// Thrown back by rubber: where, which way it faces, and how hard it was hit.
    Bounce { at: V2, normal: V2, speed: f64 },
    /// The horn caught a lantern, or let go of it.
    Hook(V2),
    LetGo(V2),
    /// A balloon burst.
    Pop(V2),
    /// Into a cannon, and out of it: which way, and where the marker was if it has a bar.
    Load(V2),
    Fire { at: V2, angle: f64, marker: Option<f64> },
    /// Thrown by a kicker, to the left or to the right.
    Kicked { at: V2, left: bool },
    /// Touched a firefly.
    Firefly(V2),
    /// Came down on water, or went into it: where, and how fast it fell.
    Splash { at: V2, speed: f64, under: bool },
    /// That jump was off a wave: how big it was, from 0 to 1, and how many tiles that is worth.
    Crest { at: V2, wave: f64, tiles: f64 },
    /// Out of the water, up a bank.
    Climb,
    /// Caught by the dark.
    Swallowed,
    /// Through paper, or thrown back by it with a rip: its number.
    Tear(usize),
    Rip(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Playing,
    Finished,
    Died,
}

#[derive(Debug, Clone)]
pub struct Sim {
    pub level: Arc<Level>,
    pub rate: Rate,
    pub player: Player,
    pub gadgets: Gadgets,
    pub solids: Vec<Solid>,
    pub hp: i32,
    /// Ticks played, which is also the level time.
    pub ticks: u32,
    pub outcome: Outcome,
    /// What happened during the last tick.
    pub events: Vec<Event>,
    /// How far through the last tick the goal was touched, from 0 to 1.
    pub touched: f64,
    goal: Rect,
}

impl Sim {
    pub fn new(level: Arc<Level>, rate: Rate, hp: i32, mods: Mods) -> Self {
        let (gadgets, solids) = Gadgets::new(&level, rate);
        Self {
            player: Player::new(level.spawn_px(), rate, mods),
            goal: finish::goal(&level),
            level,
            rate,
            gadgets,
            solids,
            hp,
            ticks: 0,
            outcome: Outcome::Playing,
            events: Vec::new(),
            touched: 1.0,
        }
    }

    /// The Godot game as it was, tick for tick. Only for checking against recordings of it.
    pub fn original(level: Arc<Level>, hp: i32, mods: Mods) -> Self {
        let mut sim = Self::new(level, Rate(1), hp, mods);
        sim.player.original = true;
        let (gx, gy) = (sim.level.goal.0 as f64 * TILE - 32.0, sim.level.goal.1 as f64 * TILE - 128.0);
        sim.goal = Rect::new(gx + 3.0, gy + 16.0, 122.0, 96.0);
        sim
    }

    /// Puts another version of the level under an attempt that is under way, for the builder. The unicorn stays where it is
    /// and goes on as it was, and so does every gadget that is the same in both. If it is now inside something, the rules
    /// push it out or let it fall. What was pressed so far no longer leads here, so a recording of this attempt is worth
    /// nothing.
    pub fn refit(&mut self, level: Arc<Level>) {
        let (mut gadgets, mut solids) = Gadgets::new(&level, self.rate);
        gadgets.carry_on(&mut solids, &self.gadgets, &self.solids);
        let p = &mut self.player;
        // It hangs on for as long as there is something to hang from. Whatever has hold of it has caught it already, even
        // if it has just been changed.
        match p.hold {
            Hold::Swing(s) => match gadgets.lanterns.iter_mut().find(|l| l.at == s.at) {
                Some(l) => l.waiting = false,
                None => p.hold = Hold::Free,
            },
            Hold::Barrel(b) => match gadgets.cannons.iter_mut().find(|k| k.what.at == b.at) {
                Some(k) => {
                    k.waiting = false;
                    p.hold = Hold::Barrel(Loaded { since: b.since, ..k.what });
                }
                None => p.hold = Hold::Free,
            },
            Hold::Wire(s) => match gadgets.wires.iter_mut().find(|w| (w.from, w.to) == (s.from, s.to)) {
                Some(w) => w.waiting = false,
                None => p.hold = Hold::Free,
            },
            Hold::Free | Hold::Ceiling | Hold::Wall | Hold::Ground => {}
        }
        // These are numbers of gadgets and solids that may be others now.
        p.body.touched.retain(|h| matches!(h.collider, Collider::Tile(..)));
        self.events.clear();
        self.goal = finish::goal(&level);
        (self.level, self.gadgets, self.solids) = (level, gadgets, solids);
    }

    /// Puts the hooves on the ground. Levels start the unicorn a hair above it, and it would spend its
    /// first moments landing.
    pub fn settle(&mut self) {
        let space = Space { level: &self.level, solids: &self.solids };
        self.player.body.snap(&space, false);
    }

    pub fn space(&self) -> Space<'_> {
        Space { level: &self.level, solids: &self.solids }
    }

    /// Plays one tick.
    pub fn step(&mut self, c: &Controls) {
        self.events.clear();
        if self.outcome != Outcome::Playing {
            return;
        }
        self.ticks += 1;
        let before = self.player.body.pos;
        self.hp -= self.gadgets.step(&self.level, &mut self.solids, &mut self.player, c, &mut self.events);
        let space = Space { level: &self.level, solids: &self.solids };
        self.player.step(&space, c, &mut self.events);
        self.hp -= self.player.damage;
        self.gadgets.collect(&mut self.solids, &mut self.player, c, &mut self.events);
        if self.gadgets.swallows(&self.player.rect()) {
            self.hp = 0;
            self.events.push(Event::Swallowed);
        }

        if self.hp <= 0 || self.player.body.pos.y > self.level.kill_y() {
            self.outcome = Outcome::Died;
        } else if self.player.original {
            if self.goal.overlaps(&self.player.rect()) {
                self.outcome = Outcome::Finished;
            }
        } else if let Some(when) = finish::touch(&self.player, before, &self.goal).filter(|_| self.gadgets.lit()) {
            (self.outcome, self.touched) = (Outcome::Finished, when);
        }
    }
}
