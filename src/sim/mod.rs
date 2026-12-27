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
pub mod mods;
pub mod player;
pub mod review;
pub mod tape;

use collide::{Rect, Solid, Space};
use gadgets::Gadgets;
use level::{Level, TILE};
use mods::Mods;
use player::{Player, Pose, Rate};
use std::sync::Arc;

pub type V2 = glam::DVec2;

/// Goes up whenever the rules change in a way that could make a recorded run come out differently.
pub const RULES: u32 = 7;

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
        self.gadgets.collect(&mut self.player, c, &mut self.events);

        if self.hp <= 0 || self.player.body.pos.y > self.level.kill_y() {
            self.outcome = Outcome::Died;
        } else if self.player.original {
            if self.goal.overlaps(&self.player.rect()) {
                self.outcome = Outcome::Finished;
            }
        } else if let Some(when) = finish::touch(&self.player, before, &self.goal) {
            (self.outcome, self.touched) = (Outcome::Finished, when);
        }
    }
}
