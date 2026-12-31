//! Lone blocks: a single tile sticking up out of flat ground is drawn as an object standing there, a
//! stump or an urn, instead of as land. It is only a picture. To the rules it is a tile like any other.

use super::biome::{BIOMES, of};
use crate::chance;
use crate::sim::level::{Level, Material};
use std::collections::BTreeMap;

/// The pictures are a tile with this much room all round, for leaves and for a foot in the ground.
pub const ROOM: f32 = 8.0;

/// Whether this tile stands by itself on flat ground: air to its left, right and above, and level floor
/// on both sides. That leaves out steps, slopes, the ends of ledges, taller posts and anything floating.
fn is_lone(level: &Level, x: i32, y: i32) -> bool {
    let flat = |x: i32| level.cell(x, y + 1).is_some_and(|c| c.slope.is_none() && c.material != Material::Pool);
    // A tile in the top row carries on up for ever.
    y > 0
        && level.cell(x, y).is_some_and(|c| c.slope.is_none())
        && ![(x - 1, y), (x + 1, y), (x, y - 1)].iter().any(|(x, y)| level.solid(*x, *y))
        && (x - 1..=x + 1).all(flat)
        // Something the level itself puts on top belongs on land.
        && !level.props.iter().any(|p| (p.x.floor() as i32, p.y) == (x, y))
}

/// The land under them, as if they were not there.
pub fn without(level: &Level, blocks: &BTreeMap<(i32, i32), &'static str>) -> Level {
    let mut ground = level.clone();
    for (x, y) in blocks.keys() {
        ground.cut(*x, *y, 1, 1);
    }
    ground
}

