//! How the unicorn moves: running, jumping, sticking, kicking and blinking.
//!
//! The numbers and the order things happen in are the original game's, which its levels and medal
//! times depend on. What differs is how often it is asked: the original ticked 60 times a second,
//! and [`Rate`] lets the same movement be sampled more finely, so a button press lands within a few
//! milliseconds of when it happened without any jump going higher or further.

use super::collide::{Collider, Hit, Rect, RayHit, Space};
use super::level::{Material, TILE};
use super::mods::{Ability, Mods, Stat};
use super::{Controls, Event, V2};
use crate::sim::body::{BODY, Body};

mod sky;
mod tricks;
mod water;
pub use sky::{GOLD_WIRE, KICKER, Slide};
pub use tricks::{GOLD_SHOT, HANGS_BY, Loaded, MARK, SHOT, Swing, on_the_mark, pointing, rising};
pub use water::{TOUCHES, Wet, lift};

/// The length of the tick the movement was designed at.
pub const REF_DT: f64 = 1.0 / 60.0;

/// How finely the movement is sampled.
///
/// The original adds a whole tick's acceleration before moving, so its arcs sit a little to one
/// side of the true curve: a jump peaks at 129.7 px, not 124.3. [`Rate::shift`] moves finer steps
/// onto that same arc. At a rate of 1 it is zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rate(pub u32);

impl Rate {
    pub fn hz(self) -> u32 {
        60 * self.0
    }

    pub fn dt(self) -> f64 {
        REF_DT / self.0 as f64
    }

    /// Extra pixels to travel in a step during which the speed changed by `dv`.
    pub fn shift(self, dv: V2) -> V2 {
        dv * (self.0 as f64 - 1.0) * 0.5 * self.dt()
    }
}

const MAX_RUN_SPEED: f64 = 420.0;
const RUN_ACCEL: f64 = 2800.0;
const RUN_FRICTION: f64 = 4200.0;
pub const GRAVITY: f64 = 1700.0;
const MAX_FALL_SPEED: f64 = 2200.0;
const AIR_ACCEL: f64 = 0.55;
const AIR_FRICTION: f64 = 0.10;
pub const FALL_GRAVITY: f64 = 1.35;
pub const LOW_JUMP_GRAVITY: f64 = 1.15;
/// Pressed gently onto the ground, so running downhill does not hop.
const GROUND_BIAS: f64 = 30.0;

/// Running downhill builds up extra speed: at most this share of the usual top speed, times how
/// steep it is. That comes to 16% on a gentle slope and 25% on a steep one.
const RUSH_MOST: f64 = 0.35;
/// Shares of top speed gained a second going down, and lost a second afterwards on the ground.
/// Jumping keeps it.
const RUSH_GAIN: f64 = 0.5;
const RUSH_FADE: f64 = 0.2;

/// Small jumps going uphill build up speed too, if each follows the last closely: every one after the first adds
/// this share of the usual top speed, up to this much altogether. It wears off as it does after a downhill.
const HOP_GAIN: f64 = 0.10;
const HOP_MOST: f64 = 0.50;
/// They take nobody past this speed, not counting a gallop, whatever gifts and the wind have added already.
const HOP_FASTEST: f64 = 720.0;
/// In a small jump the button is held no longer than this, and the next one comes this soon after landing.
const HOP_HELD: f64 = 0.15;
const HOP_PAUSE: f64 = 0.15;
/// Ground this steep, going up, is uphill.
const UPHILL: f64 = 0.1;
/// Whatever throws, catches or hurts the unicorn leaves it no more extra speed than a downhill gives anybody.
const RUSH_KEPT: f64 = 0.25;

/// Running flat out for long enough breaks into a gallop, so that whoever is not launching gets somewhere too.
/// It takes this many seconds on the ground, and over the last few tenths of them the speed rises, by this
/// share of the usual top speed.
const GALLOP_AFTER: f64 = 2.0;
const GALLOP_RISES: f64 = 0.4;
const GALLOP: f64 = 0.25;
/// A gallop takes nobody past this speed, on the flat. Whoever has gifts or the wind to thank for more than that
/// keeps it, but gains no more.
const GALLOP_MOST: f64 = 550.0;
/// Flat out is this share of a run or more. Below the other share the run up is lost, this many times as fast as
/// it was gained; between the two, and in the air, it stays as it is.
const FLAT_OUT: f64 = 0.9;
const BROKEN_OFF: f64 = 0.5;
const GALLOP_LOST: f64 = 4.0;

const JUMP_VELOCITY: f64 = -650.0;
const COYOTE_TIME: f64 = 0.08;
const JUMP_BUFFER_TIME: f64 = 0.08;
const JUMP_CUT: f64 = 0.50;

/// Horn position: past the front of the body, and just above its top.
const HORN_X: f64 = 4.0;
const HORN_Y: f64 = -55.0;
const HORN_REACH: f64 = 18.0;
const HORN_INSET: f64 = 4.0;
pub const BODY_CENTRE_X: f64 = 19.0;
const BODY_HALF_W: f64 = 22.0;
const KICK_MIN_SPEED: f64 = 1040.0;
/// No launch is faster than this, whatever adds up.
const KICK_MAX_SPEED: f64 = 2400.0;
/// A jump pressed this long before the horn catches a ceiling waits for the catch, and launches.
const EARLY_LAUNCH: f64 = 0.08;
/// The horn pressed this long before it touches a ceiling or a wall, or after, is a tap: it launches at once. Held for longer
/// than that it sticks, and waits for another press.
const TAP: f64 = 0.08;
/// A launch this soon after the last one is in rhythm, and rhythm goes no faster than this.
const RHYTHM_GAP: f64 = 1.2;
const RHYTHM_MOST: f64 = 1900.0;
/// A stampede gains this much speed a second.
const STAMPEDE_GAIN: f64 = 260.0;
/// Landing on a rainbow at this speed counts as a launch, up to the fastest anything falls.
const RAINBOW_LEAST: f64 = 700.0;
const RAINBOW_MOST: f64 = 2200.0;
/// How long the way a rainbow points is remembered: at the very top the body rests on its corner.
const RAINBOW_LIP: f64 = 0.08;
const LAUGH_BOUNCE: f64 = 900.0;
/// Pixels to each step of a run.
const RUN_STEP: f64 = 46.0;
const WALL_REATTACH_TIME: f64 = 0.10;
const WALL_DETACH_GRACE: f64 = 0.06;

