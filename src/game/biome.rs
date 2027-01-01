//! The seven biomes, the two places of the carnival and the three of the night sky: names, colours, weather, and which plants grow where.

use crate::chance;
use crate::engine::art::Art;
use crate::engine::canvas::Colour;
use crate::sim::level::{Level, Scatter};
use sha2::{Digest, Sha512};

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
    /// What colour water is there, if there is any. Never red, which is for what hurts.
    pub water: Colour,
    /// Of the eyes in the ground: always the sky's own haze, never white.
    pub eyes: Colour,
    pub thorns: &'static [&'static str],
    pub air: Air,
    ground: &'static [Growth],
    trees: &'static [Growth],
    /// What stands in for a lone block of rock, and of wood, in the order they take turns.
    pub blocks: [&'static [&'static str]; 2],
    /// Whether its wood is something that somebody built, such as bricks or boards. Then it gets a trim where it meets rock,
    /// and stones if not: see `joins.rs`.
    pub built: bool,
}

const BRAMBLES: &[&str] = &["shared/bramble_0", "shared/bramble_1", "shared/bramble_2"];
const KNIVES: &[&str] = &["shared/knives_0", "shared/knives_1"];
const SPIKES: &[&str] = &["shared/spikes_0", "shared/spikes_1"];

/// The first so many belong to the story, the next two to the carnival, and the rest to the night sky.
pub const STORY: usize = 7;
pub const SKY: usize = 9;

/// Those that a level can be made in. The night sky's are at the end, and are only there if it is.
pub fn on_offer() -> &'static [Biome] {
    if super::HAS_SKY { &BIOMES } else { &BIOMES[..SKY] }
}

/// Specks of star dust, hanging in the air.
const fn dust(colour: Colour) -> Air {
    Air { picture: "shared/dot", amount: 54, life: 9.0, dir: (0.35, -0.2), spread: 120.0, speed: (3.0, 16.0), scale: (1.0, 2.0), colour }
}

pub static BIOMES: [Biome; 12] = [
    Biome {
        key: "pinelight",
        name: "Pinelight",
        accent: Colour::hex(0x9CDB43),
        water: Colour::hex(0x2A8CC4),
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
        built: false,
    },
    Biome {
        key: "dunes",
        name: "Whistling Dunes",
        accent: Colour::hex(0xE4D2AA),
        water: Colour::hex(0x24A3B4),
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
        built: false,
    },
    Biome {
        key: "deep",
        name: "The Admiring Deep",
        accent: Colour::hex(0x5FCDE4),
        water: Colour::hex(0x2F7FD0),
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
        built: false,
    },
    Biome {
        key: "tangle",
        name: "Tangleglow",
        accent: Colour::hex(0xCE93D8),
        water: Colour::hex(0x4A78D2),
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
        built: false,
    },
    Biome {
        key: "dawnspire",
        name: "Dawnspire",
        accent: Colour::hex(0xFFD66B),
        water: Colour::hex(0x3E92D4),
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
        built: true,
    },
    Biome {
        key: "hushbell",
        name: "Hushbell",
        accent: Colour::hex(0xA9C4FF),
        water: Colour::hex(0x4C98DC),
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
        built: true,
    },
    Biome {
        key: "rainbow",
        name: "Rainbow's End",
        accent: Colour::hex(0xFF9EB5),
        water: Colour::hex(0x36A6E2),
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
        built: false,
    },
    Biome {
        key: "carnival",
        name: "The Midway",
        accent: Colour::hex(0xFFA36B),
        water: Colour::hex(0x3C78C6),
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
        built: true,
    },
    Biome {
        key: "bigtop",
        name: "The Big Top",
        accent: Colour::hex(0x7FD6C2),
        water: Colour::hex(0x2F98AE),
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
        built: true,
    },
    Biome {
        key: "planets",
        name: "The Planets",
        accent: Colour::hex(0xFF9F78),
        water: Colour::hex(0x2C9CB0),
        eyes: Colour::hex(0x8FB8B4),
        thorns: SPIKES,
        air: dust(Colour(1.0, 0.92, 0.78, 0.6)),
        ground: &[
            ("tuft_a", 9.0, 0),
            ("tuft_b", 8.0, 0),
            ("sprout", 3.0, 0),
            ("rock_a", 3.0, 0),
            ("rock_b", 2.0, 1),
            ("flag", 0.8, 0),
            ("probe", 1.0, 1),
            ("dish", 1.0, 1),
        ],
        trees: &[("ring_tree_a", 5.0, 1), ("ring_tree_b", 5.0, 1), ("telescope", 1.6, 1), ("rocket", 1.2, 1)],
        blocks: [&["meteor"], &["alien_crate"]],
        built: true,
    },
    Biome {
        key: "aurora",
        name: "The Aurora",
        accent: Colour::hex(0x6FE0AE),
        water: Colour::hex(0x2A98A4),
        eyes: Colour::hex(0x86A8D8),
        thorns: SPIKES,
        air: dust(Colour(0.78, 1.0, 0.92, 0.6)),
        ground: &[
            ("tuft_a", 9.0, 0),
            ("tuft_b", 8.0, 0),
            ("bells_a", 4.0, 0),
            ("bells_b", 3.0, 0),
            ("rock_a", 3.0, 0),
            ("rock_b", 2.0, 1),
            ("lost_kite", 0.8, 0),
        ],
        trees: &[("pine_a", 5.0, 1), ("pine_b", 5.0, 1), ("menhir", 2.0, 1)],
        blocks: [&["runestone", "owl_stone"], &["star_logs"]],
        built: true,
    },
    Biome {
        key: "nebula",
        name: "The Nebula",
        accent: Colour::hex(0xE69AD8),
        water: Colour::hex(0x5A78DC),
        eyes: Colour::hex(0xB48AC4),
        thorns: SPIKES,
        air: dust(Colour(1.0, 0.86, 0.96, 0.6)),
        ground: &[
            ("tuft_a", 9.0, 0),
            ("tuft_b", 8.0, 0),
            ("flower_a", 4.0, 0),
            ("rock_a", 3.0, 0),
            ("rock_b", 2.0, 1),
            ("fallen_star", 1.0, 0),
            ("jar", 0.8, 0),
        ],
        trees: &[("star_tree_a", 5.0, 1), ("star_tree_b", 5.0, 1), ("star_lamp", 2.0, 0)],
        blocks: [&["star_block", "star_geode"], &["star_crate"]],
        built: false,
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
        pick(from, self.random())
    }
}

