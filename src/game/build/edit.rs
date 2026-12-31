//! What the builder's tools do to a plan. None of it knows about the mouse or the screen.

use super::plan::{Kind, LEFT, Plan, RIGHT, Thing, Tile};
use crate::sim::level::{Material, Slope};
use std::collections::{BTreeMap, BTreeSet};

/// The tiles from one to another, in a line without gaps.
pub fn between(from: (i32, i32), to: (i32, i32)) -> impl Iterator<Item = (i32, i32)> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let n = dx.abs().max(dy.abs());
    (0..=n).map(move |i| {
        let at = |a: i32, d: i32| a + (d as f64 * i as f64 / n.max(1) as f64).round() as i32;
        (at(from.0, dx), at(from.1, dy))
    })
}

/// A square of tiles round one, this many across.
pub fn blot((x, y): (i32, i32), across: i32) -> (i32, i32, i32, i32) {
    let back = (across - 1) / 2;
    (x - back, y - back, across, across)
}

/// The rectangle with these two tiles in its corners.
pub fn span(a: (i32, i32), b: (i32, i32)) -> (i32, i32, i32, i32) {
    (a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs() + 1, (a.1 - b.1).abs() + 1)
}

/// Lays land along a line drawn by hand: for each column, the row its surface is to be in. `base` is how the level was
/// before the stroke began, so that the line can be drawn over itself.
///
/// Under the line the ground is filled in down to whatever is there already, or to the bottom. Over it, land that the
/// line has been drawn through is taken away. A step of one tile turns into a slope: a gentle one if there is room.
pub fn sculpt(p: &mut Plan, base: &Plan, line: &BTreeMap<i32, i32>, material: Material, smooth: bool) {
    let (ground, h) = (Tile::flat(material), p.size().1);
    for (&x, &y) in line {
        for j in 0..h {
            p.set(x, j, base.tile(x, j));
        }
        if !base.tile(x, y).is_air() {
            for j in (0..y).rev().take_while(|j| !base.tile(x, *j).is_air()) {
                p.set(x, j, Tile::AIR);
            }
        }
        for j in y.max(0)..h {
            let was = base.tile(x, j);
            if !was.is_air() && was.slope().is_none() {
                break;
            }
            p.set(x, j, ground);
        }
    }
    if !smooth {
        return;
    }
    let sloped = |s| Tile::new(material, Some(s));
    let mut skip = None;
    for (&x, &y) in line {
        if skip == Some(x) {
            continue;
        }
        // Ground that was there before counts as the start of the line, so that a stroke joins on to it.
        let from = line.get(&(x - 1)).copied().or_else(|| [y + 1, y - 1].into_iter().find(|r| base.is_floor(x - 1, *r)));
        let wide = line.get(&(x + 1)) == Some(&y);
        let (row, [steep, first, second]) = match from {
            Some(f) if f == y + 1 => (y, [Slope::Up45, Slope::Up26A, Slope::Up26B]),
            Some(f) if f == y - 1 => (y - 1, [Slope::Down45, Slope::Down26A, Slope::Down26B]),
            _ => continue,
        };
        if wide {
            p.set(x, row, sloped(first));
            p.set(x + 1, row, sloped(second));
            skip = Some(x + 1);
        } else {
            p.set(x, row, sloped(steep));
        }
    }
}

/// The tiles of a rectangle, those that are in the level.
pub fn squares(p: &Plan, (x, y, w, h): (i32, i32, i32, i32)) -> impl Iterator<Item = (i32, i32)> + use<> {
    let (wide, high) = p.size();
    (y.max(0)..(y + h).min(high)).flat_map(move |j| (x.max(0)..(x + w).min(wide)).map(move |i| (i, j)))
}

/// Whether ground of this kind can have small ramps put to its steps by [`ease`].
pub fn takes_ramps(m: Material) -> bool {
    matches!(m, Material::Rock | Material::Wood | Material::Bedrock)
}

/// A slope up one row: its first column, the row, how many columns it has, and whether it rises to the right.
#[derive(Clone, Copy)]
struct Rise {
    x: i32,
    y: i32,
    wide: i32,
    rises: bool,
}

