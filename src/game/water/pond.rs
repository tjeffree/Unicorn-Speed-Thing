//! The surface of a lake: a row of columns an art pixel wide, each pulled back level and dragged along by its neighbours.
//!
//! There are two of them in one place, added together. Long waves go fast and far, short ones are slow and soon gone, as in
//! real water, so whatever disturbs it sends out a swell with ripples following after. Under those the calm water has a slow
//! swell of its own, which is a sum of a few sines and never changes.

use crate::sim::collide::Rect;
use crate::sim::finish::PX;
use std::f32::consts::TAU;
use std::ops::Range;

/// The side of an art pixel, and how long a step of the water takes. Both are fixed, so it never depends on the frame rate.
pub const SIDE: f32 = PX as f32;
pub const STEP: f32 = 1.0 / 120.0;

/// The most that waves may lift or lower the surface.
const MOST: f32 = 44.0;
/// Less movement than this is none, and so is less foam.
const CALM: f32 = 0.06;
const BARE: f32 = 0.03;
/// How long foam lasts, and how much of it goes to the columns beside it in a step.
const FOAM_LASTS: f32 = 1.5;
const FOAM_SPREADS: f32 = 0.05;
/// So many steps go by between two looks at whether it is calm again.
const LOOKS: u32 = 16;

/// The near edge of the surface is a little lower than where the rules have it and the far one higher: the unicorn runs
/// between the two.
const NEAR: f32 = -2.0;
const FAR: f32 = 7.0;
/// Over so many columns the two come together at the banks.
const NARROWS: f32 = 9.0;

/// How a kind of waves behaves: how fast they go, how hard they are pulled level, how soon short ones die out, and all.
/// Any faster or thicker, and the steps would be too long for them.
struct Kind {
    pace: f32,
    level: f32,
    thick: f32,
    drag: f32,
}

const SWELL: Kind = Kind { pace: 330.0, level: 16.0, thick: 200.0, drag: 1.1 };
const RIPPLES: Kind = Kind { pace: 150.0, level: 26.0, thick: 110.0, drag: 1.6 };

/// A sine, good to a thousandth and many times quicker than the real one. There are a lot of them in water.
pub fn sine(x: f32) -> f32 {
    let t = x * (1.0 / TAU);
    let t = t - (t as i32) as f32;
    let t = if t > 0.5 { t - 1.0 } else if t < -0.5 { t + 1.0 } else { t };
    let y = t * (8.0 - 16.0 * t.abs());
    y * (0.775 + 0.225 * y.abs())
}

/// The swell of calm water, in pixels: nowhere still, and nowhere the same for long.
pub fn slow(x: f32, time: f32) -> f32 {
    2.4 * sine(x * 0.021 - time * 1.05) + 1.7 * sine(x * 0.034 + time * 0.85 + 1.3) + 1.1 * sine(x * 0.083 - time * 1.9 + 4.0)
}

/// Waves of one kind: how high each column is, how fast it rises, and how hard it is pulled.
#[derive(Debug, Default, Clone)]
struct Waves {
    at: Vec<f32>,
    going: Vec<f32>,
    pull: Vec<f32>,
}

impl Waves {
    fn new(n: usize) -> Self {
        Self { at: vec![0.0; n], going: vec![0.0; n], pull: vec![0.0; n] }
    }

    /// One step. At the ends there is nobody to drag a column along, so waves come back from the banks.
    fn step(&mut self, k: &Kind) {
        let (pace, thick) = (k.pace * k.pace / (SIDE * SIDE), k.thick / (SIDE * SIDE));
        let (at, going, n) = (&self.at, &self.going, self.at.len());
        // By a column and those on both sides of it.
        let bend = |at: [f32; 3], going: [f32; 3]| pace * (at[0] + at[2] - 2.0 * at[1]) + thick * (going[0] + going[2] - 2.0 * going[1]) - k.level * at[1];
        self.pull[0] = bend([at[0], at[0], at[1]], [going[0], going[0], going[1]]);
        self.pull[n - 1] = bend([at[n - 2], at[n - 1], at[n - 1]], [going[n - 2], going[n - 1], going[n - 1]]);
        for ((pull, at), going) in self.pull[1..n - 1].iter_mut().zip(at.windows(3)).zip(going.windows(3)) {
            *pull = bend([at[0], at[1], at[2]], [going[0], going[1], going[2]]);
        }
        let keep = (-k.drag * STEP).exp();
        for ((at, going), pull) in self.at.iter_mut().zip(&mut self.going).zip(&self.pull) {
            *going = (*going + pull * STEP) * keep;
            *at = (*at + *going * STEP).clamp(-MOST, MOST);
        }
    }

