//! The ground is watching. Pairs of eyes live deep in the solid ground, where they can never hide the
//! way. They open when the unicorn launches, more of them with each launch in a chain, follow it
//! about, and blink when it blinks. They are only for show.

use super::save::Audience;
use super::view::MIDDLE;
use crate::chance;
use crate::engine::canvas::{Canvas, Colour};
use crate::sim::V2;
use crate::sim::level::{Level, Material};

/// One pair of eyes at most in each patch of ground this big.
const PATCH: (f64, f64) = (150.0, 122.0);
/// Tiles of solid ground all round them.
const DEEP: i32 = 2;
/// How far away the nearest ones notice an ordinary run, and how much further each launch reaches.
const NEAR: f32 = 380.0;
const REACH: f32 = 270.0;
/// How fast the news of a launch spreads.
const NEWS: f32 = 3000.0;
const BLINK: f32 = 0.14;

struct Pair {
    x: f32,
    y: f32,
    r: f32,
    open: f32,
    /// Which of them stay when only a few are wanted.
    keen: f32,
}

pub struct Crowd {
    /// In order of x.
    pairs: Vec<Pair>,
    audience: Audience,
    colour: Colour,
    /// Seconds since the last launch, the last blink and the last hurt.
    since_launch: f32,
    since_blink: f32,
    since_hurt: f32,
    happy: f32,
}

impl Crowd {
    pub fn new(level: &Level, colour: Colour, audience: Audience) -> Self {
        let size = level.size_px();
        // In bedrock they would be lost among the stones.
        let bright = |m: Material| matches!(m, Material::Pool | Material::Rubber | Material::Bedrock | Material::Cloud);
        let solid = |x: i32, y: i32| level.solid(x, y) && level.cell(x, y).is_none_or(|c| !bright(c.material));
        let mut pairs = Vec::new();
        for i in 0..(size.x / PATCH.0) as i32 + 1 {
            for j in 0..(size.y / PATCH.1) as i32 + 1 {
                let x = (i as f64 + 0.25 + 0.5 * chance::at(i, j, 1) as f64) * PATCH.0;
                let y = (j as f64 + 0.25 + 0.5 * chance::at(i, j, 2) as f64) * PATCH.1;
                let (tx, ty) = ((x / 64.0) as i32, (y / 64.0) as i32);
                let deep = (-DEEP..=DEEP).all(|dy| (-DEEP..=DEEP).all(|dx| solid(tx + dx, ty + dy)));
                if deep && chance::at(i, j, 3) < 0.86 {
                    let r = 8.0 + 10.0 * chance::at(i, j, 4).powi(2);
                    pairs.push(Pair { x: x as f32, y: y as f32, r, open: 0.0, keen: chance::at(i, j, 5) });
                }
            }
        }
        pairs.sort_by(|a, b| a.x.total_cmp(&b.x));
        Self { pairs, colour, ..Self::nobody(audience) }
    }

    pub fn nobody(audience: Audience) -> Self {
        Self { pairs: Vec::new(), audience, colour: Colour::WHITE, since_launch: 9.0, since_blink: 9.0, since_hurt: 9.0, happy: 0.0 }
    }

    pub fn invite(&mut self, audience: Audience) {
        self.audience = audience;
    }

    pub fn launch(&mut self) {
        self.since_launch = 0.0;
    }

    pub fn blink(&mut self) {
        self.since_blink = 0.0;
    }

    pub fn hurt(&mut self) {
        self.since_hurt = 0.0;
    }

    /// Everybody shuts their eyes and starts again.
    pub fn restart(&mut self) {
        self.pairs.iter_mut().for_each(|p| p.open = 0.0);
        (self.since_launch, self.happy) = (9.0, 0.0);
    }

    fn near(&self, from: f32, to: f32) -> std::ops::Range<usize> {
        self.pairs.partition_point(|p| p.x < from)..self.pairs.partition_point(|p| p.x < to)
    }

    /// `lit` is how many colours the tail has.
    pub fn animate(&mut self, dt: f32, unicorn: V2, lit: f32, finished: bool) {
        for t in [&mut self.since_launch, &mut self.since_blink, &mut self.since_hurt] {
            *t += dt;
        }
        self.happy = if finished { (self.happy + dt * 8.0).min(1.0) } else { 0.0 };
        if self.audience == Audience::Off {
            return;
        }
        let (x, y) = (unicorn.x as f32 + MIDDLE.0, unicorn.y as f32 + MIDDLE.1);
        let most = if self.audience == Audience::Few { 0.22 } else { 1.0 };
        let reach = if lit > 0.5 { (NEAR + REACH * lit).min(self.since_launch * NEWS + NEAR) } else { NEAR };
        for i in self.near(x - 2600.0, x + 2600.0) {
            let p = &mut self.pairs[i];
            let far = (p.x - x).hypot(p.y - y);
            let to: f32 = if p.keen > most || far > reach {
                0.0
            } else if lit > 0.5 || finished {
                1.0
            } else {
                0.5
            };
            let by = dt / if to > p.open { 0.12 } else { 0.55 };
            p.open += (to - p.open).clamp(-by, by);
        }
    }