/// One of these, the common ones more often. `at` is from 0 to 1.
fn pick(from: &'static [Growth], at: f64) -> Growth {
    let mark = at * from.iter().map(|g| g.1).sum::<f64>();
    let mut sum = 0.0;
    for g in from {
        sum += g.1;
        if mark < sum {
            return *g;
        }
    }
    from[from.len() - 1]
}

/// Free tiles a tree needs over its foot, and any other plant.
const TREE_ROOM: i32 = 6;
const PLANT_ROOM: i32 = 2;

/// The tiles that are spoken for.
struct Busy {
    w: i32,
    tiles: Vec<bool>,
}

impl Busy {
    /// Everything the player needs to read, with some room round it.
    fn of(level: &Level) -> Self {
        let mut busy = Self { w: level.w, tiles: vec![false; (level.w * level.h) as usize] };
        busy.block(level.spawn.0, level.spawn.1, 2);
        busy.block(level.goal.0, level.goal.1, 4);
        for (x, y, _) in level.hints.iter().chain(&level.arrows) {
            busy.block(*x, *y, 1);
        }
        let rows = level.brambles.iter().copied();
        let rows = rows.chain(level.anemones.iter().map(|a| (a.0, a.1, a.2)));
        for (x, y, n) in rows.chain(level.springs.iter().map(|s| (s.0, s.1, 1))) {
            busy.take(x - 1, x + n, y);
        }
        for p in &level.props {
            busy.block(p.x as i32, p.y, 2);
        }
        for k in &level.kickers {
            busy.block(k.x, k.y + k.h, 1);
        }
        // Nothing may be taken for a cannon, or hide one.
        for c in &level.cannons {
            (0..4).for_each(|down| busy.block(c.x, c.y + down, 3));
        }
        busy
    }

    /// From one column to another, both included. What sticks out of the level does not matter.
    fn take(&mut self, from: i32, to: i32, y: i32) {
        for x in from.max(0)..=to.min(self.w - 1) {
            if let Some(t) = usize::try_from(y * self.w + x).ok().and_then(|i| self.tiles.get_mut(i)) {
                *t = true;
            }
        }
    }

