//! What the carnival adds to the unicorn: being thrown back by rubber, swinging from a lantern, and
//! being fired out of a cannon. None of it exists in the story's levels.
//!
//! They have one thing in common: they fling the unicorn off some way it may not be holding. So
//!
//! - for a moment afterwards it does not matter what is held, and then a launch needs its direction held
//!   as ever;
//! - being thrown is not jumping: letting go of jump cuts nothing short, and holding it adds nothing;
//! - endless things may turn speed round but not add to it. Only things that run out, such as balloons, may do
//!   that. A lantern does add a little to a long fall, as falling is heavier than swinging, but it takes seconds
//!   and stops at the speed anybody falls at.

use super::*;
use crate::sim::maths::{acos, atan2, cos, sin};

/// How long after being flung sideways speed looks after itself, and how long before touching rubber it is
/// already safe to turn round.
const FLUNG: f64 = 0.25;
const EARLY: f64 = 0.10;
/// Any faster than an ordinary run after being flung is a launch, and is kept while its direction is held.
const LAUNCH_LEAST: f64 = MAX_RUN_SPEED;
/// A press meant for letting go must not turn into a blink a moment later.
pub(super) const NO_BLINK: f64 = 0.10;

/// The least rubber throws back, from a wall and from a floor.
const WALL_LEAST: f64 = 640.0;
const FLOOR_LEAST: f64 = 520.0;
/// And with jump held, so that nobody has to pump for long to get out of a net.
const FLOOR_LEAST_JUMP: f64 = 800.0;
const FLOOR_MOST: f64 = 1700.0;
/// What a floor gives back of a fall. Falling is heavier than rising, so 86% comes out as high as it went in:
/// holding jump climbs a tenth higher each time.
const FLOOR_GIVES: f64 = 0.80;
const FLOOR_GIVES_JUMP: f64 = 0.92;
/// How hard a wall tosses upwards, without and with jump held.
const TOSS: f64 = 420.0;
const TOSS_JUMP: f64 = 640.0;

/// Where the rope is tied: the root of the horn.
pub const HANGS_BY: V2 = V2::new(19.0, -56.0);
/// However slowly it arrived, a swing goes through its lowest point at least this fast, like any launch.
const SWING_LEAST: f64 = KICK_MIN_SPEED;
/// A trapeze swings up this far at the most, however fast it is, so that it always has an end to jump from.
const SWING_END: f64 = 75.0 * DEGREE;
/// How steeply the unicorn leaves from the very end of a swing, which gets it as far as it can go. Sooner is flatter,
/// in step.
const SWING_UP: f64 = 45.0 * DEGREE;
/// Going up costs a swing speed, but a jump from it is no slower than this, or than the swing was at the bottom.
const SWING_PUSH: f64 = 1150.0;
/// For this long after turning back, letting go is as good as at the very end. Nobody can see the moment itself.
const SWING_LATE: f64 = 0.20;
/// Caught close by, a trapeze lets out rope up to this length, this fast. On a short one it is all over too soon to
/// time anything.
const SWING_ROPE: f64 = 192.0;
const SWING_LETS_OUT: f64 = 900.0;
/// From this share of the way up a jump goes nearly as far as from the end.
const SWING_RIPE: f64 = 0.85;
/// A swing that something has slowed is pulled down up to this many times as hard, until it is itself again.
const SWING_MENDS: f64 = 3.0;
const DEGREE: f64 = std::f64::consts::PI / 180.0;
/// The share of its speed the unicorn keeps when it was flying straight at the lantern.
const TURNED: f64 = 0.94;
/// What is left of a swing into something hard.
const SWING_KNOCK: f64 = 0.45;
/// A swing that drags along the ground slower than this is over.
const DRAGS: f64 = 320.0;

/// What an ordinary cannon fires at, and a gold one. How fast somebody arrives makes no difference.
pub const SHOT: f64 = 1500.0;
pub const GOLD_SHOT: f64 = 1900.0;
/// A cannon without a bar fires by itself after this long.
const SHORT_FUSE: f64 = 0.12;
/// How much of the bar is on the mark, and what is left of a shot from either end of it.
pub const MARK: f64 = 0.26;
const WEAKEST: f64 = 0.50;
/// A press this soon after landing in a cannon was meant for something else.
const DEAF: f64 = 0.08;

