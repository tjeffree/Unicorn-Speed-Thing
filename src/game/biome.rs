//! The seven biomes and the two places of the carnival: names, colours, weather, and which plants grow where.

use crate::engine::art::Art;
use crate::engine::canvas::Colour;
use crate::sim::level::Level;
use sha2::{Digest, Sha512};
use std::collections::HashSet;

/// Specks drifting through the air.
pub struct Air {
    pub picture: &'static str,
    pub amount: usize,
    pub life: f32,
    pub dir: (f32, f32),
    /// Degrees either side.
    pub spread: f32,
    pub speed: (f32, f32),
    pub scale: (f32, f32),
    pub colour: Colour,
}

/// A plant or rock: its picture, how common it is, and free tiles needed either side.
type Growth = (&'static str, f64, i32);

/// The tune the bells play, one note to each touch, in semitones above E flat. They are five notes
/// that fit any bar of Hushbell's songs, which are made of the same five.
pub const BELLS: [f32; 16] = [4.0, 0.0, 2.0, -5.0, 0.0, 2.0, 4.0, 0.0, 7.0, 9.0, 7.0, 4.0, 2.0, 4.0, 2.0, 0.0];

pub struct Biome {
    /// What `.lvl` files call it, and its folders of pictures and of songs.
    pub key: &'static str,
    pub name: &'static str,
    pub accent: Colour,
    /// Of the eyes in the ground: always the sky's own haze, never white.
    pub eyes: Colour,
    pub thorns: &'static [&'static str],
    pub air: Air,
    ground: &'static [Growth],
    trees: &'static [Growth],
    /// What stands in for a lone block of rock, and of wood, in the order they take turns.
    pub blocks: [&'static [&'static str]; 2],
}

const BRAMBLES: &[&str] = &["shared/bramble_0", "shared/bramble_1", "shared/bramble_2"];
const KNIVES: &[&str] = &["shared/knives_0", "shared/knives_1"];
const SPIKES: &[&str] = &["shared/spikes_0", "shared/spikes_1"];

/// The first so many belong to the story, and the rest to the carnival.
pub const STORY: usize = 7;

