//! What the night sky adds to the unicorn: being thrown by a kicker, sticking in cloud, sliding along a wire, and
//! winking on the spot. None of it exists in the story or the carnival.
//!
//! The rule of the carnival's tricks holds here as well: what is always there may turn speed round, or turn a fall into
//! it, but going round and round must not add to it. Falling is heavier than rising, so whatever sends a fall back up has
//! to keep some of it.

use super::*;

/// How a kicker throws: sideways and up, whatever hit it. That is about nine tiles on the level.
pub const KICKER: V2 = V2::new(1300.0, -420.0);

/// The horn sticks in cloud when it lands at least this fast.
const CLOUD_LEAST: f64 = 120.0;
/// What is left of the speed when it is all spent on going straight up. 86% comes out as high as it went in.
const CLOUD_GIVES: f64 = 0.86;

/// What a wire keeps of the part of a speed that goes across it. Its square is what falling is heavier by.
const WIRE_ACROSS: f64 = 0.86;
/// Below this share of the speed, which way it was going along the wire is down to chance.
const WIRE_SQUARE: f64 = 0.05;
/// How fast a gold wire pulls, and how soon.
pub const GOLD_WIRE: f64 = 1500.0;
const GOLD_PULL: f64 = 4200.0;
/// A jump off a wire adds this to where it was going.
const WIRE_JUMP: f64 = 560.0;

/// Sliding along a wire by the horn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slide {
    pub from: V2,
    pub to: V2,
    pub gold: bool,
    /// Pixels along it, from `from`.
    pub far: f64,
    /// Towards `to`, or away from it if it is less than nothing.
    pub speed: f64,
}

impl Slide {
    pub fn long(&self) -> f64 {
        (self.to - self.from).length()
    }

    /// Which way the wire runs.
    pub fn along(&self) -> V2 {
        (self.to - self.from) / self.long()
    }

    pub fn spot(&self) -> V2 {
        self.from + self.along() * self.far.clamp(0.0, self.long())
    }

    /// How the unicorn goes on if it comes off now without a jump.
    pub fn going(&self) -> V2 {
        self.along() * self.speed
    }

    /// And with one.
    pub fn leaves(&self) -> V2 {
        (self.going() - V2::new(0.0, WIRE_JUMP)).clamp_length_max(KICK_MAX_SPEED)
    }
}

/// Which way the player is steering, if any.
fn lean(c: &Controls) -> f64 {
    if c.x.abs() > 0.01 { c.x.signum() } else { 0.0 }
}

impl Player {
    pub fn slide(&self) -> Option<&Slide> {
        if let Hold::Wire(s) = &self.hold { Some(s) } else { None }
    }

    // ------------------------------------------------------------ kickers

    /// Thrown by a kicker. Like a good shot from a cannon it gets there whatever is held, until something else is
    /// pressed.
    pub fn kicked(&mut self, dir: f64, c: &Controls) {
        self.fling(V2::new(KICKER.x * dir, KICKER.y));
        (self.carried, self.fired_with) = (true, lean(c));
    }

    // ------------------------------------------------------------ cloud

    /// Whether the unicorn, having just landed at speed `v`, sticks in what it landed on.
    pub(super) fn sinks(&self, space: &Space, c: &Controls, v: V2) -> bool {
        c.kick && self.wall_cooldown <= 0.0 && v.y > CLOUD_LEAST && self.ground(space) == Some(Material::Cloud)
    }

    /// Whether it is about to, so that a press now is meant for the launch.
    pub(super) fn about_to_sink(&self, space: &Space, c: &Controls) -> bool {
        if !c.kick || self.hold != Hold::Free || self.body.vel.y <= CLOUD_LEAST {
            return false;
        }
        let m = space.test_motion(&self.rect(), self.body.vel * EARLY_LAUNCH);
        m.hit.is_some_and(|h| {
            h.normal.y < -0.6 && matches!(h.collider, Collider::Tile(x, y) if space.level.cell(x, y).is_some_and(|c| c.material == Material::Cloud))
        })
    }

    /// The horn is in the cloud, with whichever was faster stored in it: the speed or the fall. Adding the two up, as a
    /// ceiling does, would make every hop on the flat faster than the last.
    pub(super) fn sink(&mut self, v: V2, events: &mut Vec<Event>) {
        self.hold = Hold::Ground;
        self.stored_speed = v.x.abs().max(v.y);
        self.catch(events);
    }

