//! A tap of the horn, just as it touches a ceiling or a wall, launches at once, and up a wall the horn held takes somebody as
//! high as jump held. That is for people, and has been so since version 9 of the rules: recordings and levels from before go by
//! the old ones, and so do bots.

use std::sync::Arc;
use unicorn::sim::level::Level;
use unicorn::sim::mods::Mods;
use unicorn::sim::player::Hold;
use unicorn::sim::tape::Tape;
use unicorn::sim::{Controls, Event, RULES};

/// Milliseconds in a tick.
const TICK: f64 = 1000.0 / 240.0;

/// A roof this many tiles over the floor, or a cliff to run and jump at.
#[derive(Clone, Copy)]
enum What {
    Roof(i32),
    Cliff,
}

const ALL: [What; 3] = [What::Roof(2), What::Roof(3), What::Cliff];

fn board(what: What, rules: u32) -> Arc<Level> {
    let ground = match what {
        What::Roof(tiles) => format!("rock 0 30 200 10\nrock 12 {} 180 1", 29 - tiles),
        What::Cliff => "rock 0 30 14 10\nrock 19 5 4 50".into(),
    };
    Arc::new(Level::parse("99", &format!("name T\nbiome dunes\nrules {rules}\nsize 200 60\nspawn 5 30\ngoal 190 30\n{ground}")).unwrap())
}

/// Runs to the right, jumps, and has the horn out whenever `horn` says so. What happened, and when in milliseconds.
fn go(what: What, rules: u32, by: &Tape, horn: &dyn Fn(f64) -> bool) -> (Vec<(f64, Event)>, Tape) {
    let mut sim = by.start(&board(what, rules), 5, &Mods::default());
    let (mut was, mut seen, mut kept) = (Controls::default(), Vec::new(), by.blank_like());
    while sim.ticks < 240 * 3 {
        let (t, x) = (sim.ticks as f64 * TICK, sim.player.body.pos.x / 64.0);
        let jump = if let What::Cliff = what { (13.0..20.0).contains(&x) } else { x > 20.0 };
        let c = Controls { x: 1.0, kick: horn(t), jump, ..Controls::default() }.after(&was);
        was = c;
        kept.note(&c);
        sim.step(&c);
        seen.extend(sim.events.iter().map(|e| (t, *e)));
    }
    (seen, kept)
}

fn first(seen: &[(f64, Event)], what: fn(&Event) -> bool) -> Option<f64> {
    seen.iter().find(|e| what(&e.1)).map(|e| e.0)
}

/// When the horn touches, if it is out all the way.
fn touch(what: What, rules: u32, by: &Tape) -> f64 {
    first(&go(what, rules, by, &|_| true).0, |e| matches!(e, Event::Stick)).expect("it gets there")
}

/// How long after the touch it launches, if the horn is tapped `tap` milliseconds after it, or before. With `held` the horn
/// was out already, and put away 60 milliseconds before the tap.
fn tapped(what: What, rules: u32, by: &Tape, tap: f64, held: bool) -> Option<f64> {
    let touch = touch(what, rules, by);
    let at = touch + tap;
    let (seen, _) = go(what, rules, by, &|t| t >= at || held && t < at - 60.0);
    first(&seen, |e| matches!(e, Event::Kick)).map(|t| t - touch)
}

#[test]
fn a_tap_launches_at_once() {
    let player = Tape::blank(true);
    for what in ALL {
        for held in [false, true] {
            for tap in [-70.0, -40.0, -10.0, 10.0, 40.0, 70.0] {
                let after = tapped(what, RULES, &player, tap, held).expect("a launch");
                assert!((after - f64::max(tap, 0.0)).abs() < 10.0, "tapped {tap} ms after the touch, off {after} ms after it");
            }
        }
    }
}

#[test]
fn out_for_longer_it_sticks_and_much_later_it_is_too_late() {
    let player = Tape::blank(true);
    for what in ALL {
        assert_eq!(tapped(what, RULES, &player, -130.0, false), None, "that is no tap");
    }
    // For a tenth of a second it still brushes the roof, at the top of the jump.
    assert_eq!(tapped(What::Roof(3), RULES, &player, 230.0, false), None, "the roof is gone by then");
}

#[test]
fn old_levels_old_recordings_and_bots_do_without() {
    for what in ALL {
        for tap in [-40.0, -10.0] {
            assert_eq!(tapped(what, 8, &Tape::blank(true), tap, false), None, "a level from before");
            assert_eq!(tapped(what, RULES, &Tape::blank(true).by_rules(8), tap, false), None, "a recording from before");
            assert_eq!(tapped(what, RULES, &Tape::blank(false), tap, false), None, "a bot");
        }
    }
}

