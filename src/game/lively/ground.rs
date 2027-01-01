//! Bits of whatever the ground is made of, where somebody lands on it, launches off it or gallops over it.
//!
//! How many there are says how hard it was: none for a small step, a few for a jump, and a burst for a long fall. Each uphill
//! hop of a chain throws a little more than the last. They fly up and back, so that they are behind the unicorn and never in
//! front of what is to come, and are gone in half a second. Grit falls where the horn catches, and more where it lets go.
//!
//! They fly by the tick, so it comes out the same at any frame rate. Their colours are taken from the pictures of the ground
//! itself. Pools and water throw up something of their own, so there is none of this on them.

use crate::chance;
use crate::engine::art::{Art, Sprite};
use crate::engine::canvas::{Area, Colour};
use crate::game::view::{View, sheet, tile};
use crate::game::water::{SIDE, alike};
use crate::sim::level::{Level, Material, TILE};
use crate::sim::player::{BODY_CENTRE_X, GRAVITY, Hold};
use crate::sim::{Event, PLAY_RATE, Sim, V2};
use std::cell::OnceCell;

/// There are never more bits than this.
const MOST: usize = 120;
/// A landing slower than this is a small step, in pixels a second. For so many more there is another bit, up to so many.
const SMALL_STEP: f64 = 430.0;
const FOR_ANOTHER: f64 = 62.0;
const MOST_AT_ONCE: f64 = 20.0;
/// From one clod to the next at a gallop, in pixels.
const STRIDE: f64 = 46.0;
/// The horn from where the unicorn is, and how far from it the rock can be that it is in.
const HORN: V2 = V2::new(BODY_CENTRE_X, -56.0);
const REACHES: f64 = 34.0;
/// Where the edge of the ground is looked for, over and under where it ought to be.
const ABOUT: f64 = 40.0;
/// How long bits lie where they fell.
const LIES: f32 = 0.16;
/// How many colours there are of each material, from its top and from its underside.
const SHADES: usize = 5;

/// What is thrown up: of which material, and from its top or its underside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Dirt {
    of: Material,
    top: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Bit {
    at: V2,
    was: V2,
    vel: V2,
    left: f32,
    dirt: Dirt,
    shade: u8,
    lies: bool,
}

/// Where the horn is, if it is in something that grit comes out of.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Grip {
    at: V2,
    dirt: Dirt,
}

type Paints = [[Colour; SHADES]; 14];

#[derive(Debug, Default)]
pub struct Ground {
    bits: Vec<Bit>,
    seed: u32,
    /// What the unicorn did a tick ago: how fast it fell, whether it stood, and what it hung from.
    fell: f64,
    stood: bool,
    hung: bool,
    grip: Option<Grip>,
    /// How far it is from the last clod.
    stride: f64,
    /// Found out when the first of them is drawn.
    paints: OnceCell<Paints>,
}

/// Whether a place is in the ground, and in what.
fn inside(level: &Level, at: V2) -> Option<Material> {
    let (x, y) = ((at.x / TILE).floor(), (at.y / TILE).floor());
    let p = level.profile(x as i32, y as i32)?;
    let (across, down) = (at.x / TILE - x, at.y - y * TILE);
    (down >= p.left + (p.right - p.left) * across).then(|| level.nearest(x as i32, y as i32))?.map(|c| c.material)
}

/// The edge of the ground that is first come to from a place, going a way for so many pixels. None if that is a pool, or if
/// there is none, as on a bell or on water.
fn edge(level: &Level, from: V2, way: V2, far: f64) -> Option<(V2, Material)> {
    let steps = (far / 2.0) as i32;
    (0..=steps).map(|k| from + way * k as f64 * 2.0).find_map(|at| inside(level, at).map(|m| (at - way * 2.0, m))).filter(|e| e.1 != Material::Pool)
}

impl Ground {
    pub fn new() -> Self {
        Self { bits: Vec::with_capacity(MOST), stood: true, ..Self::default() }
    }

    /// Everything still, as at the start of an attempt.
    pub fn restart(&mut self) {
        self.bits.clear();
        (self.fell, self.stood, self.hung, self.grip, self.stride) = (0.0, true, false, None, 0.0);
    }

