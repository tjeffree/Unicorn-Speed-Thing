//! Plays every level with bots at the game's real rate: the safe line with little and plenty of
//! warning and with every story choice that can reach the level, the fast line, and restarts.
//!
//! `cargo test --test levels -- --nocapture` prints every time.

mod common;

use common::*;
use std::collections::BTreeMap;
use std::sync::Arc;
use unicorn::game::story::EASY_HP;
use unicorn::sim::bot::{self, Bot, Style};
use unicorn::sim::level::Level;
use unicorn::sim::mods::Mods;
use unicorn::sim::player::Rate;
use unicorn::sim::tape::Tape;
use unicorn::sim::{Controls, Outcome, PLAY_RATE, Sim};

struct Job {
    level: Arc<Level>,
    name: String,
    style: Style,
    mods: Mods,
    rate: Rate,
}

struct Report {
    ticks: u32,
    damage: i32,
}

fn play(job: &Job) -> Result<Report, String> {
    let mut sim = Sim::new(job.level.clone(), job.rate, 5, job.mods.clone());
    let mut bot = Bot::new(&job.level, job.style);
    let mut from = (0, sim.player.body.pos);
    loop {
        let c = bot.play();
        sim.step(&c);
        bot.watch(&sim);
        let at = sim.player.body.pos / 64.0;
        let fail = |what: &str| {
            let t = sim.ticks / job.rate.0;
            Err(format!("{} {}: {what} at tile {:.1},{:.1} after {t} ticks ({})", job.level.id, job.name, at.x, at.y, bot.progress()))
        };
        match sim.outcome {
            Outcome::Finished => return Ok(Report { ticks: sim.ticks, damage: 5 - sim.hp }),
            Outcome::Died => return fail("died"),
            Outcome::Playing => {}
        }
        if sim.player.body.pos.distance(from.1) > 60.0 {
            from = (sim.ticks, sim.player.body.pos);
        } else if sim.ticks - from.0 > job.rate.hz() * 9 {
            return fail("stuck");
        }
        if sim.ticks > job.rate.hz() * 100 {
            return fail("too slow");
        }
    }
}

/// The jobs for every level: `(is it a safe line, job)`.
fn jobs(rate: Rate) -> Vec<Job> {
    let styles = [("safe:16", Style::Safe(16.0)), ("safe:32", Style::Safe(32.0)), ("safe:48", Style::Safe(48.0)), ("fast", Style::Fast)];
    let job = |level: &Arc<Level>, (name, style): (&str, Style)| Job { level: level.clone(), name: name.into(), style, mods: Mods::default(), rate };
    levels().iter().flat_map(|l| styles.map(|s| job(l, s))).collect()
}

#[test]
fn every_level_can_be_finished() {
    let jobs = jobs(PLAY_RATE);
    let results = parallel(&jobs, play);
    let times: BTreeMap<String, BTreeMap<String, u32>> =
        serde_json::from_str(&std::fs::read_to_string("assets/levels/times.json").unwrap()).unwrap();
    let mut bad = Vec::new();
    for (job, r) in jobs.iter().zip(&results) {
        match r {
            Err(e) => bad.push(e.clone()),
            Ok(r) if r.damage > 0 && job.name == "fast" => bad.push(format!("{} fast line gets hurt", job.level.id)),
            Ok(r) => {
                let ref_ticks = r.ticks as f64 / job.rate.0 as f64;
                let medals = &times[&job.level.id];
                let was = medals[if job.name == "fast" { "fast" } else { "safe" }];
                println!("{} {:24} {ref_ticks:8.2} ticks, was {was:5}, damage {}", job.level.id, job.name, r.damage);
            }
        }
    }
    // Medals have to be honest: the author time beaten by the script, silver by the safe line.
    for level in levels() {
        let times = &times[&level.id];
        let best = |fast: bool| {
            let mine = jobs.iter().zip(&results).filter(|(j, _)| j.level.id == level.id && (j.name == "fast") == fast);
            mine.filter_map(|(j, r)| Some(r.as_ref().ok()?.ticks as f64 / j.rate.0 as f64)).fold(0.0, f64::max)
        };
        if best(true) > times["fast"] as f64 {
            bad.push(format!("{}: the fast line takes {}, not {}", level.id, best(true), times["fast"]));
        }
        if best(false) > times["safe"] as f64 * 1.05 {
            bad.push(format!("{}: the safe line takes {}, not {}", level.id, best(false), times["safe"]));
        }
    }
    bad.iter().for_each(|b| println!("FAIL {b}"));
    assert!(bad.is_empty(), "{} of {} runs failed, first: {}", bad.len(), jobs.len(), bad[0]);
}

