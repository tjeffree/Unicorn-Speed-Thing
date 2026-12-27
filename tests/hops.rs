//! Small jumps, one after another, going uphill: they build up speed, and nothing else does.
//!
//! `cargo test --test hops -- --nocapture` prints how much.

mod common;

use common::story;
use std::sync::Arc;
use unicorn::sim::level::Level;
use unicorn::sim::mods::Mods;
use unicorn::sim::player::Rate;
use unicorn::sim::{Controls, Event, PLAY_RATE, Sim};

/// Tiles before the hill: too few to gallop, or enough.
const RUNNING: i32 = 3;
const GALLOPING: i32 = 18;

/// How somebody hops: how long jump is held, and how long after landing it is pressed again, in seconds. Below zero is
/// before landing.
#[derive(Clone, Copy)]
struct Hops {
    held: f64,
    pause: f64,
}

const NEAT: Hops = Hops { held: 0.07, pause: 0.03 };
const NONE: Hops = Hops { held: 0.0, pause: f64::INFINITY };

#[derive(Debug, Clone, Default)]
struct Climb {
    /// At each jump, the extra speed built up so far as a share of the usual.
    hops: Vec<f64>,
    /// The fastest between each jump and the next.
    speeds: Vec<f64>,
    fastest: f64,
    /// Seconds from the foot of the hill to however far along it was to go.
    took: f64,
}

/// A hill of so many rows between columns 20 and 200: `up26`, `up45`, the mirror image of either, or none at all.
fn hill(kind: &str, rows: i32, before: i32) -> Arc<Level> {
    let wide = if kind.ends_with("26") { rows * 2 } else { rows };
    let top = 40 - rows;
    let text = match kind {
        "flat" => format!("spawn {} 40\ngoal 210 40\nrock 0 40 220 20", 20 - before),
        _ if kind.starts_with("up") => {
            format!("spawn {} 40\ngoal 210 {top}\nrock 0 40 20 20\n{kind} 20 40 {rows}\nrock {} {top} {} {}", 20 - before, 20 + wide, 200 - wide, 60 - top)
        }
        _ => format!("spawn {} 40\ngoal 8 {top}\nrock 200 40 20 20\n{kind} {} {top} {rows}\nrock 0 {top} {} {}", 199 + before, 200 - wide, 200 - wide, 60 - top),
    };
    small(&text)
}

fn small(text: &str) -> Arc<Level> {
    Arc::new(Level::parse("99", &format!("name T\nbiome dunes\ntags t\nsize 220 60\n{text}")).unwrap())
}

/// Hops along for so many tiles from the foot of the hill, looking after every tick. `look` is told how far it is.
fn hop(level: &Arc<Level>, rate: Rate, mods: &Mods, how: Hops, tiles: f64, mut look: impl FnMut(&Sim, f64)) -> Climb {
    let mut sim = Sim::new(level.clone(), rate, 5, mods.clone());
    sim.settle();
    let (way, dt) = (if level.goal.0 > level.spawn.0 { 1.0 } else { -1.0 }, rate.dt());
    let hold = Controls { x: way, ..Controls::default() };
    let (mut since, mut landed, mut was) = (f64::INFINITY, 0.0, Controls::default());
    let (mut out, mut began) = (Climb::default(), None);
    let along = |sim: &Sim| {
        let r = sim.player.rect();
        if way > 0.0 { r.max.x / 64.0 - 20.0 } else { 200.0 - r.min.x / 64.0 }
    };
    while sim.ticks < rate.hz() * 20 && along(&sim) < tiles {
        let floor = sim.player.body.on_floor;
        landed = if floor { landed + dt } else { 0.0 };
        since += dt;
        // Whoever jumps before landing sees it coming.
        let soon = how.pause < 0.0 && !floor && {
            let mut next = sim.clone();
            (0..(-how.pause / dt).round() as i32).any(|_| {
                next.step(&hold);
                next.player.body.on_floor
            })
        };
        if along(&sim) > -0.5 && since > how.held + 0.02 && (floor && landed > how.pause || soon) {
            since = 0.0;
        }
        let now = Controls { jump: since < how.held, ..hold }.after(&was);
        was = now;
        sim.step(&now);
        if sim.events.contains(&Event::Jump) {
            out.hops.push(sim.events.iter().find_map(|e| if let Event::Hop(x) = e { Some(*x) } else { None }).unwrap_or(0.0));
            out.speeds.push(0.0);
        }
        let (v, far) = (sim.player.body.vel.x * way, along(&sim));
        if far >= 0.0 {
            began.get_or_insert(sim.ticks);
            out.fastest = out.fastest.max(v);
        }
        if let Some(s) = out.speeds.last_mut() {
            *s = s.max(v);
        }
        look(&sim, far);
    }
    out.took = (sim.ticks - began.expect("it never got to the hill")) as f64 * dt;
    out
}