/// Hanging from a lantern, as if by a rod: there is only an angle, and a speed round the circle.
///
/// A trapeze goes to and fro, and the later the unicorn lets go on the way up, the further it flies. A gold one goes
/// right round if it is fast enough, and lets go the way it is moving.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Swing {
    pub at: V2,
    pub rope: f64,
    /// From straight down, in radians, and more to the right.
    pub angle: f64,
    /// Along the circle, the same way round.
    pub speed: f64,
    pub gold: bool,
    /// How fast a trapeze goes through the bottom.
    most: f64,
    /// What pulls it down. A fast one is pulled harder on the way up, or it would go over the top.
    pull: f64,
    /// Seconds since it turned back.
    turned: f64,
}

impl Swing {
    /// Which way it is going, or would be if it were going round to the right.
    pub fn way(&self) -> V2 {
        V2::new(cos(self.angle), -sin(self.angle))
    }

    /// What being this far up is worth, in speed squared.
    fn height(&self) -> f64 {
        2.0 * GRAVITY * self.rope * (1.0 - cos(self.angle))
    }

    /// How much of the way up a trapeze has gone, from 0 on the way down to 1 at the end and for a moment after.
    fn climbed(&self) -> f64 {
        if self.turned < SWING_LATE {
            return 1.0;
        }
        if self.angle * self.speed <= 0.0 {
            return 0.0;
        }
        let end = acos((cos(self.angle) - self.speed * self.speed / (2.0 * self.pull * self.rope)).clamp(-1.0, 1.0));
        (self.angle.abs() / end.max(1e-9)).min(1.0)
    }

    /// Whether letting go now goes about as far as it can.
    pub fn ripe(&self) -> bool {
        !self.gold && self.climbed() >= SWING_RIPE
    }

    /// How the unicorn would leave if it let go now.
    pub fn leaves(&self) -> V2 {
        let climbed = if self.gold { 0.0 } else { self.climbed() };
        if climbed <= 0.0 {
            return self.way() * self.speed;
        }
        let up = (SWING_UP * climbed).min(self.angle.abs());
        let left = (self.most * self.most - self.height()).max(0.0).sqrt();
        V2::new(cos(up) * self.angle.signum(), -sin(up)) * left.max(self.most.min(SWING_PUSH))
    }

    /// Off again from here at the speed it has, up or down.
    fn sets_off(&mut self) {
        self.most = (self.speed * self.speed + self.height()).sqrt().min(KICK_MAX_SPEED);
        self.is_pulled();
    }

    fn is_pulled(&mut self) {
        if self.angle * self.speed < 0.0 { self.descend() } else { self.climb() }
    }

    /// On the way up: pulled hard enough to come to an end in time.
    fn climb(&mut self) {
        // Caught higher than that, it has to stop soon.
        let angle = self.angle.abs();
        let end = (angle + 15.0 * DEGREE).min(100.0 * DEGREE).max(angle + 2.0 * DEGREE).max(SWING_END);
        self.pull = (self.speed * self.speed / (2.0 * self.rope * (cos(self.angle) - cos(end)))).max(GRAVITY);
    }

    /// On the way down: pulled just hard enough to be as fast as ever at the bottom, and to mend if that is slow.
    fn descend(&mut self) {
        let pull = |fast: f64| (fast * fast - self.speed * self.speed) / (2.0 * self.rope * (1.0 - cos(self.angle))).max(1.0);
        self.pull = pull(self.most).max(pull(SWING_LEAST).min(SWING_MENDS * GRAVITY));
    }

    fn spot(&self) -> V2 {
        self.at + V2::new(sin(self.angle), cos(self.angle)) * self.rope
    }
}

/// Sitting in a cannon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loaded {
    pub at: V2,
    /// Degrees: 0 is right and 90 is up.
    pub angle: f64,
    /// How fast it fires.
    pub speed: f64,
    /// Seconds the marker takes from one end of the bar to the other. With 0 there is no bar, and it fires by itself.
    pub sweep: f64,
    pub since: f64,
}

impl Loaded {
    /// Where the marker is on the bar, from 0 to 1, if there is one. It runs to and fro.
    pub fn marker(&self) -> Option<f64> {
        (self.sweep > 0.0).then(|| 1.0 - (1.0 - (self.since / self.sweep).rem_euclid(2.0)).abs())
    }

