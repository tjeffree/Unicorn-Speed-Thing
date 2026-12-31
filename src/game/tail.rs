//! The unicorn's tail: a ribbon that gains a colour of the rainbow with each faster launch.
//!
//! It moves as smoothly as film and is painted like the unicorn: afresh for every frame, in whole art
//! pixels on the unicorn's own grid, in flat colours with a chequer for shadow. The motion comes from
//! below, the paint from [`Tail::paint`], and neither knows much about the other.
//!
//! The root of it swings on a spring: it trails behind movement, hangs when there is none, and is
//! flung forward by a sudden stop. Whatever the root does then runs down the ribbon as a wave, as
//! fast as the unicorn is going, so at speed the ribbon lies exactly along the path just flown. The
//! way it turns over when the unicorn turns round runs down it too. All of that is worked out from
//! a short memory of what the root has done, so nothing builds up, nothing jitters, and it moves the
//! same at any frame rate. It is only for show: nothing here touches the rules.
//!
//! Launches bank speed, so a chain of them climbs in even steps. Those steps are the colours.
//!
//! A run has a colour of its own, which is not in the rainbow: the hair flushes pink from the root down as the
//! run builds up to a gallop, and is pink to the tip at full speed. It grows no longer or wider for it, so it is
//! never taken for a launch.

use crate::chance;
use crate::engine::canvas::{Area, Canvas, Colour};
use crate::sim::V2;
use crate::sim::finish::{CORNER, PX};
use crate::sim::player::Player;
use std::collections::VecDeque;
use std::f64::consts::{PI, TAU};

/// Red to violet. The shader has the same, but for the sixth.
pub const RAINBOW: [Colour; 7] = [
    Colour::hex(0xFA4D5C),
    Colour::hex(0xFF9E40),
    Colour::hex(0xFFE65C),
    Colour::hex(0x6BE073),
    Colour::hex(0x57B8FF),
    Colour::hex(0x7C83F5),
    Colour::hex(0xB87AFF),
];

/// Somewhere from red to violet, by the six that are easiest to tell apart.
pub fn hue(t: f32) -> Colour {
    const BANDS: [Colour; 6] = [RAINBOW[0], RAINBOW[1], RAINBOW[2], RAINBOW[3], RAINBOW[4], RAINBOW[6]];
    let at = t.clamp(0.0, 1.0) * 5.0;
    let i = (at as usize).min(4);
    let (a, b, f) = (BANDS[i], BANDS[i + 1], at - i as f32);
    Colour(a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f, a.2 + (b.2 - a.2) * f, 1.0)
}

/// The unicorn's own light and shadow.
const HAIR: Colour = Colour::hex(0xDCDCDC);
const HAIR_SHADOW: Colour = Colour::hex(0x9C9C9C);
/// What the hair flushes with a good run.
const FLUSH: Colour = Colour::hex(0xFF86C2);
const FLUSH_SHADOW: Colour = Colour::hex(0xD95A93);
const FLUSH_SHINE: Colour = Colour::hex(0xFFD3E8);
/// Locks of hair end at different lengths, one for each colour.
const LOCKS: [f64; 7] = [0.90, 1.0, 0.86, 0.96, 0.82, 0.93, 0.87];

/// Pieces it is laid out in.
const PIECES: usize = 56;

/// Where it grows from, when facing right.
const ROOT: V2 = V2::new(4.0, -27.0);
/// The middle of the body, which it is mirrored about.
const MIDDLE: f64 = CORNER.x + 8.0 * PX;

/// The root's spring: how quick, and how soon it settles (1 is no overshoot at all).
const SPRING: f64 = 34.0;
const DAMPING: f64 = 0.52;
const FASTEST: f64 = 2400.0;
/// How long the tail takes to come up to the unicorn's speed, or lose it.
const WEIGHT: f64 = 0.10;
/// How strongly it holds its resting curve, in terms of the speed that would straighten it.
const HOLD: f64 = 260.0;
/// How fast waves run down it when the unicorn is still.
const CREEP: f64 = 190.0;
/// How quickly each part falls back into its resting curve once the wind is out of it.
const SAG: f64 = 5.5;

/// Seconds a chain may pause for, such as at the top of a climb, before the colours go.
const PATIENCE: f32 = 0.35;
/// How many tails a second the flush of a run goes by, at the most, and how many hairs come loose on the way.
const COOLS: f32 = 5.0;
const LOOSE: f32 = 8.0;