const HURT_TIME: f64 = 0.35;
const HURT_BOUNCE: f64 = 420.0;
const HURT_PUSH: f64 = 220.0;
const POOL_DAMAGE_PER_SECOND: f64 = 5.0;

/// The second is for the easiest difficulty.
const BLINK_COOLDOWN: [f64; 2] = [5.0, 4.0];
const BLINK_UP: f64 = 300.0;
const BLINK_DOWN: f64 = 300.0;
const BLINK_SIDEWAYS: f64 = 25.0;
const BLINK_STEP: f64 = 8.0;
const BLINK_PROBE: f64 = 120.0;
const BLINK_CLEARANCE: f64 = 2.0;
/// This close above a floor, a blink down goes through it, as if from standing on it. A jump and a bounce off a wall go no
/// higher. From further up the floor is what the player is after.
const BLINK_OVER: f64 = 160.0;
const BLINK_CEILING_BOOST: V2 = V2::new(250.0, -50.0);

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Hold {
    #[default]
    Free,
    Ceiling,
    Wall,
    /// From a lantern, by a rope.
    Swing(Swing),
    /// In a cannon.
    Barrel(Loaded),
    /// With the horn in a cloud.
    Ground,
    /// On a wire.
    Wire(Slide),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    Idle,
    Run,
    Jump,
    Fall,
    Ceiling,
    Wall,
}

/// How far a small jump has got towards the next one, going uphill.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Hop {
    /// There is no such jump: it was too high, not a jump at all, or the chain has been broken.
    #[default]
    None,
    /// In the air, with jump held for so many seconds.
    Held(f64),
    /// In the air, and let go in time.
    Small,
    /// Down again uphill, with so many seconds left to jump in.
    Landed(f64),
}

impl Pose {
    /// Which picture on the unicorn's sheet shows it. `step` counts the steps of a run.
    pub fn picture(self, step: usize) -> usize {
        match self {
            Pose::Idle => 0,
            Pose::Jump => 1,
            Pose::Fall => 2,
            Pose::Ceiling => 3,
            Pose::Wall => 4,
            Pose::Run => 6 + step % 2,
        }
    }
}

/// A ceiling or a wall that the horn would have caught.
#[derive(Debug, Clone, Copy)]
struct Missed {
    hold: Hold,
    /// The speed it would have stored, the side a wall is on, and how long ago that was.
    speed: f64,
    side: f64,
    since: f64,
}

#[derive(Debug, Clone)]
pub struct Player {
    pub body: Body,
    pub hold: Hold,
    pub facing: f64,
    pub mods: Mods,
    /// Health lost this tick, for the world to take.
    pub damage: i32,
    rate: Rate,
    /// Move exactly as the Godot game did, flaws and all.
    pub original: bool,

    /// Extra speed from running downhill or hopping uphill, as a share of top speed, and which way.
    rush: f64,
    rush_dir: f64,
    hop: Hop,
    /// Seconds run flat out, up to a gallop.
    run_up: f64,
    coyote: f64,
    jump_buffer: f64,
    jumped: bool,
    /// How much longer a fresh jump rises before gravity starts, standing in for the rest of the
    /// original's jump tick.
    float: f64,
    stored_speed: f64,
    kept_speed: f64,
    kept_dir: f64,
    wall_side: f64,
    wall_cooldown: f64,
    wall_grace: f64,
    hurt_time: f64,
    pool_damage: f64,
    air_blink_used: bool,
    blink_cooldown: f64,
    horn_up: Option<RayHit>,
    horn_reach: f64,
    /// Time left for a jump pressed just before catching a ceiling.
    early: f64,
    /// What it has just run into with the horn away, which a tap can still catch.
    missed: Option<Missed>,
    /// Jump was pressed on the way to a roof and did nothing, so letting go of it does nothing either.
    unheard: bool,
    /// It is on its way up from a launch made with the horn, which is still out. That takes it as high as holding jump does.
    horn_lifts: bool,
    /// A tap of the horn launches at once. [`super::tape::Tape::start`] says for whom.
    pub taps: bool,
    /// Time since the last launch, and since a launch's direction was let go of.
    since_kick: f64,
    let_go: f64,
    /// Extra running speed from a stampede.
    stampede: f64,
    /// The last uphill of a rainbow, and how much longer it counts.
    lip: V2,
    lip_left: f64,
    laughed: f64,
    /// Time left during which sideways speed looks after itself.
    flung: f64,
    /// Flying from a well-timed cannon, which needs no steering; and what was held as it fired, until that is let go.
    carried: bool,
    fired_with: f64,
    /// Going up because something threw it, and not because it jumped; and whether that was rubber.
    thrown: bool,
    on_rubber: bool,
    /// Time left during which jump does not blink, and time since the horn was brought out.
    no_blink: f64,
    horn_for: f64,
    /// A lantern or a cannon is about to take hold.
    pub about_to_be_caught: bool,
    wet: Wet,
}

fn toward(from: f64, to: f64, by: f64) -> f64 {
    if (to - from).abs() <= by { to } else { from + (to - from).signum() * by }
}

/// What a surface does, wherever the horn or hooves touch it.
fn sticks(space: &Space, on: Collider, at: V2) -> bool {
    match on {
        Collider::Tile(..) => space.level.cell_at(at).is_some_and(|c| !matches!(c.material, Material::Pool | Material::Rubber)),
        Collider::Solid(i) => space.solids[i].sticky,
    }
}

fn is_pool(space: &Space, on: Collider, at: V2) -> bool {
    matches!(on, Collider::Tile(..)) && space.level.cell_at(at).is_some_and(|c| c.material == Material::Pool)
}

