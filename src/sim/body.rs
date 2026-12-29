//! The unicorn's body: sliding along the world, and knowing floor from wall from ceiling.
//!
//! This is Godot 4.5's grounded `move_and_slide` with the settings the game uses: up is up, slopes
//! to 45 degrees are floor, floor speed is constant along slopes, and walls stop floor movement.

use super::V2;
use super::maths;
use super::collide::{Hit, MARGIN, Motion, Rect, Space};

const EPS: f64 = 0.00001;
const UP: V2 = V2::new(0.0, -1.0);
/// 45 degrees, and a hundredth of a radian of forgiveness.
const FLOOR_ANGLE: f64 = std::f64::consts::FRAC_PI_4 + 0.01;
const MAX_SLIDES: usize = 4;
const FLOOR_SNAP: f64 = 12.0;

/// The body box, relative to the origin at its lower left.
pub const BODY: Rect = Rect { min: V2::new(-3.0, -52.0), max: V2::new(41.0, 0.0) };

#[derive(Debug, Clone, Default)]
pub struct Body {
    pub pos: V2,
    pub vel: V2,
    pub on_floor: bool,
    pub on_wall: bool,
    pub on_ceiling: bool,
    floor_normal: V2,
    /// What the last [`Self::slide`] touched, in order.
    pub touched: Vec<Hit>,
}

/// The part of `v` that runs along a surface.
fn along(v: V2, normal: V2) -> V2 {
    v - normal * v.dot(normal)
}

fn tiny(v: V2) -> bool {
    v.x.abs() < EPS && v.y.abs() < EPS
}

fn is_floor(normal: V2) -> bool {
    maths::acos(normal.dot(UP).clamp(-1.0, 1.0)) <= FLOOR_ANGLE
}

fn is_ceiling(normal: V2) -> bool {
    maths::acos(normal.dot(-UP).clamp(-1.0, 1.0)) <= FLOOR_ANGLE
}

impl Body {
    pub fn at(pos: V2) -> Self {
        Self { pos, ..Default::default() }
    }

    /// Which way the floor falls and how steeply: positive when it falls to the right, 0.71 at 45
    /// degrees, and 0 on the flat or in the air.
    pub fn slope(&self) -> f64 {
        if self.on_floor { self.floor_normal.x } else { 0.0 }
    }

    pub fn floor_normal(&self) -> V2 {
        self.floor_normal
    }

    pub fn rect(&self) -> Rect {
        BODY.shift(self.pos)
    }

    /// Moves as far as it can. `straight` ignores the sideways nudge that keeping clear of a
    /// surface can cause.
    fn carry(&mut self, space: &Space, motion: V2, straight: bool) -> Motion {
        let mut m = space.test_motion(&self.rect(), motion);
        if straight {
            let length = motion.length();
            let mut precision = 0.001;
            let mut cancel = true;
            if let Some(h) = m.hit {
                precision += length * (m.blocked - m.safe);
                cancel = h.depth <= MARGIN + precision;
            }
            if cancel {
                let dir = if length > EPS { motion / length } else { V2::ZERO };
                let forward = dir * m.travel.dot(dir);
                if (m.travel - forward).length() < MARGIN + precision {
                    m.travel = forward;
                    m.remainder = motion - forward;
                }
            }
        }
        self.pos += m.travel;
        m
    }

    fn note(&mut self, normal: V2) {
        if is_floor(normal) {
            self.on_floor = true;
            self.floor_normal = normal;
        } else if is_ceiling(normal) {
            self.on_ceiling = true;
        } else {
            self.on_wall = true;
        }
    }