    /// Whether to fire now would be well timed.
    pub fn ready(&self) -> bool {
        self.marker().is_none_or(on_the_mark)
    }

    /// How fast it would fire now. The further off the mark, the weaker, and so the shorter. That is not always a
    /// mistake: a shot that goes just far enough goes sooner.
    pub fn power(&self) -> f64 {
        let off = self.marker().map_or(0.0, |m| ((m - 0.5).abs() - MARK / 2.0).max(0.0) / (0.5 - MARK / 2.0));
        self.speed * (1.0 - (1.0 - WEAKEST) * off)
    }
}

/// Whether a place on the bar is in the middle of it.
pub fn on_the_mark(marker: f64) -> bool {
    (marker - 0.5).abs() <= MARK / 2.0
}

pub(super) fn is_rubber(space: &Space, h: &Hit) -> bool {
    matches!(h.collider, Collider::Tile(x, y) if space.level.cell(x, y).is_some_and(|c| c.material == Material::Rubber))
}

/// Which way the player is steering, if any.
fn lean(c: &Controls) -> f64 {
    if c.x.abs() > 0.01 { c.x.signum() } else { 0.0 }
}

/// Which way an angle in degrees points: 0 is right and 90 is up.
pub fn pointing(angle: f64) -> V2 {
    let angle = angle.to_radians();
    V2::new(cos(angle), -sin(angle))
}

/// How fast to throw something for it to rise this many pixels.
pub fn rising(up: f64) -> f64 {
    // Every arc in this game is the one the original's steps would have made, which comes to a little less than
    // the smooth one.
    let lost = GRAVITY * REF_DT * 0.5;
    lost + (lost * lost + 2.0 * GRAVITY * up).sqrt()
}

impl Player {
    pub fn swing(&self) -> Option<&Swing> {
        if let Hold::Swing(s) = &self.hold { Some(s) } else { None }
    }

    pub fn loaded(&self) -> Option<&Loaded> {
        if let Hold::Barrel(b) = &self.hold { Some(b) } else { None }
    }

    /// Whether something threw it, and it is still going up.
    pub fn thrown(&self) -> bool {
        self.thrown
    }

    /// Whether the horn has only just been brought out.
    pub fn stabs(&self) -> bool {
        self.horn_for <= 0.12
    }

    /// Off some way at speed, whatever is held.
    pub fn fling(&mut self, v: V2) {
        // Bouncing off a floor leaves sideways speed alone, so a run is still a run, however fast, and no launch.
        let running = self.kept_speed <= 0.0 && v.x == self.body.vel.x && v.x.abs() <= self.run_speed();
        self.hold = Hold::Free;
        self.body.vel = v;
        self.drop_kick_speed();
        if v.x.abs() > LAUNCH_LEAST && !running {
            (self.kept_speed, self.kept_dir) = (v.x.abs(), v.x.signum());
        }
        self.flung = FLUNG;
        self.throw();
        if v.x.abs() > 1.0 {
            self.facing = v.x.signum();
        }
    }

    /// Thrown upwards by something that leaves sideways speed alone.
    pub fn toss(&mut self, up: f64) {
        // If it was going up faster already, that is still what threw it.
        let rubber = self.on_rubber && self.body.vel.y <= -up;
        self.body.vel.y = self.body.vel.y.min(-up);
        self.throw();
        self.on_rubber = rubber;
    }

    fn throw(&mut self) {
        (self.body.on_floor, self.carried) = (false, false);
        (self.coyote, self.jump_buffer, self.float) = (0.0, 0.0, 0.0);
        self.end_run();
        (self.thrown, self.on_rubber, self.air_blink_used) = (true, false, false);
    }

    /// Taken hold of by something, with its speed remembered.
    pub(super) fn taken(&mut self, by: Hold) {
        self.hold = by;
        self.drop_kick_speed();
        (self.body.on_floor, self.carried) = (false, false);
        (self.float, self.flung, self.rush, self.stampede) = (0.0, 0.0, 0.0, 0.0);
        (self.thrown, self.on_rubber, self.air_blink_used) = (false, false, false);
    }