impl Player {
    pub fn new(pos: V2, rate: Rate, mods: Mods) -> Self {
        Self {
            body: Body::at(pos),
            hold: Hold::Free,
            facing: 1.0,
            mods,
            damage: 0,
            rate,
            original: false,
            rush: 0.0,
            rush_dir: 0.0,
            hop: Hop::None,
            run_up: 0.0,
            coyote: 0.0,
            jump_buffer: 0.0,
            jumped: false,
            float: 0.0,
            stored_speed: 0.0,
            kept_speed: 0.0,
            kept_dir: 0.0,
            wall_side: 0.0,
            wall_cooldown: 0.0,
            wall_grace: 0.0,
            hurt_time: 0.0,
            pool_damage: 0.0,
            air_blink_used: false,
            blink_cooldown: 0.0,
            horn_up: None,
            horn_reach: HORN_REACH,
            early: 0.0,
            missed: None,
            unheard: false,
            horn_lifts: false,
            taps: false,
            since_kick: f64::INFINITY,
            let_go: 0.0,
            stampede: 0.0,
            lip: V2::ZERO,
            lip_left: 0.0,
            laughed: 0.0,
            flung: 0.0,
            carried: false,
            fired_with: 0.0,
            thrown: false,
            on_rubber: false,
            no_blink: 0.0,
            horn_for: f64::INFINITY,
            about_to_be_caught: false,
            wet: Wet::default(),
        }
    }

    pub fn rect(&self) -> Rect {
        self.body.rect()
    }

    pub fn stuck(&self) -> bool {
        self.hold != Hold::Free
    }

    pub fn blink_cooldown_left(&self) -> f64 {
        self.blink_cooldown.max(0.0)
    }

    pub fn blink_cooldown_total(&self) -> f64 {
        self.mods.stat(Stat::BlinkCooldown, self.mods.pick(BLINK_COOLDOWN))
    }

    /// Whether it is moving at the speed of a launch, or holding on with that speed stored.
    pub fn launched(&self) -> bool {
        self.kept_speed > 0.0
    }

    /// The speed a launch is moving at, or that the next one will leave with; 0 if neither.
    pub fn launch_speed(&self) -> f64 {
        if self.stuck() { self.stored_speed } else { self.kept_speed }
    }

    /// How far a run has built up towards the fastest it will get, from 0 to 1: a gallop, or with the right gift
    /// a launch.
    pub fn run_up(&self) -> f64 {
        if self.stampede > 0.0 {
            let slowest = self.mods.stat(Stat::KickMinSpeed, KICK_MIN_SPEED);
            return (self.stampede / (slowest - self.run_speed()).max(1.0)).min(1.0);
        }
        self.run_up / GALLOP_AFTER
    }

    /// How it is moving, and if something has just stopped a launch, how it is about to again.
    pub fn going(&self) -> V2 {
        if self.kept_speed > 0.0 { V2::new(self.kept_speed * self.kept_dir, self.body.vel.y) } else { self.body.vel }
    }

    /// The first hurts of an attempt can be laughed off, with the right gift. Any other ends a gallop.
    pub fn laugh_it_off(&mut self, events: &mut Vec<Event>) -> bool {
        if self.laughed >= self.mods.stat(Stat::Laughs, 0.0) {
            self.end_run();
            return false;
        }
        self.laughed += 1.0;
        self.hop = Hop::None;
        self.body.vel.y = -LAUGH_BOUNCE;
        self.hurt_time = HURT_TIME;
        events.push(Event::Laugh);
        true
    }

    /// Brings blink back for a near miss.
    pub fn dare(&mut self, events: &mut Vec<Event>) {
        if self.blink_cooldown > 0.0 {
            self.blink_cooldown = 0.0;
            events.push(Event::PickUp);
        }
    }

    pub fn reset_blink(&mut self) {
        self.blink_cooldown = 0.0;
    }

    /// After a blink in mid-air, until landing: up is locked, down is not.
    pub fn air_blink_used(&self) -> bool {
        self.air_blink_used
    }

    pub fn pose(&self) -> Pose {
        let v = self.body.vel;
        match self.hold {
            Hold::Ceiling | Hold::Swing(_) | Hold::Wire(_) => Pose::Ceiling,
            Hold::Ground => Pose::Fall,
            Hold::Wall => Pose::Wall,
            Hold::Barrel(_) => Pose::Jump,
            Hold::Free if !self.body.on_floor && v.y < 0.0 => Pose::Jump,
            Hold::Free if !self.body.on_floor => Pose::Fall,
            Hold::Free if v.x.abs() > 10.0 => Pose::Run,
            Hold::Free => Pose::Idle,
        }
    }

    /// Which picture shows it now. The legs move with the ground covered, so they never slip.
    pub fn picture(&self) -> usize {
        self.pose().picture((self.body.pos.x / RUN_STEP).floor().rem_euclid(2.0) as usize)
    }