fn climb(kind: &str, before: i32, how: Hops, tiles: f64) -> Climb {
    hop(&hill(kind, 30, before), PLAY_RATE, &Mods::default(), how, tiles, |_, _| ())
}

#[test]
fn each_small_jump_up_a_hill_is_faster_than_the_last() {
    for (kind, mirror, tiles) in [("up26", "down26", 12.0), ("up45", "down45", 6.0)] {
        for (before, usual) in [(RUNNING, 420.0), (GALLOPING, 525.0)] {
            let (run, c) = (climb(kind, before, NONE, tiles), climb(kind, before, NEAT, tiles));
            println!("{kind} from {usual}: {:.2} s, or {:.2} s hopping: {:.0?}", run.took, c.took, c.speeds);
            assert_eq!(c.hops[0], 0.0, "the first is only a jump");
            assert!((c.speeds[0] - usual).abs() < 1.0 && c.speeds[2] > usual + 75.0, "it is felt by the third: {:?}", c.speeds);
            assert!(c.speeds.windows(2).all(|s| s[1] > s[0] + 10.0 || s[1] > usual + 200.0), "{:?}", c.speeds);
            assert!(c.took < run.took * 0.80, "{kind}: hopping takes {} s and running {} s", c.took, run.took);
            // Even from a short run up it is quicker than a gallop up the same hill.
            assert!(c.took < climb(kind, GALLOPING, NONE, tiles).took * 0.95);
            let left = climb(mirror, before, NEAT, tiles);
            assert!((left.took - c.took).abs() < 0.05 && (left.fastest - c.fastest).abs() < 25.0, "to the left it is the same: {left:?}, {c:?}");
        }
        // However long the hill there is an end to it, and that is a lot slower than a launch.
        let long = climb(kind, GALLOPING, NEAT, 25.0);
        assert!((730.0..=735.0 + 1e-6).contains(&long.fastest), "{}", long.fastest);
    }
}

#[test]
fn nothing_else_builds_it_up() {
    for (kind, tiles) in [("up26", 12.0), ("up45", 6.0), ("flat", 40.0)] {
        for (before, usual) in [(RUNNING, 420.0), (GALLOPING, 525.0)] {
            let none = |what: &str, how: Hops| {
                let c = climb(kind, before, how, tiles);
                assert!(c.hops.len() >= 2 && c.hops.iter().all(|h| *h == 0.0), "{what}, {kind}: {:?}", c.hops);
                // On the flat there is room to break into a gallop on the way.
                assert!(c.fastest <= if kind == "flat" { 525.0 } else { usual } + 1e-6, "{what}, {kind}: {}", c.fastest);
            };
            none("full jumps", Hops { held: 0.40, pause: 0.0 });
            none("middling ones", Hops { held: 0.18, pause: 0.02 });
            none("too long between", Hops { held: 0.07, pause: 0.17 });
            if kind == "flat" {
                none("on the flat", NEAT);
            }
        }
    }
}