    fn roll(&mut self, from: f64, to: f64) -> f64 {
        from + (to - from) * chance::roll(&mut self.seed) as f64
    }

    fn throw(&mut self, at: V2, vel: V2, dirt: Dirt) {
        if self.bits.len() < MOST {
            let (left, shade) = (self.roll(0.22, 0.52) as f32, self.roll(0.0, SHADES as f64 - 0.01) as u8);
            self.bits.push(Bit { at, was: at, vel, left, dirt, shade, lies: false });
        }
    }

    /// Throws up so many bits of the ground under the unicorn, up to so high. They go `back` as much as they go to either side.
    fn kick_up(&mut self, sim: &Sim, many: f64, high: f64, back: f64) {
        let body = &sim.player.body;
        let feet = body.pos + V2::new(BODY_CENTRE_X, 0.0);
        // On a slope only one side of it is down on the ground.
        let far = ABOUT + 32.0 * (body.slope() != 0.0 || sim.events.iter().any(|e| matches!(e, Event::Hop(_)))) as i32 as f64;
        for _ in 0..many.min(MOST_AT_ONCE) as usize {
            let aside = self.roll(-1.0, 1.0);
            let from = feet + V2::new(aside * 19.0, -ABOUT * 0.5);
            // At the end of a ledge there may be nothing under one of its hooves.
            let Some((at, of)) = edge(&sim.level, from, V2::Y, far) else { continue };
            let up = self.roll(0.35, 1.0) * high * (1.0 - 0.35 * aside.abs());
            self.throw(at, V2::new(aside * high * 0.5 - back, -up), Dirt { of, top: true });
        }
    }

    /// Lets so much grit fall from where the horn is, or was.
    fn crumble(&mut self, g: Grip, many: f64) {
        for _ in 0..many as usize {
            let (aside, down) = (self.roll(-1.0, 1.0), self.roll(0.0, 1.0));
            self.throw(g.at + V2::new(aside * 9.0, down * 3.0), V2::new(aside * 75.0, down * 130.0 - 40.0), g.dirt);
        }
    }

    /// Takes in what has just happened, after every tick.
    pub fn feel(&mut self, sim: &Sim) {
        self.fly(&sim.level);
        let (p, level) = (&sim.player, &*sim.level);
        let (body, v) = (&p.body, p.body.vel);
        let (stood, fell) = (std::mem::replace(&mut self.stood, body.on_floor), std::mem::replace(&mut self.fell, v.y.max(0.0)));
        if p.wet().under {
            return;
        }

        // The horn goes in, and comes out again.
        let grip = match p.hold {
            Hold::Ceiling => edge(level, body.pos + HORN, -V2::Y, REACHES).map(|(at, of)| Grip { at, dirt: Dirt { of, top: false } }),
            Hold::Wall => [p.facing, -p.facing].into_iter().find_map(|way| {
                let (at, of) = edge(level, body.pos + HORN, V2::new(way, 0.0), REACHES)?;
                Some(Grip { at, dirt: Dirt { of, top: false } })
            }),
            Hold::Ground => edge(level, body.pos + V2::new(BODY_CENTRE_X, -ABOUT * 0.5), V2::Y, ABOUT).map(|(at, of)| Grip { at, dirt: Dirt { of, top: true } }),
            _ => None,
        };
        let hangs = matches!(p.hold, Hold::Ceiling | Hold::Wall | Hold::Ground);
        let was = if hangs == self.hung { None } else { std::mem::replace(&mut self.grip, grip) };
        if hangs && !self.hung {
            match grip {
                // Into a cloud it goes with all the speed of the fall.
                Some(g) if g.dirt.top => self.kick_up(sim, 5.0 + fell / 130.0, 130.0 + fell * 0.13, 0.0),
                Some(g) => self.crumble(g, 3.0 + p.launch_speed() / 450.0),
                None => {}
            }
        } else if let Some(g) = was {
            match g.dirt.top {
                true => self.kick_up(sim, 9.0, 260.0, v.x * 0.16),
                false => self.crumble(g, 4.0 + v.length() / 220.0),
            }
        }
        self.hung = hangs;

        for e in &sim.events {
            match *e {
                Event::Hop(faster) => self.kick_up(sim, 3.0 + 18.0 * faster, 190.0 + 260.0 * faster, v.x * 0.35),
                // Rubber does not come to pieces. It is only dusty.
                Event::Bounce { at, normal, speed } => {
                    if let Some((at, of)) = edge(level, at + normal * 8.0, -normal, 24.0) {
                        for _ in 0..(speed / 260.0).min(6.0) as usize {
                            let (aside, out) = (self.roll(-1.0, 1.0), self.roll(0.3, 1.0));
                            let along = V2::new(-normal.y, normal.x) * aside;
                            self.throw(at + normal * 2.0 + along * 16.0, along * 190.0 + normal * out * 190.0, Dirt { of, top: true });
                        }
                    }
                }
                _ => {}
            }
        }
        if !body.on_floor {
            self.stride = 0.0;
        } else if !stood && fell > SMALL_STEP {
            self.kick_up(sim, 2.0 + (fell - SMALL_STEP) / FOR_ANOTHER, 150.0 + fell * 0.20, -v.x * 0.18);
        } else if p.launched() || p.run_up() >= 1.0 {
            self.stride += v.x.abs() * PLAY_RATE.dt();
            if self.stride >= STRIDE {
                self.stride %= STRIDE;
                self.kick_up(sim, 1.6 + (v.x.abs() / 700.0).min(2.4), 120.0 + (v.x.abs() * 0.1).min(110.0), v.x * 0.12);
            }
        }
    }

