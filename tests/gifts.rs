//! The clips on the story screens: each one shows its gift doing what it is for, and a unicorn without the gift
//! not managing it.
//!
//! `cargo test --test gifts -- --nocapture` prints how each comes out.

mod common;

use common::*;
use std::sync::Arc;
use unicorn::game::clip::{self, Acted};
use unicorn::sim::PLAY_RATE;
use unicorn::sim::mods::Mods;

struct Shown {
    id: String,
    height: f32,
    with: Acted,
    without: Acted,
}

fn clips() -> Vec<Shown> {
    let story = story();
    let choices: Vec<_> = story.scenes().flat_map(|s| &s.choices).collect();
    parallel(&choices, |c| {
        let level = Arc::new(clip::level(&c.id).unwrap());
        let with = clip::act(&level, &c.mods(), None);
        let without = clip::act(&level, &Mods::default(), Some(with.ticks));
        Shown { id: c.id.clone(), height: level.h as f32 * 64.0, with, without }
    })
}

#[test]
fn every_gift_is_shown_to_make_a_difference() {
    let mut bad = Vec::new();
    for c in clips() {
        let seconds = c.with.ticks as f32 / PLAY_RATE.hz() as f32;
        let apart = |tick: u32| {
            let (a, b) = (c.with.trace.at(tick as f64).unwrap(), c.without.trace.at(tick as f64).unwrap());
            (a.x - b.x).hypot(a.y - b.y)
        };
        let end = c.with.trace.points.last().unwrap();
        let other = c.without.trace.points.last().unwrap();
        let parted = (0..c.with.ticks).find(|t| apart(*t) > 100.0).map(|t| t as f32 / PLAY_RATE.hz() as f32);
        println!(
            "{:20} {seconds:.1} s, parted at {parted:?}, with {:.1},{:.1} hurt {} died {}, without {:.1},{:.1} hurt {} died {}",
            c.id,
            end.x / 64.0,
            end.y / 64.0,
            c.with.hurt.len(),
            c.with.trace.died,
            other.x / 64.0,
            other.y / 64.0,
            c.without.hurt.len(),
            c.without.trace.died,
        );
        let mut say = |what: &str| bad.push(format!("{}: {what}", c.id));
        if c.with.trace.died || !c.with.hurt.is_empty() {
            say("the gift does not get it through");
        }
        if !(1.5..5.0).contains(&seconds) {
            say("it should take a few seconds");
        }
        // Early enough for there to be time to see it.
        if parted.is_none_or(|t| t > seconds - 0.4) {
            say("nobody could see the difference");
        }
        if c.with.trace.points.iter().any(|p| p.y < 40.0 || p.y > c.height) {
            say("it leaves the picture");
        }
        if (c.with.laughs > 0) != (c.id == "deny_it") {
            say("only thick skin laughs");
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// What the card says has to fit on it.
#[test]
fn every_gift_says_what_it_changes() {
    let story = story();
    let scenes: Vec<_> = story.scenes().collect();
    for n in 0..1usize << scenes.len() {
        let taken: Vec<usize> = (0..scenes.len()).map(|i| n >> i & 1).collect();
        for (i, scene) in scenes.iter().enumerate() {
            for c in &scene.choices {
                let said = story.upshots(&taken[..i], c);
                assert!((1..=3).contains(&said.len()), "{}: {said:?}", c.id);
                assert!(said.iter().any(|u| u.helps), "{}: {said:?}", c.id);
            }
        }
    }
    // The Iron Band takes blink away, and whichever gift comes in Tangleglow gives it back.
    let says = |taken: &[usize], choice: usize, words: &str| {
        let c = &scenes[taken.len()].choices[choice];
        story.upshots(taken, c).iter().any(|u| u.words.contains(words))
    };
    assert!(says(&[1, 0, 0], 0, "blink again") && says(&[1, 0, 0], 1, "blink again") && !says(&[0, 0, 0], 0, "blink again"));
    // Until then being admired is no help, and neither is a bright voice to a horn that sticks to nothing.
    assert!(says(&[1, 0], 0, "No help") && !says(&[0, 0], 0, "No help"));
    assert!(says(&[0, 0, 0, 0, 1], 1, "No help") && !says(&[1, 0, 0, 0, 1], 1, "No help") && !says(&[0, 0, 0, 0, 0], 1, "No help"));
}