pub static BIOMES: [Biome; 9] = [
    Biome {
        key: "pinelight",
        name: "Pinelight",
        accent: Colour::hex(0x9CDB43),
        eyes: Colour::hex(0x7D9397),
        thorns: BRAMBLES,
        air: Air {
            picture: "shared/dot",
            amount: 46,
            life: 7.0,
            dir: (1.0, -0.25),
            spread: 25.0,
            speed: (12.0, 34.0),
            scale: (1.0, 2.0),
            colour: Colour(1.0, 0.97, 0.75, 0.7),
        },
        ground: &[
            ("tuft_a", 10.0, 0),
            ("tuft_b", 9.0, 0),
            ("flower_a", 4.0, 0),
            ("flower_b", 4.0, 0),
            ("mushroom", 2.0, 0),
            ("rock_a", 2.0, 0),
            ("bush_b", 3.0, 1),
            ("bush_a", 3.0, 1),
            ("rock_b", 1.0, 1),
        ],
        trees: &[("pine_a", 5.0, 1), ("pine_b", 5.0, 1), ("pine_c", 3.0, 2)],
        blocks: [&["stump", "waystone", "toadstool", "cairn", "owl"], &["logs", "stump", "crate"]],
    },
    Biome {
        key: "dunes",
        name: "Whistling Dunes",
        accent: Colour::hex(0xE4D2AA),
        eyes: Colour::hex(0x94877E),
        thorns: &["shared/cactus_0", "shared/cactus_1"],
        air: Air {
            picture: "shared/dot",
            amount: 80,
            life: 4.0,
            dir: (1.0, 0.05),
            spread: 6.0,
            speed: (90.0, 210.0),
            scale: (1.0, 2.0),
            colour: Colour(1.0, 0.92, 0.72, 0.6),
        },
        ground: &[
            ("tuft_a", 9.0, 0),
            ("tuft_b", 7.0, 0),
            ("bush_a", 4.0, 1),
            ("bush_b", 4.0, 1),
            ("rock_a", 4.0, 0),
            ("rock_b", 2.0, 1),
        ],
        trees: &[("horn_a", 5.0, 1), ("horn_b", 5.0, 1), ("windsock", 2.0, 1)],
        blocks: [&["urn", "tablet", "fossil", "sphinx"], &["basket"]],
    },
    Biome {
        key: "deep",
        name: "The Admiring Deep",
        accent: Colour::hex(0x5FCDE4),
        eyes: Colour::hex(0x748198),
        thorns: SPIKES,
        air: Air {
            picture: "shared/bubble",
            amount: 34,
            life: 8.0,
            dir: (0.1, -1.0),
            spread: 12.0,
            speed: (26.0, 60.0),
            scale: (1.0, 2.4),
            colour: Colour(0.9, 1.0, 1.0, 0.55),
        },
        ground: &[
            ("tuft_a", 8.0, 0),
            ("tuft_b", 8.0, 0),
            ("shell", 4.0, 0),
            ("rock_a", 3.0, 0),
            ("rock_b", 2.0, 1),
            ("coral_b", 3.0, 1),
        ],
        trees: &[("coral_a", 5.0, 1), ("kelp_a", 5.0, 0), ("kelp_b", 4.0, 0), ("coral_c", 2.0, 1)],
        blocks: [&["sponge", "clam", "ruin"], &["chest"]],
    },
    Biome {
        key: "tangle",
        name: "Tangleglow",
        accent: Colour::hex(0xCE93D8),
        eyes: Colour::hex(0x7E789C),
        thorns: BRAMBLES,
        air: Air {
            picture: "shared/dot",
            amount: 60,
            life: 6.0,
            dir: (0.2, -1.0),
            spread: 60.0,
            speed: (10.0, 30.0),
            scale: (1.0, 2.2),
            colour: Colour(0.87, 0.95, 0.48, 0.8),
        },
        ground: &[
            ("tuft_a", 8.0, 0),
            ("tuft_b", 7.0, 0),
            ("flower_a", 5.0, 0),
            ("bulb", 5.0, 0),
            ("rock_a", 2.0, 0),
            ("rock_b", 1.0, 1),
            ("bush_a", 2.0, 1),
        ],
        trees: &[("vine_a", 5.0, 1), ("vine_b", 5.0, 1)],
        blocks: [&["books", "glowjar", "knotstone"], &["rootball", "books"]],
    },
    Biome {
        key: "dawnspire",
        name: "Dawnspire",
        accent: Colour::hex(0xFFD66B),
        eyes: Colour::hex(0x8D80A2),
        thorns: SPIKES,
        air: Air {
            picture: "shared/dot",
            amount: 50,
            life: 6.0,
            dir: (0.15, -1.0),
            spread: 20.0,
            speed: (24.0, 60.0),
            scale: (1.0, 2.4),
            colour: Colour(1.0, 0.86, 0.5, 0.85),
        },
        ground: &[
            ("tuft_a", 8.0, 0),
            ("tuft_b", 7.0, 0),
            ("flower_a", 4.0, 0),
            ("crystal_c", 5.0, 0),
            ("rock_a", 2.0, 0),
            ("rock_b", 1.0, 1),
        ],
        trees: &[
            ("crystal_a", 5.0, 1),
            ("crystal_b", 4.0, 1),
            ("column_broken", 3.0, 1),
            ("column", 2.0, 1),
            ("banner", 2.0, 0),
        ],
        blocks: [&["hourglass", "capital", "geode", "plinth"], &["capital", "plinth"]],
    },
    Biome {
        key: "hushbell",
        name: "Hushbell",
        accent: Colour::hex(0xA9C4FF),
        eyes: Colour::hex(0x6F7CA6),
        thorns: SPIKES,
        air: Air {
            picture: "shared/dot",
            amount: 70,
            life: 7.0,
            dir: (0.25, 1.0),
            spread: 25.0,
            speed: (22.0, 60.0),
            scale: (1.0, 2.2),
            colour: Colour(0.92, 0.96, 1.0, 0.8),
        },
        ground: &[
            ("tuft_a", 9.0, 0),
            ("tuft_b", 8.0, 0),
            ("rock_a", 2.0, 0),
            ("rock_b", 1.0, 1),
            ("bush_a", 3.0, 1),
            ("bush_b", 3.0, 1),
            ("lantern", 2.0, 0),
            ("barrel", 2.0, 0),
            ("chimney", 1.0, 1),
            ("snowman", 0.5, 1),
        ],
        trees: &[
            ("pine_a", 5.0, 1),
            ("pine_b", 5.0, 1),
            ("lamp_post", 3.0, 1),
            ("bell_frame", 1.0, 1),
            ("well", 1.0, 1),
            ("cottage", 1.5, 2),
        ],
        blocks: [&["ice", "shrine", "snowfort"], &["firewood"]],
    },
    Biome {
        key: "rainbow",
        name: "Rainbow's End",
        accent: Colour::hex(0xFF9EB5),
        eyes: Colour::hex(0x9A8FB0),
        thorns: BRAMBLES,
        air: Air {
            picture: "shared/dot",
            amount: 44,
            life: 7.0,
            dir: (0.5, -0.6),
            spread: 40.0,
            speed: (12.0, 36.0),
            scale: (1.0, 2.2),
            colour: Colour(1.0, 0.97, 0.85, 0.8),
        },
        ground: &[
            ("tuft_a", 8.0, 0),
            ("tuft_b", 7.0, 0),
            ("flower_a", 4.0, 0),
            ("flower_b", 4.0, 0),
            ("rock_a", 2.0, 0),
            ("rock_b", 1.0, 1),
            ("bush_a", 3.0, 1),
            ("bush_b", 3.0, 1),
            ("puddle", 2.0, 1),
            ("sunflower", 1.5, 0),
            ("pinwheel", 1.0, 1),
            ("prism", 0.5, 1),
            ("arch", 0.5, 1),
        ],
        trees: &[("tree_a", 5.0, 1), ("tree_b", 5.0, 1)],
        blocks: [&["drum", "gem", "cake"], &["toyblock"]],
    },
    Biome {
        key: "carnival",
        name: "The Midway",
        accent: Colour::hex(0xFFA36B),
        eyes: Colour::hex(0x8A6486),
        thorns: KNIVES,
        air: Air {
            picture: "shared/dot",
            amount: 54,
            life: 7.0,
            dir: (0.3, -1.0),
            spread: 40.0,
            speed: (10.0, 34.0),
            scale: (1.0, 2.2),
            colour: Colour(1.0, 0.80, 0.52, 0.75),
        },
        ground: &[
            ("tuft_a", 9.0, 0),
            ("tuft_b", 8.0, 0),
            ("popcorn", 2.0, 0),
            ("tickets", 2.0, 0),
            ("lost_balloon", 1.5, 0),
            ("playbill", 1.2, 0),
            ("teddy", 0.8, 0),
            ("stake", 1.5, 1),
            ("tin_cans", 0.8, 1),
        ],
        trees: &[
            ("bulb_mast", 5.0, 1),
            ("gallopers", 2.0, 1),
            ("high_striker", 2.0, 1),
            ("booth", 2.0, 1),
            ("funny_mirror", 1.2, 1),
            ("candyfloss", 1.8, 2),
            ("organ", 1.0, 2),
        ],
        blocks: [&["popcorn_tub", "heavy_weight", "jack_box"], &["prize_crate"]],
    },
    Biome {
        key: "bigtop",
        name: "The Big Top",
        accent: Colour::hex(0x7FD6C2),
        eyes: Colour::hex(0x96705F),
        thorns: KNIVES,
        air: Air {
            picture: "shared/dot",
            amount: 60,
            life: 8.0,
            dir: (0.25, 0.5),
            spread: 70.0,
            speed: (6.0, 22.0),
            scale: (1.0, 2.0),
            colour: Colour(1.0, 0.90, 0.68, 0.6),
        },
        ground: &[
            ("tuft_a", 9.0, 0),
            ("tuft_b", 8.0, 0),
            ("flower_a", 3.0, 0),
            ("clubs", 1.8, 0),
            ("top_hat", 1.0, 0),
            ("megaphone", 1.0, 0),
            ("star_ball", 1.4, 1),
            ("weights", 1.0, 1),
            ("stool", 1.0, 1),
            ("costume_trunk", 0.8, 1),
        ],
        trees: &[
            ("mast", 4.0, 1),
            ("floodlight", 4.0, 1),
            ("drum_stack", 2.0, 1),
            ("unicycle", 1.6, 1),
            ("tub", 1.2, 1),
            ("artists_door", 1.2, 2),
            ("lion_wagon", 1.0, 2),
        ],
        blocks: [&["star_podium", "hat_box", "bass_drum"], &["lion_crate"]],
    },
];