/// Gifts add up, so by the last levels there are 128 different unicorns. Every one of them can finish
/// every level it can reach, on the easiest difficulty as well, where the levels are a little different. Where the bots
/// cannot show it, a recording found by `hunt --prove` does.
#[test]
fn every_unicorn_can_finish_every_level() {
    let story = story();
    let text = std::fs::read_to_string("tests/proofs.txt").unwrap();
    let proofs: BTreeMap<(&str, &str), &str> = text.lines().filter_map(|l| {
        let mut w = l.split(' ');
        Some(((w.next()?, w.next()?), w.next()?))
    }).collect();
    let mut told = 0;
    let mut runs = Vec::new();
    for level in levels() {
        told += story.before(&level.id).is_some() as u32;
        let gifts = (0..1u32 << told).map(|n| (0..told).map(|i| (n >> i & 1) as usize).collect::<Vec<_>>());
        runs.extend(gifts.flat_map(|g| [(level.clone(), g.clone(), 5), (level.clone(), g, EASY_HP)]));
    }
    assert!(runs.iter().any(|r| r.1.len() == 7), "nobody gets all seven gifts");
    let bad = parallel(&runs, |(level, gifts, hp)| {
        let mods = story.rules(*hp, gifts);
        let name: String = gifts.iter().map(|g| g.to_string()).chain(mods.easy.then(|| "e".into())).collect();
        if let Some(tape) = proofs.get(&(level.id.as_str(), name.as_str())) {
            let end = Tape::from_text(tape).unwrap().play(level, 5, &mods, |_| ());
            return (end.outcome != Outcome::Finished).then(|| format!("{} {name}: the recording no longer works", level.id));
        }
        let styles = [Style::Safe(32.0), Style::Safe(16.0), Style::Safe(48.0), Style::Fast];
        let job = |style| Job { level: level.clone(), name: name.clone(), style, mods: mods.clone(), rate: PLAY_RATE };
        let tries: Vec<_> = styles.into_iter().map(|s| play(&job(s))).take_while(|r| r.is_err()).collect();
        (tries.len() == styles.len()).then(|| format!("{} {name}: nobody has finished this", level.id))
    });
    let bad: Vec<String> = bad.into_iter().flatten().collect();
    bad.iter().take(60).for_each(|b| println!("FAIL {b}"));
    assert!(bad.is_empty(), "{} of {} not shown to be possible; run hunt --prove tests/proofs.txt", bad.len(), runs.len());
}

/// Nothing may leak from one attempt into the next, and nothing may depend on chance.
#[test]
fn every_attempt_is_identical() {
    let levels = levels();
    let drift = parallel(&levels, |level| {
        let run = || {
            let mut path = Vec::new();
            bot::run(level, Style::Fast, 5, &Mods::default(), 2000, |s| path.push((s.player.body.pos, s.player.body.vel, s.hp)));
            path
        };
        (level.id.clone(), run() == run())
    });
    for (id, same) in drift {
        assert!(same, "level {id} played out differently the second time");
    }
}

/// Runs right along the ground and reports the speed at each of these columns.
fn speeds_at(ground: &str, columns: &[f64]) -> Vec<f64> {
    let text = format!("name Test\nbiome pinelight\ntags t\nsize 220 60\nspawn 5 20\ngoal 210 50\n{ground}\nway 210 50\n[fast]\nright");
    let level = Arc::new(Level::parse("99", &text).unwrap());
    let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
    let mut bot = Bot::new(&level, Style::Fast);
    let mut out = Vec::new();
    while out.len() < columns.len() && sim.ticks < PLAY_RATE.hz() * 40 {
        sim.step(&bot.play());
        bot.watch(&sim);
        if sim.player.body.pos.x / 64.0 >= columns[out.len()] {
            out.push(sim.player.body.vel.x);
        }
    }
    out
}

