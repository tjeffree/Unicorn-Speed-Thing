//! Water, and the wave the unicorn pushes before it. None of it exists in the story, the carnival or the night sky.
//!
//! Whoever is fast enough runs on water as on a floor. The wave grows with the way run, and a jump spends all of it on
//! height. It never gives any speed: on flat water speed would be free, and walls and ceilings would stop mattering.
//! Whoever gets slow goes under, a little at a time, and has to paddle to a bank.

use super::*;

/// Sideways at this share of a run or more, water is as good as a floor.
const HOLDS: f64 = BROKEN_OFF;
/// Seconds from getting slow to going under, and from getting fast again to being all the way up.
const SINKS: f64 = 0.35;
const RISES: f64 = 0.25;
/// Nothing held on water is a glide. On land it is a dead stop.
const GLIDE: f64 = 1400.0;

/// The way a wave takes to grow to all it will be.
const WAVE_GROWS: f64 = 7.0 * TILE;
/// How many tiles a jump off a full wave rises, by the speed it was made at. An ordinary jump is [`PLAIN`].
const LIFTS: [(f64, f64); 5] = [(210.0, PLAIN), (420.0, 3.5), (525.0, 5.0), (1040.0, 7.0), (1500.0, 8.0)];
const PLAIN: f64 = 2.03;
/// A wave smaller than this makes no difference worth telling.
const RIPPLE: f64 = 0.15;

/// This close over the water counts as on it, and this deep as in it. Between the two it is not too late to jump.
pub const TOUCHES: f64 = 1.5;
const UNDER: f64 = 6.0;
/// How deep the hooves hang, and how fast it paddles.
const FLOATS: f64 = 30.0;
const PADDLE: f64 = 120.0;
const PADDLE_ACCEL: f64 = 900.0;
/// How hard water stops what falls into it, and how it bears it up again.
const STOPS: f64 = 9000.0;
const BEARS: f64 = 2200.0;
const SURFACES: f64 = 240.0;
/// Going up faster than this, it is on its way out.
const LEAVES: f64 = 300.0;
/// A bank is climbed if it is no higher than this over the water, with so much to spare.
const BANK: f64 = 72.0;
const BANK_SPARE: f64 = 16.0;

/// How the unicorn and the water are getting on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wet {
    /// The water it is on, in or just over. Its top is the surface.
    pub lake: Option<Rect>,
    /// Running on it, or slowly sinking but not yet through.
    pub riding: bool,
    /// Hooves well below the surface.
    pub under: bool,
    /// How well the water still holds it: 1 is on top, and at 0 it goes under.
    pub bearing: f64,
    /// How far the wave in front has grown, from 0 to 1, and which way it goes.
    pub wave: f64,
    pub way: f64,
    /// A jump after the end of the water still has the wave for so long.
    wave_left: f64,
    /// Going up off a wave.
    pub lifted: bool,
    /// Whether this water was solid at the last tick, and how fast the unicorn fell.
    held: bool,
    fall: f64,
}

impl Default for Wet {
    fn default() -> Self {
        Self { lake: None, riding: false, under: false, bearing: 1.0, wave: 0.0, way: 0.0, wave_left: 0.0, lifted: false, held: false, fall: 0.0 }
    }
}

/// How many tiles a jump rises off a wave made at this speed.
pub fn lift(speed: f64, wave: f64) -> f64 {
    let mut most = LIFTS[LIFTS.len() - 1].1;
    for w in LIFTS.windows(2) {
        let ((a, low), (b, high)) = (w[0], w[1]);
        if speed < b {
            most = low + (high - low) * ((speed - a) / (b - a)).max(0.0);
            break;
        }
    }
    PLAIN + (most - PLAIN) * wave
}

/// The speed a jump has to leave with to rise so many pixels.
fn leap(up: f64) -> f64 {
    // A jump spends a whole tick of the original rising before it slows, which comes to a little more than the smooth arc.
    let more = GRAVITY * REF_DT * 0.5;
    (more * more + 2.0 * GRAVITY * up).sqrt() - more
}

impl Player {
    pub fn wet(&self) -> &Wet {
        &self.wet
    }

    /// Whether it is going fast enough for water to hold it.
    fn skims(&self) -> bool {
        self.going().x.abs() >= HOLDS * self.mods.stat(Stat::MaxRunSpeed, MAX_RUN_SPEED)
    }

    /// Whether this water is solid to it. It has to come from above.
    pub fn is_held_by(&self, lake: &Rect) -> bool {
        let here = self.wet.lake.as_ref() == Some(lake);
        self.body.pos.y <= lake.min.y + TOUCHES && (self.skims() || here && self.wet.riding && self.wet.bearing > 0.0)
    }