    pub fn step(&mut self, space: &Space, c: &Controls, events: &mut Vec<Event>) {
        let dt = self.rate.dt();
        self.jumped = false;
        self.damage = 0;
        for t in [
            &mut self.hurt_time,
            &mut self.wall_grace,
            &mut self.wall_cooldown,
            &mut self.blink_cooldown,
            &mut self.early,
            &mut self.lip_left,
            &mut self.flung,
            &mut self.no_blink,
        ] {
            if *t > 0.0 {
                *t -= dt;
            }
        }
        self.since_kick += dt;
        self.horn_for = if c.kick_pressed { 0.0 } else { self.horn_for + dt };
        self.missed = self.missed.map(|m| Missed { since: m.since + dt, ..m }).filter(|m| m.since <= TAP && self.hold == Hold::Free);
        self.horn_lifts &= c.kick && self.hold == Hold::Free && self.body.vel.y < 0.0;
        self.mods.tick(dt);

        if self.hold == Hold::Free && c.x.abs() > 0.15 {
            self.facing = c.x.signum();
        }
        self.horn_up = self.above_horn(space);

        // While stuck, reach a little further than "just touching" so sliding does not let go.
        let extra = if self.hold == Hold::Wall { 6.0 } else { (self.body.vel.x.abs() * REF_DT).min(48.0) };
        self.horn_reach = HORN_REACH + extra;

        if self.body.on_floor {
            self.coyote = self.mods.stat(Stat::CoyoteTime, COYOTE_TIME);
            self.air_blink_used = false;
            (self.thrown, self.carried) = (false, false);
        } else {
            self.coyote = (self.coyote - dt).max(0.0);
        }
        let mut can_jump = self.body.on_floor || self.coyote > 0.0;
        let mut can_blink = self.mods.has(Ability::Blink) && self.no_blink <= 0.0;

        match self.hold {
            Hold::Free => {}
            Hold::Ceiling => can_blink = !self.step_ceiling(space, c, events),
            Hold::Wall => {
                self.step_wall(space, c, events);
                can_blink = false;
            }
            Hold::Swing(s) => {
                self.step_swing(s, space, c, events);
                can_blink = false;
            }
            Hold::Barrel(b) => {
                self.step_barrel(b, c, events);
                can_blink = false;
            }
            Hold::Ground => {
                // The press that launched is used up, and one that did not is a blink down or nothing.
                can_blink &= !self.step_ground(space, c, events);
                can_jump = false;
            }
            Hold::Wire(s) => {
                self.step_wire(s, space, c, events);
                can_blink = false;
            }
        }

        let caught = self.hold == Hold::Free && self.about_to_be_caught;
        if c.jump_pressed && (caught || !c.down && !can_jump && (self.about_to_catch(space, c) || self.about_to_sink(space, c))) {
            self.early = EARLY_LAUNCH;
        } else if c.jump_pressed && !c.down && !can_jump && self.will_catch(space, c) {
            // Too soon to be meant for the launch, but with the horn out on the way to a roof it is not meant for a blink.
            self.unheard = true;
        } else if c.jump_pressed {
            self.jump_buffer = 0.0;
            if c.down {
                // Down and jump is always a blink down, even on the ground.
                let fell = self.body.vel;
                if can_blink && (self.blink(space, true, events) || self.wink(space, true, events)) {
                    self.air_blink_used = true;
                    if self.body.on_floor {
                        self.land_on_rainbow(space, c, fell);
                    }
                }
            } else if can_jump {
                self.jump_buffer = self.mods.stat(Stat::JumpBufferTime, JUMP_BUFFER_TIME);
            } else if !self.air_blink_used
                && can_blink
                && !self.about_to_bounce(space)
                && (self.blink(space, false, events) || self.wink(space, false, events))
            {
                self.air_blink_used = true;
            } else if self.about_to_land_uphill(space) {
                // A moment too soon for the next hop, and there is nowhere to blink to: it waits for the ground.
                self.jump_buffer = JUMP_BUFFER_TIME;
            }
        } else {
            self.jump_buffer = (self.jump_buffer - dt).max(0.0);
        }

        if self.hold == Hold::Free {
            self.step_free(space, c, events);
        }
        self.feel_pools(space, dt, events);
    }

    fn step_free(&mut self, space: &Space, c: &Controls, events: &mut Vec<Event>) {
        let dt = self.rate.dt();
        let grounded = self.body.on_floor;
        let accel = self.mods.stat(Stat::RunAccel, RUN_ACCEL) * if grounded { 1.0 } else { AIR_ACCEL };
        let friction = self.mods.stat(Stat::RunFriction, RUN_FRICTION) * if grounded { 1.0 } else { AIR_FRICTION };
        let friction = self.glides().unwrap_or(friction);
        let swims = self.swims();
        let mut v = self.body.vel;
        let before = v;
        self.feel_carried(c);
        let looks_after_itself = self.flung > 0.0 || self.carried;

        // Kick speed lasts for as long as its direction is held.
        if self.kept_speed > 0.0 {
            let dir = if c.x.abs() > 0.01 { c.x.signum() } else { 0.0 };
            self.let_go = if dir == 0.0 { self.let_go + dt } else { 0.0 };
            let grace = dir == 0.0 && self.let_go < self.mods.stat(Stat::LaunchGrace, 0.0);
            if looks_after_itself || dir == self.kept_dir || grace || self.about_to_bounce(space) {
                v.x = self.kept_speed * self.kept_dir;
            } else {
                self.drop_kick_speed();
            }
        }
        let rising_on = self.feel_rainbow(space, grounded);
        self.build_rush(c, dt);
        self.feel_hop(c, dt);
        self.build_gallop(c, dt);
        self.build_stampede(c, &mut v, dt);
        if self.kept_speed <= 0.0 {
            v.x = if looks_after_itself {
                v.x
            } else if c.x.abs() > 0.01 {
                toward(v.x, c.x * (self.run_speed() + self.stampede), accel * dt)
            } else {
                toward(v.x, 0.0, friction * dt)
            };
        }
        let mut dv = V2::new(if self.kept_speed > 0.0 { 0.0 } else { v.x - before.x }, 0.0);

        if swims {
            v = self.swim(space, c, events);
            dv = v - before;
        } else if grounded {
            if v.y >= 0.0 {
                v.y = GROUND_BIAS;
            }
            self.float = 0.0;
        } else if self.float > 0.0 {
            self.float -= dt;
        } else {
            let mul = if v.y > 0.0 {
                FALL_GRAVITY
            } else if v.y < 0.0 && !c.jump && !self.thrown && !self.horn_lifts {
                LOW_JUMP_GRAVITY
            } else {
                1.0
            };
            let g = self.mods.stat(Stat::Gravity, GRAVITY);
            v.y = (v.y + g * mul * dt).min(self.mods.stat(Stat::MaxFallSpeed, MAX_FALL_SPEED));
            dv.y = v.y - before.y;
            if v.y >= 0.0 {
                (self.thrown, self.on_rubber) = (false, false);
            }
        }

        if self.jump_buffer > 0.0 && (grounded || self.coyote > 0.0) {
            v.y = self.mods.stat(Stat::JumpVelocity, JUMP_VELOCITY);
            self.build_hops(events);
            if let Some(up) = self.take_wave(events) {
                v.y = v.y.min(-up);
            }
            if let Some(way) = rising_on {
                // Off a rainbow, a jump adds to where the launch was already going.
                v.y += way.y * self.kept_speed;
                self.kept_speed *= way.x.abs();
                v.x = self.kept_speed * self.kept_dir;
                self.lip_left = 0.0;
            }
            dv.y = 0.0;
            self.jump_buffer = 0.0;
            self.coyote = 0.0;
            self.jumped = true;
            self.thrown = false;
            events.push(Event::Jump);
        }
        // Leaving the ground upwards, by jumping or by being thrown: the original spends a whole
        // tick rising before gravity gets a say.
        if v.y < 0.0 && (grounded || self.jumped) {
            self.float = REF_DT - dt - 1e-9;
        }
        // A jump that waited for the ground may have been let go of by now.
        let let_go = c.jump_released && !std::mem::take(&mut self.unheard);
        if (let_go || self.jumped && !c.jump) && v.y < 0.0 && !self.thrown && !self.horn_lifts {
            v.y *= self.mods.stat(Stat::JumpCutMultiplier, JUMP_CUT);
        }

        let into = v.x;
        self.body.vel = v;
        self.body.slide(space, dt, self.rate.shift(dv));
        if self.body.on_wall {
            (self.rush, self.stampede) = (0.0, 0.0);
        }
        if self.bounce(space, c, v, events) {
            self.feel_hazards(space, events);
            return;
        }
        if let Some(way) = rising_on.filter(|_| !self.jumped && !self.body.on_floor) {
            // Off the top of a rainbow: the launch goes on the way it was pointing.
            self.body.vel = way * self.kept_speed;
            self.kept_speed *= way.x.abs();
            self.lip_left = 0.0;
        } else if !grounded && self.body.on_floor {
            if self.sinks(space, c, v) {
                self.sink(v, events);
                return;
            }
            self.land_on_rainbow(space, c, v);
        }

        // On a steep slope a fast unicorn may be down again on the very tick it jumps.
        if self.body.on_floor && matches!(self.hop, Hop::Held(_) | Hop::Small) {
            self.hop = if self.body.slope() * self.rush_dir < -UPHILL { Hop::Landed(HOP_PAUSE) } else { Hop::None };
        }

        // Lost the floor going downhill without jumping: settle back onto it.
        if grounded && !self.jumped && self.body.vel.y >= 0.0 && !self.body.on_floor {
            self.body.snap(space, false);
        }
        self.feel_hazards(space, events);

        if self.taps && self.wall_cooldown <= 0.0 {
            if c.kick_pressed
                && let Some(m) = self.missed.take()
            {
                return self.catch_late(m, space, c, events);
            }
            if !c.kick {
                self.feel_missed(space, into);
            }
        }
        if !c.kick || self.wall_cooldown > 0.0 {
            return;
        }
        if self.mods.has(Ability::CeilingStick)
            && self.body.vel.y < -30.0
            && self.horn_up.is_some_and(|h| sticks(space, h.collider, h.point))
            // The original does not look again after moving, so running off the end of a ceiling
            // could catch thin air and throw away all speed. Kept only where it is being copied.
            && (self.original || self.above_horn(space).is_some())
        {
            self.hold = Hold::Ceiling;
            self.stored_speed = self.worth_keeping();
            self.catch(events);
            self.feel_tap();
        } else if self.mods.has(Ability::WallStick) && !self.body.on_floor && into.abs() > if swims { 1.0 } else { 30.0 } {
            let wall = self.body.touched.iter().map(|h| h.normal).find(|n| n.x.abs() > 0.85 && n.y.abs() < 0.35);
            let Some(n) = wall else { return };
            let side = if n.x > 0.0 { -1.0 } else { 1.0 };
            if side * into > 0.0 {
                self.wall_side = side;
                if self.horn_on_wall(space) {
                    self.hold = Hold::Wall;
                    self.wall_grace = WALL_DETACH_GRACE;
                    self.stored_speed = self.worth_keeping().max(into.abs());
                    self.catch(events);
                    self.feel_tap();
                }
            }
        }
    }