/// Speed squared goes up by about this much with each launch under a two-tile roof.
const STEP: f64 = 251_000.0;
const FIRST: f64 = 1040.0;

/// How many colours a launch at this speed is worth, from 1 to 7.
pub fn colours(speed: f64) -> u32 {
    1 + ((speed * speed - FIRST * FIRST) / STEP).round().clamp(0.0, 6.0) as u32
}

/// What the root was doing at a moment, now some way down the ribbon.
#[derive(Debug, Clone, Copy)]
struct Memory {
    /// How far waves had run by then.
    run: f64,
    /// Which way the ribbon left the root.
    angle: f64,
    /// Which face of it showed: 1, -1, or edge on in between.
    face: f64,
    /// How much sagging had been done by then.
    sag: f64,
}

/// A fleck of colour come loose.
#[derive(Debug, Clone, Copy)]
struct Fleck {
    at: V2,
    vel: V2,
    age: f32,
    life: f32,
    colour: Colour,
}

/// One art pixel of the tail, if there is anything there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Dab {
    #[default]
    Bare,
    Hair,
    HairShadow,
    /// Hair flushed by a run.
    Flush(Tone),
    /// Counting from red.
    Stripe(u8, Tone),
    /// The very middle of the glint that runs down it with each launch.
    Glint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Shade,
    Plain,
    Bright,
}

impl Dab {
    fn colour(self) -> Colour {
        match self {
            Dab::Bare => HAIR.fade(0.0),
            Dab::Hair => HAIR,
            Dab::HairShadow => HAIR_SHADOW,
            Dab::Flush(Tone::Shade) => FLUSH_SHADOW,
            Dab::Flush(Tone::Plain) => FLUSH,
            Dab::Flush(Tone::Bright) => FLUSH_SHINE,
            Dab::Stripe(i, tone) => {
                let c = RAINBOW[i as usize];
                match tone {
                    // As much darker as the unicorn's shadow is than its coat, and a little cooler.
                    Tone::Shade => c.times(Colour(0.68, 0.66, 0.80, 1.0)),
                    Tone::Plain => c,
                    Tone::Bright => Colour(0.55 + c.0 * 0.45, 0.55 + c.1 * 0.45, 0.55 + c.2 * 0.45, 1.0),
                }
            }
            Dab::Glint => Colour::WHITE,
        }
    }
}

/// The tail as painted: art pixels from a corner of the grid.
#[derive(Debug, Default)]
struct Painting {
    left: i32,
    top: i32,
    wide: usize,
    dabs: Vec<Dab>,
}

/// A point along the ribbon: its middle, and from there to its edge.
#[derive(Debug, Clone, Copy, Default)]
struct Spot {
    at: V2,
    half: V2,
}

pub struct Tail {
    past: VecDeque<Memory>,
    now: Memory,
    /// How fast the root is swinging.
    swing: f64,
    /// The speed the tail itself has.
    vel: V2,
    ripple: f64,
    spots: Vec<Spot>,
    /// Where the unicorn was when it was laid out.
    laid: V2,
    /// Colours to show, and how many are showing: it unrolls with a little spring to it.
    wanted: f32,
    lit: f32,
    growing: f32,
    /// How far down a run has flushed it, as a share of its length.
    flush: f32,
    /// How far down the ribbon each flash of light has got.
    flashes: Vec<f32>,
    flecks: Vec<Fleck>,
    /// Time since the unicorn was last moving at launch speed.
    idle: f32,
    /// Went straight up off a wall, where there is no speed to keep but plenty to show.
    climbing: bool,
    seed: u32,
    /// Colours gained since last asked, for the sound of it.
    pub gained: bool,
}

/// What the unicorn is doing at a moment, as far as its tail can tell.
#[derive(Debug, Clone, Copy)]
pub struct Pull {
    /// The unicorn's place.
    pub at: V2,
    pub facing: f64,
    pub on_floor: bool,
    /// The air it is in.
    pub wind: V2,
}

/// The colours in the order they arrive, from violet.
fn nth(i: usize) -> Colour {
    RAINBOW[6 - i.min(6)]
}

