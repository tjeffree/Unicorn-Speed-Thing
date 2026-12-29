//! Interactive level pieces. Most act before the player each tick and look only at the player's box; those that
//! are picked up or take hold act after it, on where it has got to.
//!
//! Times are in ticks of the original 60 a second, and scaled by the [`Rate`]. Where there are two of something,
//! the second is for the easiest difficulty.

use super::collide::{Rect, Solid};
use super::level::{Blow, Level, Material, TILE, Wind};
use super::mods::{Change, Source, Stat, StatMod};
use super::player::{GOLD_SHOT, GRAVITY, HANGS_BY, Hold, LOW_JUMP_GRAVITY, Loaded, Player, Rate, SHOT, rising};
use super::{Controls, Event, V2};

const THORN_HEIGHT: f64 = 34.0;
const THORN_INSET: f64 = 8.0;
const ANEMONE_HEIGHT: f64 = 36.0;
/// The beat they open to is the same for everybody. On the easiest difficulty they only shut sooner.
const ANEMONE_BEAT: u32 = 170;
const ANEMONE_CLOSED: u32 = 100;
const ANEMONE_OPEN: [u32; 2] = [70, 40];
const ANEMONE_WARN: u32 = 24;
const CRUMBLE_HEIGHT: f64 = 40.0;
const CRUMBLE_HOLD: [u32; 2] = [40, 70];
const CRUMBLE_GONE: [u32; 2] = [150, 90];
const SHARD_SHAKE: [u32; 2] = [18, 32];
const SHARD_GRAVITY: f64 = 1700.0 / 3600.0;
const SHARD_MAX_FALL: f64 = 24.0;
const SPARKLE_RADIUS: f64 = 36.0;
const SPARKLE_AWAY: u32 = 180;
const BOOST_RADIUS: f64 = 19.0;
const BOOST_SPEED: f64 = 2.0;
const BOOST_SECONDS: f64 = 12.0;
const WIND_REFRESH: u32 = 6;
const WIND_LINGERS: f64 = 0.15;
const AGAINST_WIND: f64 = 0.7;
const HURT_BOUNCE: f64 = 420.0;
/// A bell rings for two and a half seconds after it was last touched, or four.
const RING: [f64; 2] = [150.0, 240.0];
/// Chimes flicker for this long before they fall silent.
pub const RING_WARN: f64 = 30.0;
const CHIME_HEIGHT: f64 = 40.0;
const BALLOON_RADIUS: f64 = 34.0;
const STAB: f64 = 1.5;
const BALLOON_AWAY: u32 = 150;
/// How far outside a lantern's ring counts as having left it, how close it lets somebody come who is flying
/// at it, and how far above it still counts as level with it.
const RING_LEAVE: f64 = 10.0;
const RING_CLOSE: f64 = 128.0;
const LEVEL_WITH: f64 = 12.0;
const CANNON_RADIUS: f64 = 30.0;
/// Seconds before being caught in which a press is meant for what follows.
const CAUGHT_SOON: f64 = 0.08;
/// Times paper throws somebody back before it is ripped right through, and how hard. Below `PAPER_FEELS`
/// they are only leaning on it.
const PAPER_HOLDS: u32 = 2;
const PAPER_FEELS: f64 = 60.0;
const PAPER_LEAST: f64 = 260.0;
const PAPER_MOST: f64 = 700.0;
/// Air either side of a sheet of paper, within its tile.
/// How close to thorns counts as daring.
const DARING: f64 = 46.0;

#[derive(Debug, Clone)]
pub struct Anemone {
    pub at: V2,
    pub tiles: i32,
    offset: u32,
    solid: usize,
    /// Closed, warning, and two open pictures.
    pub frame: u8,
}

#[derive(Debug, Clone)]
pub struct Crumble {
    pub at: V2,
    pub tiles: i32,
    solid: usize,
    /// Ticks since it was first stood on.
    since: Option<u32>,
    pub offset: V2,
    pub alpha: f64,
}

#[derive(Debug, Clone)]
pub struct Shard {
    pub at: V2,
    ahead: f64,
    floor_below: f64,
    since: Option<u32>,
    speed: f64,
    pub fallen: f64,
    pub shake: f64,
    pub broken: bool,
}

#[derive(Debug, Clone)]
pub struct Spring {
    pub at: V2,
    height: f64,
    cooldown: u32,
}