    /// The horn has just caught something. If it was only just brought out that was a tap, and it launches at once.
    fn feel_tap(&mut self) {
        if self.taps && self.horn_for <= TAP {
            self.early = EARLY_LAUNCH;
        }
    }

    /// Remembers a ceiling or a wall that it has just touched with the horn away, and how fast it came.
    fn feel_missed(&mut self, space: &Space, into: f64) {
        if self.missed.is_some() {
            return;
        }
        let up = self.body.vel.y < -30.0 && self.above_horn(space).is_some_and(|h| sticks(space, h.collider, h.point));
        if up && self.mods.has(Ability::CeilingStick) {
            self.missed = Some(Missed { hold: Hold::Ceiling, speed: self.worth_keeping(), side: 0.0, since: 0.0 });
        } else if self.mods.has(Ability::WallStick) && !self.body.on_floor && into.abs() > 30.0 {
            let side = into.signum();
            let wall = self.body.touched.iter().any(|h| h.normal.x * side < -0.85 && h.normal.y.abs() < 0.35);
            if wall && self.horn_on_wall(space) {
                self.missed = Some(Missed { hold: Hold::Wall, speed: self.worth_keeping().max(into.abs()), side, since: 0.0 });
            }
        }
    }

    /// A tap a moment after the touch: the horn catches after all, with the speed it had then, and launches.
    fn catch_late(&mut self, m: Missed, space: &Space, c: &Controls, events: &mut Vec<Event>) {
        (self.hold, self.wall_side, self.wall_grace, self.stored_speed) = (m.hold, m.side, WALL_DETACH_GRACE, m.speed);
        self.catch(events);
        if m.hold == Hold::Wall { self.launch_off_wall(space, c, events) } else { self.launch_off_ceiling(space, c, events) }
    }

    /// Whether the horn is out on the way up to a ceiling that it will reach.
    fn will_catch(&self, space: &Space, c: &Controls) -> bool {
        let up = self.body.vel.y;
        if !self.taps || !c.kick || self.hold != Hold::Free || up > -30.0 || !self.mods.has(Ability::CeilingStick) {
            return false;
        }
        let horn = self.horn(self.facing);
        let hit = space.ray(horn, horn - V2::new(0.0, HORN_REACH + up * up / (2.0 * GRAVITY)), false);
        hit.is_some_and(|h| sticks(space, h.collider, h.point - h.normal))
    }

    /// The speed the horn stores. Rubber throws for ever, so what it adds on the way up is not for keeping.
    fn worth_keeping(&self) -> f64 {
        if self.on_rubber { self.body.vel.x.abs() } else { self.body.vel.length() }
    }