/// On the ground it wears off as it does after a downhill, and jumping along keeps most of it.
#[test]
fn it_wears_off_on_the_flat() {
    let level = hill("up26", 6, RUNNING);
    let mut at = Vec::new();
    let up = |how: Hops, at: &mut Vec<(f64, f64)>| {
        at.clear();
        let mut done = None;
        // The same way up for both, and then running on or jumping on.
        let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
        sim.settle();
        let (mut was, mut since, mut landed) = (Controls::default(), 9.0, 0.0);
        for _ in 0..PLAY_RATE.hz() * 6 {
            let (dt, x, floor) = (PLAY_RATE.dt(), sim.player.rect().max.x / 64.0, sim.player.body.on_floor);
            if x > 32.0 && floor {
                done.get_or_insert(sim.ticks);
            }
            let now = if done.is_some() { how } else { NEAT };
            landed = if floor { landed + dt } else { 0.0 };
            since += dt;
            if x > 19.5 && since > now.held + 0.02 && floor && landed > now.pause {
                since = 0.0;
            }
            let c = Controls { x: 1.0, jump: since < now.held, ..Controls::default() }.after(&was);
            was = c;
            sim.step(&c);
            if let Some(t) = done {
                at.push(((sim.ticks - t) as f64 * dt, sim.player.body.vel.x));
            }
        }
    };
    let speed = |at: &[(f64, f64)], t: f64| at.iter().find(|a| a.0 >= t).unwrap().1;
    up(NONE, &mut at);
    let (first, later) = (speed(&at, 0.05), speed(&at, 1.0));
    println!("off the top at {first:.0}, a second later {later:.0}");
    assert!(first > 540.0 && (70.0..100.0).contains(&(first - later)), "{first}, {later}");
    up(Hops { held: 0.40, pause: 0.0 }, &mut at);
    assert!(speed(&at, 1.5) > first - 10.0, "{}", speed(&at, 1.5));
}

#[test]
fn stopping_turning_and_being_hurt_or_thrown_end_it() {
    let level = hill("up26", 30, RUNNING);
    // Plays the same hops up to 8 tiles along, and then something else for a moment, and hops on.
    let after = |x: f64, seconds: f64| {
        let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
        sim.settle();
        let (mut was, mut since, mut landed, mut other, mut hops) = (Controls::default(), 9.0, 0.0, 0.0, Vec::new());
        while sim.ticks < PLAY_RATE.hz() * 5 {
            let (dt, far, floor) = (PLAY_RATE.dt(), sim.player.rect().max.x / 64.0 - 20.0, sim.player.body.on_floor);
            landed = if floor { landed + dt } else { 0.0 };
            since += dt;
            if far > -0.5 && since > 0.09 && floor && landed > 0.03 {
                since = 0.0;
            }
            let odd = far > 8.0 && other < seconds;
            other += if odd { dt } else { 0.0 };
            let c = Controls { x: if odd { x } else { 1.0 }, jump: since < 0.07, ..Controls::default() }.after(&was);
            was = c;
            sim.step(&c);
            if sim.events.contains(&Event::Jump) && far > 8.0 {
                hops.push(sim.events.iter().find_map(|e| if let Event::Hop(x) = e { Some(*x) } else { None }).unwrap_or(0.0));
            }
        }
        hops
    };
    assert!(after(1.0, 0.0)[0] > 0.35, "nothing else, and it goes on: {:?}", after(1.0, 0.0));
    for (what, x) in [("letting go", 0.0), ("turning round", -1.0)] {
        let hops = after(x, 0.02);
        assert!(hops[0] <= 0.1 && hops[1] <= 0.2, "{what} for a moment starts it from nothing: {hops:?}");
    }
    // Thorns and springs send everybody the same way, however they came.
    for thing in ["bramble 45 34 2", "spring 45 34 5"] {
        let foot = "spawn 17 40\ngoal 210 34\nrock 0 40 20 20\nup26 20 40 6\nrock 32 34 188 26";
        let (mut before, mut after) = (0.0, 0.0);
        hop(&small(&format!("{foot}\n{thing}")), PLAY_RATE, &Mods::default(), NEAT, 40.0, |s, far| {
            let v = s.player.body.vel.x;
            if far < 20.0 {
                before = v;
            }
            if s.events.iter().any(|e| matches!(e, Event::Hurt | Event::Spring)) {
                after = v;
            }
        });
        assert!(before > 550.0 && after > 0.0 && after <= 525.0 + 1e-6, "{thing}: {before}, then {after}");
    }
}