impl Spring {
    pub fn squashed(&self) -> bool {
        self.cooldown > 0
    }
}

#[derive(Debug, Clone)]
pub struct Sparkle {
    pub at: V2,
    away: u32,
}

impl Sparkle {
    pub fn there(&self) -> bool {
        self.away == 0
    }

}

/// Solid, and sticky like rock. Touching it in any way makes every chime in the level solid for a
/// while.
#[derive(Debug, Clone)]
pub struct Bell {
    pub at: V2,
    touched: bool,
    /// Ticks since it was last struck.
    pub since: u32,
}

#[derive(Debug, Clone)]
pub struct Chime {
    pub at: V2,
    pub tiles: i32,
    solid: usize,
    /// Whether it can be stood on now.
    pub there: bool,
}

/// Something that takes hold of the unicorn when it comes near, and not again until it has been away.
#[derive(Debug, Clone)]
pub struct Lantern {
    pub at: V2,
    pub gold: bool,
    /// How far away it catches.
    pub ring: f64,
    pub waiting: bool,
    /// How fast the unicorn was coming nearer at the last tick.
    closing: f64,
}

#[derive(Debug, Clone)]
pub struct Cannon {
    pub what: Loaded,
    pub waiting: bool,
}

/// Bursts on the horn, and throws the unicorn up.
#[derive(Debug, Clone)]
pub struct Balloon {
    pub at: V2,
    /// How many pixels it throws.
    up: f64,
    /// Ticks until it is back.
    away: u32,
}

impl Balloon {
    pub fn there(&self) -> bool {
        self.away == 0
    }
}

/// Solid to anything that comes at it slower than `speed`, but not for ever: it rips each time.
#[derive(Debug, Clone)]
pub struct Paper {
    pub rect: Rect,
    pub speed: f64,
    solid: usize,
    /// Lying flat, to be fallen through.
    pub flat: bool,
    pub rips: u32,
    pub torn: bool,
}

impl Paper {
    /// The part of a speed that goes into it.
    pub fn hit(&self, v: V2) -> f64 {
        if self.flat { v.y } else { v.x.abs() }
    }
}

/// Doubles run speed for a while. There is one go at it each attempt.
#[derive(Debug, Clone)]
pub struct Boost {
    pub at: V2,
    pub taken: bool,
}

fn near_pool(level: &Level, body: &Rect) -> bool {
    let (a, b) = ((body.min / TILE).floor(), (body.max / TILE).floor());
    let mut cells = (a.y as i32..=b.y as i32).flat_map(|y| (a.x as i32..=b.x as i32).map(move |x| (x, y)));
    cells.any(|(x, y)| level.cell(x, y).is_some_and(|c| c.material == Material::Pool))
}

fn within(at: V2, radius: f64, r: &Rect) -> bool {
    at.clamp(r.min, r.max).distance_squared(at) < radius * radius
}

/// Goes through the gadgets of a new version of a level, and gives `keep` each that was in the old one just the same,
/// along with how it was. They come in much the same order, so each is looked for from where the last was found.
fn unchanged<T>(new: &mut [T], old: &[T], same: impl Fn(&T, &T) -> bool, mut keep: impl FnMut(&mut T, &T)) {
    let mut from = 0;
    for n in new {
        if let Some(i) = (from..old.len()).chain(0..from).find(|i| same(n, &old[*i])) {
            keep(n, &old[i]);
            from = i + 1;
        }
    }
}

#[derive(Debug, Clone)]
pub struct Gadgets {
    pub anemones: Vec<Anemone>,
    pub shards: Vec<Shard>,
    winds: Vec<(Wind, Rect, u32)>,
    pub springs: Vec<Spring>,
    pub crumbles: Vec<Crumble>,
    pub sparkles: Vec<Sparkle>,
    pub boosts: Vec<Boost>,
    pub bells: Vec<Bell>,
    pub chimes: Vec<Chime>,
    pub lanterns: Vec<Lantern>,
    pub cannons: Vec<Cannon>,
    pub balloons: Vec<Balloon>,
    pub papers: Vec<Paper>,
    /// Ticks until the chimes fall silent.
    ringing: f64,
    rate: Rate,
    tick: u32,
}

/// Hurts the player the way hazards do: one hit, and a bounce.
fn hurt(p: &mut Player, bounce: f64, events: &mut Vec<Event>) -> i32 {
    if p.laugh_it_off(events) {
        return 0;
    }
    p.body.vel.y = p.body.vel.y.min(-bounce);
    events.push(Event::Hurt);
    1
}