#[test]
fn downhill_is_a_little_faster_and_uphill_is_no_slower() {
    // Flat, then a gentle slope down, flat again, and back up the same height.
    let ground = "rock 0 20 20 40\ndown26 20 20 12\nrock 44 32 60 28\nup26 104 32 12\nrock 128 20 92 40";
    let v = speeds_at(ground, &[15.0, 40.0, 46.0, 75.0, 110.0, 126.0, 150.0]);
    assert_eq!(v[0], 420.0, "an ordinary run");
    // From here on it is a gallop, which is 105 faster, and a slope adds as much to that as to any run.
    assert!((585.0..600.0).contains(&v[1]), "a gentle slope adds about 16%: {}", v[1]);
    assert!(v[2] > 565.0 && v[2] < v[1], "it wears off gradually: {}", v[2]);
    assert_eq!(v[3..], [525.0; 4], "and is gone; uphill changes nothing");

    let steep = speeds_at("rock 0 20 8 40\ndown45 8 20 25\nrock 33 45 187 15", &[14.0, 31.0]);
    assert!((515.0..530.0).contains(&steep[0]), "a steep slope adds about 25%: {}", steep[0]);
    assert!(steep[0] < 1040.0 * 0.6, "nowhere near a launch");
    assert!((620.0..635.0).contains(&steep[1]), "and the same to a gallop: {}", steep[1]);
}

const FLAT: &str = "rock 0 40 220 20\n";

/// Runs along flat ground at this rate: the speed after every tick, and how far the run had built up.
fn run_flat(mut sim: Sim, seconds: u32) -> Vec<(f64, f64)> {
    let hold = Controls { x: 1.0, ..Controls::default() };
    (0..sim.rate.hz() * seconds).map(|_| {
        sim.step(&hold);
        (sim.player.body.vel.x, sim.player.run_up())
    }).collect()
}

fn flat() -> Arc<Level> {
    let text = format!("name T\nbiome dunes\ntags t\nsize 220 60\nspawn 5 40\ngoal 210 50\n{FLAT}");
    Arc::new(Level::parse("99", &text).unwrap())
}

#[test]
fn a_long_run_becomes_a_gallop_at_any_rate() {
    for rate in [1, 2, 4, 8].map(Rate) {
        let run = run_flat(Sim::new(flat(), rate, 5, Mods::default()), 6);
        let when = |what: &dyn Fn(&(f64, f64)) -> bool| run.iter().position(what).unwrap() as f64 * rate.dt();
        let (full, faster, fastest) = (when(&|r| r.0 >= 420.0), when(&|r| r.0 > 420.0), when(&|r| r.0 >= 525.0));
        // To within a tick or two of the slowest rate.
        assert!((faster - full - 1.6).abs() < 0.05, "{rate:?}: nothing happens for a while: {faster}");
        assert!((fastest - full - 2.0).abs() < 0.05, "{rate:?}: and then it gets faster, but not all at once: {fastest}");
        assert!(run.windows(2).all(|w| w[1].0 >= w[0].0 && w[1].1 >= w[0].1), "{rate:?}: it only ever builds up");
        assert_eq!(run[run.len() / 2..].iter().map(|r| r.0).fold(0.0, f64::max), 525.0, "{rate:?}: and there it stops");
        assert_eq!(run.last().unwrap().1, 1.0);
    }
    // Much less than a launch, and that is what the horn is for.
    let mut launch: f64 = 0.0;
    try_out(&format!("{FLAT}rock 12 36 6 2\n"), LAUNCH, &[], |s| launch = launch.max(s.player.body.vel.x));
    assert!(525.0 < launch * 0.55, "{launch}");
}

/// The Godot game knows nothing of it.
#[test]
fn the_original_never_gallops() {
    let run = run_flat(Sim::original(flat(), 5, Mods::default()), 6);
    assert_eq!(run.iter().map(|r| r.0).fold(0.0, f64::max), 420.0);
    assert!(run.iter().all(|r| r.1 == 0.0));
}