    /// The most that anything moves.
    fn stir(&self) -> f32 {
        self.at.iter().zip(&self.going).fold(0.0, |most, (at, going)| most.max(at.abs()).max(going.abs() * 0.1))
    }
}

/// What draws the water away from a lake: where it is from the left bank, and which way it comes.
#[derive(Debug, Clone, Copy)]
pub struct Ebb {
    pub front: f32,
    pub on: f32,
    /// Where somebody still runs on it. There it stays as it is.
    pub keeps: f32,
}

/// How far the surface sinks right in front of that, in pixels, how far off half of it is left, and how wide a stretch is kept.
const EBBS: f32 = 34.0;
const EBBS_OVER: f32 = 300.0;
const KEPT: f32 = 190.0;

impl Ebb {
    fn at(&self, x: f32) -> f32 {
        let off = ((x - self.front) * self.on).max(0.0) / EBBS_OVER;
        let kept = ((x - self.keeps).abs() / KEPT - 0.4).clamp(0.0, 1.0);
        EBBS / (1.0 + off * off * 2.0) * kept
    }
}

/// What can be seen of a column: how many art pixels over the level its top is, and how many of those are foam.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Edge {
    pub up: i16,
    pub foam: i16,
}

/// A lake's surface.
#[derive(Debug, Default, Clone)]
pub struct Pond {
    swell: Waves,
    ripples: Waves,
    /// How much foam lies on each column, from 0 to 1.
    foam: Vec<f32>,
    /// How little of it is enough to be seen there: foam comes in patches.
    patches: Vec<f32>,
    /// The near and the far edge of the surface, as they were last laid out.
    pub edges: [Vec<Edge>; 2],
    /// Nothing moves but the slow swell.
    pub calm: bool,
    pub ebb: Option<Ebb>,
    steps: u32,
}

impl Pond {
    pub fn new(r: &Rect) -> Self {
        let n = ((r.max.x - r.min.x) / PX).round().max(3.0) as usize;
        let patch = |i: usize| 0.58 + 0.22 * (i as f32 * 0.9).sin() + 0.12 * (i as f32 * 2.3).sin();
        Self {
            swell: Waves::new(n),
            ripples: Waves::new(n),
            foam: vec![0.0; n],
            patches: (0..n).map(patch).collect(),
            edges: [vec![Edge::default(); n], vec![Edge::default(); n]],
            calm: true,
            ebb: None,
            steps: 0,
        }
    }

    pub fn settle(&mut self) {
        for v in [&mut self.swell.at, &mut self.swell.going, &mut self.ripples.at, &mut self.ripples.going, &mut self.foam] {
            v.fill(0.0);
        }
        (self.calm, self.ebb) = (true, None);
    }

    pub fn columns(&self) -> usize {
        self.foam.len()
    }

    pub fn step(&mut self) {
        if self.calm {
            return;
        }
        self.swell.step(&SWELL);
        self.ripples.step(&RIPPLES);
        let keep = (-STEP / FOAM_LASTS).exp();
        let last = self.foam.len() - 1;
        let mut before = self.foam[0];
        for i in 0..=last {
            let (here, next) = (self.foam[i], self.foam[(i + 1).min(last)]);
            self.foam[i] = (here + (before + next - 2.0 * here) * FOAM_SPREADS) * keep;
            before = here;
        }
        self.steps = (self.steps + 1) % LOOKS;
        if self.steps == 0 && self.stir() < CALM && self.foam.iter().all(|f| *f < BARE) {
            self.settle();
        }
    }

    /// The columns within `reach` of a place, which is from the left bank, and for each how far off it is as a share of `half`.
    fn around(&self, x: f32, half: f32, reach: f32) -> impl Iterator<Item = (usize, f32)> + use<> {
        let n = self.columns() as f32;
        let (from, to) = (((x - reach) / SIDE).clamp(0.0, n) as usize, ((x + reach) / SIDE).ceil().clamp(0.0, n) as usize);
        (from..to).map(move |i| (i, ((i as f32 + 0.5) * SIDE - x) / half))
    }