impl Gadgets {
    pub fn new(level: &Level, rate: Rate) -> (Self, Vec<Solid>) {
        let px = |x: i32, y: i32| V2::new(x as f64 * TILE, y as f64 * TILE);
        let size = level.size_px();
        let mut solids = Vec::new();
        let mut add = |rect: Rect, on: bool, hazard: bool, sticky: bool| {
            solids.push(Solid { rect, on, hazard, sticky, paper: false });
            solids.len() - 1
        };
        // The level's sides, which cannot be stuck to.
        for x in [-TILE, size.x] {
            add(Rect::new(x, -3000.0, TILE, size.y + 4000.0), true, false, false);
        }
        let row = |x: i32, y: i32, n: i32, inset: f64, h: f64| {
            let at = px(x, y);
            Rect::new(at.x + inset, at.y - h, n as f64 * TILE - 2.0 * inset, h)
        };
        for (x, y, n) in &level.brambles {
            add(row(*x, *y, *n, THORN_INSET, THORN_HEIGHT), true, true, false);
        }
        let anemones = level
            .anemones
            .iter()
            .map(|(x, y, n, offset)| Anemone {
                at: px(*x, *y),
                tiles: *n,
                offset: offset.rem_euclid(ANEMONE_BEAT as i32) as u32,
                solid: add(row(*x, *y, *n, 9.0, ANEMONE_HEIGHT), false, true, false),
                frame: 0,
            })
            .collect();
        let crumbles = level
            .crumbles
            .iter()
            .map(|(x, y, n)| {
                let at = px(*x, *y);
                let rect = Rect::new(at.x, at.y, *n as f64 * TILE, CRUMBLE_HEIGHT);
                Crumble { at, tiles: *n, solid: add(rect, true, false, true), since: None, offset: V2::ZERO, alpha: 1.0 }
            })
            .collect();
        for (x, y) in &level.bells {
            let at = px(*x, *y);
            add(Rect::new(at.x, at.y, TILE, TILE), true, false, true);
        }
        let chimes = level
            .chimes
            .iter()
            .map(|(x, y, n)| {
                let at = px(*x, *y);
                let rect = Rect::new(at.x, at.y, *n as f64 * TILE, CHIME_HEIGHT);
                Chime { at, tiles: *n, solid: add(rect, false, false, true), there: false }
            })
            .collect();
        let papers: Vec<Paper> = level
            .papers
            .iter()
            .map(|p| {
                let rect = p.rect();
                Paper { rect, speed: p.speed, solid: add(rect, true, false, false), flat: p.w > p.h, rips: 0, torn: false }
            })
            .collect();
        let middle = |x: f64, y: f64| V2::new(x * TILE + 32.0, y * TILE + 32.0);
        for p in &papers {
            solids[p.solid].paper = true;
        }
        let g = Gadgets {
            papers,
            lanterns: level.swings.iter().map(|s| Lantern { at: middle(s.x, s.y), ring: s.rope * TILE, gold: s.gold, waiting: true, closing: 0.0 }).collect(),
            cannons: level
                .cannons
                .iter()
                .map(|c| {
                    let speed = if c.gold { GOLD_SHOT } else { SHOT };
                    let what = Loaded { at: middle(c.x as f64, c.y as f64), angle: c.angle, speed, sweep: c.seconds, since: 0.0 };
                    Cannon { what, waiting: true }
                })
                .collect(),
            balloons: level
                .balloons
                .iter()
                .map(|(x, y, tiles)| Balloon { at: middle(*x, *y), up: tiles * TILE, away: 0 })
                .collect(),
            anemones,
            crumbles,
            chimes,
            bells: level.bells.iter().map(|(x, y)| Bell { at: px(*x, *y), touched: false, since: u32::MAX / 2 }).collect(),
            ringing: 0.0,
            shards: level
                .shards
                .iter()
                .map(|(x, y, ahead)| Shard {
                    at: px(*x, *y),
                    ahead: *ahead,
                    floor_below: level.drop_below(*x, *y).unwrap_or(6) as f64,
                    since: None,
                    speed: 0.0,
                    fallen: 0.0,
                    shake: 0.0,
                    broken: false,
                })
                .collect(),
            winds: level
                .winds
                .iter()
                .map(|w| {
                    let r = Rect { min: px(w.x, w.y), max: px(w.x + w.w, w.y + w.h) };
                    (w.clone(), r, WIND_REFRESH * rate.0)
                })
                .collect(),
            springs: level.springs.iter().map(|(x, y, h)| Spring { at: px(*x, *y), height: *h, cooldown: 0 }).collect(),
            sparkles: level
                .sparkles
                .iter()
                .map(|(x, y)| Sparkle { at: middle(*x, *y), away: 0 })
                .collect(),
            boosts: level
                .speeds
                .iter()
                .map(|(x, y)| Boost { at: middle(*x, *y), taken: false })
                .collect(),
            rate,
            tick: 0,
        };
        (g, solids)
    }

