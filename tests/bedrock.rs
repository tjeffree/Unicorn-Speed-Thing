//! Bedrock is rock that nobody can blink through: not up, not down, not through a slope of it, and not round its corners.
//! In everything else it is rock.
//!
//! `cargo test --test bedrock -- --nocapture` prints how many blinks were tried.

mod common;

use common::*;
use std::sync::Arc;
use unicorn::chance;
use unicorn::sim::bot::{Bot, Style};
use unicorn::sim::level::{Level, Material, Slope};
use unicorn::sim::mods::{Change, Mods, Source, Stat, StatMod};
use unicorn::sim::player::Hold;
use unicorn::sim::{Controls, Event, Outcome, PLAY_RATE, Sim, V2};

/// 30 tiles square, with a floor of rock along its foot.
fn level(ground: &str) -> Arc<Level> {
    Arc::new(Level::parse("99", &format!("name T\nbiome dunes\ntags t\nsize 30 30\nspawn 2 28\ngoal 27 28\nrock 0 28 30 2\n{ground}")).unwrap())
}

/// The body is 44 px wide, from 3 px left of where it is, and 52 px high.
const LEFT: f64 = 3.0;
const RIGHT: f64 = 41.0;
const HIGH: f64 = 52.0;

/// Presses jump, or down and jump. Returns where it blinks to, if it does.
fn press(sim: &mut Sim, down: bool) -> Option<V2> {
    if down {
        sim.settle();
    }
    sim.step(&Controls { jump: true, jump_pressed: true, down, ..Default::default() });
    let to = sim.events.iter().find_map(|e| if let Event::Blink { to, .. } = e { Some(*to) } else { None });
    let left = sim.player.blink_cooldown_left();
    assert_eq!(to.is_some(), left > 0.0, "only a blink has to be waited for, not a press that came to nothing: {left} s");
    to
}

type Tiles = (f64, f64);

/// The same with rock and then with bedrock where the ground says `what`, from a place in tiles to another.
fn both(ground: &str, (x, y): Tiles, facing: f64, down: bool) -> [Option<Tiles>; 2] {
    ["rock", "bedrock"].map(|m| {
        let mut sim = Sim::new(level(&ground.replace("what", m)), PLAY_RATE, 5, Mods::default());
        (sim.player.body.pos, sim.player.facing) = (V2::new(x, y) * 64.0, facing);
        press(&mut sim, down).map(|to| (to.x / 64.0, to.y / 64.0))
    })
}

/// In the middle of column 10, in the air a little over the floor.
const UNDER: Tiles = (10.2, 27.9);

#[test]
fn nobody_blinks_through_a_single_tile_of_it() {
    for ground in ["rock 0 25 30 1\nwhat 10 25 1 1", "what 0 25 30 1", "rock 0 24 30 3\nwhat 9 25 3 1"] {
        let top = if ground.contains("24") { 24.0 } else { 25.0 };
        let [rock, bedrock] = both(ground, UNDER, 0.0, false);
        assert!(rock.is_some_and(|to| (to.1 - top).abs() < 0.1), "up, {ground}: {rock:?}");
        assert_eq!(bedrock, None, "up, {ground}");
        let [rock, bedrock] = both(ground, (10.2, top - 0.01), 0.0, true);
        assert!(rock.is_some_and(|to| (to.1 - 28.0).abs() < 0.1), "down, {ground}: {rock:?}");
        assert_eq!(bedrock, None, "down, {ground}");
    }
}

#[test]
fn it_does_not_matter_where_on_the_way_it_is() {
    // A floor of rock to blink up to, and a row of something else under it, on it or higher.
    for row in 21..=26 {
        let [rock, bedrock] = both(&format!("rock 0 25 30 1\nwhat 6 {row} 9 1"), UNDER, 1.0, false);
        // A tile over the floor there is still room to stand under.
        assert_eq!(rock.map(|to| to.1.round()), Some(if row == 24 { 24.0 } else { 25.0 }), "row {row}");
        assert_eq!(bedrock, rock.filter(|_| row < 24), "row {row}");
    }
    // Nor does anything beyond it count, however near.
    assert_eq!(both("what 0 26 30 1\nrock 0 24 30 1", UNDER, 1.0, false)[1], None);
}