/// The nearest way round from one angle to another.
fn round_to(from: f64, to: f64) -> f64 {
    (to - from + PI).rem_euclid(TAU) - PI
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// The way the resting curve goes: out behind and a little up, over, and down. `s` is how far along,
/// and `face` runs from 1 to -1 as the unicorn turns round.
fn rest(face: f64, s: f64) -> V2 {
    let (down, back) = (-0.35 + 1.75 * (s * 1.25).min(1.0)).sin_cos();
    V2::new(-back * face, down)
}

impl Tail {
    pub fn new(p: &Pull) -> Self {
        let mut t = Self {
            past: VecDeque::with_capacity(256),
            now: Memory { run: 0.0, angle: rest(p.facing, 0.0).to_angle(), face: p.facing, sag: 0.0 },
            swing: 0.0,
            vel: V2::ZERO,
            ripple: 0.0,
            spots: Vec::with_capacity(PIECES + 1),
            laid: p.at,
            wanted: 0.0,
            lit: 0.0,
            growing: 0.0,
            flush: 0.0,
            flashes: Vec::new(),
            flecks: Vec::new(),
            idle: 9.0,
            climbing: false,
            seed: 1,
            gained: false,
        };
        // As if it had been standing here for ever.
        t.past.push_back(Memory { run: -1e6, sag: -1e6, ..t.now });
        t.shape(p);
        t
    }

    pub fn restart(&mut self, p: &Pull) {
        *self = Self { seed: self.seed, ..Self::new(p) };
    }

    fn dice(&mut self) -> f64 {
        chance::roll(&mut self.seed) as f64
    }

    /// A launch at this speed.
    pub fn launch(&mut self, speed: f64, up: bool) {
        let n = colours(speed) as f32;
        if n > self.wanted {
            self.gained = true;
            for _ in 0..9 {
                self.shed(0.1, nth(n as usize - 1));
            }
        }
        (self.wanted, self.idle, self.climbing) = (n, 0.0, up);
        self.glint();
    }

    /// A glint runs down it: some speed has been gained.
    pub fn glint(&mut self) {
        self.flashes.push(0.0);
    }

    /// Lets go of a fleck of a colour somewhere past this share of the way along.
    fn shed(&mut self, from: f64, colour: Colour) {
        let s = from + self.dice() * (1.0 - from);
        let spot = self.spots[((s * PIECES as f64) as usize).min(PIECES)];
        let (a, b, c) = (self.dice(), self.dice(), self.dice());
        self.flecks.push(Fleck {
            at: spot.at + spot.half * (a * 2.0 - 1.0),
            vel: self.vel * 0.3 + V2::new(b - 0.5, c - 0.7) * 200.0,
            age: 0.0,
            life: 0.35 + a as f32 * 0.45,
            colour,
        });
    }

    /// How many colours are showing.
    pub fn lit(&self) -> f32 {
        self.lit
    }

    /// A place along it, from 0 at the root to 1 at the tip, with the unicorn at `unicorn`.
    pub fn at(&self, share: f64, unicorn: V2) -> V2 {
        let i = (share.clamp(0.0, 1.0) * PIECES as f64) as usize;
        self.spots.get(i).map_or(self.laid, |s| s.at) + unicorn - self.laid
    }

    fn length(&self) -> f64 {
        54.0 + 40.0 * self.lit as f64
    }

    /// Half the width where it is widest: an art pixel for each colour, and one over.
    fn breadth(&self) -> f64 {
        PX * 0.5 * (self.lit as f64 + 1.6).max(2.4)
    }

    /// Moves on by `dt` seconds, during which the unicorn went from one place to another.
    pub fn animate(&mut self, from: &Pull, to: &Pull, player: &Player, dt: f32) {
        if dt <= 0.0 {
            return self.shape(to);
        }
        self.count(player, dt);
        self.warm(player, dt);
        // The spring is worked out in small steps; everything else is exact.
        let steps = (dt as f64 * 480.0).ceil().clamp(1.0, 60.0);
        // The moment of a launch moves the unicorn a whole step at once. The tail need not feel all of it.
        let vel = ((to.at - from.at) / dt as f64).clamp_length_max(FASTEST);
        for _ in 0..steps as usize {
            self.pull(to, vel, dt as f64 / steps);
        }
        self.shape(to);
        for f in &mut self.flecks {
            f.age += dt;
            f.vel *= (-2.5 * dt as f64).exp();
            f.vel.y += 160.0 * dt as f64;
            f.at += f.vel * dt as f64;
        }
        self.flecks.retain(|f| f.age < f.life);
        for f in &mut self.flashes {
            *f += dt * 4.2;
        }
        self.flashes.retain(|f| *f < 1.4);
    }

    /// How many colours there should be, and how many are out.
    fn count(&mut self, player: &Player, dt: f32) {
        let speed = player.launch_speed();
        self.climbing &= player.body.vel.y < -120.0 || player.stuck();
        if player.launched() {
            // Speed can come from other places than launches, such as falling onto a rainbow.
            if colours(speed) as f32 > self.wanted {
                self.launch(speed, false);
            }
            self.idle = 0.0;
        } else if self.climbing || player.stuck() && self.wanted > 0.0 && speed > 700.0 {
            self.idle = 0.0;
        } else {
            self.idle += dt;
        }
        if self.idle > PATIENCE && self.wanted > 0.0 {
            // They come off one at a time, the last to arrive first.
            let next = (self.wanted - dt * 16.0).max(0.0);
            if next.ceil() < self.wanted.ceil() {
                for _ in 0..7 {
                    self.shed(0.3, nth(self.wanted.ceil() as usize - 1));
                }
            }
            self.wanted = next;
        }
        // At full stretch the end of it glitters.
        if self.lit > 4.5 && self.dice() < dt as f64 * 6.0 * self.lit as f64 {
            let colour = (self.dice() * self.lit as f64) as usize;
            self.shed(0.65, nth(colour));
        }
        // A spring that overshoots once, worked out exactly.
        let (w, z) = (17.0f32, 0.62f32);
        let d = w * (1.0 - z * z).sqrt();
        let off = self.lit - self.wanted;
        let b = (self.growing + z * w * off) / d;
        let (e, (s, c)) = ((-z * w * dt).exp(), (d * dt).sin_cos());
        self.growing = e * ((b * d - z * w * off) * c - (off * d + z * w * b) * s);
        self.lit = (self.wanted + e * (off * c + b * s)).clamp(0.0, 7.4);
    }

    /// How far down a run has flushed it. When that goes it is quick but not sudden, and hairs come loose.
    fn warm(&mut self, player: &Player, dt: f32) {
        let next = (player.run_up() as f32).max(self.flush - COOLS * dt);
        if (next * LOOSE).ceil() < (self.flush * LOOSE).ceil() && !player.launched() {
            self.shed(next.max(0.0) as f64, FLUSH);
        }
        self.flush = next.max(0.0);
    }

    /// Swings the root for a moment, and remembers it.
    fn pull(&mut self, p: &Pull, vel: V2, h: f64) {
        let air = vel - p.wind;
        let speed = air.length();
        let quick = (speed / 700.0).min(1.0);
        // Its own speed lags behind, so it streams out on setting off and flies forward on stopping.
        self.vel += (vel - self.vel) * (1.0 - (-h / WEIGHT).exp());
        let to = -air + (self.vel - vel) * 0.8 + rest(p.facing, 0.0) * HOLD;
        let off = round_to(self.now.angle, to.y.atan2(to.x));
        self.swing += (off * SPRING * SPRING - self.swing * 2.0 * DAMPING * SPRING) * h;
        self.now.angle += self.swing * h;
        self.now.face += (p.facing - self.now.face) * (1.0 - (-26.0 * h).exp());
        self.now.run += (CREEP + speed) * h;
        self.now.sag += SAG * (1.0 - quick) * h;
        self.ripple = (self.ripple + h * (4.0 + speed / 60.0)) % TAU;

        if self.past.back().is_none_or(|m| self.now.run - m.run > 3.0) {
            self.past.push_back(self.now);
        }
        // Keep one from beyond the end, to have something on both sides of every point.
        let end = self.now.run - 420.0;
        while self.past.len() > 2 && self.past[1].run < end {
            self.past.pop_front();
        }
    }

    /// Lays the ribbon out from the root down.
    fn shape(&mut self, p: &Pull) {
        let length = self.length();
        let step = length / PIECES as f64;
        let quick = (self.vel.length() / 900.0).min(1.0);
        let mut at = p.at + V2::new(MIDDLE + (ROOT.x - MIDDLE) * self.now.face, ROOT.y);
        self.spots.clear();
        self.laid = p.at;
        let (mut newer, mut older) = (self.now, self.now);
        let mut next = self.past.len();
        for k in 0..=PIECES {
            let s = k as f64 / PIECES as f64;
            let run = self.now.run - s * length;
            while older.run > run && next > 0 {
                next -= 1;
                (newer, older) = (older, self.past[next]);
            }
            let t = if newer.run > older.run { ((run - older.run) / (newer.run - older.run)).clamp(0.0, 1.0) } else { 1.0 };
            let (angle, face) = (mix(older.angle, newer.angle, t), mix(older.face, newer.face, t));
            // The longer since it was pulled straight, the more it hangs.
            let hung = 1.0 - (-(self.now.sag - mix(older.sag, newer.sag, t)).min(50.0)).exp();
            let hung = hung.max((1.0 - quick) * (s * 1.4).min(1.0) * 0.55);
            // Where the two pull opposite ways the ribbon bunches up instead of snapping over.
            let way = V2::from_angle(angle) * (1.0 - hung) + rest(face, s) * hung;
            let sway = (self.ripple - s * 8.0).sin() * s.powf(0.8) * (0.16 + 0.22 * quick);
            let along = V2::from_angle(sway).rotate(way);

            // Narrow where it grows, full a third of the way along, and thinning out at the end.
            let shape = (0.5 + s * 2.0).min(1.0) * (1.0 - 0.75 * s.powi(4));
            let swell: f64 = self.flashes.iter().map(|f| (-((s - *f as f64) / 0.13).powi(2)).exp() * 0.45).sum();
            let roll = 1.0 + 0.12 * (self.ripple * 0.5 - s * 6.0).sin();
            let wide = self.breadth() * shape * (1.0 + swell) * roll * face;
            self.spots.push(Spot { at, half: V2::new(along.y, -along.x) * wide });
            at += along * step;
            if p.on_floor {
                at.y = at.y.min(p.at.y - 2.0);
            }
        }
    }

    /// Paints the ribbon as it lies, with the unicorn drawn at `at`.
    fn paint(&self, at: V2) -> Painting {
        // In art pixels from here on, on the grid the unicorn is on.
        let shift = at - self.laid - (at + CORNER);
        let spots: Vec<Spot> = self.spots.iter().map(|s| Spot { at: (s.at + shift) / PX, half: s.half / PX }).collect();
        let (mut low, mut high) = (V2::splat(f64::MAX), V2::splat(f64::MIN));
        for s in &spots {
            let r = s.half.length() + 1.5;
            (low, high) = (low.min(s.at - r), high.max(s.at + r));
        }
        let (left, top) = (low.x.floor() as i32, low.y.floor() as i32);
        let (wide, tall) = ((high.x.ceil() as i32 - left + 1) as usize, (high.y.ceil() as i32 - top + 1) as usize);
        let mut p = Painting { left, top, wide, dabs: vec![Dab::Bare; wide * tall] };
        // From the root to the tip, and whoever comes to a pixel first keeps it, so that where it doubles
        // back the nearer part is in front.
        let mut taken = vec![false; wide * tall];
        for (k, w) in spots.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            let along = b.at - a.at;
            let long = along.length_squared().max(1e-6);
            // A little over at each end, so that bends have no holes.
            let over = 0.75 / long.sqrt();
            let r = a.half.length().max(b.half.length()) + 1.0;
            let (lo, hi) = ((a.at.min(b.at) - r).floor(), (a.at.max(b.at) + r).ceil());
            for y in (lo.y as i32).max(top)..=(hi.y as i32).min(top + tall as i32 - 1) {
                for x in (lo.x as i32).max(left)..=(hi.x as i32).min(left + wide as i32 - 1) {
                    let spot = (y - top) as usize * wide + (x - left) as usize;
                    if taken[spot] {
                        continue;
                    }
                    let c = V2::new(x as f64 + 0.5, y as f64 + 0.5);
                    let t = (c - a.at).dot(along) / long;
                    if t < -over || t > 1.0 + over {
                        continue;
                    }
                    let t = t.clamp(0.0, 1.0);
                    let half = a.half.lerp(b.half, t);
                    // Never thinner than a pixel, even edge on.
                    let reach = half.length().max(0.5);
                    let side = (c - a.at - along * t).dot(half.normalize_or(V2::Y));
                    if side.abs() <= reach {
                        let s = (k as f64 + t) / PIECES as f64;
                        (taken[spot], p.dabs[spot]) = (true, self.dab(s, side / reach, (x + y) & 1 == 0));
                    }
                }
            }
        }
        p
    }

    /// What goes at a point `s` of the way along and `side` of the way across, -1 being the upper
    /// edge. `odd` is every other pixel, like the squares of a chessboard.
    fn dab(&self, s: f64, side: f64, odd: bool) -> Dab {
        let across = (side * 0.5 + 0.5).clamp(0.0, 0.999);
        let lit = self.lit as f64;
        // Colours arrive from violet up, so red comes last, on top.
        // The next one only once there is room for it, or it would show as stray specks.
        let last = ((lit - 0.2).ceil().max(1.0) as usize - 1).min(6);
        let colour = 6 - (((1.0 - across) * lit.max(1.0)) as usize).min(last);
        let end = LOCKS[colour];
        if s > end || s > end - 0.12 && odd && lit > 0.5 {
            return Dab::Bare;
        }
        let near = self.flashes.iter().map(|f| (s - *f as f64).abs()).fold(1.0, f64::min);
        if near < 0.012 {
            return Dab::Glint;
        }
        // Light and shadow run down it in waves, meeting in a chequer as they do on the unicorn.
        let wave = (self.ripple - s * 9.0 + across).sin();
        let shadow = wave < -0.72 || wave < -0.15 && odd;
        let bright = near < 0.045 || near < 0.075 && odd;
        let flushed = s < self.flush as f64 * (end + 0.08) - if odd { 0.08 } else { 0.0 };
        // At a full gallop there is nothing left to gain, and it shines.
        let shines = self.flush >= 1.0 && (wave > 0.85 || wave > 0.5 && odd);
        match lit < 0.35 {
            true if flushed => Dab::Flush(match shadow {
                true => Tone::Shade,
                false if shines => Tone::Bright,
                false => Tone::Plain,
            }),
            true if shadow => Dab::HairShadow,
            true => Dab::Hair,
            false if bright => Dab::Stripe(colour as u8, Tone::Bright),
            false if shadow => Dab::Stripe(colour as u8, Tone::Shade),
            false => Dab::Stripe(colour as u8, Tone::Plain),
        }
    }

    /// Draws it for a unicorn drawn at `at`.
    pub fn draw(&self, c: &mut Canvas, at: V2) {
        for f in &self.flecks {
            // They go out rather than fade: there are no half-seen pixels here.
            let side = if f.age < f.life * 0.6 { PX as f32 } else { PX as f32 * 0.5 };
            c.fill(Area::centred(f.at.x as f32, f.at.y as f32, side, side), f.colour);
        }
        let p = self.paint(at);
        let corner = at + CORNER;
        for (j, row) in p.dabs.chunks(p.wide).enumerate() {
            let mut x = 0;
            while x < row.len() {
                // Neighbours of one colour go down in one stroke.
                let run = row[x..].iter().take_while(|d| **d == row[x]).count();
                if row[x] != Dab::Bare {
                    let (left, top) = (corner.x + (p.left + x as i32) as f64 * PX, corner.y + (p.top + j as i32) as f64 * PX);
                    c.fill(Area::new(left as f32, top as f32, run as f32 * PX as f32, PX as f32), row[x].colour());
                }
                x += run;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::assets;
    use crate::sim::bot::{Bot, Style};
    use crate::sim::level::Level;
    use crate::sim::mods::Mods;
    use crate::sim::{Event, Outcome, PLAY_RATE, Sim};
    use std::sync::Arc;

    #[test]
    fn the_ladder_of_launches_is_the_rainbow() {
        let ladder = [1040.0, 1155.0, 1259.0, 1355.0, 1445.0, 1529.0, 1609.0, 1685.0];
        assert_eq!(ladder.map(colours), [1, 2, 3, 4, 5, 6, 7, 7]);
        assert_eq!(colours(700.0), 1);
        assert_eq!(colours(2200.0), 7);
    }

    struct Ride {
        most: f32,
        /// The furthest any part moved against the unicorn from one frame to the next, and the most
        /// that movement itself changed.
        moved: f64,
        shaken: f64,
        /// Where the tip was, every tenth of a second.
        tips: Vec<V2>,
    }

    fn ride(file: &str, ticks_a_frame: u32) -> Ride {
        let level = Arc::new(Level::parse("27", &assets::text(file)).unwrap());
        let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
        let mut bot = Bot::new(&level, Style::Fast);
        let pull = |s: &Sim| Pull { at: s.player.body.pos, facing: s.player.facing, on_floor: false, wind: V2::ZERO };
        let mut last = pull(&sim);
        let mut tail = Tail::new(&last);
        let mut r = Ride { most: 0.0, moved: 0.0, shaken: 0.0, tips: Vec::new() };
        let mut steps = vec![V2::ZERO; PIECES + 1];
        let mut was: Vec<V2> = tail.spots.iter().map(|j| j.at - last.at).collect();
        while sim.outcome == Outcome::Playing {
            sim.step(&bot.play());
            bot.watch(&sim);
            for e in &sim.events {
                match e {
                    Event::Kick => tail.launch(sim.player.body.vel.length(), sim.player.body.vel.x == 0.0),
                    Event::Blink { from, to, .. } => last.at += *to - *from,
                    _ => {}
                }
            }
            if sim.ticks.is_multiple_of(ticks_a_frame) {
                let now = pull(&sim);
                tail.animate(&last, &now, &sim.player, ticks_a_frame as f32 / PLAY_RATE.hz() as f32);
                for ((j, w), step) in tail.spots.iter().zip(&mut was).zip(&mut steps) {
                    assert!(j.at.is_finite());
                    let new = j.at - now.at - *w;
                    *w = j.at - now.at;
                    r.moved = r.moved.max(new.length());
                    r.shaken = r.shaken.max((new - *step).length());
                    *step = new;
                }
                last = now;
                r.most = r.most.max(tail.lit);
            }
            if sim.ticks.is_multiple_of(24) {
                r.tips.push(tail.spots[PIECES].at - sim.player.body.pos);
            }
        }
        r
    }

    #[test]
    fn it_is_fluid_and_alike_at_any_frame_rate() {
        let long = ride("levels/27_skybreak.lvl", 1);
        assert!(long.most > 6.5, "a long chain earns every colour: {}", long.most);
        for file in ["levels/27_skybreak.lvl", "levels/17_the_well.lvl", "levels/21_between_the_lines.lvl"] {
            let r = ride(file, 1);
            println!("{file}: moved {:.1}, shaken {:.1}", r.moved, r.shaken);
            assert!(r.moved < 24.0 && r.shaken < 22.0, "{file}: moved {:.1}, shaken {:.1}", r.moved, r.shaken);
            // A quarter of the frames gives the same dance.
            let slow = ride(file, 4);
            let apart: f64 = r.tips.iter().zip(&slow.tips).map(|(a, b)| a.distance(*b)).sum::<f64>() / r.tips.len() as f64;
            println!("{apart:.1} apart");
            assert!(apart < 30.0, "{file}: {apart:.1} pixels apart on average");
        }
    }

    /// Every colour shows, in order, and it is all in one piece.
    #[test]
    fn it_is_painted_in_whole_pixels_of_few_colours() {
        let at = V2::new(1000.3, 500.7);
        let still = Pull { at, facing: 1.0, on_floor: false, wind: V2::ZERO };
        let mut t = Tail::new(&still);
        (t.lit, t.wanted) = (7.0, 7.0);
        let player = Player::new(at, PLAY_RATE, Mods::default());
        let mut last = still;
        for _ in 0..240 {
            let now = Pull { at: last.at + V2::new(1700.0 / 240.0, 0.0), ..last };
            t.animate(&last, &now, &player, 1.0 / 240.0);
            (t.lit, t.wanted, t.idle) = (7.0, 7.0, 0.0);
            last = now;
        }
        let p = t.paint(last.at);
        for i in 0..7u8 {
            let n = p.dabs.iter().filter(|d| matches!(d, Dab::Stripe(c, _) if *c == i)).count();
            assert!(n > 12, "colour {i} has {n} pixels");
        }
        // Down through the middle of it, the stripes come in the order of the rainbow.
        let x = p.wide - 1 - 24;
        let seen: Vec<u8> = p.dabs.chunks(p.wide).filter_map(|r| if let Dab::Stripe(c, _) = r[x] { Some(c) } else { None }).collect();
        assert!(seen.windows(2).all(|w| w[0] <= w[1]) && seen.len() >= 7, "{seen:?}");
        // Moving the unicorn a little moves the paint with it, and does not repaint it.
        assert_eq!(t.paint(last.at + V2::new(1.3, 0.4)).dabs, p.dabs);
    }

    /// A run turns the hair pink from the root down, and a launch has no pink in it.
    #[test]
    fn a_run_has_a_colour_of_its_own() {
        let text = "name T\nbiome dunes\nsize 220 60\nspawn 5 40\ngoal 210 50\nrock 0 40 220 20\nrock 34 36 6 2\n[fast]\nright\nuntil x>=33\nceiling";
        let level = Arc::new(Level::parse("99", text).unwrap());
        // For each frame: how far built up, how many pixels of its own hair, of pink and of rainbow, and how long.
        let film = |ticks_a_frame: u32| {
            let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
            let mut bot = Bot::new(&level, Style::Fast);
            let pull = |s: &Sim| Pull { at: s.player.body.pos, facing: s.player.facing, on_floor: s.player.body.on_floor, wind: V2::ZERO };
            let mut last = pull(&sim);
            let (mut tail, mut frames) = (Tail::new(&last), Vec::new());
            while sim.ticks < PLAY_RATE.hz() * 6 {
                sim.step(&bot.play());
                bot.watch(&sim);
                if sim.events.contains(&Event::Kick) {
                    tail.launch(sim.player.body.vel.length(), false);
                }
                if sim.ticks.is_multiple_of(ticks_a_frame) {
                    let now = pull(&sim);
                    tail.animate(&last, &now, &sim.player, ticks_a_frame as f32 / PLAY_RATE.hz() as f32);
                    last = now;
                }
                if sim.ticks.is_multiple_of(24) {
                    let p = tail.paint(last.at);
                    let count = |f: fn(&Dab) -> bool| p.dabs.iter().filter(|d| f(d)).count();
                    let kinds = [
                        count(|d| matches!(d, Dab::Hair | Dab::HairShadow)),
                        count(|d| matches!(d, Dab::Flush(_))),
                        count(|d| matches!(d, Dab::Stripe(..))),
                    ];
                    frames.push((sim.player.run_up(), kinds, tail.length(), sim.player.launched()));
                }
            }
            frames
        };
        let frames = film(1);
        for (built, [hair, pink, stripes], long, _) in frames.iter().filter(|f| !f.3 && f.0 > 0.0) {
            assert!(*stripes == 0 && *long == 54.0, "no longer and no wider than any run's: {stripes}, {long}");
            let share = *pink as f64 / (hair + pink) as f64;
            assert!((share - built).abs() < 0.2, "as pink as the run is built up: {share} at {built}");
            assert!(*built < 1.0 || *hair == 0, "and pink to the tip at a gallop: {hair}");
        }
        assert!(frames.iter().filter(|f| f.0 == 1.0).count() > 5, "it gallops for a while");
        let launch = frames.iter().skip_while(|f| !f.3).skip(3);
        assert!(launch.clone().count() > 5 && launch.clone().all(|f| f.1[1] == 0 && f.1[2] > 20), "all rainbow and no pink");
        // A quarter of the frames shows the same.
        for (a, b) in frames.iter().zip(&film(4)) {
            assert!(a.1.iter().zip(&b.1).all(|(a, b)| a.abs_diff(*b) < 25), "{a:?} against {b:?}");
        }
    }

    #[test]
    fn it_settles_when_the_unicorn_does() {
        let still = Pull { at: V2::new(100.0, 100.0), facing: 1.0, on_floor: true, wind: V2::ZERO };
        let player = Player::new(still.at, PLAY_RATE, Mods::default());
        let mut t = Tail::new(&still);
        t.launch(1700.0, false);
        (0..900).for_each(|_| t.animate(&still, &still, &player, 1.0 / 120.0));
        assert!(t.lit < 0.05 && t.flecks.is_empty() && t.flashes.is_empty(), "the colours are gone: {}", t.lit);
        let tip = t.spots[PIECES].at;
        assert!(tip.x < 100.0 && tip.y > 75.0 && tip.y <= 100.0, "hanging behind, above the floor: {tip}");
        // Turning round turns the ribbon over, all the way to the end.
        let left = Pull { facing: -1.0, ..still };
        (0..400).for_each(|_| t.animate(&left, &left, &player, 1.0 / 120.0));
        assert!(t.now.face < -0.99 && t.spots[PIECES].at.x > 130.0, "{:?}", t.spots[PIECES].at);
    }
}