    /// Sent off by the player's own press.
    pub(super) fn shoot(&mut self, v: V2, how: Event, events: &mut Vec<Event>) {
        self.fling(v);
        (self.since_kick, self.no_blink) = (0.0, NO_BLINK);
        events.extend([how, Event::Kick]);
    }

    /// What was hit the hardest at speed `v`, of what counts. There are two in a corner.
    pub(super) fn hardest(&self, v: V2, counts: impl Fn(&Hit) -> bool) -> Option<Hit> {
        self.body.touched.iter().filter(|h| counts(h)).copied().min_by(|a, b| v.dot(a.normal).total_cmp(&v.dot(b.normal)))
    }

    // ------------------------------------------------------------ rubber

    /// Throws the unicorn back if the move just made, at speed `v`, ran it into rubber.
    pub(super) fn bounce(&mut self, space: &Space, c: &Controls, v: V2, events: &mut Vec<Event>) -> bool {
        let Some(h) = self.hardest(v, |h| is_rubber(space, h)) else { return false };
        let n = h.normal;
        let into = (-v.dot(n)).max(0.0);
        let mut turns_only = false;
        let out = if n.y < -0.95 {
            let (gives, least) = if c.jump { (FLOOR_GIVES_JUMP, FLOOR_LEAST_JUMP) } else { (FLOOR_GIVES, FLOOR_LEAST) };
            V2::new(v.x, -(into * gives).clamp(least, FLOOR_MOST))
        } else if n.y.abs() < 0.35 {
            let up = if c.jump { TOSS_JUMP } else { TOSS };
            V2::new(n.x.signum() * into.max(WALL_LEAST), v.y.min(-up))
        } else if n.y > 0.0 {
            // The underside of something: straight back down.
            V2::new(v.x, into)
        } else {
            // A slope is a bumper with two ways out, so that it can be read at a glance: whoever runs into it goes
            // straight up, and whoever falls on it goes off level, downhill.
            turns_only = true;
            let all = v.length().max(FLOOR_LEAST);
            if v.x * n.x < 0.0 && v.x.abs() >= v.y { V2::new(0.0, -all) } else { V2::new(n.x.signum() * all, 0.0) }
        };
        events.push(Event::Bounce { at: h.point, normal: n, speed: into });
        self.fling(out.clamp_length_max(KICK_MAX_SPEED));
        self.on_rubber = !turns_only;
        true
    }

    /// Whether rubber is about to be touched, so that turning round now is not letting go of a launch, and jump
    /// means a higher bounce and not a blink.
    pub(super) fn about_to_bounce(&self, space: &Space) -> bool {
        let m = space.test_motion(&self.rect(), self.body.vel * EARLY);
        m.hit.is_some_and(|h| is_rubber(space, &h))
    }

    // ------------------------------------------------------------ the trapeze

    /// The horn hooks on to a lantern, and the rope is as long as the unicorn is far away.
    pub fn hook(&mut self, at: V2, gold: bool, events: &mut Vec<Event>) {
        self.end_run();
        let from = self.body.pos + HANGS_BY - at;
        let (rope, angle) = (from.length().max(1.0), atan2(from.x, from.y));
        let mut s = Swing { at, rope, angle, speed: 0.0, gold, most: 0.0, pull: GRAVITY, turned: 9.0 };
        let v = self.body.vel;
        let round = v.dot(s.way());
        // Which way round is plain, unless it is flying straight at the lantern.
        let way = if round.abs() > v.length() * 0.05 { round.signum() } else { self.facing };
        let speed = round.abs().max(v.length() * TURNED);
        // As fast as it takes to go through the bottom at the speed of a launch.
        let above = s.rope * (1.0 - cos(s.angle));
        let least = (SWING_LEAST * SWING_LEAST - 2.0 * GRAVITY * above).max(0.0).sqrt();
        s.speed = way * speed.max(least).min(KICK_MAX_SPEED);
        if !gold {
            s.sets_off();
        }
        self.taken(Hold::Swing(s));
        self.stored_speed = s.speed.abs();
        events.push(Event::Hook(at));
    }

