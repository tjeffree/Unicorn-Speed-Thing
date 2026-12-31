//! Everything there is to build with, as it is laid out along the foot of the builder.

use super::super::HAS_SKY;
use super::super::biome::BIOMES;
use super::plan::{DAY, Kind, LEFT, NIGHT, RIGHT, Thing, UP};
use crate::engine::assets;
use crate::sim::level::Material;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stuff {
    /// Land that follows the pointer, with slopes where it rises and falls.
    Hills,
    Ramp,
    Ground(Material),
    /// Which kind, which way it points and whether it is a gold one.
    Thing(Kind, u8, bool),
    /// A picture of the biome's own.
    Prop(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub stuff: Stuff,
    pub name: &'static str,
    /// What it does, for whoever has not met it.
    pub says: &'static str,
}

const fn part(stuff: Stuff, name: &'static str, says: &'static str) -> Part {
    Part { stuff, name, says }
}

pub const TABS: &[&str] = if HAS_SKY {
    &["Land", "Dangers", "Helpers", "Carnival", "Night sky", "Scenery"]
} else {
    &["Land", "Dangers", "Helpers", "Carnival", "Scenery"]
};
/// The place of the one whose parts go by the biome.
pub const SCENERY: usize = TABS.len() - 1;

const LAND: [Part; 9] = [
    part(Stuff::Hills, "Hills", "Draw the line of the land. It fills in below, and makes the slopes by itself."),
    part(Stuff::Ground(Material::Rock), "Rock", "Solid ground. The horn sticks to it."),
    part(Stuff::Ground(Material::Wood), "Wood", "The same as rock, but looks lighter. Good for ledges and posts."),
    part(Stuff::Ground(Material::Bedrock), "Bedrock", "Like rock, but nobody can blink through it."),
    part(Stuff::Ramp, "Ramp", "Drag from one end to the other. Running down one builds up speed."),
    part(Stuff::Ground(Material::Rainbow), "Rainbow", "A launch keeps its direction on it, uphill and down."),
    part(Stuff::Ground(Material::Rubber), "Rubber", "Throws back whatever runs into it. The horn does not stick."),
    CLOUD,
    part(Stuff::Ground(Material::Pool), "Toxic pool", "Looks like ground. Hurts for as long as it is touched."),
];
const CLOUD: Part = part(Stuff::Ground(Material::Cloud), "Cloud", "Land with the horn out and it sticks. Launch along it, or straight up with no direction held.");

const DANGERS: [Part; 3] = [
    part(Stuff::Thing(Kind::Bramble, 0, false), "Thorns", "One hit, and a bounce. Drag sideways for more."),
    part(Stuff::Thing(Kind::Anemone, 0, false), "Shy anemone", "Opens and shuts to a beat. Click one to move it along the beat."),
    part(Stuff::Thing(Kind::Shard, 0, false), "Falling spike", "Hangs from a ceiling, and falls when somebody comes near."),
];

const HELPERS: [Part; 9] = [
    part(Stuff::Thing(Kind::Spring, 0, false), "Spring", "Throws the unicorn up. Pull the dot to say how high."),
    part(Stuff::Thing(Kind::Crumble, 0, false), "Crumbler", "Falls away soon after it is stood on, and comes back."),
    part(Stuff::Thing(Kind::Sparkle, 0, false), "Sparkle", "Gives blink back at once."),
    part(Stuff::Thing(Kind::Wind, RIGHT, false), "Wind", "Faster with it, slower against it. Turn it with R."),
    part(Stuff::Thing(Kind::Wind, UP, false), "Updraft", "Carries the unicorn up. Hold jump to rise."),
    part(Stuff::Thing(Kind::Bell, 0, false), "Bell", "Touch it, and every chime is solid for two and a half seconds."),
    part(Stuff::Thing(Kind::Chime, 0, false), "Chime", "Only there while a bell rings."),
    part(Stuff::Thing(Kind::Speed, 0, false), "Speed boost", "Runs twice as fast for twelve seconds. Once an attempt."),
    part(Stuff::Thing(Kind::Paper, 0, false), "Paper", "Bursts for a launch, and is a wall to anybody slower. Turn it with R."),
];

const CARNIVAL: [Part; 7] = [
    part(Stuff::Thing(Kind::Swing, 0, false), "Lantern", "Catches whoever flies past beneath it. Jump at the end of the swing."),
    part(Stuff::Thing(Kind::Swing, 0, true), "Gold lantern", "Goes right round, and lets go the way you are going."),
    part(Stuff::Thing(Kind::Balloon, 0, false), "Balloon", "Bursts on the horn and throws you up."),
    part(Stuff::Thing(Kind::Cannon, 0, false), "Cannon", "Jump as the marker is in the middle. Pull the dot to aim it."),
    part(Stuff::Thing(Kind::Cannon, 0, true), "Gold cannon", "Fires further."),
    part(Stuff::Thing(Kind::Paper, 1, true), "Gold paper", "Wants more speed than a plain launch."),
    part(Stuff::Ground(Material::Rubber), "Rubber", "Throws back whatever runs into it. The horn does not stick."),
];

const SKY: [Part; 8] = [
    part(Stuff::Thing(Kind::Kicker, RIGHT, false), "Kicker", "A spring on a wall. Throws you off just as hard every time. Drag down for a longer one."),
    CLOUD,
    part(Stuff::Thing(Kind::Wire, 0, false), "Wire", "The horn slides along it, faster downhill. Drag to its other end."),
    part(Stuff::Thing(Kind::Wire, 0, true), "Gold wire", "Pulls you from the end you begin at to the other, uphill too."),
    part(Stuff::Thing(Kind::Wink, DAY, false), "Day block", "Only there by day. Every blink turns day into night, and back. It is day at first."),
    part(Stuff::Thing(Kind::Wink, NIGHT, false), "Night block", "Only there by night. Every blink turns day into night, and back. It is day at first."),
    part(Stuff::Thing(Kind::Firefly, 0, false), "Firefly", "The goal stays shut until every one has been found. Seven at the most."),
    part(Stuff::Thing(Kind::Dark, RIGHT, false), "The dark", "Comes after the unicorn from here, at a steady speed. Turn it with R."),
];

const SIGNS: [Part; 5] = [
    part(Stuff::Thing(Kind::Hint, 0, false), "Sign", "Says something to whoever comes near. Click one to write on it."),
    part(Stuff::Thing(Kind::Arrow, RIGHT, false), "Arrow", "Points the way. Turn it with R."),
    part(Stuff::Thing(Kind::Arrow, LEFT, false), "Arrow back", "Points the way. Turn it with R."),
    part(Stuff::Thing(Kind::Arrow, UP, false), "Arrow up", "Points the way. Turn it with R."),
    part(Stuff::Thing(Kind::Eye, 0, false), "Watchful eye", "Opens for the unicorn and follows it about."),
];

/// The parts under a tab. Scenery is the biome's own.
pub fn parts(tab: usize, biome: usize) -> Vec<Part> {
    match tab {
        0 => LAND.into_iter().filter(|p| HAS_SKY || *p != CLOUD).collect(),
        1 => DANGERS.to_vec(),
        2 => HELPERS.to_vec(),
        3 => CARNIVAL.to_vec(),
        4 if HAS_SKY => SKY.to_vec(),
        _ => {
            let folder = format!("images/biomes/{}/props/", BIOMES[biome.min(BIOMES.len() - 1)].key);
            let pictures = assets::names(&folder).map(|n| n[folder.len()..].trim_end_matches(".png")).collect::<Vec<_>>();
            let props = pictures.into_iter().map(|n| part(Stuff::Prop(n), "", "Only to look at. Turn it with R. Plants scatter themselves, and keep clear of these."));
            SIGNS.into_iter().chain(props).collect()
        }
    }
}

impl Part {
    /// What a click puts down, with its corner in this tile.
    pub fn thing(&self, x: f64, y: f64) -> Option<Thing> {
        Some(match self.stuff {
            Stuff::Thing(kind, way, gold) => {
                let mut t = Thing { way, gold, ..Thing::new(kind, x, y) };
                match kind {
                    Kind::Wind => {
                        t.n = super::edit::usual_wind(way);
                        (t.w, t.h) = if way == UP { (3, 7) } else { (8, 3) };
                    }
                    // Gold paper is only paper that wants more.
                    Kind::Paper if gold => (t.n, t.gold, t.way) = (1500.0, false, 0),
                    _ => {}
                }
                t
            }
            Stuff::Prop(name) => Thing { words: name.into(), ..Thing::new(Kind::Prop, x + 0.5, y) },
            _ => return None,
        })
    }

    /// Its name. Pictures go by the name of their file.
    pub fn title(&self) -> String {
        let Stuff::Prop(name) = self.stuff else { return self.name.into() };
        let words = name.trim_end_matches("_a").trim_end_matches("_b").trim_end_matches("_c").replace('_', " ");
        let mut letters = words.chars();
        letters.next().map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
    }

    /// Whether it is painted on and not put down.
    pub fn is_land(&self) -> bool {
        matches!(self.stuff, Stuff::Hills | Stuff::Ramp | Stuff::Ground(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::art::Art;

    #[test]
    fn every_kind_of_thing_can_be_had_and_every_picture_exists() {
        let art = Art::load();
        let mut kinds: Vec<Kind> = Vec::new();
        for (b, biome) in BIOMES.iter().enumerate() {
            for tab in 0..TABS.len() {
                let parts = parts(tab, b);
                assert!((3..=24).contains(&parts.len()), "{} has {} parts under {}", biome.name, parts.len(), TABS[tab]);
                for p in parts {
                    assert!(!p.title().is_empty() && p.says.len() > 8);
                    kinds.extend(p.thing(3.0, 4.0).map(|t| t.kind));
                    if let Stuff::Prop(name) = p.stuff {
                        assert!(art.find(&format!("biomes/{}/props/{name}", biome.key)).is_some(), "{name}");
                    }
                }
            }
        }
        for k in Kind::ALL {
            let should = HAS_SKY || k < Kind::Kicker;
            assert_eq!(kinds.contains(&k), should, "whether there is a way to get a {}", k.nature().name);
        }
        let cloud = |tab| parts(tab, 0).iter().any(|p| p.stuff == Stuff::Ground(Material::Cloud));
        assert_eq!((0..TABS.len()).any(cloud), HAS_SKY);
    }
}