    /// Goes on from another version of the level, for the builder, where it changes under a run. Every gadget that was in
    /// it with exactly the same numbers stays as it is. One that is new, or has been moved or changed, starts afresh.
    /// Where a shard ends its fall goes by the new floor.
    pub fn carry_on(&mut self, solids: &mut [Solid], old: &Self, old_solids: &[Solid]) {
        self.tick = old.tick;
        let mut stay = |new: usize, was: usize| solids[new].on = old_solids[was].on;
        unchanged(&mut self.anemones, &old.anemones, |a, b| (a.at, a.tiles, a.offset) == (b.at, b.tiles, b.offset), |n, o| {
            n.frame = o.frame;
            stay(n.solid, o.solid);
        });
        unchanged(&mut self.crumbles, &old.crumbles, |a, b| (a.at, a.tiles) == (b.at, b.tiles), |n, o| {
            *n = Crumble { solid: n.solid, ..o.clone() };
            stay(n.solid, o.solid);
        });
        unchanged(&mut self.papers, &old.papers, |a, b| (a.rect, a.speed) == (b.rect, b.speed), |n, o| {
            *n = Paper { solid: n.solid, ..o.clone() };
            stay(n.solid, o.solid);
        });
        // With no bell left nothing would ever count down, and the chimes would stay for good.
        if !self.bells.is_empty() {
            self.ringing = old.ringing;
            unchanged(&mut self.bells, &old.bells, |a, b| a.at == b.at, |n, o| *n = o.clone());
            unchanged(&mut self.chimes, &old.chimes, |a, b| (a.at, a.tiles) == (b.at, b.tiles), |n, o| {
                n.there = o.there;
                stay(n.solid, o.solid);
            });
        }
        unchanged(&mut self.shards, &old.shards, |a, b| (a.at, a.ahead) == (b.at, b.ahead), |n, o| {
            *n = Shard { floor_below: n.floor_below, ..o.clone() };
        });
        let same_wind = |a: &Wind, b: &Wind| (a.blow, a.strength) == (b.blow, b.strength);
        unchanged(&mut self.winds, &old.winds, |a, b| a.1 == b.1 && same_wind(&a.0, &b.0), |n, o| n.2 = o.2);
        unchanged(&mut self.springs, &old.springs, |a, b| (a.at, a.height) == (b.at, b.height), |n, o| *n = o.clone());
        unchanged(&mut self.sparkles, &old.sparkles, |a, b| a.at == b.at, |n, o| *n = o.clone());
        unchanged(&mut self.boosts, &old.boosts, |a, b| a.at == b.at, |n, o| *n = o.clone());
        unchanged(&mut self.lanterns, &old.lanterns, |a, b| (a.at, a.ring, a.gold) == (b.at, b.ring, b.gold), |n, o| *n = o.clone());
        unchanged(&mut self.cannons, &old.cannons, |a, b| a.what == b.what, |n, o| *n = o.clone());
        unchanged(&mut self.balloons, &old.balloons, |a, b| (a.at, a.up) == (b.at, b.up), |n, o| *n = o.clone());
    }

    /// Ticks of the original 60 a second until the chimes fall silent.
    pub fn ringing(&self) -> f64 {
        self.ringing / self.rate.0 as f64
    }