    pub(super) fn step_swing(&mut self, mut s: Swing, space: &Space, c: &Controls, events: &mut Vec<Event>) {
        if c.jump_pressed || c.kick_pressed {
            self.shoot(s.leaves().clamp_length_max(KICK_MAX_SPEED), Event::LetGo(s.at), events);
            // Like a good shot from a cannon, a good jump gets there whatever is held.
            (self.carried, self.fired_with) = (s.ripe(), lean(c));
            return;
        }
        let dt = self.rate.dt();
        let was = s;
        let pull = if s.gold { self.mods.stat(Stat::Gravity, GRAVITY) } else { s.pull };
        s.speed -= pull * sin(s.angle) * dt;
        s.angle += s.speed / s.rope * dt;
        s.angle -= std::f64::consts::TAU * (s.angle / std::f64::consts::TAU).round();
        s.turned += dt;
        if !s.gold && s.rope < SWING_ROPE {
            s.rope = (s.rope + SWING_LETS_OUT * dt).min(SWING_ROPE);
            s.is_pulled();
        }
        if !s.gold && was.speed * s.speed <= 0.0 {
            s.turned = 0.0;
            s.descend();
        } else if !s.gold && was.angle * s.angle <= 0.0 {
            s.sets_off();
        }
        let to = s.spot() - HANGS_BY;
        self.body.vel = (to - self.body.pos) / dt;
        self.body.slide(space, dt, V2::ZERO);

        let v = s.way() * s.speed;
        if self.body.pos.distance(to) > 1.0 {
            // Something is in the way: rubber sends the swing back whole, anything else takes most of it.
            if let Some(h) = self.hardest(v, |h| v.dot(h.normal) < 0.0) {
                let rubber = is_rubber(space, &h);
                if rubber {
                    events.push(Event::Bounce { at: h.point, normal: h.normal, speed: -v.dot(h.normal) });
                }
                s.speed *= if rubber { -1.0 } else { -SWING_KNOCK };
            }
            let from = self.body.pos + HANGS_BY - s.at;
            (s.angle, s.rope) = (atan2(from.x, from.y), from.length().max(1.0));
            if !s.gold {
                s.sets_off();
            }
        }
        self.body.vel = s.way() * s.speed;
        if s.speed.abs() > 60.0 && cos(s.angle) > 0.2 {
            self.facing = s.speed.signum();
        }
        self.stored_speed = if s.gold { s.speed.abs() } else { s.most };
        self.hold = Hold::Swing(s);
        let health = self.damage;
        self.feel_hazards(space, events);
        if self.damage > health || self.body.on_floor && s.speed.abs() < DRAGS {
            self.hold = Hold::Free;
        }
    }

    // ------------------------------------------------------------ the cannon

    pub fn load(&mut self, cannon: Loaded, events: &mut Vec<Event>) {
        self.end_run();
        self.taken(Hold::Barrel(cannon));
        self.stored_speed = cannon.speed;
        self.body.vel = V2::ZERO;
        self.body.pos = cannon.at - BODY.centre();
        events.push(Event::Load(cannon.at));
    }

    pub(super) fn step_barrel(&mut self, mut b: Loaded, c: &Controls, events: &mut Vec<Event>) {
        let (marker, ready, power) = (b.marker(), b.ready(), b.power());
        b.since += self.rate.dt();
        self.hold = Hold::Barrel(b);
        let pressed = c.jump_pressed || c.kick_pressed;
        // With no bar there is no wrong moment, so a press a little too soon still counts.
        let fires = if marker.is_some() { pressed && b.since > DEAF } else { pressed || self.early > 0.0 || b.since >= SHORT_FUSE };
        if !fires {
            return;
        }
        self.early = 0.0;
        let mut way = pointing(b.angle);
        if way.x.abs() < 1e-9 {
            // Straight up is straight up, whatever the last digit of a cosine says.
            way.x = 0.0;
        }
        self.shoot(way * power, Event::Fire { at: b.at, angle: b.angle, marker }, events);
        // A good shot gets there whatever is held. A bad one is up to the player.
        (self.carried, self.fired_with) = (ready, lean(c));
    }

    /// Steering against a good shot ends it, but only with a fresh press: whoever flew in holding left may still
    /// be holding it on the way out to the right.
    pub(super) fn feel_carried(&mut self, c: &Controls) {
        let way = lean(c);
        if self.carried && way != self.fired_with {
            self.fired_with = 0.0;
            // Stopped by a wall, or going straight up, there is no way it was going to keep to.
            self.carried = way == 0.0 || way * self.body.vel.x > 0.0;
        }
    }
}
