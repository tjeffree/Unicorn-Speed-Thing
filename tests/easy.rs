//! The easiest difficulty, where the levels themselves are kinder.

mod common;

use common::{levels, parallel, story};
use std::collections::BTreeSet;
use std::sync::Arc;
use unicorn::sim::bot::{self, Style};
use unicorn::sim::level::Level;
use unicorn::sim::mods::Mods;
use unicorn::sim::{Controls, Outcome, PLAY_RATE, Sim};

/// Plays a small level holding right for so long and then nothing.
fn stand(ground: &str, mods: &Mods, right: u32, mut look: impl FnMut(&Sim)) {
    let text = format!("name T\nbiome dunes\ntags t\nsize 60 30\nspawn 5 20\ngoal 55 28\nrock 0 28 60 2\n{ground}");
    let level = Arc::new(Level::parse("99", &text).unwrap());
    let mut sim = Sim::new(level, PLAY_RATE, 5, mods.clone());
    sim.settle();
    for t in 0..PLAY_RATE.hz() * 14 {
        sim.step(&Controls { x: (t < right) as i32 as f64, ..Controls::default() });
        look(&sim);
    }
}

/// How long something was so the first time, and how long it then was not, in 60ths of a second.
fn spells(seen: &[bool]) -> (f64, f64) {
    let start = seen.iter().position(|s| *s).expect("it never was");
    let on = seen[start..].iter().take_while(|s| **s).count();
    let off = seen[start + on..].iter().take_while(|s| !**s).count();
    (on as f64 / PLAY_RATE.0 as f64, off as f64 / PLAY_RATE.0 as f64)
}

/// Everything that is kinder, in 60ths of a second: how long a crumbling platform holds and is gone, a bell rings, a
/// loose spike shakes, an anemone is open and shut, and blink takes to come back.
fn kindness(mods: &Mods) -> [f64; 7] {
    let mut seen: [Vec<bool>; 4] = Default::default();
    stand("crumble 4 20 3", mods, 0, |s| {
        let c = &s.gadgets.crumbles[0];
        seen[0].push(c.offset.x != 0.0);
        seen[1].push(c.offset.y != 0.0);
    });
    let (holds, gone) = (spells(&seen[0]).0, spells(&seen[1]).0);
    let mut rings = Vec::new();
    // Past a bell, and away from it.
    stand("rock 0 20 60 1\nbell 8 18\nchime 20 10 2", mods, 400, |s| rings.push(s.gadgets.chimes[0].there && s.player.rect().min.x > 9.0 * 64.0 + 5.0));
    stand("rock 0 20 60 1\nshard 6 14 3", mods, 0, |s| seen[2].push(s.gadgets.shards[0].shake != 0.0 && s.gadgets.shards[0].fallen == 0.0));
    stand("rock 0 20 60 1\nanemone 20 20 1", mods, 0, |s| seen[3].push(s.gadgets.anemones[0].frame >= 2));
    let (open, shut) = spells(&seen[3]);
    let blink = Sim::new(levels()[0].clone(), PLAY_RATE, 5, mods.clone()).player.blink_cooldown_total() * 60.0;
    [holds, gone, spells(&rings).0, spells(&seen[2]).0, open, shut, blink]
}

/// What the other difficulties, trials and the carnival have is what everybody had before there was an easier one.
#[test]
fn only_the_easiest_difficulty_is_kinder() {
    let story = story();
    let usual = [40.0, 150.0, 150.0, 18.0, 70.0, 100.0, 300.0];
    let near = |a: [f64; 7], b: [f64; 7]| a.iter().zip(&b).all(|(a, b)| (a - b).abs() <= 1.5);
    for mods in [Mods::default(), story.rules(5, &[]), story.rules(1, &[])] {
        let k = kindness(&mods);
        assert!(!mods.easy && near(k, usual), "{k:?}");
    }
    let k = kindness(&story.rules(10, &[]));
    assert!(near(k, [70.0, 90.0, 240.0, 32.0, 40.0, 130.0, 240.0]), "{k:?}");
    // It adds up with the gifts: an echo is as much longer as ever.
    let echo = [0, 0, 0, 0, 0, 0];
    let ringing = |hp: i32| (0..2).map(|g| kindness(&story.rules(hp, &[&echo[..5], &[g]].concat()))[2]).fold(0.0, f64::max);
    assert!((ringing(5) - 210.0).abs() < 1.5 && (ringing(10) - 336.0).abs() < 1.5, "{} {}", ringing(5), ringing(10));
    // Nothing about it is a gift, so nothing shows in the mane or beside the hearts.
    assert!(story.rules(10, &[]).stats.is_empty() && story.rules(10, &[]).lost.is_empty());
}

/// The cautious bot is a beginner who takes care, and gets everywhere without losing any more than usual.
#[test]
fn a_careful_beginner_finishes_every_level() {
    let story = story();
    let mut told = 0;
    let mut runs = Vec::new();
    for level in levels() {
        told += story.before(&level.id).is_some() as usize;
        // Without gifts, with the first of every two, and with the second, but not the stampede, which is too quick for it.
        let second = |i: usize| (i != 4) as usize;
        let gifts: BTreeSet<Vec<usize>> = [vec![], vec![0; told], (0..told).map(second).collect()].into();
        runs.extend(gifts.into_iter().map(|g| (level.clone(), g)));
    }
    let bad = parallel(&runs, |(level, gifts)| {
        let play = |hp| bot::run(level, Style::Safe(32.0), hp, &story.rules(hp, gifts), PLAY_RATE.hz() * 100, |_| ()).0;
        let (easy, usual) = (play(10), play(5));
        let lost = 10 - easy.hp;
        println!("{} {gifts:?}: {:.1} s and {lost} hearts, usually {:.1} s and {}", level.id, easy.ticks as f64 / 240.0, usual.ticks as f64 / 240.0, 5 - usual.hp);
        (easy.outcome != Outcome::Finished || lost > 5 - usual.hp).then(|| format!("{} {gifts:?}", level.id))
    });
    let bad: Vec<_> = bad.into_iter().flatten().collect();
    assert!(bad.is_empty(), "too much for a beginner: {bad:?}");
}