impl Rise {
    /// The one that has a part in this tile, if it is whole.
    fn at(p: &Plan, x: i32, y: i32) -> Option<Self> {
        let is = |x: i32, s: Slope| p.tile(x, y).slope() == Some(s);
        let (x, wide, rises) = match p.tile(x, y).slope()? {
            Slope::Up45 => (x, 1, true),
            Slope::Down45 => (x, 1, false),
            Slope::Up26A if is(x + 1, Slope::Up26B) => (x, 2, true),
            Slope::Up26B if is(x - 1, Slope::Up26A) => (x - 1, 2, true),
            Slope::Down26A if is(x + 1, Slope::Down26B) => (x, 2, false),
            Slope::Down26B if is(x - 1, Slope::Down26A) => (x - 1, 2, false),
            _ => return None,
        };
        Some(Self { x, y, wide, rises })
    }

    fn columns(self) -> std::ops::Range<i32> {
        self.x..self.x + self.wide
    }

    /// Whether it leads up a step and no further. One that goes on was drawn as a hill or a ramp.
    fn is_small(self, p: &Plan) -> bool {
        p.is_floor(self.high(), self.y) && p.tile(self.low(), self.y + 1).slope().is_none()
    }

    /// The columns beside it, on the step and at its foot.
    fn high(self) -> i32 {
        if self.rises { self.x + self.wide } else { self.x - 1 }
    }

    fn low(self) -> i32 {
        if self.rises { self.x - 1 } else { self.x + self.wide }
    }
}

/// Draws tiles of ground over a level, with small ramps to the steps of one tile that makes: gentle ones if there is
/// room, steep ones if not. They go in front of the step, so what was drawn stays whole.
///
/// Ground is drawn a block at a time, so a ramp that is there already may have a block put in its place or on the step
/// it leads to. Then it goes, and comes back wherever there is a step now. A block on a hill may break a slope of it in
/// half as well, and then that half is made good.
pub fn ease(base: &Plan, drawn: &BTreeSet<(i32, i32)>, material: Material) -> Plan {
    let mut p = base.clone();
    for &(x, y) in drawn {
        p.set(x, y, Tile::flat(material));
    }
    // Where a ramp could be: the tile in front of the step, and whether it would rise to the right.
    let mut steps: BTreeMap<(i32, i32, bool), Material> = BTreeMap::new();
    let mut broken: BTreeSet<(i32, i32)> = BTreeSet::new();
    for &(x, y) in drawn {
        for (i, j) in (y..=y + 1).flat_map(|j| (x - 2..=x + 2).map(move |i| (i, j))) {
            let Some(s) = Rise::at(base, i, j) else { continue };
            let whole = s.columns().all(|i| p.tile(i, j) == base.tile(i, j));
            let faced = !p.tile(s.low(), j).is_air() && base.tile(s.low(), j).is_air();
            if whole && (!s.is_small(base) || p.is_floor(s.high(), j) && !faced) {
                continue;
            }
            for i in s.columns().filter(|i| !drawn.contains(&(*i, j))) {
                p.set(i, j, Tile::AIR);
                if !s.is_small(base) {
                    broken.insert((i, j));
                }
            }
            let front = if s.rises { s.high() - 1 } else { s.high() + 1 };
            steps.insert((front, j, s.rises), base.tile(s.x, j).material().unwrap_or(material));
        }
    }
    for &(x, y) in drawn {
        // It may be the step, or the ground in front of one. In a long stroke most tiles are neither.
        for (x, y, rises) in [(x - 1, y, true), (x + 1, y, false), (x, y - 1, true), (x, y - 1, false)] {
            if p.tile(x, y).is_air() && p.is_floor(if rises { x + 1 } else { x - 1 }, y) {
                steps.insert((x, y, rises), material);
            }
        }
    }
    let flat = |x: i32, y: i32| p.tile(x, y).slope().is_none() && p.tile(x, y).material().is_some_and(|m| m != Material::Pool);
    let room = |x: i32, y: i32| p.is_floor(x, y + 1) && p.tile(x, y - 1).is_air() && !in_use(&p, x, y);
    let mut ramps = Vec::new();
    for (&(x, y, rises), &m) in &steps {
        let up = if rises { 1 } else { -1 };
        // The horn does not stick to rubber, and what runs into it is to be thrown back.
        if y < 1 || !p.is_floor(x + up, y) || matches!(p.tile(x + up, y).material(), Some(Material::Rubber | Material::Cloud)) {
            continue;
        }
        let long = (0..4).take_while(|k| room(x - up * k, y)).count() as i32;
        // A step that faces this one may want as much.
        let faced = long < 4 && flat(x - up * long, y);
        // Two tiles make a gentle one, and one a steep one.
        let wide = (if faced { long / 2 } else { long }).min(2);
        if wide > 0 {
            ramps.push(((x, y), (x - up * (wide - 1), y), m, !rises));
        }
    }
    for (from, to, m, falls) in ramps {
        ramp(&mut p, from, to, m, falls);
    }
    for (x, y) in broken.into_iter().filter(|(x, y)| !drawn.contains(&(*x, *y))) {
        let there = |x: i32, y: i32| !p.tile(x, y).is_air();
        let was = base.tile(x, y);
        if there(x, y) {
            continue;
        }
        if there(x - 1, y) && there(x + 1, y) {
            // Between the block and the rest of the hill, where there would be a hole.
            p.set(x, y, was.plain());
        } else if !there(x, y + 1) {
            // It hangs in the air, and there would be nothing left of it.
            p.set(x, y, was);
        }
    }
    p
}