#[test]
fn landing_on_it_is_allowed() {
    // Down in the open, from the air.
    let [rock, bedrock] = both("what 0 25 30 1", (10.2, 23.8), 1.0, true);
    assert!(rock.is_some_and(|to| to.1 > 27.9), "it is near enough to the floor to go through it: {rock:?}");
    assert!(bedrock.is_some_and(|to| (to.1 - 25.0).abs() < 0.1), "{bedrock:?}");
    // Through a floor of rock and on to one of bedrock, flat or falling away in front.
    for floor in ["what 0 25 30 1", "down45 8 24 4 what", "down26 8 24 2 what"] {
        let [rock, bedrock] = both(&format!("rock 8 21 6 1\n{floor}"), (10.2, 20.99), 1.0, true);
        assert!(rock.is_some_and(|to| to.1 < 27.5), "{floor}: {rock:?}");
        assert_eq!(rock, bedrock, "{floor}");
    }
    // Up beside it, through rock, on to a floor that goes on as bedrock behind.
    let [rock, bedrock] = both("what 0 25 9 1\nrock 9 25 11 1", (9.2, 27.9), 1.0, false);
    assert!(rock.is_some() && rock == bedrock);
}

/// A blink goes a little ahead if it can. There may be no bedrock over where it starts, nor over where it lands.
#[test]
fn there_is_no_slipping_round_a_corner() {
    let x = |px: f64| 12.0 + px / 64.0;
    // Bedrock to the left of column 12 and rock from there on, and a little of the unicorn on the left.
    let ground = "what 0 25 12 1\nrock 12 25 18 1";
    for px in [0.1, 1.0, 5.0, 12.0, 24.0, 40.0] {
        for facing in [-1.0, 1.0] {
            let [rock, bedrock] = both(ground, (x(LEFT - px), 27.9), facing, false);
            assert!(rock.is_some() && bedrock.is_none(), "{px} px of it under bedrock, facing {facing}: {bedrock:?}");
        }
    }
    // All of it under rock, but where it would land is over bedrock: then it goes straight up instead.
    for px in [0.1, 5.0, 20.0, 24.9] {
        let at = (x(LEFT + px), 27.9);
        let [rock, bedrock] = both(ground, at, -1.0, false).map(Option::unwrap);
        assert!((rock.0 - at.0 + 25.0 / 64.0).abs() < 1e-9 && bedrock == (at.0, rock.1), "{px} px from it: {rock:?}, {bedrock:?}");
        let [rock, bedrock] = both(ground, at, 1.0, false);
        assert!(rock.is_some() && rock == bedrock, "the other way there is nothing against it");
    }
    // The same going down, with bedrock on the right.
    let ground = "rock 0 25 12 1\nwhat 12 25 18 1";
    for px in [0.1, 5.0, 24.0] {
        let [rock, bedrock] = both(ground, (x(px - RIGHT), 24.99), -1.0, true);
        assert!(rock.is_some() && bedrock.is_none(), "{px} px of it on bedrock: {bedrock:?}");
        let [rock, bedrock] = both(ground, (x(-px - RIGHT), 24.99), 1.0, true).map(Option::unwrap);
        assert!(bedrock.0 < rock.0 && bedrock.1 == rock.1, "straight down instead: {bedrock:?}");
    }
    // Half off the end of a ledge, it is still standing on it.
    let [rock, bedrock] = both("what 0 25 12 1", (x(LEFT - 12.0), 24.99), 1.0, true);
    assert!(rock.is_some() && bedrock.is_none());
}

#[test]
fn slopes_of_it_shut_the_way_as_well() {
    // A wedge under a floor of rock, with air all round it.
    for wedge in ["up45 10 27 1 what 0", "down45 10 26 1 what 0", "half 10 26 up26a what", "half 10 26 up26b what", "half 10 26 down26a what", "half 10 26 down26b what"] {
        let ground = format!("rock 0 24 30 1\n{wedge}");
        let [rock, bedrock] = both(&ground, UNDER, 0.0, false);
        assert!(rock.is_some() && bedrock.is_none(), "up, {wedge}: {rock:?}, {bedrock:?}");
        let [rock, bedrock] = both(&ground, (10.2, 23.99), 0.0, true);
        // Unless its thick end is where it would land anyway.
        let on_it = rock.filter(|to| to.1 < 27.0);
        assert!(rock.is_some() && bedrock == on_it, "down, {wedge}: {rock:?}, {bedrock:?}");
    }
    // To stand on a slope of it is no reason not to go up from there, whichever way it faces.
    for (hill, y) in [("up45 6 28 6 what", 24.85), ("up26 4 28 4 what", 25.2)] {
        for facing in [-1.0, 1.0] {
            let [rock, bedrock] = both(&format!("{hill}\nrock 0 21 30 1"), (8.5, y), facing, false);
            assert!(rock.is_some() && rock == bedrock, "{hill}, facing {facing}: {rock:?}, {bedrock:?}");
        }
    }
}