    fn block(&mut self, x: i32, y: i32, r: i32) {
        self.take(x - r, x + r, y);
    }

    /// Only for tiles of the level.
    fn has(&self, x: i32, y: i32) -> bool {
        self.tiles[(y * self.w + x) as usize]
    }
}

/// Everything decorating a level, in the order to draw it: what the level asks for, then plants
/// scattered over open floors, clear of anything the player needs to read.
pub fn decorate(level: &Level, art: &Art) -> Vec<Decoration> {
    let biome = &BIOMES[of(level)];
    let busy = Busy::of(level);
    // Trees first, so small plants draw in front.
    let (mut back, mut front) = (Vec::new(), Vec::new());
    let picture = |name: &str| art.find(&format!("biomes/{}/props/{name}", biome.key));
    for p in &level.props {
        let tall = picture(&p.name).is_some_and(|s| s.h() > 130.0) && p.name != "pine_arch";
        let d = Decoration { name: p.name.clone(), x: p.x, y: p.y as f64, flip: p.flip };
        if tall { back.push(d) } else { front.push(d) }
    }
    let (trees, plants) = match level.scatter {
        Some(s) => sow(level, biome, &busy, s),
        None => as_ever(level, biome, busy),
    };
    // Those in water are taken away only now, so that all the others stand where they would without it.
    let dry = |d: &Decoration| !is_drowned(level, biome, d);
    back.extend(trees.into_iter().filter(dry));
    back.extend(front);
    back.extend(plants.into_iter().filter(dry));
    back
}

/// Whether a plant stands on the bed of a lake, where only stones belong. What does grow there is in `water/life.rs`. Under the
/// sea everything is at home.
fn is_drowned(level: &Level, biome: &Biome, d: &Decoration) -> bool {
    let (x, y) = (d.x.floor() as i32, d.y as i32);
    let under = level.waters.iter().any(|w| x >= w.x && x < w.x + w.w && y > w.y && y <= w.y + w.h);
    under && biome.key != "deep" && !d.name.starts_with("rock")
}

/// The trees and the other plants of one of the game's own levels, exactly where the original put them. It rolls the dice
/// from left to right, so a change to a level moves every plant after it.
fn as_ever(level: &Level, biome: &Biome, mut busy: Busy) -> (Vec<Decoration>, Vec<Decoration>) {
    let mut rng = PythonRandom::new(&format!("decor-{}", level.id));
    let floors: Vec<(i32, i32)> =
        (0..level.w).flat_map(|x| (0..level.h).map(move |y| (x, y))).filter(|(x, y)| level.is_floor(*x, *y)).collect();
    let clear = |busy: &Busy, x: i32, y: i32, r: i32| (x - r..=x + r).all(|i| level.is_floor(i, y) && !busy.has(i, y));
    let (mut trees, mut plants) = (Vec::new(), Vec::new());
    for (x, y) in &floors {
        if rng.random() < 0.16 && level.headroom(*x, *y) >= TREE_ROOM {
            let (name, _, r) = rng.pick(biome.trees);
            if clear(&busy, *x, *y, r) {
                trees.push(tree(name, *x, *y));
                busy.block(*x, *y, r);
            }
        }
    }
    for (x, y) in &floors {
        if busy.has(*x, *y) || rng.random() > 0.42 {
            continue;
        }
        let (name, _, r) = rng.pick(biome.ground);
        if level.headroom(*x, *y) >= PLANT_ROOM && clear(&busy, *x, *y, r) {
            let turned = rng.random() < 0.5;
            plants.push(plant(name, *x, *y, turned, rng.random()));
            busy.block(*x, *y, r);
        }
    }
    (trees, plants)
}

/// Never mirrored: light comes from the left.
fn tree(name: &str, x: i32, y: i32) -> Decoration {
    Decoration { name: name.into(), x: x as f64 + 0.5, y: y as f64, flip: false }
}

/// Any plant but a tree, somewhere in the middle of its tile: `at` is from 0 to 1.
fn plant(name: &str, x: i32, y: i32, turned: bool, at: f64) -> Decoration {
    let flip = turned && ["tuft", "flower", "bush", "bulb"].iter().any(|k| name.starts_with(k));
    Decoration { name: name.into(), x: x as f64 + 0.35 + (0.65 - 0.35) * at, y: y as f64, flip }
}