    /// Running downhill gets gradually faster, and the extra wears off on the flat. Uphill is the
    /// same as flat. A launch is already far faster, so it gains nothing.
    fn build_rush(&mut self, c: &Controls, dt: f64) {
        let dir = if c.x.abs() > 0.01 { c.x.signum() } else { 0.0 };
        if dir == 0.0 || dir != self.rush_dir || self.kept_speed > 0.0 || self.original {
            (self.rush, self.rush_dir, self.hop) = (0.0, dir, Hop::None);
            return;
        }
        if !self.body.on_floor {
            return;
        }
        let most = RUSH_MOST * (self.body.slope() * dir).max(0.0);
        self.rush = if self.rush < most { (self.rush + RUSH_GAIN * dt).min(most) } else { (self.rush - RUSH_FADE * dt).max(most) };
    }

    /// Keeps up with a small jump: how long it is held for, or how long ago it landed.
    fn feel_hop(&mut self, c: &Controls, dt: f64) {
        self.hop = match self.hop {
            Hop::Held(_) if !c.jump => Hop::Small,
            Hop::Held(t) if t + dt <= HOP_HELD + 1e-9 => Hop::Held(t + dt),
            Hop::Landed(t) if t > dt => Hop::Landed(t - dt),
            Hop::Small => Hop::Small,
            _ => Hop::None,
        };
    }

    /// Another jump. If it follows a small one uphill it builds up speed.
    fn build_hops(&mut self, events: &mut Vec<Event>) {
        let most = (HOP_FASTEST / self.mods.stat(Stat::MaxRunSpeed, MAX_RUN_SPEED) - 1.0).min(HOP_MOST);
        if matches!(self.hop, Hop::Landed(_)) && most > 0.0 {
            self.rush = self.rush.max((self.rush + HOP_GAIN).min(most));
            events.push(Event::Hop(self.rush));
        }
        self.hop = Hop::Held(0.0);
    }

    /// Whether a small jump is just about to end on ground that goes on up.
    fn about_to_land_uphill(&self, space: &Space) -> bool {
        !self.original && matches!(self.hop, Hop::Held(_) | Hop::Small) && {
            let m = space.test_motion(&self.rect(), self.body.vel * JUMP_BUFFER_TIME);
            m.hit.is_some_and(|h| h.normal.y < -0.6 && h.normal.x * self.rush_dir < -UPHILL)
        }
    }

    /// Running flat out breaks into a gallop after a while, and a gallop outlasts a hop, a landing and a brush with
    /// a step. Stopping, turning round and leaning on a wall wear it out in moments. A launch is far faster
    /// already, and a stampede does the same but better, so neither has any use for it.
    fn build_gallop(&mut self, c: &Controls, dt: f64) {
        if self.kept_speed > 0.0 || self.original || self.mods.stat(Stat::Stampede, 0.0) > 0.0 {
            self.run_up = 0.0;
            return;
        }
        let v = self.body.vel.x;
        let dir = if c.x.abs() > 0.01 { c.x.signum() } else { v.signum() };
        let pace = v * dir / self.mods.stat(Stat::MaxRunSpeed, MAX_RUN_SPEED);
        if pace < BROKEN_OFF {
            self.run_up = (self.run_up - GALLOP_LOST * dt).max(0.0);
        } else if pace >= FLAT_OUT && self.body.on_floor {
            self.run_up = (self.run_up + dt).min(GALLOP_AFTER);
        }
    }

    /// Whatever throws, catches or hurts the unicorn ends a gallop, and takes back what it added: springs and the
    /// like are placed for an ordinary run, and send everybody the same way.
    pub fn end_run(&mut self) {
        let galloping = self.kept_speed <= 0.0 && self.body.vel.x.abs() <= self.run_speed();
        self.run_up = 0.0;
        (self.rush, self.hop) = (self.rush.min(RUSH_KEPT), Hop::None);
        if galloping {
            let most = self.run_speed();
            self.body.vel.x = self.body.vel.x.clamp(-most, most);
        }
    }

    /// The fastest it could be running now, without a stampede.
    fn run_speed(&self) -> f64 {
        let run = self.mods.stat(Stat::MaxRunSpeed, MAX_RUN_SPEED);
        let gallop = GALLOP * ((self.run_up - GALLOP_AFTER) / GALLOP_RISES + 1.0).max(0.0);
        run * (1.0 + self.rush) + (run * gallop).min(GALLOP_MOST - run).max(0.0)
    }

    /// With the right gift, running on and on gets as fast as a launch, and then is one.
    fn build_stampede(&mut self, c: &Controls, v: &mut V2, dt: f64) {
        let dir = if c.x.abs() > 0.9 { c.x.signum() } else { 0.0 };
        if self.mods.stat(Stat::Stampede, 0.0) <= 0.0 || dir == 0.0 || self.kept_speed > 0.0 || v.x * dir < 0.0 {
            self.stampede = 0.0;
        } else if self.body.on_floor && v.x.abs() > 300.0 {
            self.stampede += STAMPEDE_GAIN * dt;
            let fast = self.mods.stat(Stat::KickMinSpeed, KICK_MIN_SPEED);
            if v.x.abs() >= fast - 1.0 {
                (self.kept_speed, self.kept_dir, self.stampede) = (fast, dir, 0.0);
                v.x = fast * dir;
            }
        }
    }

    /// What the hooves are on. The body is a box, so on a slope only one corner is near it.
    fn ground(&self, space: &Space) -> Option<Material> {
        let xs = [BODY_CENTRE_X, BODY_CENTRE_X - 21.0, BODY_CENTRE_X + 21.0];
        let below = |d: f64, x: f64| space.level.cell_at(self.body.pos + V2::new(x, d)).map(|c| c.material);
        [2.0, 34.0].into_iter().find_map(|d| xs.into_iter().find_map(|x| below(d, x)))
    }

    /// Going up a rainbow at launch speed: which way it points.
    fn feel_rainbow(&mut self, space: &Space, grounded: bool) -> Option<V2> {
        if !grounded || self.kept_speed <= 0.0 {
            self.lip_left = 0.0;
            return None;
        }
        let n = self.body.floor_normal();
        if n.x * self.kept_dir < -0.1 && self.ground(space) == Some(Material::Rainbow) {
            (self.lip, self.lip_left) = (n, RAINBOW_LIP);
        }
        (self.lip_left > 0.0).then(|| V2::new(-self.lip.y * self.kept_dir, -(self.lip.x * self.kept_dir).abs()))
    }

