//! Replays inputs recorded in the original Godot game through this one, at the original's 60 ticks
//! a second, and checks that the unicorn goes to the same places. The levels are as they were then:
//! some have changed since, to close shortcuts.
//!
//! `godot_runs.txt` has the inputs of every tick, and where the unicorn was once every 30. Set PARITY=1
//! and pass `-- --nocapture` to see every difference.

mod common;

use common::*;
use unicorn::sim::{Controls, Outcome, Sim, V2};

/// Pixels. Godot finds the ground by halving each step eight times, which leaves enough noise on
/// slopes to gain a pixel or two on a long one.
const CLOSE: f64 = 8.0;

/// How many of the 328 recordings end the same way here. The rest part for known reasons, each
/// looked into: the horn could catch on seams inside Godot's walls, every 16 tiles, and there are
/// none here; and where a pixel decides whether a step is clipped, a recording cannot react.
const SAME: usize = 295;

struct Mark {
    tick: usize,
    pos: V2,
    vel: V2,
    floor: bool,
    hp: i32,
}

struct Run {
    level: String,
    job: String,
    ticks: usize,
    controls: Vec<u8>,
    marks: Vec<Mark>,
}

fn runs() -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for line in std::fs::read_to_string("tests/godot_runs.txt").unwrap().lines() {
        let (kind, rest) = line.split_once(' ').unwrap();
        if kind == "run" {
            let w: Vec<&str> = rest.split(' ').collect();
            out.push(Run {
                level: w[0].into(),
                job: w[1].into(),
                ticks: w[2].parse().unwrap(),
                controls: Vec::new(),
                marks: Vec::new(),
            });
            continue;
        }
        let run = out.last_mut().unwrap();
        for word in rest.split(' ').filter(|w| !w.is_empty()) {
            if kind == "c" {
                let (n, c) = word.split_once(':').unwrap();
                run.controls.extend(std::iter::repeat_n(c.parse::<u8>().unwrap(), n.parse().unwrap()));
            } else {
                let v: Vec<f64> = word.split(',').map(|v| v.parse().unwrap()).collect();
                run.marks.push(Mark {
                    tick: v[0] as usize,
                    pos: V2::new(v[1], v[2]),
                    vel: V2::new(v[3], v[4]),
                    floor: v[5] == 1.0,
                    hp: v[6] as i32,
                });
            }
        }
    }
    out
}

fn controls(m: u8) -> Controls {
    let on = |b: u8| m & b != 0;
    Controls {
        x: on(2) as i32 as f64 - on(1) as i32 as f64,
        down: on(4),
        jump: on(8),
        kick: on(16),
        jump_pressed: on(32),
        kick_pressed: on(64),
        jump_released: on(128),
    }
}

#[test]
fn moves_exactly_like_the_original() {
    let levels = levels_in("tests/godot_levels");
    let story = godot_story();
    let runs = runs();
    let results = parallel(&runs, |run| {
        let level = levels.iter().find(|l| l.id == run.level).unwrap();
        let mods = match run.job.split_once('+') {
            Some((_, choice)) => {
                let (scene, n) = choice.rsplit_once('_').unwrap();
                story_mods(&story, scene, n.parse().unwrap())
            }
            None => Default::default(),
        };
        let mut sim = Sim::original(level.clone(), 5, mods);
        let mut marks = run.marks.iter().peekable();
        let mut worst: f64 = 0.0;
        for (i, m) in run.controls.iter().enumerate() {
            // The last recorded tick is the one after the goal was touched.
            if sim.outcome != Outcome::Playing {
                break;
            }
            sim.step(&controls(*m));
            let Some(k) = marks.next_if(|k| k.tick == i + 1) else { continue };
            let b = &sim.player.body;
            let off = b.pos.distance(k.pos);
            worst = worst.max(off);
            if off > CLOSE || sim.hp != k.hp || off < 1.0 && b.on_floor != k.floor {
                return Err(format!(
                    "{} {}: tick {}: at {:.2} going {:.0} floor {} health {}, not {:.2} going {:.0} floor {} health {}",
                    run.level, run.job, k.tick, b.pos, b.vel, b.on_floor, sim.hp, k.pos, k.vel, k.floor, k.hp
                ));
            }
        }
        if sim.outcome != Outcome::Finished {
            return Err(format!("{} {}: {:?} after {} ticks, not finished", run.level, run.job, sim.outcome, sim.ticks));
        }
        Ok((worst, sim.ticks as i64 - (run.ticks as i64 - 1)))
    });

    let bad: Vec<&String> = results.iter().filter_map(|r| r.as_ref().err()).collect();
    let good: Vec<&(f64, i64)> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
    if std::env::var("PARITY").is_ok() {
        bad.iter().for_each(|b| println!("{b}"));
        let worst = good.iter().map(|g| g.0).fold(0.0, f64::max);
        println!("{} of {} the same, furthest {worst:.3} px", good.len(), results.len());
        let mut late = std::collections::BTreeMap::new();
        good.iter().for_each(|g| *late.entry(g.1).or_insert(0) += 1);
        println!("finish tick difference: {late:?}");
    }
    assert!(good.len() >= SAME, "only {} of {} runs match, first: {}", good.len(), results.len(), bad[0]);
}