#[test]
fn a_gallop_outlasts_a_hop_and_not_a_stop() {
    /// A run long enough to gallop.
    const RUN: &str = "right\nuntil x>=30\n";
    // How far built up, and how fast, so many 60ths of a second after getting to column 30.
    let after = |ground: &str, script: &str, ticks: u32| {
        let (mut since, mut out) = (None, None);
        try_out(&format!("{FLAT}{ground}"), &format!("{RUN}{script}"), &[], |s| {
            if s.player.body.pos.x >= 30.0 * 64.0 {
                since.get_or_insert(s.ticks);
            }
            if since.is_some_and(|t| s.ticks == t + ticks * 4) {
                out = Some((s.player.run_up(), s.player.body.vel.x));
            }
        });
        out.unwrap()
    };
    assert_eq!(after("", "", 60), (1.0, 525.0));
    let hops = "jump 24\nwait 2\nuntil floor\n".repeat(6);
    for ticks in [10, 40, 60, 100, 200] {
        assert_eq!(after("", &hops, ticks), (1.0, 525.0), "hopping along, after {ticks}");
    }
    assert_eq!(after("", "jump 24\nwait 6\nstop\nwait 20\nright", 80).0, 1.0, "letting go for a moment in the air");
    // It is worn out in half a second, not at a stroke.
    let stopped = |ticks| after("", "stop", ticks).0;
    assert!(stopped(12) > 0.3 && stopped(12) < 0.9 && stopped(40) == 0.0, "{} {}", stopped(12), stopped(40));
    let turned = after("", "left", 24).0;
    assert!(turned < 0.6 && after("", "left", 40).1 >= -420.0, "turning round costs most of it: {turned}");
    let step = after("rock 32 39 10 1", "until slow\njump 24", 40);
    assert!((0.2..0.8).contains(&step.0), "a brush with a step costs some of it: {}", step.0);
    assert_eq!(after("rock 34 30 2 10", "", 90), (0.0, 0.0), "leaning on a wall costs it all");
    let hurt = after("bramble 32 40 1", "", 24);
    assert!(hurt.0 < 0.1 && hurt.1 <= 420.0, "so do thorns: {hurt:?}");
    let sprung = after("spring 32 40 6", "", 24);
    assert!(sprung.0 < 0.01 && sprung.1 == 420.0, "and springs, which send everybody the same way: {sprung:?}");
}

/// Hopping on the spot, or to and fro on a ledge, gets nobody going.
#[test]
fn a_gallop_takes_room() {
    let mut most: f64 = 0.0;
    let script = format!("right\nuntil x>=8\n{}", "left\nuntil x<=5\nright\nuntil x>=8\n".repeat(20));
    try_out(FLAT, &script, &[], |s| most = most.max(s.player.body.vel.x.abs()));
    assert_eq!(most, 420.0);
}

#[test]
fn gifts_and_gallops_get_along() {
    let run = |gifts: &[usize]| run_flat(Sim::new(flat(), PLAY_RATE, 5, story().mods(gifts)), 5);
    let top = |gifts: &[usize]| run(gifts).iter().map(|r| r.0).fold(0.0, f64::max);
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a}, not {b}");
    // There is a top speed for galloping, whoever does it, and anybody faster than that just runs.
    near(top(&[0, 1]), 525.0);
    near(top(&[0, 0]), 550.0);
    near(top(&[1, 1]), 550.0);
    near(top(&[1, 0, 1]), (420.0 + 40.0) * 1.25 * 1.08);
    // A stampede is better all the way, and the tail shows how near it is to a launch.
    let (with, without) = (run(&[0, 1, 1, 0, 1]), run(&[0, 1, 1, 0, 0]));
    assert!(with.iter().zip(&without).all(|(a, b)| a.0 >= b.0), "never behind a gallop");
    let second = PLAY_RATE.hz() as usize;
    assert!(with[second].0 > without[4 * second].0 + 40.0, "past it before it has begun");
    let launch = with.iter().position(|r| r.0 >= 1040.0).unwrap();
    assert!((2 * second..3 * second).contains(&launch), "and a launch soon after: {launch} ticks");
    assert!(with[launch - 1].1 > 0.98 && with[launch + 1].1 == 0.0, "{:?}", with[launch - 1]);
}

/// The campaign has no speed boosts, but levels can.
#[test]
fn a_speed_boost_doubles_running_for_a_while() {
    let text = "name Test\nbiome pinelight\ntags t\nsize 200 20\nspawn 5 17\ngoal 190 17\nrock 0 17 200 3\nspeed 12 16\nway 190 17\n[fast]\nright";
    let level = Arc::new(Level::parse("99", text).unwrap());
    assert_eq!(level.problems(), Vec::<String>::new());
    let mut fastest: f64 = 0.0;
    let (sim, _) = bot::run(&level, Style::Fast, 5, &Mods::default(), PLAY_RATE.hz() * 20, |s| fastest = fastest.max(s.player.body.vel.x));
    assert_eq!(fastest, 840.0);
    assert_eq!(sim.outcome, Outcome::Finished);
    // It would take 28 seconds at an ordinary run.
    assert!(sim.ticks < PLAY_RATE.hz() * 18, "{}", sim.ticks);
}