/// Whether something is in a tile that would be buried by ground nobody has drawn there.
fn in_use(p: &Plan, x: i32, y: i32) -> bool {
    let square = (x as f64 + 0.05, y as f64 + 0.05, 0.9, 0.9);
    let goal = (p.goal.0 - 1..=p.goal.0 + 1).contains(&x) && (p.goal.1 - 2..p.goal.1).contains(&y);
    (x, y + 1) == p.spawn || goal || p.things.iter().any(|t| !matches!(t.kind, Kind::Wind | Kind::Prop) && t.meets(square))
}

/// A slope from one tile to another, solid underneath down to its foot. How far across and how far up says how steep.
/// `falls` is which way it goes if they are level with each other.
pub fn ramp(p: &mut Plan, from: (i32, i32), to: (i32, i32), material: Material, falls: bool) {
    let (left, right) = if from.0 <= to.0 { (from, to) } else { (to, from) };
    let (wide, rise) = (right.0 - left.0 + 1, left.1 - right.1);
    let up = if rise == 0 { !falls } else { rise > 0 };
    let gentle = wide >= 2 && (rise.abs() + 1) * 4 <= wide * 3;
    let (across, n) = if gentle { (2, wide / 2) } else { (1, wide) };
    let kinds: &[Slope] = match (up, gentle) {
        (true, true) => &[Slope::Up26A, Slope::Up26B],
        (true, false) => &[Slope::Up45],
        (false, true) => &[Slope::Down26A, Slope::Down26B],
        (false, false) => &[Slope::Down45],
    };
    let foot = if up { left.1 } else { left.1 + n - 1 };
    for i in 0..n {
        let row = if up { left.1 - i } else { left.1 + i };
        for (k, s) in kinds.iter().enumerate() {
            let x = left.0 + i * across + k as i32;
            p.set(x, row, Tile::new(material, Some(*s)));
            p.fill((x, row + 1, 1, foot - row), Tile::flat(material));
        }
    }
}

/// How much open air may be filled in at once. More than that is the sky, and nobody means to fill that.
pub const SKY: usize = 4000;

/// Turns everything of a kind that hangs together into something else. Returns whether it did: not if there was
/// nothing to change, or it was the sky.
pub fn bucket(p: &mut Plan, at: (i32, i32), t: Tile) -> bool {
    let old = p.tile(at.0, at.1);
    if !p.has(at.0, at.1) || old == t || old.slope().is_some() {
        return false;
    }
    let was = p.clone();
    let (mut todo, mut n) = (vec![at], 0);
    while let Some((x, y)) = todo.pop() {
        if !p.has(x, y) || p.tile(x, y) != old {
            continue;
        }
        p.set(x, y, t);
        n += 1;
        if old.is_air() && n > SKY {
            *p = was;
            return false;
        }
        todo.extend([(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]);
    }
    true
}

/// Takes away the tiles of a square, and what is there besides. Half of a gentle slope takes the other half along.
pub fn erase(p: &mut Plan, (x, y, w, h): (i32, i32, i32, i32), tiles_only: bool) -> bool {
    let mut changed = false;
    for j in y..y + h {
        for i in x..x + w {
            let other = match p.tile(i, j).slope() {
                Some(Slope::Up26A | Slope::Down26A) => i + 1,
                Some(Slope::Up26B | Slope::Down26B) => i - 1,
                _ => i,
            };
            if other != i && matches!(p.tile(other, j).slope(), Some(Slope::Up26A | Slope::Up26B | Slope::Down26A | Slope::Down26B)) {
                changed |= p.set(other, j, Tile::AIR);
            }
            changed |= p.set(i, j, Tile::AIR);
        }
    }
    if !tiles_only {
        let square = (x as f64 + 0.05, y as f64 + 0.05, w as f64 - 0.1, h as f64 - 0.1);
        let n = p.things.len();
        // A wind is as big as a room. It goes when its own middle is rubbed out.
        p.things.retain(|t| {
            let (l, top, tw, th) = t.area();
            if t.kind == Kind::Wind { !(square.0 < l + tw / 2.0 + 0.5 && square.0 + square.2 > l + tw / 2.0 - 0.5 && square.1 < top + th / 2.0 + 0.5 && square.1 + square.3 > top + th / 2.0 - 0.5) } else { !t.meets(square) }
        });
        changed |= p.things.len() != n;
    }
    changed
}

/// A piece of a level, to put down somewhere else.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub w: i32,
    pub h: i32,
    tiles: Vec<Tile>,
    /// Placed from the corner of the piece.
    pub things: Vec<Thing>,
}

