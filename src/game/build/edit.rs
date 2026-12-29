//! What the builder's tools do to a plan. None of it knows about the mouse or the screen.

use super::plan::{Kind, LEFT, Plan, RIGHT, Thing, Tile};
use crate::sim::level::{Material, Slope};
use std::collections::BTreeMap;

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