/// Plays a small level made of `ground` with a script, looking after every tick.
fn try_out(ground: &str, script: &str, gifts: &[usize], look: impl FnMut(&Sim)) -> Sim {
    play_small(&format!("size 220 60\nspawn 5 40\ngoal 210 50\n{ground}\nway 210 50"), script, &story().mods(gifts), 20, look)
}

const ROOF: &str = "rock 0 40 40 20\nrock 12 36 6 2\n";

#[test]
fn a_launch_keeps_its_direction_on_a_rainbow() {
    let highest = |material: &str, script: &str| {
        let mut top: f64 = 99.0;
        let ground = format!("{ROOF}up26 40 40 4 {material}\n");
        try_out(&ground, &format!("{LAUNCH}{script}"), &[], |s| {
            if s.player.body.pos.x > 48.0 * 64.0 {
                top = top.min(s.player.body.pos.y / 64.0);
            }
        });
        36.0 - top
    };
    let jump = "until x>=46.5\njump 30";
    let (rock, bow) = (highest("rainbow", "").max(0.0), highest("rainbow", jump));
    let plain = highest("wood", jump);
    assert!((0.5..1.6).contains(&rock), "running off the top flies on upwards: {rock} tiles");
    assert!((4.5..7.5).contains(&bow) && plain < 2.6, "a jump goes much higher: {bow} tiles, not {plain}");
}

#[test]
fn a_fall_onto_a_rainbow_turns_into_speed() {
    // Off a ledge while launched, down onto a long slope.
    let after = |material: &str, drop: i32| {
        let mut fastest: f64 = 0.0;
        let ground = format!("{ROOF}down26 40 {} 8 {material}\n", 40 + drop);
        try_out(&ground, LAUNCH, &[], |s| fastest = fastest.max(s.player.launch_speed()));
        fastest
    };
    assert_eq!(after("wood", 6), 1040.0);
    let (small, big) = (after("rainbow", 3), after("rainbow", 8));
    assert!((1300.0..1750.0).contains(&small) && big > small + 100.0 && big <= 2200.0, "{small}, {big}");
}

#[test]
fn blinking_down_onto_a_rainbow_keeps_the_fall() {
    // Off a ledge, falling, and the rest of the way in a blink.
    let ground = |slope: &str| format!("rock 0 20 20 40\ndown26 20 36 11 {slope}\n");
    let speed = |slope: &str| {
        let mut v: f64 = 0.0;
        let script = "right\nuntil falling y>=33\ndown on\njump 2\nwait 3\ndown off";
        let text = format!("name T\nbiome rainbow\ntags t\nsize 220 60\nspawn 5 20\ngoal 210 50\n{}\nway 210 50\n[fast]\n{script}", ground(slope));
        let level = Arc::new(Level::parse("99", &text).unwrap());
        let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
        let mut bot = Bot::new(&level, Style::Fast);
        let mut blinked = false;
        for _ in 0..PLAY_RATE.hz() * 4 {
            sim.step(&bot.play());
            bot.watch(&sim);
            blinked |= sim.events.iter().any(|e| matches!(e, unicorn::sim::Event::Blink { .. }));
            if blinked && sim.outcome == Outcome::Playing {
                v = v.max(sim.player.launch_speed());
            }
        }
        assert!(blinked, "it never blinked");
        v
    };
    assert_eq!(speed("wood"), 0.0);
    assert!(speed("rainbow") > 700.0, "{}", speed("rainbow"));
}