impl Clip {
    /// The tiles of a rectangle, and the things that have their middle in it.
    pub fn of(p: &Plan, (x, y, w, h): (i32, i32, i32, i32)) -> Self {
        let tiles = (0..w * h).map(|i| p.tile(x + i % w, y + i / w)).collect();
        let things = p.things.iter().filter(|t| inside(t, (x, y, w, h)));
        let things = things.map(|t| Thing { x: t.x - x as f64, y: t.y - y as f64, ..t.clone() }).collect();
        Self { w, h, tiles, things }
    }

    pub fn is_empty(&self) -> bool {
        self.things.is_empty() && self.tiles.iter().all(|t| t.is_air())
    }

    pub fn tile(&self, x: i32, y: i32) -> Tile {
        self.tiles[(y * self.w + x) as usize]
    }

    /// Puts it down with its corner here. Its air covers nothing up.
    pub fn put(&self, p: &mut Plan, x: i32, y: i32) {
        for j in 0..self.h {
            for i in 0..self.w {
                let t = self.tile(i, j);
                if !t.is_air() {
                    p.set(x + i, y + j, t);
                }
            }
        }
        p.things.extend(self.things.iter().map(|t| Thing { x: t.x + x as f64, y: t.y + y as f64, ..t.clone() }));
    }

    pub fn mirrored(&self) -> Self {
        let tiles = (0..self.w * self.h).map(|i| self.tile(self.w - 1 - i % self.w, i / self.w).mirrored()).collect();
        let things = self.things.iter().map(|t| {
            let (left, _, wide, _) = t.area();
            let x = self.w as f64 - left - wide + (t.x - left);
            turned(&Thing { x, ..t.clone() })
        });
        Self { tiles, things: things.collect(), ..*self }
    }
}

/// Takes a rectangle out, things and all.
pub fn lift(p: &mut Plan, at: (i32, i32, i32, i32)) -> Clip {
    let clip = Clip::of(p, at);
    p.fill(at, Tile::AIR);
    p.things.retain(|t| !inside(t, at));
    clip
}

fn inside(t: &Thing, (x, y, w, h): (i32, i32, i32, i32)) -> bool {
    let (l, top, tw, th) = t.area();
    let (mx, my) = (l + tw / 2.0, top + th / 2.0);
    mx >= x as f64 && mx < (x + w) as f64 && my >= y as f64 && my < (y + h) as f64
}

/// A thing facing the other way.
fn turned(t: &Thing) -> Thing {
    let mut t = t.clone();
    match t.kind {
        Kind::Wind | Kind::Arrow => {
            t.way = match t.way {
                RIGHT => LEFT,
                LEFT => RIGHT,
                w => w,
            }
        }
        Kind::Cannon => t.n = (180.0 - t.n).rem_euclid(360.0),
        Kind::Prop => t.gold = !t.gold,
        Kind::Kicker => t.way = if t.way == LEFT { RIGHT } else { LEFT },
        Kind::Dark if t.way != super::plan::UP => t.way = if t.way == LEFT { RIGHT } else { LEFT },
        // Its area is in the right place, and now its first end is at the other side of that.
        Kind::Wire => (t.x, t.n) = (t.x + t.n, -t.n),
        _ => {}
    }
    t
}