    /// One tick of everything. Returns the health the player lost.
    pub fn step(&mut self, level: &Level, solids: &mut [Solid], p: &mut Player, c: &Controls, events: &mut Vec<Event>) -> i32 {
        let sub = self.rate.0;
        let fine = sub as f64;
        let mut damage = 0;

        let shuts = ANEMONE_CLOSED + p.mods.pick(ANEMONE_OPEN);
        for a in &mut self.anemones {
            let t = (self.tick / sub + a.offset) % ANEMONE_BEAT;
            let open = (ANEMONE_CLOSED..shuts).contains(&t);
            let body = &mut solids[a.solid];
            let around = Rect::new(a.at.x, a.at.y - ANEMONE_HEIGHT, a.tiles as f64 * TILE, ANEMONE_HEIGHT);
            // Never open around a player who is already standing in it: hurt them once instead.
            if open && !body.on && around.overlaps(&p.rect()) {
                if t == ANEMONE_CLOSED && self.tick.is_multiple_of(sub) {
                    damage += hurt(p, HURT_BOUNCE, events);
                }
            } else {
                body.on = open;
            }
            a.frame = match t {
                t if open => 2 + (t / 8 % 2) as u8,
                t if (ANEMONE_CLOSED - ANEMONE_WARN..ANEMONE_CLOSED).contains(&t) => 1,
                _ => 0,
            };
        }

        let shakes = p.mods.pick(SHARD_SHAKE);
        for s in &mut self.shards {
            if s.broken {
                continue;
            }
            let body = p.rect();
            let Some(since) = &mut s.since else {
                let near = (body.centre().x - s.at.x - TILE / 2.0).abs() < s.ahead * TILE;
                let below = body.max.y > s.at.y && body.min.y < s.at.y + (s.floor_below + 1.0) * TILE;
                if near && below {
                    s.since = Some(0);
                    events.push(Event::ShardLoose);
                }
                continue;
            };
            *since += 1;
            if *since <= shakes * sub {
                s.shake = if since.div_ceil(sub) % 4 < 2 { 2.0 } else { -2.0 };
                continue;
            }
            // The same fall as one step of `speed` a tick, taken in finer steps.
            let gain = SHARD_GRAVITY / fine;
            let faster = (s.speed + gain).min(SHARD_MAX_FALL);
            s.fallen += (faster + (faster - s.speed) * (fine - 1.0) * 0.5) / fine;
            s.speed = faster;
            let tip = Rect::new(s.at.x + 18.0, s.at.y + s.fallen + 8.0, 28.0, 72.0);
            let hit = tip.overlaps(&body);
            if hit {
                damage += hurt(p, 260.0, events);
            }
            if hit || s.fallen + 80.0 >= s.floor_below * TILE {
                s.broken = true;
                events.push(Event::Shatter(s.at + V2::new(TILE / 2.0, s.fallen + 60.0)));
            }
        }

        for (w, area, since) in &mut self.winds {
            *since += 1;
            if !area.overlaps(&p.rect()) {
                *since = WIND_REFRESH * sub;
                continue;
            }
            if *since < WIND_REFRESH * sub {
                continue;
            }
            *since = 0;
            let (source, stat, mul) = match w.blow {
                Blow::Up => (Source::WindUp, Stat::Gravity, w.strength),
                Blow::Right | Blow::Left => {
                    let with = if w.blow == Blow::Right { c.x } else { -c.x };
                    if with.abs() <= 0.1 {
                        continue;
                    }
                    (Source::WindRun, Stat::MaxRunSpeed, if with > 0.0 { w.strength } else { AGAINST_WIND })
                }
            };
            p.mods.apply(StatMod::new(source, stat, Change::Mul(mul), WIND_LINGERS));
        }

        for s in &mut self.springs {
            s.cooldown = s.cooldown.saturating_sub(1);
            let pad = Rect::new(s.at.x + 6.0, s.at.y - 26.0, 52.0, 26.0);
            if s.cooldown > 8 * sub || p.body.vel.y < -40.0 || !pad.overlaps(&p.rect()) {
                continue;
            }
            // Enough to rise that many tiles without holding jump. Holding it goes further.
            p.body.vel.y = -(2.0 * GRAVITY * LOW_JUMP_GRAVITY * s.height * TILE).sqrt();
            p.end_run();
            s.cooldown = 16 * sub;
            events.push(Event::Spring);
        }

        let (holds, gone) = (p.mods.pick(CRUMBLE_HOLD), p.mods.pick(CRUMBLE_GONE));
        for k in &mut self.crumbles {
            let body = p.rect();
            let wide = k.tiles as f64 * TILE;
            let Some(since) = &mut k.since else {
                let top = Rect::new(k.at.x, k.at.y - 6.0, wide, 6.0);
                let under = Rect::new(k.at.x, k.at.y + CRUMBLE_HEIGHT, wide, 24.0);
                let standing = p.body.on_floor && top.overlaps(&body);
                let hanging = !p.body.on_floor && p.body.vel == V2::ZERO && under.overlaps(&body);
                if standing || hanging {
                    k.since = Some(0);
                    events.push(Event::Crumble);
                }
                continue;
            };
            *since += 1;
            let t = *since as f64 / fine;
            if *since <= holds * sub {
                let shake = t / holds as f64 * 4.0;
                k.offset.x = if since.div_ceil(sub) % 4 < 2 { shake } else { -shake };
                continue;
            }
            solids[k.solid].on = false;
            let falling = t - holds as f64;
            if falling < gone as f64 {
                k.offset = V2::new(0.0, 0.32 * falling * falling);
                k.alpha = (1.0 - falling / 40.0).clamp(0.0, 1.0);
                continue;
            }
            // Come back once nobody is in the way, so no one can be stranded.
            if !Rect::new(k.at.x, k.at.y, wide, CRUMBLE_HEIGHT).grow(2.0).overlaps(&body) {
                solids[k.solid].on = true;
                (k.since, k.offset, k.alpha) = (None, V2::ZERO, 1.0);
            }
        }

        self.ring(solids, p, events);
        self.tear(solids, p, events);
        self.foresee(p, c);
        if p.launched() && p.mods.stat(Stat::Daring, 0.0) > 0.0 {
            let body = p.rect().grow(DARING);
            if solids.iter().any(|s| s.on && s.hazard && s.rect.overlaps(&body)) || near_pool(level, &body) {
                p.dare(events);
            }
        }

        self.tick += 1;
        damage
    }