    /// Moves the bits on by a tick.
    fn fly(&mut self, level: &Level) {
        let h = PLAY_RATE.dt();
        self.bits.retain_mut(|b| {
            (b.was, b.left) = (b.at, b.left - h as f32);
            if b.lies || b.left <= 0.0 {
                return b.left > 0.0;
            }
            b.vel.y += GRAVITY * h;
            let to = b.at + b.vel * h;
            if level.waters.iter().any(|w| w.rect().contains(to)) {
                return false;
            }
            match inside(level, to) {
                None => b.at = to,
                // Against a wall, or up against a ceiling.
                Some(_) if inside(level, V2::new(b.at.x, to.y)).is_none() => b.vel.x = 0.0,
                Some(_) if b.vel.y < 0.0 => b.vel.y = 0.0,
                Some(m) => {
                    (b.lies, b.left) = (true, b.left.min(LIES));
                    return m != Material::Pool;
                }
            }
            true
        });
    }

    /// There is nothing to move on here. It is all done by the tick.
    pub fn animate(&mut self, _sim: &Sim, _at: V2, _dt: f32) {}

    /// Draws them in a biome, `t` of the way from the last tick to this one.
    pub fn draw(&self, v: &mut View, biome: &str, t: f64) {
        if self.bits.is_empty() {
            return;
        }
        let art = v.art;
        let paints = self.paints.get_or_init(|| paints(art, biome));
        for b in &self.bits {
            let (at, vel) = (b.was.lerp(b.at, t).as_vec2(), b.vel.as_vec2().abs());
            // A fast one is a streak, standing or lying.
            let long = if !b.lies && vel.max_element() > 260.0 { SIDE * 2.0 } else { SIDE };
            let (w, h) = if vel.y > vel.x { (SIDE, long) } else { (long, SIDE) };
            // What lies there lies on the ground, and not half in it.
            let a = Area::centred(at.x, at.y - if b.lies { SIDE * 0.5 } else { 0.0 }, w, h);
            if v.sees(a) {
                v.canvas.fill(a, paints[b.dirt.of as usize * 2 + b.dirt.top as usize][b.shade as usize]);
            }
        }
    }
}

/// The colours of every kind of ground: of its underside, and then of its top.
fn paints(art: &Art, biome: &str) -> Paints {
    use Material::*;
    let mut all = [[Colour::WHITE; SHADES]; 14];
    for m in [Rock, Wood, Rainbow, Rubber, Bedrock, Cloud] {
        let sheet = sheet(art, biome, m);
        // A tile with air over it, and one with air under it.
        for (top, id, rows) in [(true, 1, 0..28), (false, 17, 30..64)] {
            all[m as usize * 2 + top as usize] = common(art, &tile(&sheet, id), rows);
        }
    }
    all
}