    /// Stuck in a cloud. With a direction held a press launches along it, as from a ceiling, and without one straight up,
    /// as from a wall. Returns true if this tick let go.
    pub(super) fn step_ground(&mut self, space: &Space, c: &Controls, events: &mut Vec<Event>) -> bool {
        self.body.vel = V2::ZERO;
        if self.ground(space) != Some(Material::Cloud) {
            self.hold = Hold::Free;
            return false;
        }
        let pressed = c.kick_pressed || c.jump_pressed || self.early > 0.0;
        if !pressed || c.down && c.jump_pressed {
            // Down and jump is a blink, here as anywhere.
            return false;
        }
        self.early = 0.0;
        if c.down {
            self.hold = Hold::Free;
            return true;
        }
        let speed = self.kick_speed();
        self.drop_kick_speed();
        if c.x.abs() > 0.25 {
            (self.kept_speed, self.kept_dir) = (speed, c.x.signum());
            self.body.vel = V2::new(self.kept_dir * speed, 0.0);
            self.push_off(space, events);
        } else {
            self.hold = Hold::Free;
            self.toss(speed * CLOUD_GIVES);
            (self.since_kick, self.no_blink) = (0.0, tricks::NO_BLINK);
            events.push(Event::Kick);
        }
        true
    }

    // ------------------------------------------------------------ wires

    /// The horn hooks on to a wire, this far along it.
    pub fn hook_wire(&mut self, from: V2, to: V2, gold: bool, far: f64, events: &mut Vec<Event>) {
        self.end_run();
        let mut s = Slide { from, to, gold, far, speed: 0.0 };
        let (v, along) = (self.body.vel, s.along());
        let round = v.dot(along);
        let across = (v.length_squared() - round * round).max(0.0).sqrt();
        // Falling square on to it, it goes the way it faces.
        let way = if round.abs() > v.length() * WIRE_SQUARE { round.signum() } else { (self.facing * along.x).signum() };
        s.speed = way * V2::new(round, across * WIRE_ACROSS).length().min(KICK_MAX_SPEED);
        self.taken(Hold::Wire(s));
        self.stored_speed = s.speed.abs();
        events.push(Event::Hook(s.spot()));
    }

    pub(super) fn step_wire(&mut self, mut s: Slide, space: &Space, c: &Controls, events: &mut Vec<Event>) {
        if c.down {
            self.fling(s.going());
            events.push(Event::LetGo(s.spot()));
            return;
        }
        if c.jump_pressed || c.kick_pressed {
            self.shoot(s.leaves(), Event::LetGo(s.spot()), events);
            return;
        }
        let (dt, along) = (self.rate.dt(), s.along());
        if !s.gold {
            s.speed += self.mods.stat(Stat::Gravity, GRAVITY) * along.y * dt;
        } else if s.speed < GOLD_WIRE {
            s.speed = (s.speed + GOLD_PULL * dt).min(GOLD_WIRE);
        }
        s.speed = s.speed.clamp(-KICK_MAX_SPEED, KICK_MAX_SPEED);
        s.far += s.speed * dt;
        let to = s.spot() - HANGS_BY;
        self.body.vel = (to - self.body.pos) / dt;
        self.body.slide(space, dt, V2::ZERO);
        let v = s.going();
        self.stored_speed = s.speed.abs();
        if along.x.abs() > 0.1 && s.speed.abs() > 60.0 {
            self.facing = (along.x * s.speed).signum();
        }
        if self.body.pos.distance(to) > 1.0 {
            // Something is in the way: rubber sends it back, a floor takes it over, and a wall ends it.
            if let Some(h) = self.hardest(v, |h| v.dot(h.normal) < 0.0) {
                if tricks::is_rubber(space, &h) {
                    events.push(Event::Bounce { at: h.point, normal: h.normal, speed: -v.dot(h.normal) });
                    s.speed = -s.speed;
                    s.far = (self.body.pos + HANGS_BY - s.from).dot(along);
                } else {
                    let floor = h.normal.y < -0.6;
                    self.fling(if floor { V2::new(v.x, 0.0) } else { V2::new(0.0, v.y.max(0.0)) });
                    self.body.on_floor = floor;
                    events.push(Event::LetGo(s.spot()));
                    return;
                }
            }
        }
        self.body.vel = v;
        if s.far <= 0.0 && s.speed < 0.0 || s.far >= s.long() && s.speed > 0.0 {
            // Off the end, the way it points.
            self.fling(v);
            events.push(Event::LetGo(s.spot()));
            return;
        }
        self.hold = Hold::Wire(s);
        let health = self.damage;
        self.feel_hazards(space, events);
        if self.damage > health {
            self.hold = Hold::Free;
        }
    }

    // ------------------------------------------------------------ winking

    /// In a level whose blocks change with every blink there is always something to blink for. If there is nowhere to go,
    /// it happens on the spot.
    pub(super) fn wink(&mut self, space: &Space, down: bool, events: &mut Vec<Event>) -> bool {
        if space.level.winks.is_empty() || !self.mods.has(Ability::Blink) || self.blink_cooldown > 0.0 {
            return false;
        }
        let at = self.body.pos;
        events.push(Event::Blink { from: at, to: at, down, pose: self.pose(), facing: self.facing });
        self.blink_cooldown = self.blink_cooldown_total();
        true
    }
}