/// Ground that touches the top of the level carries on up for ever.
#[test]
fn nobody_gets_out_over_the_top() {
    assert_eq!(both("what 0 0 30 1", (10.2, 2.0), 1.0, false), [None, None]);
}

// ------------------------------------------------------------ any map at all

/// Numbers that look random and are the same every time.
struct Dice(i32, i32);

impl Dice {
    fn roll(&mut self, n: u32) -> u32 {
        self.1 += 1;
        ((chance::at(self.0, self.1, 5) * n as f32) as u32).min(n - 1)
    }

    fn between(&mut self, from: f64, to: f64) -> f64 {
        from + (to - from) * self.roll(1 << 16) as f64 / 65_536.0
    }
}

/// Blocks, slopes and holes without much sense. `what` is the word for bedrock.
fn heap(seed: i32, what: &str) -> String {
    let mut d = Dice(seed, 0);
    let mut out = String::new();
    for _ in 0..10 + d.roll(30) {
        let material = ["rock", what, "wood", what][d.roll(4) as usize];
        let (x, y) = (1 + d.roll(24), 5 + d.roll(20));
        out += &match d.roll(8) {
            0 => format!("half {x} {y} {} {material}\n", ["up26a", "up26b", "down26a", "down26b"][d.roll(4) as usize]),
            1 => format!("up45 {x} {} {} {material} {}\n", y + 1, 1 + d.roll(3), d.roll(2)),
            2 => format!("down45 {x} {y} {} {material} {}\n", 1 + d.roll(3), d.roll(2)),
            3 => format!("up26 {x} {} 1 {material} 0\n", y + 1),
            4 => format!("cut {x} {y} {} {}\n", 1 + d.roll(4), 1 + d.roll(4)),
            _ => format!("{material} {x} {y} {} {}\n", 1 + d.roll(5), 1 + d.roll(2)),
        };
    }
    out
}

/// Whether any bedrock reaches into a box, worked out without asking the rules: tile by tile, by the highest it gets
/// between the sides of the box.
fn bedrock_in(l: &Level, min: V2, max: V2) -> bool {
    let tiles = |a: f64, b: f64| (a / 64.0).floor() as i32..=(b / 64.0).floor() as i32;
    tiles(min.y, max.y).flat_map(|y| tiles(min.x, max.x).map(move |x| (x, y))).any(|(x, y)| {
        let Some(c) = l.cell(x, y.max(0)).filter(|c| c.material == Material::Bedrock) else { return false };
        let (left, right) = match c.slope.filter(|_| y >= 0) {
            None => (0.0, 0.0),
            Some(Slope::Up45) => (64.0, 0.0),
            Some(Slope::Down45) => (0.0, 64.0),
            Some(Slope::Up26A) => (64.0, 32.0),
            Some(Slope::Up26B) => (32.0, 0.0),
            Some(Slope::Down26A) => (0.0, 32.0),
            Some(Slope::Down26B) => (32.0, 64.0),
        };
        let corner = V2::new(x as f64, y as f64) * 64.0;
        // The underside of a ceiling is 2 px inside its tile, but not that of a slope.
        let sloping = [y, y - 1].iter().any(|y| l.cell(x, *y).is_some_and(|c| c.slope.is_some()));
        let deep = if sloping || l.solid(x, y + 1) { 64.0 } else { 62.0 };
        let top = |x: f64| left + (right - left) * ((x - corner.x) / 64.0).clamp(0.0, 1.0);
        let highest = corner.y + top(min.x).min(top(max.x));
        max.y > highest && min.y < corner.y + deep
    })
}