/// The share of floor tiles where a tree would like to grow, and any other plant, in a level as lush as usual. Many of
/// them get in each other's way. These leave the story's levels with about as many of each as they have always had.
const TREES: f32 = 0.26;
const PLANTS: f32 = 0.41;
/// The thicker they stand the more get in each other's way, so twice as many plants take more than twice the seeds.
const CROWDING: f32 = 1.3;
/// The most free tiles that anything needs either side.
const WIDEST: i32 = 2;
/// How often those that found no place look again, now that some have grown and others have given up. Each time carries what
/// happens in one place a little further along its row: with two, to somebody 14 tiles away at the very most.
const LOOKS: usize = 2;

/// Something that would like to grow.
struct Seed {
    x: i32,
    growth: Growth,
    tree: bool,
    /// How many seeds there have to be, 1 being as usual, for this one to be among them. Whoever has the least comes first, so
    /// a lusher level has everything that a barer one has, in the same places, and more.
    needs: f32,
    fate: Fate,
}

#[derive(Clone, Copy, PartialEq)]
enum Fate {
    Open,
    Grows,
    GivesUp,
}

impl Seed {
    fn before(&self, o: &Self) -> bool {
        (self.needs, self.x, self.tree) < (o.needs, o.x, o.tree)
    }
}

/// Everything in a row that wants some of the same tiles as the nth, whatever becomes of it.
fn rivals(row: &[Seed], n: usize) -> impl Iterator<Item = &Seed> {
    let s = &row[n];
    let near = |o: &&Seed| (o.x - s.x).abs() <= 2 * WIDEST;
    let (left, right) = (row[..n].iter().rev().take_while(near), row[n + 1..].iter().take_while(near));
    left.chain(right).filter(|o| (o.x - s.x).abs() <= s.growth.2 + o.growth.2)
}

/// Decides who grows. That is whoever comes before all of its rivals, and they have to give up.
fn settle(row: &mut [Seed]) {
    for _ in 0..LOOKS {
        for n in 0..row.len() {
            if row[n].fate == Fate::Open && !rivals(row, n).any(|o| o.fate != Fate::GivesUp && o.before(&row[n])) {
                row[n].fate = Fate::Grows;
            }
        }
        for n in 0..row.len() {
            if row[n].fate == Fate::Open && rivals(row, n).any(|o| o.fate == Fate::Grows) {
                row[n].fate = Fate::GivesUp;
            }
        }
    }
}