/// Launched up a cliff with the horn, a press of jump used to blink through the roof that the horn was going to catch.
#[test]
fn on_the_way_to_a_roof_the_horn_will_catch_a_jump_does_not_blink() {
    let way_up = |rules: u32| {
        let text = format!("name T\nbiome dunes\nrules {rules}\nsize 60 60\nspawn 5 30\ngoal 50 30\nrock 0 30 14 10\nrock 16 5 4 50\nrock 10 23 6 1");
        let mut sim = Tape::blank(true).by_rules(rules).start(&Arc::new(Level::parse("99", &text).unwrap()), 5, &Mods::default());
        let (mut was, mut stuck, mut seen) = (Controls::default(), None, Vec::new());
        while sim.ticks < 240 * 3 {
            // A moment on the wall, up off it with the horn, round to face away from it, and a jump.
            let jump = match stuck {
                None => (13.0..20.0).contains(&(sim.player.body.pos.x / 64.0)),
                Some(s) => (50..56).contains(&(sim.ticks - s)),
            };
            let kick = stuck.is_none_or(|s| !(24..30).contains(&(sim.ticks - s)));
            let x = if stuck.is_some_and(|s| sim.ticks - s >= 36) { -1.0 } else { 1.0 };
            let c = Controls { x, kick, jump, ..Controls::default() }.after(&was);
            was = c;
            sim.step(&c);
            for e in &sim.events {
                match e {
                    Event::Stick => {
                        stuck = stuck.or(Some(sim.ticks));
                        seen.push(if sim.player.hold == Hold::Ceiling { "roof" } else { "wall" });
                    }
                    Event::Kick => seen.push("launch"),
                    Event::Blink { .. } => seen.push("blink"),
                    _ => {}
                }
            }
        }
        seen.truncate(3);
        seen
    };
    assert_eq!(way_up(8), ["wall", "launch", "blink"]);
    assert_eq!(way_up(RULES), ["wall", "launch", "roof"]);
}

#[test]
fn a_run_with_taps_comes_out_the_same_when_it_is_played_again() {
    let player = Tape::blank(true);
    let launches = |e: &Event| matches!(e, Event::Kick);
    for what in ALL {
        let touch = touch(what, RULES, &player);
        let (seen, tape) = go(what, RULES, &player, &|t| t >= touch - 20.0);
        let back = Tape::from_text(&tape.to_text()).unwrap();
        assert_eq!(back, tape);
        let mut again = Vec::new();
        back.play(&board(what, RULES), 5, &Mods::default(), |s| again.extend(s.events.iter().filter(|e| launches(e)).map(|_| (s.ticks - 1) as f64 * TICK)));
        assert!(!again.is_empty());
        assert_eq!(again, seen.iter().filter(|e| launches(&e.1)).map(|e| e.0).collect::<Vec<_>>());
    }
}

/// Up a cliff from standing on the ground beside it. How many tiles the launch rises, if it is made with the horn or with jump and
/// that is held for so many ticks. With `both` jump was held already, and is let go of soon after.
fn rises(by: &Tape, rules: u32, with_horn: bool, held: u32, lean: f64, both: bool) -> f64 {
    let text = format!("name T\nbiome dunes\nrules {rules}\nsize 60 60\nspawn 5 50\ngoal 50 50\nrock 0 50 60 10\nrock 16 5 4 45");
    let mut sim = by.start(&Arc::new(Level::parse("99", &text).unwrap()), 5, &Mods::default());
    let (mut was, mut stuck, mut off, mut top) = (Controls::default(), None, None, f64::MAX);
    while sim.ticks < 240 * 4 {
        let since = stuck.map(|s| sim.ticks - s);
        // It hangs on the wall for a moment, and is off on the 30th tick.
        let (kick, jump, x) = match since {
            None => (true, sim.player.body.pos.x > 14.0 * 64.0, 1.0),
            Some(n) if with_horn => (n < 20 || (30..30 + held).contains(&n), both && n < 42, if n > 30 { lean } else { 1.0 }),
            Some(n) => (n < 20, (30..30 + held).contains(&n), if n > 30 { lean } else { 1.0 }),
        };
        let c = Controls { x, kick, jump, ..Controls::default() }.after(&was);
        was = c;
        sim.step(&c);
        for e in &sim.events {
            match e {
                Event::Stick if off.is_none() => stuck = stuck.or(Some(sim.ticks)),
                Event::Stick => return f64::NAN,
                Event::Kick => off = off.or(Some(sim.player.body.pos.y)),
                _ => {}
            }
        }
        if off.is_some() {
            top = top.min(sim.player.body.pos.y);
            if sim.player.body.vel.y > 0.0 {
                break;
            }
        }
    }
    (off.expect("a launch") - top) / 64.0
}

#[test]
fn up_a_wall_the_horn_held_does_what_jump_held_does() {
    let player = Tape::blank(true);
    for lean in [0.0, 1.0] {
        let jump = rises(&player, RULES, false, 400, lean, false);
        let horn = rises(&player, RULES, true, 400, lean, false);
        let tap = rises(&player, RULES, true, 12, lean, false);
        assert!((horn - jump).abs() < 0.05, "{horn} tiles with the horn, {jump} with jump");
        assert!(tap < horn - 0.3, "a tap goes no higher than it did: {tap} and {horn}");
        assert!((rises(&player, RULES, true, 400, lean, true) - jump).abs() < 0.05, "letting go of jump takes nothing away while the horn is out");
        // By the old rules, and for bots, the horn only launches.
        for (by, rules) in [(player.clone(), 8), (player.clone().by_rules(8), RULES), (Tape::blank(false), RULES)] {
            let old = rises(&by, rules, true, 400, lean, false);
            assert!((old - rises(&by, rules, true, 12, lean, false)).abs() < 1e-9 && old < horn - 0.3, "{old}");
        }
    }
}