    /// Gives a stretch of it a push, upwards if `by` is more than nothing, in pixels a second.
    pub fn push(&mut self, x: f32, half: f32, by: f32) {
        for (i, off) in self.around(x, half, half * 2.0) {
            let share = (-off * off * 1.5).exp();
            self.swell.going[i] += by * share * 0.6;
            self.ripples.going[i] += by * share;
            self.calm = false;
        }
    }

    /// Puts foam on a stretch of it, as much as `to` in the middle.
    pub fn froth(&mut self, x: f32, half: f32, to: f32) {
        for (i, off) in self.around(x, half, half) {
            self.foam[i] = self.foam[i].max(to * (1.0 - off * off)).min(1.0);
            self.calm = false;
        }
    }

    /// How far over where it belongs the surface is at a column, without the slow swell.
    fn stirred(&self, i: usize) -> f32 {
        let h = self.swell.at[i] + self.ripples.at[i];
        // Less and less for every bit more, and no higher than it can stand over a bank right beside it.
        let bank = i.min(self.columns() - 1 - i) as f32;
        (h / (1.0 + h.abs() / 90.0)).min(3.0 + 4.0 * bank)
    }

    /// The height of the surface at so far from the left bank.
    pub fn over(&self, x: f32, time: f32) -> f32 {
        let i = ((x / SIDE) as usize).min(self.columns() - 1);
        self.stirred(i) + slow(i as f32 * SIDE, time)
    }

    /// How fast the water there goes along, for what grows in it.
    pub fn drift(&self, x: f32) -> f32 {
        let i = ((x / SIDE).max(1.0) as usize).min(self.columns() - 2);
        let slope = self.stirred(i + 1) - self.stirred(i - 1);
        (slope * 14.0).clamp(-160.0, 160.0)
    }

    /// Works out how the two edges of some columns look at a time, in whole art pixels.
    pub fn lay_out(&mut self, seen: Range<usize>, time: f32) {
        let rows = |h: f32| (h / SIDE + 100.5) as i16 - 100;
        for i in seen {
            let (x, stirred, bank) = (i as f32 * SIDE, self.stirred(i), i.min(self.columns() - 1 - i) as f32);
            let ebb = self.ebb.map_or(0.0, |e| e.at(x));
            let near = NEAR + stirred + slow(x, time) - ebb;
            let far = 0.7 * stirred + (bank / NARROWS).min(1.0) * (FAR + slow(x * 1.3 + 500.0, time)) - 0.9 * ebb;
            let foam = |aside: f32, patch: f32| {
                if self.foam[i] < 0.12 {
                    return 0;
                }
                let patch = patch + 0.24 * sine((i as f32 + aside) * 0.37 + time * 0.8);
                ((self.foam[i] * 1.1 - patch) * 3.0 + 1.0).clamp(0.0, 3.0) as i16
            };
            let other = self.patches[(i + 37) % self.patches.len()];
            self.edges[0][i] = Edge { up: rows(near), foam: foam(0.0, self.patches[i]) };
            self.edges[1][i] = Edge { up: rows(far), foam: foam(37.0, other) };
        }
    }

    /// How much of it moves.
    pub fn stir(&self) -> f32 {
        self.swell.stir().max(self.ripples.stir())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quick_sine_is_good_enough() {
        for i in -40_000..40_000 {
            let x = i as f32 * 0.01;
            assert!((sine(x) - x.sin()).abs() < 2e-3, "{x}");
        }
    }

    /// A push sends a wave both ways, and it comes back from the banks.
    #[test]
    fn waves_travel_and_come_back() {
        let mut p = Pond::new(&Rect::new(0.0, 0.0, 1600.0, 256.0));
        p.push(800.0, 30.0, 400.0);
        let highest = |p: &mut Pond, steps: usize, i: usize| {
            let heights = (0..steps).map(|_| {
                p.step();
                p.stirred(i)
            });
            heights.fold(f32::MIN, f32::max)
        };
        let early = highest(&mut p, 60, 100);
        let passing = highest(&mut p, 120, 100);
        assert!(early < 0.3 && passing > 1.5, "{early} and then {passing}");
        let back = highest(&mut p, 340, 100);
        assert!(back > 0.4, "{back}");
        (0..120 * 20).for_each(|_| p.step());
        assert!(p.calm);
    }
}