    pub fn draw(&self, c: &mut Canvas, unicorn: V2, corner: (f32, f32), span: (f32, f32)) {
        if self.audience == Audience::Off {
            return;
        }
        let (x, y) = (unicorn.x as f32 + MIDDLE.0, unicorn.y as f32 + MIDDLE.1);
        // Shut and open again, together with the unicorn's own blink.
        let lid = (self.since_blink / (BLINK * 0.5) - 1.0).abs().min(1.0);
        let wide = 1.0 + 0.3 * (1.0 - self.since_hurt / 0.3).clamp(0.0, 1.0);
        let pupil = Colour::hex(0x1C1424);
        for p in &self.pairs[self.near(corner.0 - 60.0, corner.0 + span.0 + 60.0)] {
            if p.open < 0.03 || p.y < corner.1 - 30.0 || p.y > corner.1 + span.1 + 30.0 {
                continue;
            }
            let open = p.open * lid;
            let r = p.r * wide;
            let (dx, dy) = (x - p.x, y - p.y);
            let far = dx.hypot(dy).max(1.0);
            for side in [-1.0f32, 1.0] {
                let (ex, ey) = (p.x + side * p.r * 1.25, p.y);
                let tall = (r * 1.14 * open).max(1.2);
                c.oval(ex, ey, r, tall, self.colour);
                if self.happy > 0.0 {
                    // Smiling: the lower half is hidden, which leaves a crescent.
                    c.oval(ex, ey + r * (1.6 - 0.85 * self.happy), r * 1.25, r * 1.05, Colour::hex(0x241B2B));
                } else if open > 0.25 {
                    let look = r * 0.42;
                    c.oval(ex + dx / far * look, ey + dy / far * look * open, r * 0.44, (r * 0.48).min(tall * 0.8), pupil);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::assets;

    #[test]
    fn eyes_only_open_deep_in_the_ground() {
        let mut most = 0;
        for level in crate::game::levels().unwrap() {
            let crowd = Crowd::new(&level, Colour::WHITE, Audience::Full);
            for p in &crowd.pairs {
                // Every corner of both eyes, at their widest, is inside solid ground.
                for (dx, dy) in [(-2.6, -1.5), (2.6, -1.5), (-2.6, 1.5), (2.6, 1.5)] {
                    let (x, y) = (((p.x + dx * p.r) / 64.0).floor() as i32, ((p.y + dy * p.r) / 64.0).floor() as i32);
                    assert!(level.solid(x, y), "level {}: eyes at {},{} stick out", level.id, p.x / 64.0, p.y / 64.0);
                }
            }
            most = most.max(crowd.pairs.len());
        }
        assert!(most > 100, "the best watched level has {most}");
        let pairs = |ground: &str| Crowd::new(&Level::parse("01", &format!("size 60 30\n{ground} 0 10 60 20")).unwrap(), Colour::WHITE, Audience::Full).pairs.len();
        assert!(pairs("rock") > 50 && pairs("bedrock") == 0, "nobody lives in bedrock");
    }

    #[test]
    fn launches_wake_them_and_quiet_sends_them_back() {
        let level = Level::parse("15", &assets::text("levels/15_low_tide.lvl")).unwrap();
        let mut crowd = Crowd::new(&level, Colour::WHITE, Audience::Full);
        let at = V2::new(60.0 * 64.0, 14.0 * 64.0);
        let awake = |c: &Crowd| c.pairs.iter().filter(|p| p.open > 0.9).count();
        (0..60).for_each(|_| crowd.animate(0.01, at, 0.0, false));
        assert_eq!(awake(&crowd), 0, "a walk is nothing to stare at");
        crowd.launch();
        (0..60).for_each(|_| crowd.animate(0.01, at, 1.0, false));
        let one = awake(&crowd);
        crowd.launch();
        (0..60).for_each(|_| crowd.animate(0.01, at, 5.0, false));
        assert!(one > 0 && awake(&crowd) > one * 2, "{one} then {}", awake(&crowd));
        (0..100).for_each(|_| crowd.animate(0.01, at, 0.0, false));
        assert_eq!(awake(&crowd), 0);
    }
}