/// Whether there is any on the way from one place to another: between the two, as wide as both, or along the straight
/// line. `less` is how much smaller than the unicorn it takes the unicorn to be.
fn bedrock_between(l: &Level, from: V2, to: V2, less: f64) -> bool {
    let (corner, other) = (V2::new(less - LEFT, less - HIGH), V2::new(RIGHT - less, -less));
    let (feet, head) = (from.y.min(to.y) + less, from.y.max(to.y) - less - HIGH);
    let steps = from.distance(to).ceil().max(1.0) as i32;
    head > feet && bedrock_in(l, V2::new(from.x.min(to.x) + corner.x, feet), V2::new(from.x.max(to.x) + other.x, head))
        || (0..=steps).map(|k| from.lerp(to, k as f64 / steps as f64)).any(|at| bedrock_in(l, at + corner, at + other))
}

#[test]
fn no_blink_ever_has_bedrock_in_its_way() {
    let maps: Vec<i32> = (0..400).collect();
    let tried = parallel(&maps, |seed| {
        let [rock, bedrock] = ["rock", "bedrock"].map(|m| level(&heap(*seed, m)));
        let mut d = Dice(*seed, 10_000);
        let mut n = [0; 4];
        for _ in 0..400 {
            let mut mods = Mods::default();
            if d.roll(3) == 0 {
                // As far ahead as gifts can make it.
                mods.apply(StatMod::new(Source::Boost, Stat::BlinkHorizontalOffset, Change::Add(20.0), 99.0));
            }
            let at = V2::new(d.between(70.0, 1800.0), d.between(200.0, 1790.0));
            let (facing, down) = (d.roll(3) as f64 - 1.0, d.roll(2) == 0);
            let mut from = at;
            let [plain, barred] = [&rock, &bedrock].map(|l| {
                let mut sim = Sim::new(l.clone(), PLAY_RATE, 5, mods.clone());
                (sim.player.body.pos, sim.player.facing) = (at, facing);
                (!sim.space().blocked(&sim.player.rect())).then(|| {
                    let to = press(&mut sim, down);
                    if let Some(Event::Blink { from: f, .. }) = sim.events.iter().find(|e| matches!(e, Event::Blink { .. })) {
                        from = *f;
                    }
                    to
                })
            });
            let (Some(plain), Some(barred)) = (plain, barred) else { continue };
            n[0] += 1;
            if let Some(to) = barred {
                n[1] += 1;
                assert!(!bedrock_between(&bedrock, from, to, 0.05), "map {seed}: {from:?} to {to:?}");
            }
            // Nor is it ever refused, or sent elsewhere, for nothing.
            if plain != barred {
                n[2] += 1;
                let to = plain.expect("what goes through bedrock goes through rock");
                assert!(bedrock_between(&bedrock, from, to, -0.05), "map {seed}: {from:?} to {to:?} should have been fine, not {barred:?}");
            }
        }
        // Somebody running about in there, pressing whatever comes.
        let mut sim = Sim::new(bedrock.clone(), PLAY_RATE, 1000, Mods::default());
        let (mut c, mut was) = (Controls::default(), Controls::default());
        for t in 0..PLAY_RATE.hz() * 60 {
            if t % 24 == 0 {
                let x = [-1.0, 1.0, c.x][d.roll(3) as usize];
                c = Controls { x, jump: d.roll(2) == 0, kick: d.roll(2) == 0, down: d.roll(4) == 0, ..Default::default() };
            }
            sim.player.reset_blink();
            sim.step(&c.after(&was));
            was = c;
            for e in &sim.events {
                if let Event::Blink { from, to, .. } = e {
                    n[3] += 1;
                    assert!(!bedrock_between(&bedrock, *from, *to, 0.05), "map {seed}, tick {t}: {from:?} to {to:?}");
                }
            }
            if sim.outcome == Outcome::Finished {
                sim.outcome = Outcome::Playing;
            }
        }
        n
    });
    let n: [i32; 4] = tried.iter().fold([0; 4], |s, n| std::array::from_fn(|i| s[i] + n[i]));
    println!("{} presses, {} blinks, {} that went otherwise than through rock, and {} by somebody running about", n[0], n[1], n[2], n[3]);
    assert!(n[1] > 5000 && n[2] > 5000 && n[3] > 2000, "{n:?}");
}

// ------------------------------------------------------------ in everything else it is rock