    /// Bells and chimes. Any touch will do: head, horn, side or hooves.
    fn ring(&mut self, solids: &mut [Solid], p: &Player, events: &mut Vec<Event>) {
        if self.bells.is_empty() {
            return;
        }
        let body = p.rect();
        self.ringing -= 1.0;
        for b in &mut self.bells {
            b.since += 1;
            let around = Rect { min: b.at - V2::splat(5.0), max: b.at + V2::new(TILE + 5.0, TILE + 24.0) };
            let touching = around.overlaps(&body);
            if touching {
                self.ringing = p.mods.pick(RING) * self.rate.0 as f64 * p.mods.stat(Stat::RingTime, 1.0);
                if !b.touched {
                    b.since = 0;
                    events.push(Event::Ring(b.at + V2::splat(TILE / 2.0)));
                }
            }
            b.touched = touching;
        }
        let ringing = self.ringing > 0.0;
        for c in &mut self.chimes {
            let solid = &mut solids[c.solid];
            // Never turn solid around someone: wait until they are clear.
            c.there = ringing && (c.there || !solid.rect.grow(2.0).overlaps(&body));
            solid.on = c.there;
        }
    }

    /// Paper gives way to somebody fast enough, just before it would have stopped them.
    fn tear(&mut self, solids: &mut [Solid], p: &mut Player, events: &mut Vec<Event>) {
        let (body, v) = (p.rect(), p.going());
        let next = body.join(&body.shift(v * self.rate.dt() * 1.5)).grow(2.0);
        for (i, sheet) in self.papers.iter_mut().enumerate() {
            let into = sheet.hit(v);
            // Moving away from it, or along it, is not coming at it.
            let toward = if sheet.flat { v.y > 0.0 && body.max.y <= sheet.rect.centre().y } else { v.x * (sheet.rect.centre().x - body.centre().x) > 0.0 };
            if sheet.torn || !toward || !next.overlaps(&sheet.rect) {
                continue;
            }
            if into >= sheet.speed - 1.0 || sheet.rips >= PAPER_HOLDS {
                sheet.torn = true;
                solids[sheet.solid].on = false;
                p.reset_blink();
                events.push(Event::Tear(i));
            } else if p.hold == Hold::Free && into > PAPER_FEELS {
                // Thrown back, and there is a rip in it.
                sheet.rips += 1;
                let back = (into * 0.7).clamp(PAPER_LEAST, PAPER_MOST);
                p.fling(if sheet.flat { V2::new(v.x, -back) } else { V2::new(-v.x.signum() * back, v.y.min(-PAPER_LEAST)) });
                events.push(Event::Rip(i));
            }
        }
    }

