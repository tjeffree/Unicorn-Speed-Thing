//! The story: what is told between levels, and the gifts chosen there. Every gift is kept to the end
//! of the run, so each one adds to those before it.
//!
//! `assets/story.json` is in the format the browser story editor writes.

use crate::sim::{HEARTS, MOST_HEARTS};
use crate::sim::mods::{Ability, Change, Mods, Source, Stat, StatMod};
use serde::Deserialize;
use std::collections::HashMap;

/// Health on the easiest difficulty. The levels are kinder on it too.
pub const EASY_HP: i32 = MOST_HEARTS;
/// What each difficulty is called, and its hearts.
pub const DIFFICULTIES: [(&str, i32); 3] = [("Lil' Bean", EASY_HP), ("Serious Business", HEARTS), ("Gamer", 1)];

#[derive(Debug, Deserialize)]
pub struct Story {
    sequence: Vec<Slot>,
    nodes: HashMap<String, Scene>,
}

#[derive(Debug, Deserialize)]
struct Slot {
    level_path: String,
    vignette_id: String,
}

#[derive(Debug, Deserialize)]
pub struct Scene {
    pub title: String,
    #[serde(rename = "body_bbcode")]
    pub body: String,
    #[serde(default)]
    pub choices: Vec<Choice>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Choice {
    /// What its clip is called.
    #[serde(default)]
    pub id: String,
    /// What the gift is called.
    #[serde(default)]
    pub name: String,
    pub label: String,
    /// What it changes for the better and for the worse, a line for each.
    #[serde(default)]
    pub gains: Vec<String>,
    #[serde(default)]
    pub costs: Vec<String>,
    #[serde(rename = "after_bbcode", default)]
    pub after: String,
    #[serde(default)]
    pub effects: Vec<Effect>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Effect {
    SetAbility { ability: Ability, enabled: bool },
    StatAdd { stat: Stat, add: f64 },
    StatMul { stat: Stat, mul: f64 },
}

impl Story {
    pub fn parse(text: &str) -> Result<Self, String> {
        let story: Story = serde_json::from_str(text).map_err(|e| format!("story.json: {e}"))?;
        for s in &story.sequence {
            if !story.nodes.contains_key(&s.vignette_id) {
                return Err(format!("story.json: there is no scene called {}", s.vignette_id));
            }
        }
        Ok(story)
    }

    /// The scene told before this level ("07"), if there is one.
    pub fn before(&self, level: &str) -> Option<&Scene> {
        let mark = format!("/L{level}_");
        let slot = self.sequence.iter().find(|s| s.level_path.contains(&mark))?;
        self.nodes.get(&slot.vignette_id)
    }

    pub fn scene(&self, id: &str) -> Option<&Scene> {
        self.nodes.get(id)
    }

    /// Every scene, in the order they are told.
    pub fn scenes(&self) -> impl Iterator<Item = &Scene> {
        self.sequence.iter().filter_map(|s| self.nodes.get(&s.vignette_id))
    }

    /// What was taken: for each scene so far, the place of the choice made there.
    pub fn gifts<'a>(&'a self, chosen: &'a [usize]) -> impl Iterator<Item = &'a Choice> {
        self.scenes().zip(chosen).filter_map(|(s, c)| s.choices.get(*c))
    }

    /// What a run is played with on this much health: those gifts, and how kind the levels are. Whatever plays one
    /// again has to start from the same.
    pub fn rules(&self, hp: i32, chosen: &[usize]) -> Mods {
        Mods { easy: hp == EASY_HP, ..self.mods(chosen) }
    }

    /// All those gifts together.
    pub fn mods(&self, chosen: &[usize]) -> Mods {
        let mut mods = Mods::default();
        for (i, gift) in self.gifts(chosen).enumerate() {
            gift.add_to(&mut mods, i as u8);
        }
        mods
    }
}

/// Something a gift changes, in words, and whether that is for the better.
#[derive(Debug, Clone, PartialEq)]
pub struct Upshot<'a> {
    pub helps: bool,
    pub words: &'a str,
}

impl Story {
    /// What a gift would change for somebody who has already chosen these.
    pub fn upshots<'a>(&'a self, chosen: &[usize], gift: &'a Choice) -> Vec<Upshot<'a>> {
        let before = self.mods(chosen);
        let mut after = before.clone();
        gift.add_to(&mut after, chosen.len() as u8);
        let can_blink = after.has(Ability::Blink);
        let mut list = Vec::new();
        if can_blink && !before.has(Ability::Blink) {
            list.push(Upshot { helps: true, words: "You can blink again" });
        }
        list.extend(gift.gains.iter().map(|w| Upshot { helps: true, words: w }));
        list.extend(gift.costs.iter().map(|w| Upshot { helps: false, words: w }));
        // Earlier gifts can have taken away what this one works on.
        if gift.is_about(Stat::Daring) && !can_blink {
            list.push(Upshot { helps: false, words: "No help until you can blink again" });
        }
        if gift.is_about(Stat::LaunchRest) && !after.has(Ability::WallStick) && !after.has(Ability::CeilingStick) {
            list.push(Upshot { helps: false, words: "No help while your horn sticks to nothing" });
        }
        list
    }
}

impl Choice {
    fn is_about(&self, what: Stat) -> bool {
        self.effects.iter().any(|e| matches!(e, Effect::StatAdd { stat, .. } | Effect::StatMul { stat, .. } if *stat == what))
    }

    /// This choice and nothing else.
    pub fn mods(&self) -> Mods {
        let mut mods = Mods::default();
        self.add_to(&mut mods, 0);
        mods
    }

    /// `gift` tells this choice's changes from those of others.
    fn add_to(&self, mods: &mut Mods, gift: u8) {
        for (i, e) in self.effects.iter().enumerate() {
            let (stat, change) = match *e {
                Effect::SetAbility { ability, enabled } => {
                    // What one gift took away another can give back.
                    mods.lost.retain(|a| *a != ability);
                    if !enabled {
                        mods.lost.push(ability);
                    }
                    continue;
                }
                Effect::StatAdd { stat, add } => (stat, Change::Add(add)),
                Effect::StatMul { stat, mul } => (stat, Change::Mul(mul)),
            };
            mods.apply(StatMod::new(Source::Story(gift, i as u8), stat, change, f64::INFINITY));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::assets;

    #[test]
    fn gifts_add_up() {
        let story = Story::parse(&assets::text("story.json")).unwrap();
        assert_eq!(story.scenes().count(), 7, "one for every colour");
        assert!(story.scenes().all(|s| s.choices.len() == 2 && s.choices.iter().all(|c| !c.name.is_empty())));
        let run = |chosen: &[usize]| story.mods(chosen).stat(Stat::MaxRunSpeed, 420.0);
        assert_eq!(run(&[]), 420.0);
        assert_eq!(run(&[1]), 460.0);
        assert_eq!(run(&[1, 0]), 575.0, "the second does not replace the first");
        // Iron takes blink away, and either kind of magic gives it back.
        assert!(!story.mods(&[1, 0, 0]).has(Ability::Blink));
        assert!(story.mods(&[1, 0, 0, 0]).has(Ability::Blink) && story.mods(&[1, 0, 0, 1]).has(Ability::Blink));
        assert_eq!(story.gifts(&[0, 1]).map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Stardust", "Rhythm"]);
    }
}