/// Pressing a moment too soon is not punished, unless there is somewhere to blink to: then it is a blink, as ever.
#[test]
fn a_press_just_before_landing_counts() {
    for kind in ["up26", "up45"] {
        // Let go of again before it has even landed, or not.
        for how in [Hops { held: 0.03, pause: -0.05 }, Hops { held: 0.07, pause: -0.03 }] {
            let c = climb(kind, RUNNING, how, 8.0);
            assert!(c.hops.len() >= 5 && c.hops[4] > 0.35, "{kind}: {:?}", c.hops);
        }
    }
    let shelf = |shelf: &str| {
        let mut blinks = 0;
        let level = small(&format!("spawn 17 40\ngoal 210 10\nrock 0 40 20 20\nup26 20 40 30\nrock 80 10 140 50\n{shelf}"));
        hop(&level, PLAY_RATE, &Mods::default(), Hops { held: 0.03, pause: -0.05 }, 4.0, |s, _| {
            blinks += s.events.iter().filter(|e| matches!(e, Event::Blink { .. })).count();
        });
        blinks
    };
    assert_eq!((shelf(""), shelf("wood 14 35 20 1")), (0, 1));
}

#[test]
fn it_is_the_same_at_any_rate() {
    for (kind, tiles) in [("up26", 12.0), ("up45", 8.0)] {
        let runs = [1, 2, 4, 8].map(|r| hop(&hill(kind, 30, RUNNING), Rate(r), &Mods::default(), Hops { held: 0.099, pause: 0.049 }, tiles, |_, _| ()));
        for r in &runs {
            // To within a tick or two of the slowest rate for each hop.
            assert!((r.took / runs[2].took - 1.0).abs() < 0.06, "{kind}: {} s, not {}", r.took, runs[2].took);
            assert!((r.fastest / runs[2].fastest - 1.0).abs() < 0.08, "{kind}: {}, not {}", r.fastest, runs[2].fastest);
        }
    }
    let level = hill("up26", 30, RUNNING);
    let mut sim = Sim::original(level, 5, Mods::default());
    let mut was = Controls::default();
    for t in 0..600 {
        let c = Controls { x: 1.0, jump: t % 16 < 4, ..Controls::default() }.after(&was);
        was = c;
        sim.step(&c);
        assert!(sim.player.body.vel.x <= 420.0 && !sim.events.iter().any(|e| matches!(e, Event::Hop(_))), "the Godot game knows nothing of it");
    }
}

/// Gifts that make a faster run leave less to gain by it, so nobody gets past three quarters of a launch.
#[test]
fn nobody_hops_as_fast_as_a_launch() {
    let story = story();
    let hill = hill("up26", 30, GALLOPING);
    let (mut most, mut least): (f64, f64) = (0.0, 9999.0);
    for n in 0..1u32 << 7 {
        let gifts: Vec<usize> = (0..7).map(|i| (n >> i & 1) as usize).collect();
        // A stampede ends in a launch anyway.
        if gifts[4] == 0 {
            let [run, hops] = [NONE, NEAT].map(|how| hop(&hill, PLAY_RATE, &story.mods(&gifts), how, 40.0, |_, _| ()).fastest);
            // Whoever runs faster than that already keeps it.
            assert!(hops <= run.max(780.0) + 1e-6, "{gifts:?}: {hops}, not {run}");
            (most, least) = (most.max(hops - run), least.min(hops - run));
        }
    }
    println!("it is worth from {least:.0} to {most:.0}");
}