    /// Coming down onto a rainbow that falls away: the fall turns into speed along it.
    fn land_on_rainbow(&mut self, space: &Space, c: &Controls, v: V2) {
        let (n, dir) = (self.body.floor_normal(), c.x.signum());
        if c.x.abs() < 0.01 || n.x * dir < 0.1 || self.ground(space) != Some(Material::Rainbow) {
            return;
        }
        let along = v.dot(V2::new(-n.y, n.x) * dir).min(RAINBOW_MOST);
        if along > self.kept_speed.max(RAINBOW_LEAST) {
            (self.kept_speed, self.kept_dir) = (along, dir);
        }
    }

    /// Whether the horn is about to stick in a ceiling, so that a press now means launch, not blink.
    fn about_to_catch(&self, space: &Space, c: &Controls) -> bool {
        let up = self.body.vel.y;
        if self.original || !c.kick || self.hold != Hold::Free || up > -30.0 || !self.mods.has(Ability::CeilingStick) {
            return false;
        }
        let horn = self.horn(self.facing);
        let hit = space.ray(horn, horn - V2::new(0.0, HORN_REACH - up * EARLY_LAUNCH), false);
        hit.is_some_and(|h| sticks(space, h.collider, h.point - h.normal))
    }

    fn catch(&mut self, events: &mut Vec<Event>) {
        self.body.vel = V2::ZERO;
        (self.float, self.carried) = (0.0, false);
        self.end_run();
        self.drop_kick_speed();
        events.push(Event::Stick);
    }

    fn drop_kick_speed(&mut self) {
        (self.kept_speed, self.kept_dir) = (0.0, 0.0);
    }

    fn kick_speed(&self) -> f64 {
        let speed = self.stored_speed.max(self.mods.stat(Stat::KickMinSpeed, KICK_MIN_SPEED));
        if self.original {
            return speed;
        }
        let rhythm = self.mods.stat(Stat::Rhythm, 0.0);
        let speed = if self.since_kick < RHYTHM_GAP && speed < RHYTHM_MOST { (speed * (1.0 + rhythm)).min(RHYTHM_MOST).max(speed) } else { speed };
        speed.min(KICK_MAX_SPEED)
    }

    /// The push off itself, which the original gives a full tick of travel on top of the normal
    /// movement that follows.
    fn push_off(&mut self, space: &Space, events: &mut Vec<Event>) {
        self.hold = Hold::Free;
        self.wall_grace = 0.0;
        self.body.slide(space, REF_DT, V2::ZERO);
        self.feel_hazards(space, events);
        if self.body.vel.length() > 600.0 {
            self.since_kick = 0.0;
            self.blink_cooldown -= self.mods.stat(Stat::LaunchRest, 0.0);
            events.push(Event::Kick);
        }
    }

    /// Hanging from a ceiling. Returns true if this tick let go.
    fn step_ceiling(&mut self, space: &Space, c: &Controls, events: &mut Vec<Event>) -> bool {
        if !self.mods.has(Ability::CeilingStick) || self.horn_up.is_none() {
            self.hold = Hold::Free;
            return false;
        }
        self.body.vel = V2::ZERO;
        if !c.kick_pressed && !c.jump_pressed && self.early <= 0.0 {
            return false;
        }
        self.launch_off_ceiling(space, c, events);
        true
    }

    fn launch_off_ceiling(&mut self, space: &Space, c: &Controls, events: &mut Vec<Event>) {
        self.early = 0.0;
        self.drop_kick_speed();
        if c.down {
            self.body.vel = V2::new(0.0, 40.0);
        } else {
            let dir = if c.x.abs() > 0.25 { c.x.signum() } else { self.facing };
            self.kept_speed = self.kick_speed();
            self.kept_dir = dir;
            self.body.vel = V2::new(dir * self.kept_speed, 0.0);
        }
        self.body.pos.y += 2.0;
        self.push_off(space, events);
    }

    fn step_wall(&mut self, space: &Space, c: &Controls, events: &mut Vec<Event>) {
        if !self.mods.has(Ability::WallStick) {
            self.hold = Hold::Free;
            return;
        }
        if self.horn_on_wall(space) {
            self.wall_grace = WALL_DETACH_GRACE;
        } else if self.wall_grace <= 0.0 {
            self.hold = Hold::Free;
            return;
        }
        self.body.vel = V2::ZERO;
        if !c.kick_pressed && !c.jump_pressed && (self.early <= 0.0 || !self.taps) {
            return;
        }
        self.launch_off_wall(space, c, events);
    }

    fn launch_off_wall(&mut self, space: &Space, c: &Controls, events: &mut Vec<Event>) {
        self.early = 0.0;
        self.drop_kick_speed();
        let speed = self.kick_speed();
        let dir = if c.x.abs() > 0.25 { c.x.signum() } else { 0.0 };
        if dir == -self.wall_side {
            self.kept_speed = speed;
            self.kept_dir = dir;
            self.body.vel = V2::new(dir * speed, 0.0);
        } else {
            self.body.pos.x -= 4.0 * self.wall_side;
            self.body.vel = V2::new(0.0, -speed);
            self.horn_lifts = self.taps && c.kick && !c.jump_pressed;
        }
        self.wall_cooldown = WALL_REATTACH_TIME;
        self.push_off(space, events);
    }

    // ------------------------------------------------------------ the horn

    fn horn_side(&self) -> f64 {
        if self.hold == Hold::Wall && self.wall_side != 0.0 { self.wall_side } else { self.facing }
    }

    fn horn(&self, side: f64) -> V2 {
        self.body.pos + V2::new(BODY_CENTRE_X + side * (BODY_HALF_W + HORN_X), HORN_Y)
    }

    fn above_horn(&self, space: &Space) -> Option<RayHit> {
        let horn = self.horn(self.horn_side());
        space.ray(horn, horn - V2::new(0.0, HORN_REACH), false)
    }

    fn horn_on_wall(&self, space: &Space) -> bool {
        let side = self.horn_side();
        let from = self.horn(side) - V2::new(side * HORN_INSET, 0.0);
        let hit = space.ray(from, from + V2::new(side * self.horn_reach, 0.0), true);
        hit.is_some_and(|h| sticks(space, h.collider, h.point - h.normal))
    }

    // ------------------------------------------------------------ getting hurt