/// The biome a level belongs to, by its place in [`BIOMES`].
pub fn of(level: &Level) -> usize {
    BIOMES.iter().position(|b| b.key == level.biome).unwrap_or(0)
}

/// Something to look at: a picture with its middle at x and its foot on a floor.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoration {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub flip: bool,
}

/// Python's `random.Random` seeded with text. The original scattered its plants with it, and the
/// same numbers put every one of them back where it was.
struct PythonRandom {
    state: [u32; 624],
    at: usize,
}

impl PythonRandom {
    fn new(seed: &str) -> Self {
        let mut bytes = seed.as_bytes().to_vec();
        bytes.extend(Sha512::digest(seed.as_bytes()));
        // One long number, read from its small end 32 bits at a time.
        bytes.reverse();
        let mut key: Vec<u32> =
            bytes.chunks(4).map(|c| c.iter().rev().fold(0, |n, b| n << 8 | *b as u32)).collect();
        while key.len() > 1 && key.last() == Some(&0) {
            key.pop();
        }

        let mut s = [0u32; 624];
        s[0] = 19_650_218;
        for i in 1..624 {
            s[i] = 1_812_433_253u32.wrapping_mul(s[i - 1] ^ s[i - 1] >> 30).wrapping_add(i as u32);
        }
        let (mut i, mut j) = (1, 0);
        for _ in 0..624.max(key.len()) {
            s[i] = (s[i] ^ (s[i - 1] ^ s[i - 1] >> 30).wrapping_mul(1_664_525)).wrapping_add(key[j]).wrapping_add(j as u32);
            (i, j) = (i + 1, (j + 1) % key.len());
            if i >= 624 {
                s[0] = s[623];
                i = 1;
            }
        }
        for _ in 0..623 {
            s[i] = (s[i] ^ (s[i - 1] ^ s[i - 1] >> 30).wrapping_mul(1_566_083_941)).wrapping_sub(i as u32);
            i += 1;
            if i >= 624 {
                s[0] = s[623];
                i = 1;
            }
        }
        s[0] = 0x8000_0000;
        Self { state: s, at: 624 }
    }