/// What to draw for each lone block. They take turns from left to right, so neighbours differ, and each
/// level starts with a different one. The same level always comes out the same.
///
/// In a level made in the builder nobody waits for a turn, or drawing one block would change all the others. What each
/// is goes by where it stands, and by the same number that scatters the plants.
pub fn lone_blocks(level: &Level) -> BTreeMap<(i32, i32), &'static str> {
    let kinds = BIOMES[of(level)].blocks;
    let mut turn = level.id.bytes().fold(0usize, |n, b| n.wrapping_mul(31).wrapping_add(b as usize));
    let mut last = "";
    let mut found = BTreeMap::new();
    for (x, y) in (0..level.w).flat_map(|x| (0..level.h).map(move |y| (x, y))).filter(|(x, y)| is_lone(level, *x, *y)) {
        let kinds = match level.cell(x, y).map(|c| c.material) {
            Some(Material::Rock) => kinds[0],
            Some(Material::Wood) => kinds[1],
            // Rainbow does something to a launch and bedrock to a blink, so they always look like what they are.
            _ => continue,
        };
        if let Some(s) = level.scatter {
            let one = chance::at(x, y, s.seed.wrapping_mul(31).wrapping_add(6)) * kinds.len() as f32;
            found.insert((x, y), kinds[(one as usize).min(kinds.len() - 1)]);
            continue;
        }
        if kinds[turn % kinds.len()] == last {
            turn += 1;
        }
        last = kinds[turn % kinds.len()];
        turn += 1;
        found.insert((x, y), last);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::art::Art;

    fn level(rows: &str) -> Level {
        Level::parse("01", &format!("name x\nbiome pinelight\nsize 40 20\nrock 0 10 40 10\n{rows}")).unwrap()
    }

    fn found(rows: &str) -> Vec<(i32, i32)> {
        lone_blocks(&level(rows)).into_keys().collect()
    }

    #[test]
    fn only_single_blocks_on_flat_ground_count() {
        assert_eq!(found("rock 5 9 1 1\nwood 9 9 1 1"), [(5, 9), (9, 9)]);
        assert_eq!(found("rock 5 9 2 1"), [], "two wide");
        assert_eq!(found("wood 5 5 1 5"), [], "a starting post");
        assert_eq!(found("rock 5 7 1 1"), [], "floating");
        assert_eq!(found("rock 5 9 1 1\nrock 6 8 1 2"), [], "a step");
        assert_eq!(found("rock 5 9 1 1\ncut 6 10 9 10"), [], "the end of a ledge");
        assert_eq!(found("up45 6 10 2\nrock 5 9 1 1"), [], "the foot of a slope");
        assert_eq!(found("pool 6 10 3 2\nrock 5 9 1 1"), [], "beside a pool");
        assert_eq!(found("rainbow 5 9 1 1"), [], "rainbow");
        assert_eq!(found("bedrock 5 9 1 1"), [], "bedrock");
        assert_eq!(found("rock 5 9 1 1\nprop log 5.5 9"), [], "something stands on it");
    }

    #[test]
    fn neighbours_differ_and_nothing_changes_between_visits() {
        let mut n = 0;
        for level in crate::game::levels().unwrap() {
            let blocks = lone_blocks(&level);
            assert_eq!(blocks, lone_blocks(&level));
            let names: Vec<_> = blocks.values().collect();
            assert!(names.windows(2).all(|w| w[0] != w[1]), "level {}: {names:?}", level.id);
            n += blocks.len();
        }
        assert!(n > 20, "only {n} lone blocks");
    }

    /// In a level made in the builder a block stays what it is while others come and go, whatever the level is called by then.
    #[test]
    fn blocks_drawn_by_hand_keep_their_pictures() {
        let of = |id: &str, seed: u32, rows: &str| {
            let text = format!("biome pinelight\nscatter {seed}\nsize 90 20\nrock 0 10 90 10\n{rows}");
            lone_blocks(&Level::parse(id, &text).unwrap())
        };
        let row: String = (1..40).map(|i| format!("{} {} 9 1 1\n", ["rock", "wood"][i % 2], i * 2 + 4)).collect();
        let was = of("my1", 7, &row);
        assert_eq!(was.len(), 39);
        for (at, name) in of("my2", 7, &format!("{row}rock 3 9 1 1\ncut 40 9 1 1")) {
            assert!(at == (3, 9) || was[&at] == name, "the one at {at:?}");
        }
        assert_ne!(of("my1", 8, &row), was, "another seed");
        // Rock and wood each have kinds of their own, and none of them never turns up.
        for material in 0..2 {
            let mut kinds: Vec<_> = (0..9).flat_map(|seed| of("my1", seed, &row)).filter(|(at, _)| (at.0 / 2 % 2) as usize == material).map(|b| b.1).collect();
            kinds.sort();
            kinds.dedup();
            let mut all = BIOMES[0].blocks[material].to_vec();
            all.sort();
            assert_eq!(kinds, all);
        }
    }

    /// What you see is what you run into: flat along the top, and out to both sides.
    #[test]
    fn every_picture_fills_its_tile() {
        let art = Art::load();
        for biome in &BIOMES {
            for name in biome.blocks.iter().copied().flatten() {
                let s = art.find(&format!("biomes/{}/blocks/{name}", biome.key)).unwrap_or_else(|| panic!("no picture of {name}"));
                let room = ROOM as u32;
                assert_eq!((s.w(), s.h()), (64.0 + ROOM * 2.0, 64.0 + ROOM * 2.0), "{name}");
                let solid = |x: u32, y: u32| art.alpha(&s, x + room, y + room) == 255;
                // One pixel of the drawing, two of the screen, may be rounded off a corner.
                assert!((2..62).all(|x| solid(x, 0)) && (0..64).all(|x| solid(x, 2)), "the top of {name} is not flat");
                for x in [2, 61] {
                    assert!((2..32).filter(|y| solid(x, *y)).count() >= 24, "{name} does not reach its sides near the top");
                    assert!((0..64).filter(|y| solid(x, *y)).count() >= 38, "{name} does not reach its sides");
                }
                assert!((12..52).all(|x| (0..64).all(|y| solid(x, y))), "{name} has a hole in it");
                assert!((0..s.w() as u32).all(|x| (0..room).all(|y| art.alpha(&s, x, y) == 0)), "{name} sticks out of the top");
            }
        }
    }
}