    /// Takes in where it has got to on the water, before the next move. `lake` is what it is on or in, if any.
    pub fn feel_water(&mut self, lake: Option<Rect>, events: &mut Vec<Event>) {
        let (was, dt) = (self.wet, self.rate.dt());
        let (feet, v, fast) = (self.body.pos.y, self.going(), self.skims());
        let mid = self.body.pos.x + BODY_CENTRE_X;
        let w = &mut self.wet;
        (w.lake, w.fall) = (lake, self.body.vel.y);
        w.lifted &= self.body.vel.y < 0.0;
        w.riding = lake.is_some_and(|r| self.body.on_floor && (was.held || fast) && feet <= r.min.y + TOUCHES);
        w.under = lake.is_some_and(|r| feet > r.min.y + UNDER);
        w.bearing = match (w.riding, w.under) {
            (true, _) if fast => (was.bearing + dt / RISES).min(1.0),
            (true, _) => (was.bearing - dt / SINKS).max(0.0),
            (_, true) => 0.0,
            // Still on its way through the surface.
            _ if lake.is_some_and(|r| feet > r.min.y + TOUCHES) => was.bearing,
            _ => 1.0,
        };
        if w.riding && lake.is_some_and(|r| mid >= r.min.x && mid < r.max.x) {
            if v.x.abs() > 1.0 && v.x.signum() != w.way {
                (w.way, w.wave) = (v.x.signum(), 0.0);
            }
            w.wave = if fast { (w.wave + v.x.abs() * dt / WAVE_GROWS).min(1.0) } else { (w.wave - dt / SINKS).max(0.0) };
            w.wave_left = COYOTE_TIME;
        } else {
            w.wave_left -= dt;
            if w.wave_left <= 0.0 {
                w.wave = 0.0;
            }
        }
        if let Some(r) = lake {
            let at = V2::new(mid, r.min.y);
            if w.under && !was.under {
                events.push(Event::Splash { at, speed: self.body.vel.y.max(0.0), under: true });
            } else if w.riding && !was.riding && was.fall > 60.0 {
                events.push(Event::Splash { at, speed: was.fall, under: false });
            }
        }
        self.wet.held = lake.is_some_and(|r| self.is_held_by(&r));
    }

    /// Water slows whoever stops running far more gently than land.
    pub(super) fn glides(&self) -> Option<f64> {
        (self.wet.riding && self.body.on_floor).then_some(GLIDE)
    }

    /// A jump just now uses up the wave. Gives the speed it goes up with.
    pub(super) fn take_wave(&mut self, events: &mut Vec<Event>) -> Option<f64> {
        let wave = std::mem::take(&mut self.wet.wave);
        if wave < RIPPLE {
            return None;
        }
        let tiles = lift(self.going().x.abs(), wave);
        self.wet.lifted = true;
        let top = self.wet.lake.map_or(self.body.pos.y, |r| r.min.y);
        events.push(Event::Crest { at: V2::new(self.body.pos.x + BODY_CENTRE_X, top), wave, tiles });
        Some(leap(tiles * TILE))
    }

    /// Whether it is in the water and not on its way out.
    pub(super) fn swims(&self) -> bool {
        self.wet.under && self.hold == Hold::Free && self.body.vel.y > -LEAVES && !self.thrown
    }

    /// How it moves in the water this tick: paddling slowly, and borne up until its back is out. Against a bank it climbs.
    pub(super) fn swim(&mut self, space: &Space, c: &Controls, events: &mut Vec<Event>) -> V2 {
        let dt = self.rate.dt();
        if self.kept_speed > 0.0 || self.run_up > 0.0 {
            self.end_run();
            self.drop_kick_speed();
        }
        (self.rush, self.stampede, self.flung, self.carried) = (0.0, 0.0, 0.0, false);
        (self.coyote, self.jump_buffer, self.float, self.air_blink_used) = (0.0, 0.0, 0.0, false);
        let mut v = self.body.vel;
        let to = if c.x.abs() > 0.01 { c.x * PADDLE } else { 0.0 };
        v.x = toward(v.x, to, if v.x.abs() > PADDLE { BEARS } else { PADDLE_ACCEL } * dt);
        let Some(lake) = self.wet.lake else { return v };
        let deep = self.body.pos.y - lake.min.y - FLOATS;
        let want = (-deep * 5.0).clamp(-SURFACES, SURFACES * 0.6);
        v.y = toward(v.y, want, if v.y > SURFACES { STOPS } else { BEARS } * dt);
        if let Some(up) = self.bank(space, c, lake.min.y) {
            v = V2::new(0.0, -leap(up));
            self.thrown = true;
            events.push(Event::Climb);
        }
        v
    }

    /// How far up it is to the top of the bank it is pushing against, if it can climb that.
    fn bank(&self, space: &Space, c: &Controls, top: f64) -> Option<f64> {
        let dir = if c.x.abs() > 0.25 { c.x.signum() } else { return None };
        if self.body.pos.y > top + FLOATS + 12.0 || !self.body.on_wall {
            return None;
        }
        let x = self.body.pos.x + BODY_CENTRE_X + dir * (BODY_HALF_W + 12.0);
        let edge = space.ray(V2::new(x, top - BANK), V2::new(x, self.body.pos.y), false)?.point.y;
        let on_top = BODY.shift(V2::new(self.body.pos.x + dir * 24.0, edge - 2.0));
        (!space.blocked(&on_top)).then_some(self.body.pos.y - edge + BANK_SPARE)
    }
}