#[test]
fn bells_make_chimes_solid_for_a_while() {
    let ground = "rock 0 40 20 20\nbell 17 36\nchime 20 40 40\n";
    let (mut rung, mut solid) = (0, Vec::new());
    let mut watch = |s: &Sim| {
        rung += s.events.iter().filter(|e| matches!(e, unicorn::sim::Event::Ring(_))).count();
        if s.gadgets.chimes[0].there != solid.last().is_some_and(|c: &(bool, u32)| c.0) {
            solid.push((s.gadgets.chimes[0].there, s.ticks));
        }
    };
    // Jump up under the bell and carry on across.
    let end = try_out(ground, "right\nuntil x>=16\njump 24", &[], &mut watch);
    assert_eq!((rung, solid.len()), (1, 2), "one ring: on, then off");
    let lasted = (solid[1].1 - solid[0].1) as f64 / PLAY_RATE.hz() as f64;
    assert!((2.5..2.9).contains(&lasted), "{lasted} seconds");
    assert_eq!(end.outcome, Outcome::Died, "it does not last long enough to run forty tiles");

    // Without touching the bell there is nothing to stand on.
    let end = try_out(ground, "right", &[], |_| ());
    assert!(end.outcome == Outcome::Died && end.ticks < 5 * PLAY_RATE.hz());
    // Holding on to it keeps it ringing.
    let mut quiet = 0;
    try_out(ground, "right\nuntil x>=15.6\nstop\nkick on\njump 24\nuntil stuck", &[], |s| quiet += (s.ticks > 1000 && s.gadgets.ringing() <= 0.0) as i32);
    assert_eq!(quiet, 0);
}

#[test]
fn gifts_do_what_they_say() {
    let top = |script: &str, gifts: &[usize]| {
        let mut v: f64 = 0.0;
        try_out("rock 0 40 220 20\nrock 12 36 6 2\nrock 34 36 6 2", script, gifts, |s| v = v.max(s.player.body.vel.x));
        v
    };
    assert_eq!(top(LAUNCH, &[]), 1040.0);
    assert_eq!(top(LAUNCH, &[1]), 1300.0, "Iron Band");
    assert_eq!(top("right", &[0, 1, 1, 0, 1]), 1040.0, "a stampede reaches launch speed");
    assert!(top("right", &[0, 1, 0, 0, 0]) < 600.0, "and nothing else does");
    // Thorns hurt once, unless they are laughed off.
    let hp = |gifts: &[usize]| {
        let mut least = 5;
        try_out("rock 0 40 220 20\nbramble 14 40 1", "right", gifts, |s| least = least.min(s.hp));
        least
    };
    assert!(hp(&[0, 0, 0]) < 5);
    assert_eq!(hp(&[0, 0, 1]), 5);
}

#[test]
fn levels_have_no_mistakes() {
    for level in levels() {
        assert_eq!(level.problems(), Vec::<String>::new(), "level {}", level.id);
    }
}

/// Prints what a bot did, one line per 60th of a second.
/// `LEVEL=06 RATE=4 FROM=600 TO=700 cargo test --test levels watch -- --ignored --nocapture`
#[test]
#[ignore]
fn watch() {
    let var = |k: &str, d: u32| std::env::var(k).map_or(d, |v| v.parse().unwrap());
    let Ok(id) = std::env::var("LEVEL") else { return };
    let level = levels().into_iter().find(|l| l.id == id).unwrap();
    let rate = Rate(var("RATE", 4));
    let mut sim = Sim::new(level.clone(), rate, 5, Mods::default());
    let mut bot = Bot::new(&level, Style::Fast);
    let mut seen = Vec::new();
    while sim.outcome == Outcome::Playing && sim.ticks < var("TO", 9999) * rate.0 {
        let c = bot.play();
        sim.step(&c);
        bot.watch(&sim);
        seen.extend(sim.events.iter().map(|e| format!("{e:?}").split([' ', '(']).next().unwrap().to_string()));
        if sim.ticks.is_multiple_of(rate.0) {
            let t = sim.ticks / rate.0;
            let b = &sim.player.body;
            if t >= var("FROM", 0) {
                println!(
                    "{t:5} {:8.2},{:8.2} {:6.0},{:6.0} {} {:?} x{} {}{}{} {} {}",
                    b.pos.x / 64.0, b.pos.y / 64.0, b.vel.x, b.vel.y, if b.on_floor { "floor" } else { "air  " }, sim.player.hold, c.x,
                    if c.jump { "J" } else { "-" }, if c.kick { "K" } else { "-" }, if c.down { "D" } else { "-" }, bot.progress(), seen.join(" ")
                );
            }
            seen.clear();
        }
    }
}