/// Launches off it, climbs it and runs over its slopes, all to the very same places as on rock.
#[test]
fn it_is_rock_to_horn_and_hooves() {
    let ground = "size 60 40\nspawn 3 34\ngoal 57 10\nwhat 0 34 60 6\nwhat 8 30 8 1\nup45 20 34 3 what\nwhat 23 31 6 3\ndown26 29 31 3 what\nwhat 45 18 3 16";
    let script = "right\nuntil x>=9\nceiling\nuntil x>=42\njump 24\nwallkick up\nwallkick left\nwait 200";
    let mut paths = Vec::new();
    for what in ["rock", "bedrock"] {
        let (mut path, mut held) = (Vec::new(), Vec::new());
        play_small(&ground.replace("what", what), script, &Mods::default(), 12, |s| {
            path.push((s.player.body.pos, s.events.clone()));
            if held.last() != Some(&s.player.hold) {
                held.push(s.player.hold);
            }
        });
        assert!(held.contains(&Hold::Ceiling) && held.contains(&Hold::Wall), "{what}: {held:?}");
        assert!(path.iter().any(|p| p.1.contains(&Event::Kick)));
        paths.push(path);
    }
    assert!(paths[0] == paths[1]);
}

// ------------------------------------------------------------ the test unicorns

/// How it ended and whether it gave up, after how many seconds, and where every blink went.
fn runs(ground: &str, seconds: u32) -> (Outcome, bool, f64, Vec<Tiles>) {
    let level = Arc::new(Level::parse("99", &format!("name T\nbiome dunes\ntags t\n{ground}")).unwrap());
    let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
    let mut bot = Bot::new(&level, Style::Runner);
    let mut blinks = Vec::new();
    while sim.outcome == Outcome::Playing && !bot.gave_up() && sim.ticks < PLAY_RATE.hz() * seconds {
        sim.step(&bot.play());
        bot.watch(&sim);
        blinks.extend(sim.events.iter().filter_map(|e| if let Event::Blink { to, .. } = e { Some((to.x / 64.0, to.y / 64.0)) } else { None }));
    }
    (sim.outcome, bot.gave_up(), sim.ticks as f64 / PLAY_RATE.hz() as f64, blinks)
}

#[test]
fn a_test_unicorn_goes_another_way_where_bedrock_shuts_the_short_one() {
    // The goal is right over the start, and the only rock in the floor between them is a long way off.
    let up = |what: &str| format!("size 60 24\nspawn 40 20\ngoal 44 16\nrock 0 0 60 24\ncut 2 17 56 3\ncut 2 10 56 6\n{what} 12 16 48 1");
    let down = |what: &str| up(what).replace("spawn 40 20\ngoal 44 16", "spawn 40 16\ngoal 44 20");
    for (way, ground) in [("up", &up as &dyn Fn(&str) -> String), ("down", &down)] {
        let (outcome, _, rock, blinks) = runs(&ground("rock"), 60);
        assert!(outcome == Outcome::Finished && blinks[0].0 > 36.0, "{way}, through rock at once: {blinks:?}");
        let (outcome, _, bedrock, blinks) = runs(&ground("bedrock"), 60);
        println!("{way}: {rock:.1} s through rock, {bedrock:.1} s round the bedrock");
        assert!(outcome == Outcome::Finished && blinks.iter().any(|b| b.0 < 12.0), "{way}, after {bedrock:.1} s: {blinks:?}");
        assert!(bedrock < 20.0, "{way}: it took {bedrock:.1} s");
    }
    // A slope of it, with nothing under that, shuts the way as well.
    let wedges: String = (0..23).map(|i| format!("up26 {} 17 1 bedrock 0\n", 12 + i * 2)).collect();
    let (outcome, _, t, blinks) = runs(&up("cut").replace("cut 12 16 48 1", &format!("rock 58 0 2 24\ncut 12 16 46 1\n{wedges}")), 60);
    println!("up, past slopes: {t:.1} s, {blinks:?}");
    assert!(outcome == Outcome::Finished && t < 25.0, "after {t:.1} s: {blinks:?}");
    // Shut in for good, it says so.
    let (outcome, gave_up, ..) = runs(&up("bedrock").replace("bedrock 12 16 48 1", "bedrock 0 16 60 1"), 200);
    assert!(outcome == Outcome::Playing && gave_up);
}