    /// Whether a lantern or a cannon would take hold if the unicorn went on like this for a moment, so that a
    /// press now is meant for them.
    fn foresee(&self, p: &mut Player, c: &Controls) {
        p.about_to_be_caught = p.hold == Hold::Free && !(self.lanterns.is_empty() && self.cannons.is_empty()) && {
            let ahead = p.body.vel * CAUGHT_SOON;
            let horn = p.body.pos + HANGS_BY;
            let body = p.rect().join(&p.rect().shift(ahead));
            self.lanterns.iter().any(|l| {
                let from = horn + ahead - l.at;
                l.waiting && !c.down && !p.body.on_floor && from.y > 0.0 && from.length() < l.ring && from.dot(p.body.vel) > -p.body.vel.length() * from.length() * 0.2
            }) || self.cannons.iter().any(|k| k.waiting && within(k.what.at, CANNON_RADIUS, &body))
        };
    }

    /// Lanterns, cannons and balloons, which act on where the unicorn has just got to.
    fn catch(&mut self, p: &mut Player, c: &Controls, events: &mut Vec<Event>) {
        let (body, dt) = (p.rect(), self.rate.dt());
        // The horn reaches a little above the body, and nothing is too fast to catch a balloon.
        let sweep = |v: V2| {
            let reach = Rect { min: body.min - V2::new(0.0, 14.0), max: body.max };
            reach.join(&reach.shift(-v * dt))
        };
        let mut reach = sweep(p.body.vel);
        for b in &mut self.balloons {
            let near = within(b.at, BALLOON_RADIUS, &reach);
            if b.away > 1 || b.away == 1 && !near {
                b.away -= 1;
            } else if b.away == 0 && near && c.kick && p.hold == Hold::Free {
                b.away = BALLOON_AWAY * self.rate.0;
                // A stab goes half as high again as a horn that was already out.
                let up = if p.stabs() { b.up * STAB } else { b.up };
                p.toss(rising(up));
                reach = sweep(p.body.vel);
                events.push(Event::Pop(b.at));
            }
        }
        for l in &mut self.lanterns {
            // It catches where the unicorn passes closest, for there it is already going round: the way it flies
            // does not change at all. Whoever flies almost straight at it is caught just short.
            let from = p.body.pos + HANGS_BY - l.at;
            let far = from.length();
            let closing = -from.dot(p.body.vel) / far.max(1.0);
            let square = l.closing > 0.0 && closing <= 0.0 || closing > 0.0 && far < l.ring.min(RING_CLOSE);
            // Somebody falling past was closest while still above it, and is caught on coming level.
            let was = from.y - p.body.vel.y * dt;
            let square = square || closing <= 0.0 && was <= -LEVEL_WITH && from.y > -LEVEL_WITH;
            // Whoever passes right by a trapeze is caught once the rope is tight. On next to none there is no swinging.
            let square = if l.gold { square } else { far > RING_CLOSE * 0.9 && (square || closing <= 0.0) };
            l.closing = closing;
            l.waiting |= far > l.ring + RING_LEAVE && p.swing().is_none();
            // Holding down flies past.
            if square && far <= l.ring && l.waiting && p.hold == Hold::Free && !p.body.on_floor && from.y > -LEVEL_WITH && !c.down {
                l.waiting = false;
                p.hook(l.at, l.gold, events);
            }
        }
        for k in &mut self.cannons {
            let near = within(k.what.at, CANNON_RADIUS, &body);
            k.waiting |= !near;
            if near && k.waiting && p.hold == Hold::Free {
                k.waiting = false;
                p.load(k.what, events);
            }
        }
    }

    /// Pick-ups touched after moving.
    pub fn collect(&mut self, p: &mut Player, c: &Controls, events: &mut Vec<Event>) {
        self.catch(p, c, events);
        let body = p.rect();
        for s in &mut self.sparkles {
            if s.away > 0 {
                s.away -= 1;
            } else if within(s.at, SPARKLE_RADIUS, &body) {
                p.reset_blink();
                s.away = SPARKLE_AWAY * self.rate.0;
                events.push(Event::PickUp);
            }
        }
        for b in &mut self.boosts {
            if !b.taken && within(b.at, BOOST_RADIUS, &body) {
                b.taken = true;
                p.mods.apply(StatMod::new(Source::Boost, Stat::MaxRunSpeed, Change::Mul(BOOST_SPEED), BOOST_SECONDS));
                events.push(Event::PickUp);
            }
        }
    }
}