    fn hurt(&mut self, space: &Space, amount: i32, normal: V2, events: &mut Vec<Event>) {
        if self.laugh_it_off(events) {
            return;
        }
        let b = &mut self.body;
        if b.on_floor || normal.y < -0.5 {
            b.vel.y = b.vel.y.min(-HURT_BOUNCE);
        } else if normal.x.abs() > 0.5 {
            b.vel.y = b.vel.y.min(-HURT_BOUNCE * 0.65);
            b.vel.x = normal.x * HURT_PUSH;
            self.drop_kick_speed();
        }
        self.body.slide(space, REF_DT, V2::ZERO);
        self.damage += amount;
        events.push(Event::Hurt);
    }

    fn feel_hazards(&mut self, space: &Space, events: &mut Vec<Event>) {
        if self.hurt_time > 0.0 {
            return;
        }
        let touched = self.body.touched.iter();
        let hit = touched.copied().find(|h| matches!(h.collider, Collider::Solid(i) if space.solids[i].hazard));
        if let Some(h) = hit {
            self.hurt_time = HURT_TIME;
            self.hurt(space, 1, h.normal, events);
        }
    }

    /// How much of a heart has gone to the toxic pool that it touches, from 0 to 1.
    pub fn poisoned(&self) -> f64 {
        self.pool_damage
    }

    /// Toxic pools drain health for as long as they are touched.
    fn feel_pools(&mut self, space: &Space, dt: f64, events: &mut Vec<Event>) {
        let touched = self.body.touched.iter().find(|h| is_pool(space, h.collider, h.point - h.normal));
        let mut normal = touched.map(|h| h.normal);
        if normal.is_none() && self.body.on_floor {
            let feet = self.body.pos + V2::new(0.0, 2.0);
            if space.level.cell_at(feet).is_some_and(|c| c.material == Material::Pool) {
                normal = Some(V2::new(0.0, -1.0));
            }
        }
        let Some(n) = normal else {
            self.pool_damage = 0.0;
            return;
        };
        self.pool_damage += POOL_DAMAGE_PER_SECOND * dt;
        if self.pool_damage >= 1.0 - 1e-6 {
            self.pool_damage = (self.pool_damage - 1.0).max(0.0);
            self.hurt(space, 1, n, events);
        }
    }

    // ------------------------------------------------------------ blinking

    fn blink(&mut self, space: &Space, down: bool, events: &mut Vec<Event>) -> bool {
        if !self.mods.has(Ability::Blink) || self.blink_cooldown > 0.0 {
            return false;
        }
        let from = self.body.pos;
        let pose = self.pose();
        let was = self.hold;
        let vel = self.body.vel;
        if self.stuck() {
            self.hold = Hold::Free;
            self.wall_side = 0.0;
            self.wall_grace = 0.0;
            if was != Hold::Ground {
                self.body.pos.y += 2.0;
            }
        }
        let through = if down { self.floor_under(space).and_then(|at| self.blink_spot(space, from, at, down)) } else { None };
        let Some(to) = through.or_else(|| self.blink_spot(space, from, self.body.pos, down)) else { return false };
        self.body.pos = to;
        self.hop = Hop::None;
        events.push(Event::Blink { from, to, down, pose, facing: self.facing });
        self.body.vel = vel;
        if through.is_some() {
            // Whatever threw it up was on another floor.
            self.body.vel.y = vel.y.max(0.0);
            (self.thrown, self.on_rubber) = (false, false);
        }
        if was == Hold::Ceiling {
            self.body.vel += V2::new(self.facing * (self.stored_speed + BLINK_CEILING_BOOST.x), self.kept_speed + BLINK_CEILING_BOOST.y);
        }
        // On to paper, the fall goes on, for the paper to feel.
        let on = space.ray(to, to + V2::new(0.0, 8.0), false);
        if !on.is_some_and(|h| matches!(h.collider, Collider::Solid(i) if space.solids[i].paper)) {
            self.body.slide(space, REF_DT, V2::ZERO);
        }
        self.blink_cooldown = self.blink_cooldown_total();
        true
    }

    /// Where the unicorn would be if it stood on the floor it is just above, in the air. Not on what hurts: nobody could
    /// stand there. Nor on paper, which is there to be burst by falling on it.
    fn floor_under(&self, space: &Space) -> Option<V2> {
        if self.original || self.body.on_floor || self.stuck() {
            return None;
        }
        let m = space.test_motion(&self.rect(), V2::new(0.0, BLINK_OVER));
        let safe = |c: Collider| !matches!(c, Collider::Solid(i) if space.solids[i].hazard || space.solids[i].paper);
        m.hit.filter(|h| h.normal.y < -0.6 && safe(h.collider)).map(|_| self.body.pos + m.travel)
    }

    /// The nearest floor that way from `at` with room to stand on it, a little ahead if possible. `from` is where the
    /// unicorn really is: there may be no bedrock anywhere between that and where it would stand.
    fn blink_spot(&self, space: &Space, from: V2, at: V2, down: bool) -> Option<V2> {
        let sideways = self.facing * self.mods.stat(Stat::BlinkHorizontalOffset, BLINK_SIDEWAYS);
        let (dir, start, reach) = if down {
            (1.0, at + V2::new(0.0, 2.0), self.mods.stat(Stat::BlinkMaxDownDistance, BLINK_DOWN))
        } else {
            (-1.0, at, self.mods.stat(Stat::BlinkMaxUpDistance, BLINK_UP))
        };
        let steps = (reach / BLINK_STEP + 1e-6).floor() as i32;
        for i in 1..=steps {
            let probe = start + V2::new(0.0, dir * BLINK_STEP * i as f64);
            let Some(floor) = space.ray(probe, probe + V2::new(0.0, BLINK_PROBE), false) else { continue };
            let far_enough = if down { floor.point.y > start.y + 6.0 } else { floor.point.y < start.y - 6.0 };
            if !far_enough {
                continue;
            }
            for dx in [sideways, 0.0] {
                let spot = V2::new(at.x + dx, floor.point.y - BLINK_CLEARANCE);
                if !space.blocked(&BODY.shift(spot)) && !space.bars(&BODY.shift(from), &BODY.shift(spot)) {
                    return Some(spot);
                }
            }
        }
        None
    }
}