/// What the turn key does to a thing: the next way it can be.
pub fn turn(t: &mut Thing, back: bool) {
    let step = |v: u8, n: u8| if back { (v + n - 1) % n } else { (v + 1) % n };
    match t.kind {
        Kind::Wind => {
            t.way = step(t.way, 3);
            t.n = usual_wind(t.way);
        }
        Kind::Arrow => t.way = step(t.way, 3),
        Kind::Cannon => t.n = (t.n + if back { -15.0 } else { 15.0 }).rem_euclid(360.0),
        Kind::Swing => t.gold = !t.gold,
        Kind::Paper => (t.w, t.h) = (t.h, t.w),
        Kind::Prop => t.gold = !t.gold,
        Kind::Kicker | Kind::Wink => t.way = step(t.way, 2),
        Kind::Dark => t.way = step(t.way, 3),
        // End for end, which matters to a gold one.
        Kind::Wire => (t.x, t.y, t.n, t.m) = (t.x + t.n, t.y + t.m, -t.n, -t.m),
        Kind::Anemone => t.n = (t.n + if back { -20.0 } else { 20.0 }).rem_euclid(170.0),
        _ => {}
    }
}

/// How strongly wind usually blows: sideways it is the share of a run it makes one, and upwards what is left of gravity.
pub fn usual_wind(way: u8) -> f64 {
    if way == super::plan::UP { -0.35 } else { 1.6 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROCK: Material = Material::Rock;

    fn line(from: i32, rows: &[i32]) -> BTreeMap<i32, i32> {
        rows.iter().enumerate().map(|(i, y)| (from + i as i32, *y)).collect()
    }

    fn slopes(p: &Plan, y: i32) -> Vec<(i32, Slope)> {
        (0..p.size().0).filter_map(|x| Some((x, p.tile(x, y).slope()?))).collect()
    }

    #[test]
    fn a_line_drawn_by_hand_turns_into_hills() {
        let base = Plan::blank(60, 24);
        let mut p = base.clone();
        // Level, a gentle rise, a steep one, level, and gently down again.
        sculpt(&mut p, &base, &line(10, &[15, 15, 14, 14, 13, 12, 12, 13, 13]), ROCK, true);
        assert_eq!(slopes(&p, 14), [(12, Slope::Up26A), (13, Slope::Up26B)]);
        assert_eq!(slopes(&p, 13), [(14, Slope::Up45)]);
        assert_eq!(slopes(&p, 12), [(15, Slope::Up26A), (16, Slope::Up26B), (17, Slope::Down26A), (18, Slope::Down26B)]);
        assert!((10..19).all(|x| (16..24).all(|y| p.tile(x, y) == Tile::flat(ROCK))), "solid down to the bottom");
        assert!((10..19).all(|x| (0..11).all(|y| p.tile(x, y).is_air())));
    }

    #[test]
    fn a_line_can_be_drawn_over_itself_and_lowers_hills_too() {
        let mut base = Plan::blank(60, 24);
        base.fill((0, 10, 60, 14), Tile::flat(Material::Wood));
        let mut p = base.clone();
        sculpt(&mut p, &base, &line(20, &[6, 6, 6]), ROCK, false);
        assert_eq!(p.tile(21, 6), Tile::flat(ROCK));
        assert_eq!(p.tile(21, 10), Tile::flat(Material::Wood), "what was there stays");
        sculpt(&mut p, &base, &line(20, &[14, 14, 14]), ROCK, false);
        assert!(p.tile(21, 6).is_air() && p.tile(21, 13).is_air(), "dug out");
        assert_eq!(p.tile(21, 14), Tile::flat(Material::Wood));
    }

    #[test]
    fn a_stroke_joins_on_to_the_ground_beside_it() {
        let mut base = Plan::blank(60, 24);
        base.fill((0, 15, 20, 9), Tile::flat(ROCK));
        let mut p = base.clone();
        sculpt(&mut p, &base, &line(20, &[14, 14, 14]), ROCK, true);
        assert_eq!(slopes(&p, 14), [(20, Slope::Up26A), (21, Slope::Up26B)]);
    }

    #[test]
    fn ramps_go_where_they_are_drawn() {
        let blank = Plan::blank(60, 24);
        let drawn = |a, b| {
            let mut p = blank.clone();
            ramp(&mut p, a, b, ROCK, false);
            p
        };
        let steep = drawn((10, 15), (13, 12));
        assert_eq!((0..4).map(|i| steep.tile(10 + i, 15 - i).slope()).collect::<Vec<_>>(), [Some(Slope::Up45); 4]);
        assert!(steep.tile(13, 15) == Tile::flat(ROCK) && steep.tile(13, 16).is_air(), "solid down to its foot");
        assert_eq!(steep, drawn((13, 12), (10, 15)), "either way round");
        let gentle = drawn((10, 12), (17, 15));
        assert_eq!(gentle.tile(10, 12).slope(), Some(Slope::Down26A));
        assert_eq!(gentle.tile(17, 15).slope(), Some(Slope::Down26B));
        assert_eq!(drawn((10, 12), (10, 12)).tile(10, 12).slope(), Some(Slope::Up45));
    }

    /// Draws tiles as one stroke, with small ramps. `T` is a whole block, and slopes are drawn the way they look.
    fn stroke(p: &mut Plan, tiles: &[(i32, i32)]) {
        *p = ease(p, &tiles.iter().copied().collect(), ROCK);
    }

    fn look(p: &Plan, (x, y, w, h): (i32, i32, i32, i32)) -> Vec<String> {
        let letter = |t: Tile| match (t.is_air(), t.slope()) {
            (true, _) => '.',
            (_, None) => 'T',
            (_, Some(Slope::Up45)) => '/',
            (_, Some(Slope::Down45)) => '\\',
            (_, Some(Slope::Up26A)) => 'a',
            (_, Some(Slope::Up26B)) => 'b',
            (_, Some(Slope::Down26A)) => 'c',
            (_, Some(Slope::Down26B)) => 'd',
        };
        (y..y + h).map(|j| (x..x + w).map(|i| letter(p.tile(i, j))).collect()).collect()
    }

    /// Flat ground from row 15 down.
    fn ground() -> Plan {
        let mut p = Plan::blank(60, 24);
        (p.spawn, p.goal) = ((1, 15), (57, 15));
        p.fill((0, 15, 60, 9), Tile::flat(ROCK));
        p
    }

    #[test]
    fn blocks_get_small_ramps_where_there_is_room() {
        let mut p = ground();
        stroke(&mut p, &[(20, 14)]);
        assert_eq!(look(&p, (16, 14, 9, 1)), ["..abTcd.."]);
        // Not where a step faces another, unless both can have one.
        for (gap, row) in [(1, "TT.TT"), (2, "TT\\/TT"), (3, "TT\\./TT"), (4, "TTcdabTT"), (5, "TTcd.abTT")] {
            let mut p = ground();
            stroke(&mut p, &[(20, 14), (21, 14), (22 + gap, 14), (23 + gap, 14)]);
            assert_eq!(look(&p, (20, 14, 4 + gap, 1)), [row], "{gap} apart");
        }
        // Two high is a wall, and so is the end of a ledge.
        let mut p = ground();
        stroke(&mut p, &[(20, 14), (20, 13), (30, 8), (31, 8)]);
        assert_eq!(look(&p, (16, 13, 9, 2)), ["....T....", "....T...."]);
        assert_eq!(look(&p, (28, 7, 6, 3)), ["......", "..TT..", "......"]);
    }

    #[test]
    fn stairs_turn_into_one_slope() {
        let mut p = ground();
        stroke(&mut p, &[(20, 14), (21, 14), (22, 14), (23, 14), (21, 13), (22, 13), (23, 13), (22, 12), (23, 12)]);
        assert_eq!(look(&p, (17, 12, 9, 3)), ["..../TT..", ".../TTT..", ".abTTTT.."]);
        let mut p = ground();
        stroke(&mut p, &[(20, 14), (21, 14), (22, 14), (23, 14), (22, 13), (23, 13)]);
        assert_eq!(look(&p, (17, 13, 8, 2)), ["...abTT.", ".abTTTT."]);
    }

    /// Every block is a click by itself, and the ramps have to keep up.
    #[test]
    fn ramps_move_along_as_blocks_are_added() {
        let mut p = ground();
        stroke(&mut p, &[(20, 14)]);
        stroke(&mut p, &[(21, 14)]);
        assert_eq!(look(&p, (16, 14, 10, 1)), ["..abTTcd.."]);
        stroke(&mut p, &[(23, 14)]);
        assert_eq!(look(&p, (16, 14, 11, 1)), ["..abTT.Tcd."], "over the far half of a ramp");
        stroke(&mut p, &[(22, 14)]);
        assert_eq!(look(&p, (16, 14, 11, 1)), ["..abTTTTcd."]);
        stroke(&mut p, &[(26, 14)]);
        assert_eq!(look(&p, (22, 14, 8, 1)), ["TT\\/Tcd."], "one that faces another makes room");
        // A block on top of a step makes a wall of it on that side, and there is a step on the other.
        stroke(&mut p, &[(20, 13)]);
        assert_eq!(look(&p, (17, 13, 7, 2)), ["...Tcd.", "...TTTT"]);
        // All in one go comes to the same.
        let mut q = ground();
        stroke(&mut q, &[(20, 14), (21, 14), (22, 14), (23, 14), (26, 14), (20, 13)]);
        assert_eq!(p, q);
    }

    /// Halves of a slope that goes on are as much in the way as those of a small ramp, but there is a hill round them.
    #[test]
    fn a_block_on_a_hill_leaves_no_hole_in_it() {
        let hill = |from, to| {
            let mut p = ground();
            ramp(&mut p, from, to, ROCK, false);
            p
        };
        let up = hill((20, 14), (27, 11));
        assert_eq!(look(&up, (19, 11, 10, 4)), [".......ab.", ".....abTT.", "...abTTTT.", ".abTTTTTT."]);
        // On the lower half of a step, and on the upper.
        for (x, row) in [(22, "...TTTTTT."), (23, ".../TTTTT.")] {
            let mut p = up.clone();
            stroke(&mut p, &[(x, 13)]);
            assert_eq!(look(&p, (19, 13, 10, 1)), [row], "a block at {x}");
            assert_eq!(look(&p, (19, 11, 10, 2)), look(&up, (19, 11, 10, 2)), "the rest is as it was");
        }
        let down = hill((20, 11), (27, 14));
        for (x, row) in [(25, ".TTTTTT..."), (24, ".TTTTT\\...")] {
            let mut p = down.clone();
            stroke(&mut p, &[(x, 13)]);
            assert_eq!(look(&p, (19, 13, 10, 1)), [row], "a block at {x}");
        }
        // One that hangs in the air.
        let mut p = ground();
        for (i, s) in [Slope::Up26A, Slope::Up26B].into_iter().enumerate() {
            p.set(20 + i as i32, 8, Tile::new(ROCK, Some(s)));
        }
        p.set(19, 9, Tile::new(ROCK, Some(Slope::Up26B)));
        stroke(&mut p, &[(20, 8)]);
        assert_eq!(look(&p, (19, 8, 3, 1)), [".Tb"]);
    }

    #[test]
    fn other_slopes_and_what_stands_about_are_left_alone() {
        let mut p = ground();
        ramp(&mut p, (20, 14), (23, 13), ROCK, false);
        p.fill((24, 13, 4, 2), Tile::flat(Material::Wood));
        let was = look(&p, (18, 13, 8, 2));
        stroke(&mut p, &[(24, 12)]);
        assert_eq!(look(&p, (18, 13, 8, 2)), was, "a ramp of two steps");
        // Somebody's sign, the start and the goal.
        let mut p = ground();
        p.things.push(Thing::new(Kind::Hint, 21.0, 15.0));
        p.things.push(Thing { w: 8, h: 6, ..Thing::new(Kind::Wind, 28.0, 10.0) });
        stroke(&mut p, &[(20, 14), (30, 14), (2, 14), (54, 14)]);
        assert_eq!(look(&p, (18, 14, 5, 1)), ["abT.."]);
        assert_eq!(look(&p, (28, 14, 5, 1)), ["abTcd"], "wind does not mind");
        assert_eq!(look(&p, (0, 14, 5, 1)), ["..Tcd"]);
        assert_eq!(look(&p, (52, 14, 7, 1)), ["abT\\..."]);
        // Rubber is there to be run into, and a pool is no place for a ramp.
        let mut p = ground();
        p.set(20, 14, Tile::flat(Material::Rubber));
        p.fill((31, 15, 4, 1), Tile::flat(Material::Pool));
        stroke(&mut p, &[(19, 15), (21, 15), (30, 14)]);
        assert_eq!(look(&p, (18, 14, 5, 1)), ["..T.."]);
        assert_eq!(look(&p, (28, 14, 5, 1)), ["abT.."]);
    }

    /// Whatever is drawn, in whatever order: no half ramps, nothing drawn is lost, and nothing far away changes.
    #[test]
    fn small_ramps_are_always_whole() {
        for seed in 0..60u32 {
            let mut dice = seed * 7919 + 3;
            let mut roll = |n: i32| (crate::chance::roll(&mut dice) * n as f32) as i32 % n;
            let mut p = ground();
            for _ in 0..40 {
                let was = p.clone();
                let (x, y) = (8 + roll(40), 9 + roll(6));
                let tiles: Vec<_> = (0..1 + roll(3)).map(|i| (x + i, y)).collect();
                stroke(&mut p, &tiles);
                assert!(tiles.iter().all(|(x, y)| p.tile(*x, *y) == Tile::flat(ROCK)));
                for (i, j) in squares(&p, (0, 0, 60, 24)) {
                    let (old, new) = (was.tile(i, j), p.tile(i, j));
                    if let Some(s) = new.slope() {
                        let other = match s {
                            Slope::Up26A => p.tile(i + 1, j).slope() == Some(Slope::Up26B),
                            Slope::Up26B => p.tile(i - 1, j).slope() == Some(Slope::Up26A),
                            Slope::Down26A => p.tile(i + 1, j).slope() == Some(Slope::Down26B),
                            Slope::Down26B => p.tile(i - 1, j).slope() == Some(Slope::Down26A),
                            _ => true,
                        };
                        assert!(other, "seed {seed}: half a ramp at {i}, {j}");
                        assert!(!p.tile(i, j + 1).is_air(), "seed {seed}: a ramp in the air at {i}, {j}");
                    }
                    if old != new && !tiles.contains(&(i, j)) {
                        assert!((i - x).abs() <= 6 && (j - y).abs() <= 1, "seed {seed}: {i}, {j} is a long way from {x}, {y}");
                        assert!(old.is_air() || old.slope().is_some(), "seed {seed}: ground went at {i}, {j}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_bucket_fills_rooms_and_not_the_sky() {
        let mut p = Plan::blank(200, 40);
        assert!(!bucket(&mut p, (5, 5), Tile::flat(ROCK)));
        assert_eq!(p, Plan::blank(200, 40));
        p.fill((10, 10, 20, 10), Tile::flat(ROCK));
        p.fill((12, 12, 5, 5), Tile::AIR);
        assert!(bucket(&mut p, (13, 13), Tile::flat(Material::Pool)));
        assert_eq!(p.tiles().iter().filter(|t| t.material() == Some(Material::Pool)).count(), 25);
        assert!(bucket(&mut p, (10, 10), Tile::flat(Material::Wood)));
        assert!(p.tile(29, 19).material() == Some(Material::Wood) && p.tile(13, 13).material() == Some(Material::Pool));
    }

    #[test]
    fn a_piece_can_be_lifted_mirrored_and_put_back() {
        let mut p = Plan::blank(60, 24);
        ramp(&mut p, (10, 15), (13, 12), ROCK, false);
        p.things.push(Thing { n: 30.0, ..Thing::new(Kind::Cannon, 10.0, 14.0) });
        p.things.push(Thing { w: 2, ..Thing::new(Kind::Crumble, 10.0, 11.0) });
        p.things.push(Thing::new(Kind::Prop, 13.5, 12.0));
        let was = p.clone();
        let at = (10, 11, 4, 5);
        let clip = lift(&mut p, at);
        assert!(p.tiles().iter().all(|t| t.is_air()) && p.things.is_empty());
        assert_eq!(clip.mirrored().mirrored(), clip);
        let other = clip.mirrored();
        assert_eq!(other.tile(3, 4).slope(), Some(Slope::Down45));
        assert_eq!((other.things[0].x, other.things[0].n, other.things[1].x, other.things[2].x), (3.0, 150.0, 2.0, 0.5));
        clip.put(&mut p, at.0, at.1);
        assert_eq!(p, was);
    }

    #[test]
    fn rubbing_out_half_a_slope_takes_the_other_half() {
        let mut p = Plan::blank(60, 24);
        ramp(&mut p, (10, 15), (11, 15), ROCK, false);
        p.things.push(Thing { w: 8, h: 6, ..Thing::new(Kind::Wind, 8.0, 10.0) });
        p.things.push(Thing::new(Kind::Bell, 11.0, 15.0));
        assert!(erase(&mut p, (11, 15, 1, 1), false));
        assert!(p.tiles().iter().all(|t| t.is_air()));
        assert_eq!(p.things.len(), 1, "the bell has gone, and the wind is still blowing");
        assert!(erase(&mut p, (12, 13, 1, 1), false) && p.things.is_empty());
    }
}
