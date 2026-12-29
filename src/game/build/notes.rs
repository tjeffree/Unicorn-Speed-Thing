//! Things in a plan that are probably not meant: a sign in mid-air, a bell with nothing to ring for. They are only
//! pointed out. A level with all of them can still be played.

use super::plan::{Kind, Plan, Sits, Thing};
use crate::sim::level::Material;

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// Where, in tiles.
    pub at: (f64, f64),
    pub says: &'static str,
}

fn wrong(p: &Plan, t: &Thing) -> Option<&'static str> {
    let (l, top, w, h) = t.area();
    let tiles = || (top.floor() as i32..(top + h).ceil() as i32).flat_map(|y| (l.floor() as i32..(l + w).ceil() as i32).map(move |x| (x, y)));
    let buried = || tiles().any(|(x, y)| !p.tile(x, y).is_air());
    match t.kind.nature().sits {
        Sits::OnFloor => {
            let foot = t.y as i32;
            let columns = if t.kind == Kind::Prop { t.x.floor() as i32..t.x.floor() as i32 + 1 } else { t.x as i32..t.x as i32 + t.w };
            // Scenery may stand on a slope.
            let stands = |x: i32| if t.kind == Kind::Prop { !p.tile(x, foot).is_air() } else { p.is_floor(x, foot) };
            if foot >= p.size().1 || !columns.clone().all(stands) {
                return Some(if columns.clone().any(|x| p.tile(x, foot).is_air()) { "It has nothing to stand on." } else { "It wants flat ground." });
            }
            None
        }
        _ if t.kind == Kind::Shard => {
            let (x, y) = (t.x as i32, t.y as i32);
            if p.tile(x, y - 1).is_air() {
                Some("It has no ceiling to hang from.")
            } else if !p.tile(x, y).is_air() {
                Some("It is inside the ground.")
            } else {
                None
            }
        }
        Sits::Over if t.kind == Kind::Wind => None,
        _ if t.kind == Kind::Eye => None,
        Sits::Anywhere => {
            let (mx, my) = ((l + w / 2.0).floor() as i32, (top + h / 2.0).floor() as i32);
            (!p.tile(mx, my).is_air()).then_some("It is inside the ground.")
        }
        _ => buried().then_some("It is inside the ground."),
    }
}

pub fn notes(p: &Plan) -> Vec<Note> {
    let mut out: Vec<Note> = p
        .things
        .iter()
        .filter_map(|t| {
            let (l, top, w, _) = t.area();
            Some(Note { at: (l + w / 2.0, top), says: wrong(p, t)? })
        })
        .collect();
    let ((sx, sy), (gx, gy)) = (p.spawn, p.goal);
    if !p.tile(sx, sy - 1).is_air() {
        out.push(Note { at: (sx as f64 + 0.5, sy as f64 - 1.0), says: "The start is inside the ground." });
    }
    let ground = |x: i32, y: i32| !p.tile(x, y).is_air();
    if (gx..=gx + 1).any(|x| (gy - 2..gy).all(|y| ground(x, y))) {
        out.push(Note { at: (gx as f64 + 0.5, gy as f64 - 1.8), says: "The goal is inside the ground." });
    }
    // Falling is only a start if there is something to fall on to.
    if !(sy..p.size().1).any(|y| ground(sx, y)) {
        out.push(Note { at: (sx as f64 + 0.5, sy as f64 - 1.0), says: "There is nothing under the start." });
    } else if (sy..p.size().1).find(|y| ground(sx, *y)).is_some_and(|y| p.tile(sx, y).material() == Some(Material::Pool)) {
        out.push(Note { at: (sx as f64 + 0.5, sy as f64 - 1.0), says: "The start is over a toxic pool." });
    }
    let has = |k: Kind| p.things.iter().find(|t| t.kind == k);
    if let (Some(t), None) | (None, Some(t)) = (has(Kind::Bell), has(Kind::Chime)) {
        let says = if t.kind == Kind::Bell { "A bell needs chimes to ring for." } else { "Chimes need a bell to ring them." };
        out.push(Note { at: (t.x + 0.5, t.y), says });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::plan::Tile;
    use super::*;

    #[test]
    fn a_fresh_level_has_nothing_wrong_and_slips_are_pointed_out() {
        let mut p = Plan::fresh();
        assert_eq!(notes(&p), []);
        let mut slip = |t: Thing| {
            p.things = vec![t];
            notes(&p).into_iter().map(|n| n.says).collect::<Vec<_>>()
        };
        assert_eq!(slip(Thing::new(Kind::Spring, 10.0, 19.0)), Vec::<&str>::new());
        assert_eq!(slip(Thing::new(Kind::Spring, 10.0, 12.0)), ["It has nothing to stand on."]);
        assert_eq!(slip(Thing { w: 4, ..Thing::new(Kind::Bramble, 12.0, 19.0) }), ["It has nothing to stand on."], "half of it is over the edge");
        assert_eq!(slip(Thing::new(Kind::Shard, 10.0, 5.0)), ["It has no ceiling to hang from."]);
        assert_eq!(slip(Thing::new(Kind::Bell, 10.0, 15.0)), ["A bell needs chimes to ring for."]);
        assert_eq!(slip(Thing::new(Kind::Sparkle, 10.0, 21.0)), ["It is inside the ground."]);
        p.things.clear();
        p.spawn = (30, 10);
        assert_eq!(notes(&p)[0].says, "There is nothing under the start.");
        p.set(30, 9, Tile::flat(Material::Rock));
        assert!(notes(&p).iter().any(|n| n.says == "The start is inside the ground."));
    }
}