/// The trees and the other plants of a level made in the builder, which is drawn afresh with every stroke of the brush. What
/// would like to grow on a tile goes by a roll of the dice for that tile alone, and whether it may by its neighbours. So
/// nothing moves unless something changes right beside it, and new ground has its plants at once.
fn sow(level: &Level, biome: &Biome, busy: &Busy, scatter: Scatter) -> (Vec<Decoration>, Vec<Decoration>) {
    let (mut trees, mut plants) = (Vec::new(), Vec::new());
    let seeds = (scatter.lush as f32).powf(CROWDING);
    let kinds = [(true, biome.trees, TREES, TREE_ROOM), (false, biome.ground, PLANTS, PLANT_ROOM)];
    let mut row: Vec<Seed> = Vec::new();
    for y in 0..level.h {
        let free: Vec<bool> = (0..level.w).map(|x| level.is_floor(x, y) && !busy.has(x, y)).collect();
        let clear = |x: i32, r: i32| x >= r && x + r < level.w && free[(x - r) as usize..=(x + r) as usize].iter().all(|f| *f);
        let roll = |x: i32, n: u32| chance::at(x, y, scatter.seed.wrapping_mul(31).wrapping_add(n));
        row.clear();
        for x in (0..level.w).filter(|x| free[*x as usize]) {
            for (tree, from, share, room) in kinds {
                let needs = roll(x, tree as u32) / share;
                if needs >= seeds {
                    continue;
                }
                let growth = pick(from, roll(x, 2 + tree as u32) as f64);
                if clear(x, growth.2) && level.headroom(x, y) >= room {
                    row.push(Seed { x, growth, tree, needs, fate: Fate::Open });
                }
            }
        }
        settle(&mut row);
        for s in row.iter().filter(|s| s.fate == Fate::Grows) {
            if s.tree {
                trees.push(tree(s.growth.0, s.x, y));
            } else {
                plants.push(plant(s.growth.0, s.x, y, roll(s.x, 4) < 0.5, roll(s.x, 5) as f64));
            }
        }
    }
    (trees, plants)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::song::songbook;
    use crate::engine::art::ART;
    use std::sync::Arc;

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

    /// Water takes away what would be under it, but for the stones, and moves nothing else.
    #[test]
    fn dry_plants_do_not_grow_under_water() {
        let level = |more: &str| {
            let text = format!("biome pinelight\nsize 160 30\nspawn 3 20\ngoal 150 20\nrock 0 20 40 10\nrock 40 24 60 6\nrock 100 20 60 10\n{more}");
            Level::parse("99", &text).unwrap()
        };
        for scatter in ["", "scatter 8\n"] {
            let (dry, wet) = (level(scatter), level(&format!("water 40 20 60 4\n{scatter}")));
            let (was, is) = (decorate(&dry, &ART), decorate(&wet, &ART));
            let bed = |d: &&Decoration| d.y == 24.0 && !d.name.starts_with("rock");
            assert!(was.iter().filter(bed).count() > 15 && is.iter().filter(bed).count() == 0);
            assert!(is.iter().any(|d| d.y == 24.0), "the stones stay");
            assert!(is.iter().eq(was.iter().filter(|d| !bed(d))));
        }
    }

    // ------------------------------------------------------------ levels made in the builder

    /// Every level of the game as if it had been made in the builder.
    fn scattered(seed: u32, lush: f64) -> Vec<Level> {
        let mut all: Vec<Level> = crate::game::levels().unwrap().into_iter().chain(crate::game::courses().unwrap()).map(Arc::unwrap_or_clone).collect();
        all.iter_mut().for_each(|l| l.scatter = Some(Scatter { seed, lush }));
        all
    }

    /// Only what was scattered, and not what the level asks for by name.
    fn grown(level: &Level) -> Vec<Decoration> {
        let mut all = decorate(level, &ART);
        for p in &level.props {
            let at = all.iter().position(|d| d.name == p.name && d.x == p.x && d.y == p.y as f64).unwrap();
            all.remove(at);
        }
        all
    }

    fn total(levels: &[Level]) -> usize {
        levels.iter().map(|l| grown(l).len()).sum()
    }

    /// Its row, and the tiles it needs along it.
    fn plot(biome: &Biome, d: &Decoration) -> (i32, i32, i32) {
        let r = biome.trees.iter().chain(biome.ground).find(|g| g.0 == d.name).unwrap().2;
        let x = d.x.floor() as i32;
        (d.y as i32, x - r, x + r)
    }

    #[test]
    fn plants_have_a_place_each_and_keep_clear_of_the_level() {
        for lush in [1.0, 4.0] {
            for level in scattered(3, lush) {
                let (biome, busy) = (&BIOMES[of(&level)], Busy::of(&level));
                let mut taken = std::collections::HashSet::new();
                for d in grown(&level) {
                    let (y, from, to) = plot(biome, &d);
                    let tree = biome.trees.iter().any(|t| t.0 == d.name);
                    for x in from..=to {
                        assert!(taken.insert((x, y)), "level {}: two things at {x},{y}", level.id);
                        assert!(level.is_floor(x, y) && !busy.has(x, y), "level {}: {} at {x},{y}", level.id, d.name);
                    }
                    let (x, room) = (d.x.floor() as i32, if tree { TREE_ROOM } else { PLANT_ROOM });
                    assert!(level.headroom(x, y) >= room && !(tree && d.flip), "level {}: {} at {x},{y}", level.id, d.name);
                    assert!((level.spawn.0 - x).abs() > 2 || y != level.spawn.1);
                }
            }
        }
    }

    /// A stroke of the brush changes nothing but what grows right there.
    #[test]
    fn plants_stay_where_they_are_unless_something_changes_beside_them() {
        let (mut edits, mut moved, mut far) = (0, 0, 0);
        for level in scattered(1, 2.0) {
            let was = grown(&level);
            for i in 0..12 {
                let (x, y) = ((chance::at(i, 1, 9) * level.w as f32) as i32, (chance::at(i, 2, 9) * level.h as f32) as i32);
                // Some floor is taken away, or something is put on it.
                let y = (y..level.h).find(|y| level.is_floor(x, *y)).unwrap_or(y);
                let mut other = level.clone();
                if i % 2 == 0 { other.cut(x, y, 1, 1) } else { other.springs.push((x, y, 5.0)) }
                let now = grown(&other);
                let changed = was.iter().filter(|d| !now.contains(d)).chain(now.iter().filter(|d| !was.contains(d)));
                for d in changed {
                    let aside = (d.x.floor() as i32 - x).abs();
                    assert!(aside <= 14 && (0..=12).contains(&(d.y as i32 - y)), "level {}: {d:?} minds a change at {x},{y}", level.id);
                    moved += 1;
                    far += (aside > 5) as i32;
                }
                // And they are drawn in the same order.
                let both = |a: &[Decoration], b: &[Decoration]| a.iter().filter(|d| b.contains(d)).cloned().collect::<Vec<_>>();
                assert_eq!(both(&was, &now), both(&now, &was));
                edits += 1;
            }
        }
        println!("{edits} changes, {moved} plants came or went, {far} of them more than 5 tiles away");
        assert!(moved > edits / 2 && moved < edits * 5 && far * 50 < moved, "{edits} {moved} {far}");
    }

    #[test]
    fn new_ground_has_plants_at_once() {
        let level = |more: &str| Level::parse("99", &format!("biome tangle\nsize 90 30\nscatter 8\nspawn 3 25\ngoal 80 25\nrock 0 25 90 5\n{more}")).unwrap();
        let (bare, drawn) = (grown(&level("")), grown(&level("rock 30 12 30 2\n")));
        let (up, down): (Vec<_>, Vec<_>) = drawn.into_iter().partition(|d| d.y == 12.0);
        assert!(up.len() > 5, "{up:?}");
        assert_eq!(down, bare);
    }

    #[test]
    fn another_seed_is_another_arrangement() {
        for (a, b) in [(1, 2), (0, u32::MAX), (77, 78)] {
            let (mut same, mut all) = (0, 0);
            for (l, m) in scattered(a, 1.0).iter().zip(&scattered(b, 1.0)) {
                let (l, m) = (grown(l), grown(m));
                same += l.iter().filter(|d| m.iter().any(|e| (&e.name, e.x.floor(), e.y) == (&d.name, d.x.floor(), d.y))).count();
                all += l.len();
            }
            assert!(same * 8 < all, "{same} of {all} are the same with seeds {a} and {b}");
        }
        assert_eq!(grown(&scattered(5, 1.0)[0]), grown(&scattered(5, 1.0)[0]));
    }

    /// From bare to as thick as it gets, everything that has come up stays where it is.
    #[test]
    fn a_lusher_level_only_gains_plants() {
        let steps = [0.0, 0.1, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0];
        let all: Vec<Vec<Vec<Decoration>>> = steps.iter().map(|lush| scattered(6, *lush).iter().map(grown).collect()).collect();
        assert!(all[0].iter().all(Vec::is_empty));
        for two in all.windows(2) {
            for (less, more) in two[0].iter().zip(&two[1]) {
                assert!(less.iter().all(|d| more.contains(d)));
            }
        }
        let many: Vec<usize> = all.iter().map(|l| l.iter().map(Vec::len).sum()).collect();
        assert!(many[..6].is_sorted_by(|a, b| a < b), "{many:?}");
        let twice = many[5] as f64 / many[3] as f64;
        assert!((1.7..2.2).contains(&twice), "twice as lush has {twice} times as many");
    }

    #[test]
    fn as_many_plants_as_the_original_had() {
        let trees = |levels: &[Level]| {
            let tree = |l: &Level, d: &Decoration| BIOMES[of(l)].trees.iter().any(|t| t.0 == d.name);
            levels.iter().map(|l| grown(l).iter().filter(|d| tree(l, d)).count()).sum::<usize>()
        };
        let (story, carnival) = (0..45, 45..61);
        for seed in [1, 2, 3] {
            let ours = scattered(seed, 1.0);
            let mut theirs = ours.clone();
            theirs.iter_mut().for_each(|l| l.scatter = None);
            for part in [story.clone(), carnival.clone()] {
                let (a, b) = (total(&ours[part.clone()]) as f64, total(&theirs[part.clone()]) as f64);
                assert!((a / b - 1.0).abs() < 0.1, "{a} plants where there were {b}");
                let (a, b) = (trees(&ours[part.clone()]) as f64, trees(&theirs[part]) as f64);
                assert!((a / b - 1.0).abs() < 0.2, "{a} trees where there were {b}");
            }
        }
    }
}