    /// Moves by the current velocity for `dt` seconds, plus `extra` pixels, sliding along whatever
    /// is in the way.
    pub fn slide(&mut self, space: &Space, dt: f64, extra: V2) {
        let was_on_floor = self.on_floor;
        let floor_before = std::mem::take(&mut self.floor_normal);
        (self.on_floor, self.on_wall, self.on_ceiling) = (false, false, false);
        self.touched.clear();

        let mut motion = self.vel * dt + extra;
        let sideways = V2::new(motion.x, 0.0);
        let rising = self.vel.y < 0.0;
        let mut sliding = false;
        let mut constant_speed = false;
        let mut first = true;
        let mut last_travel = V2::ZERO;

        for _ in 0..MAX_SLIDES {
            let start = self.pos;
            let m = self.carry(space, motion, !sliding);
            let mut go_on = m.hit.is_some();

            if let Some(hit) = m.hit {
                self.touched.push(hit);
                let n = hit.normal;
                self.note(n);

                if self.on_floor && (self.vel.normalize_or_zero() + UP).length() < 0.01 {
                    if m.travel.length() <= MARGIN + EPS {
                        self.pos -= m.travel;
                    }
                    self.vel = V2::ZERO;
                    break;
                }
                if tiny(m.remainder) {
                    break;
                }

                if self.on_wall && sideways.dot(n) <= 0.0 {
                    if was_on_floor && !self.on_floor && !rising {
                        // Walked into a wall: stay put rather than creep up it.
                        if m.travel.length() <= MARGIN + EPS {
                            self.pos -= m.travel;
                        }
                        self.snap(space, true);
                        self.vel = V2::ZERO;
                        break;
                    } else if !self.on_floor {
                        motion = along(V2::new(0.0, m.remainder.y), n);
                    } else {
                        motion = m.remainder;
                    }
                } else if self.on_floor && !self.on_wall && !self.on_ceiling && constant_speed && was_on_floor && motion.dot(n) < 0.0 {
                    // Uphill: spend the whole of the sideways motion along the slope.
                    constant_speed = false;
                    let dir = along(m.remainder, n).normalize_or_zero();
                    motion = dir * (sideways.length() - m.travel.x.abs() - last_travel.x.abs());
                } else if sliding || !self.on_floor {
                    let s = along(m.remainder, n);
                    motion = if s.dot(self.vel) > 0.0 { s } else { V2::ZERO };
                    if self.on_ceiling {
                        self.vel = if rising { along(self.vel, n) } else { V2::new(0.0, self.vel.y) };
                    }
                } else {
                    motion = m.remainder;
                }
                last_travel = m.travel;
            } else if first && self.floor_if_snapped(space, was_on_floor, rising) {
                // Downhill nothing is in the way, so redo the step along the slope.
                constant_speed = false;
                sliding = true;
                self.pos = start;
                motion = along(motion, floor_before).normalize_or_zero() * sideways.length();
                go_on = true;
            }

            constant_speed = !constant_speed && !sliding;
            sliding = true;
            first = false;
            if !go_on || tiny(motion) {
                break;
            }
        }

        if was_on_floor && !rising {
            self.snap(space, false);
        }

        // A sloping wall takes some of the sideways speed.
        if self.on_wall && !self.on_floor && !self.on_ceiling && sideways.dot(self.touched[0].normal) < 0.0 {
            let s = along(self.vel, self.touched[0].normal);
            self.vel.x = if sideways.dot(s) < 0.0 { 0.0 } else { s.x };
        }
        if self.on_floor && !rising {
            self.vel.y = 0.0;
        }
    }

    fn floor_below(&self, space: &Space, or_wall: bool) -> Option<Motion> {
        let m = space.test_motion(&self.rect(), V2::new(0.0, FLOOR_SNAP));
        m.hit.is_some_and(|h| is_floor(h.normal) || or_wall && !is_ceiling(h.normal)).then_some(m)
    }

    fn floor_if_snapped(&self, space: &Space, was_on_floor: bool, rising: bool) -> bool {
        !self.on_floor && was_on_floor && !rising && self.floor_below(space, false).is_some()
    }

    /// Settles onto floor just below, so running downhill never leaves the ground.
    pub fn snap(&mut self, space: &Space, or_wall: bool) {
        if self.on_floor {
            return;
        }
        if let Some(m) = self.floor_below(space, or_wall) {
            self.on_floor = true;
            self.floor_normal = m.hit.map_or(UP, |h| h.normal);
            if m.travel.length() > MARGIN {
                self.pos.y += m.travel.y;
            }
        }
    }
}