/// The colours there are most of in some rows of a picture, but for the nearly black outlines.
fn common(art: &Art, s: &Sprite, rows: std::ops::Range<u32>) -> [Colour; SHADES] {
    let mut seen: Vec<[u8; 4]> = rows.step_by(2).flat_map(|y| (0..s.w() as u32).step_by(2).map(move |x| (x, y))).map(|(x, y)| art.pixel(s, x, y)).collect();
    let light = |c: &[u8; 4]| c[0] as u32 * 3 + c[1] as u32 * 6 + c[2] as u32;
    seen.retain(|c| c[3] == 255 && light(c) > 560);
    seen.sort_unstable();
    let mut counted: Vec<(i32, [u8; 4])> = alike(0, seen.len() as i32, |i| seen[i as usize]).map(|(from, to, c)| (to - from, c)).collect();
    counted.sort_unstable_by(|a, b| b.cmp(a));
    std::array::from_fn(|i| {
        let c = counted.get(i % counted.len().max(1)).map_or([128; 4], |c| c.1);
        Colour(c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::art::ART;
    use crate::engine::canvas::Canvas;
    use crate::engine::text::Type;
    use crate::game::biome::BIOMES;
    use crate::sim::bot::{Bot, Style};
    use crate::sim::mods::Mods;
    use std::sync::Arc;

    fn level(more: &str, script: &str) -> Arc<Level> {
        let text = format!("name T\nbiome dunes\nsize 120 40\nspawn 4 20\ngoal 115 30\nrock 0 30 120 10\n{more}\n[fast]\n{script}");
        Arc::new(Level::parse("99", &text).unwrap())
    }

    /// Plays a script, and gives how many bits were thrown up in each tick, with how all of them look at the end.
    fn film(level: &Arc<Level>, ticks: u32, mut look: impl FnMut(&Ground, &Sim)) -> (Vec<usize>, Ground) {
        let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
        let (mut bot, mut ground, mut thrown) = (Bot::new(level, Style::Fast), Ground::new(), Vec::new());
        for _ in 0..ticks {
            sim.step(&bot.play());
            bot.watch(&sim);
            ground.feel(&sim);
            thrown.push(ground.bits.iter().filter(|b| b.was == b.at && !b.lies).count());
            look(&ground, &sim);
        }
        (thrown, ground)
    }

    /// Off a ledge so many tiles high, at a walk.
    fn landing(high: i32) -> usize {
        let y = 30 - high;
        let level = level(&format!("rock 0 {y} 10 {high}"), "right\nuntil x>=10.5\nstop\nwait 400");
        let level = Arc::new(level.begun_at((4, y)));
        film(&level, 700, |_, _| ()).0.iter().sum()
    }

    #[test]
    fn a_harder_fall_throws_up_more_and_a_small_step_nothing() {
        let falls = [0, 1, 2, 5, 12].map(|h| if h == 0 { film(&Arc::new(level("", "wait 400").begun_at((4, 30))), 400, |_, _| ()).0.iter().sum() } else { landing(h) });
        println!("{falls:?}");
        assert_eq!(falls[0], 0);
        assert!(falls[1] <= 4 && falls[2] > falls[1] && falls[3] > falls[2] && falls[4] > falls[3] && falls[4] <= MOST_AT_ONCE as usize, "{falls:?}");
    }

    #[test]
    fn a_run_throws_up_nothing_until_it_is_a_gallop() {
        let (mut slow, mut fast) = (0, 0);
        let (thrown, _) = film(&level("rock 0 20 4 10", "wait 60\nright\nwait 900"), 240 * 6, |g, sim| {
            if sim.player.run_up() < 1.0 && sim.player.body.on_floor { slow = slow.max(g.bits.len()) } else { fast = fast.max(g.bits.len()) }
        });
        // It starts with a fall, which is over by the time it runs.
        assert!(thrown[300..700].iter().sum::<usize>() == 0 && fast > 2 && fast < 30, "{slow} and {fast}");
    }

    #[test]
    fn grit_falls_where_the_horn_was() {
        let (mut caught, mut left) = (0, 0);
        let (_, ground) = film(&level("rock 20 26 10 2", "wait 200\nright\nuntil x>=22\nkick on\njump 30\nuntil stuck\nwait 30\nkick off\njump off\nwait 1\nkick on\nwait 1\nkick off\nwait 60\nstop\nwait 300"), 2400, |g, sim| {
            let grit = g.bits.iter().filter(|b| !b.dirt.top).count();
            if sim.player.hold == Hold::Ceiling { caught = caught.max(grit) } else { left = left.max(grit) }
            assert!(g.bits.iter().filter(|b| !b.dirt.top && b.was == b.at && !b.lies).all(|b| (b.at.y - 28.0 * TILE).abs() < 8.0), "out of the rock: {:?}", g.bits);
        });
        assert!(caught >= 4 && left > caught, "{caught} and then {left}");
        assert!(ground.bits.is_empty(), "and it does not stay");
    }

    /// There is none from a pool, from water, or from what only looks like ground, and none under water.
    #[test]
    fn only_ground_is_made_of_ground() {
        for under in ["cut 0 30 120 10\npool 0 30 120 10", "cut 0 30 120 5\nwater 0 30 120 5", "cut 0 30 120 10\ncrumble 0 30 120"] {
            let level = level(under, "right\njump 20\nwait 40\njump 30\nwait 300");
            let (thrown, _) = film(&level, 900, |_, _| ());
            assert_eq!(thrown.iter().sum::<usize>(), 0, "{under}");
        }
    }

    /// Nothing flies through the ground, or hangs about, and there are never too many.
    #[test]
    fn nothing_can_upset_them() {
        let level = level("up45 30 30 5\nrock 40 20 3 10\nrock 20 24 8 2", "wait 1");
        let (mut ground, sim) = (Ground::new(), Sim::new(level.clone(), PLAY_RATE, 5, Mods::default()));
        let dirt = Dirt { of: Material::Rock, top: true };
        for n in 0..4000 {
            let (x, y) = (ground.roll(0.0, 7600.0), ground.roll(-200.0, 2500.0));
            let vel = V2::new(ground.roll(-5000.0, 5000.0), ground.roll(-5000.0, 5000.0));
            if inside(&level, V2::new(x, y)).is_none() {
                ground.throw(V2::new(x, y), vel, dirt);
            }
            ground.fly(&level);
            assert!(ground.bits.len() <= MOST && ground.bits.iter().all(|b| b.at.is_finite() && inside(&level, b.at).is_none()), "after {n}");
        }
        (0..240).for_each(|_| ground.fly(&level));
        assert!(ground.bits.is_empty());
        ground.restart();
        ground.feel(&sim);
        assert!(ground.bits.is_empty());
    }

    /// Each biome has a few colours of its own for it, and no bit of it can be taken for what hurts.
    #[test]
    fn they_are_the_colours_of_the_ground() {
        for b in &BIOMES {
            let all = paints(&ART, b.key);
            for m in [Material::Rock, Material::Wood, Material::Rainbow, Material::Rubber, Material::Bedrock, Material::Cloud] {
                for top in [0, 1] {
                    let set = &all[m as usize * 2 + top];
                    assert!(set.iter().any(|c| *c != set[0]), "{} {m:?}: only one colour", b.key);
                }
            }
        }
        // Whole art pixels, each of one colour.
        let (_, ground) = film(&level("rock 0 20 4 10", "right\nwait 400"), 330, |_, _| ());
        let (mut canvas, mut text) = (Canvas::default(), Type::default());
        ground.draw(&mut View { canvas: &mut canvas, text: &mut text, art: &ART, corner: (0.0, 0.0), span: (1e5, 1e5), far: (0.0, 0.0) }, "dunes", 0.5);
        assert!(canvas.quads.len() == ground.bits.len());
        assert!(canvas.quads.iter().all(|q| q.right[0] * 2.0 % SIDE == 0.0 && q.down[1] * 2.0 % SIDE == 0.0));
    }
}