    fn next(&mut self) -> u32 {
        if self.at >= 624 {
            for k in 0..624 {
                let y = self.state[k] & 0x8000_0000 | self.state[(k + 1) % 624] & 0x7fff_ffff;
                self.state[k] = self.state[(k + 397) % 624] ^ y >> 1 ^ if y & 1 == 1 { 0x9908_b0df } else { 0 };
            }
            self.at = 0;
        }
        let mut y = self.state[self.at];
        self.at += 1;
        y ^= y >> 11;
        y ^= y << 7 & 0x9d2c_5680;
        y ^= y << 15 & 0xefc6_0000;
        y ^ y >> 18
    }

    /// From 0 up to 1.
    fn random(&mut self) -> f64 {
        let (a, b) = (self.next() >> 5, self.next() >> 6);
        (a as f64 * 67_108_864.0 + b as f64) / 9_007_199_254_740_992.0
    }

    fn pick(&mut self, from: &'static [Growth]) -> Growth {
        let mark = self.random() * from.iter().map(|g| g.1).sum::<f64>();
        let mut sum = 0.0;
        for g in from {
            sum += g.1;
            if mark < sum {
                return *g;
            }
        }
        from[from.len() - 1]
    }
}

/// Everything decorating a level, in the order to draw it: what the level asks for, then plants
/// scattered over open floors, clear of anything the player needs to read.
pub fn decorate(level: &Level, art: &Art) -> Vec<Decoration> {
    let biome = &BIOMES[of(level)];
    let mut rng = PythonRandom::new(&format!("decor-{}", level.id));
    let mut busy: HashSet<(i32, i32)> = HashSet::new();
    let block = |busy: &mut HashSet<(i32, i32)>, x: i32, y: i32, r: i32| busy.extend((x - r..=x + r).map(|i| (i, y)));

    block(&mut busy, level.spawn.0, level.spawn.1, 2);
    block(&mut busy, level.goal.0, level.goal.1, 4);
    for (x, y, _) in level.hints.iter().chain(&level.arrows) {
        block(&mut busy, *x, *y, 1);
    }
    let rows = level.brambles.iter().copied();
    let rows = rows.chain(level.anemones.iter().map(|a| (a.0, a.1, a.2)));
    for (x, y, n) in rows.chain(level.springs.iter().map(|s| (s.0, s.1, 1))) {
        busy.extend((x - 1..=x + n).map(|i| (i, y)));
    }
    for p in &level.props {
        block(&mut busy, p.x as i32, p.y, 2);
    }
    // Nothing may be taken for a cannon, or hide one.
    for c in &level.cannons {
        (0..4).for_each(|down| block(&mut busy, c.x, c.y + down, 3));
    }

    let floors: Vec<(i32, i32)> =
        (0..level.w).flat_map(|x| (0..level.h).map(move |y| (x, y))).filter(|(x, y)| level.is_floor(*x, *y)).collect();
    let clear = |busy: &HashSet<(i32, i32)>, x: i32, y: i32, r: i32| {
        (x - r..=x + r).all(|i| level.is_floor(i, y) && !busy.contains(&(i, y)))
    };

    // Trees first, so small plants draw in front.
    let (mut back, mut front) = (Vec::new(), Vec::new());
    let picture = |name: &str| art.find(&format!("biomes/{}/props/{name}", biome.key));
    for p in &level.props {
        let tall = picture(&p.name).is_some_and(|s| s.h() > 130.0) && p.name != "pine_arch";
        let d = Decoration { name: p.name.clone(), x: p.x, y: p.y as f64, flip: p.flip };
        if tall { back.push(d) } else { front.push(d) }
    }
    for (x, y) in &floors {
        if rng.random() < 0.16 && level.headroom(*x, *y) >= 6 {
            let (name, _, r) = rng.pick(biome.trees);
            if clear(&busy, *x, *y, r) {
                // Never mirrored: light comes from the left.
                back.push(Decoration { name: name.into(), x: *x as f64 + 0.5, y: *y as f64, flip: false });
                block(&mut busy, *x, *y, r);
            }
        }
    }
    for (x, y) in &floors {
        if busy.contains(&(*x, *y)) || rng.random() > 0.42 {
            continue;
        }
        let (name, _, r) = rng.pick(biome.ground);
        if level.headroom(*x, *y) >= 2 && clear(&busy, *x, *y, r) {
            let turned = rng.random() < 0.5;
            let flip = turned && ["tuft", "flower", "bush", "bulb"].iter().any(|k| name.starts_with(k));
            let at = *x as f64 + 0.35 + (0.65 - 0.35) * rng.random();
            front.push(Decoration { name: name.into(), x: at, y: *y as f64, flip });
            block(&mut busy, *x, *y, r);
        }
    }
    back.extend(front);
    back
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::song::songbook;

    #[test]
    fn every_biome_has_songs_and_the_outro_has_its_own() {
        for b in &BIOMES {
            assert!(songbook().iter().any(|s| s.name == b.key), "{} has no songs", b.name);
        }
        let (set, name) = crate::game::app::FINALE.split_once('/').unwrap();
        let set = songbook().iter().find(|s| s.name == set).unwrap();
        assert!(set.songs.iter().any(|s| s.name == name), "there is no song called {name}");
    }

    #[test]
    fn random_numbers_match_python() {
        // random.Random('decor-01'): the first three of random().
        let mut r = PythonRandom::new("decor-01");
        let got = [r.random(), r.random(), r.random()];
        assert_eq!(got, PYTHON, "{got:?}");
    }

    const PYTHON: [f64; 3] = [0.9459598091798271, 0.03413974194196301, 0.20144746684602977];
}
