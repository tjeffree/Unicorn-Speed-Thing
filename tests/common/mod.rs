//! Shared by the tests that play whole levels.
#![allow(dead_code)]

use std::sync::Arc;
use unicorn::game::story::Story;
use unicorn::sim::bot::{self, Bot, Style};
use unicorn::sim::level::{Level, id_of};
use unicorn::sim::mods::Mods;
use unicorn::sim::{Outcome, PLAY_RATE, Sim, V2};
use unicorn::threads;

/// A launch off a low roof, holding right ever after.
pub const LAUNCH: &str = "right\nuntil x>=12\nceiling\n";

/// Plays a small level made of `ground` with a script for so many seconds, looking after every tick.
pub fn play_small(ground: &str, script: &str, mods: &Mods, seconds: u32, look: impl FnMut(&Sim)) -> Sim {
    let text = format!("name Test\nbiome rainbow\ntags t\n{ground}\n[fast]\n{script}");
    let level = Arc::new(Level::parse("99", &text).unwrap());
    bot::run(&level, Style::Fast, 5, mods, PLAY_RATE.hz() * seconds, look).0
}

/// Plays a level as it is meant to be played, for so many seconds at the most, by somebody who is about so many seconds early or
/// late with everything.
pub fn act(level: &Arc<Level>, script: &str, hands: Option<(u32, f64)>, seconds: u32, mut look: impl FnMut(&Sim)) -> Sim {
    let lines = script.lines().map(|l| l.split('#').next().unwrap().trim()).filter(|l| !l.is_empty());
    let mut bot = Bot::scripted(lines);
    if let Some((seed, seconds)) = hands {
        bot = bot.unsteady(seed, seconds);
    }
    let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
    while sim.outcome == Outcome::Playing && sim.ticks < PLAY_RATE.hz() * seconds {
        sim.step(&bot.play());
        bot.watch(&sim);
        look(&sim);
        if bot.is_over() && sim.player.body.vel == V2::ZERO && sim.player.loaded().is_none() {
            break;
        }
    }
    sim
}

/// Where the unicorn is, in tiles.
pub fn tiles(sim: &Sim) -> V2 {
    sim.player.body.pos / 64.0
}

pub fn levels() -> Vec<Arc<Level>> {
    levels_in("assets/levels")
}

pub fn levels_in(folder: &str) -> Vec<Arc<Level>> {
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "lvl"))
        .collect();
    files.sort();
    let read = |p: &std::path::PathBuf| {
        let id = id_of(p.file_name().unwrap().to_str().unwrap());
        Arc::new(Level::parse(id, &std::fs::read_to_string(p).unwrap()).unwrap())
    };
    files.iter().map(read).collect()
}

pub fn story() -> Story {
    Story::parse(&std::fs::read_to_string("assets/story.json").unwrap()).unwrap()
}

/// The story as it was in the Godot game, where each choice replaced the last.
pub fn godot_story() -> Story {
    Story::parse(&std::fs::read_to_string("tests/godot_story.json").unwrap()).unwrap()
}

/// The changes made by a choice, given its scene and its place in the list.
pub fn story_mods(story: &Story, scene: &str, choice: usize) -> Mods {
    story.scene(scene).unwrap().choices[choice].mods()
}

/// Runs `job` for every item on all cores, keeping the order of the results.
pub fn parallel<T: Sync, R: Send>(items: &[T], job: impl Fn(&T) -> R + Sync) -> Vec<R> {
    threads::parallel(items, threads::all(), |_, item| job(item))
}
