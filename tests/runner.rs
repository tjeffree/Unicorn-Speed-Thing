//! The runner finds its own way through levels it has never seen: small ones with one thing to get past, all of the
//! game's own, and some that change under it.
//!
//! `cargo test --test runner -- --nocapture` prints how it does.

mod common;

use common::*;
use std::collections::BTreeMap;
use std::sync::Arc;
use unicorn::sim::bot::{self, Bot, Style};
use unicorn::sim::level::Level;
use unicorn::sim::mods::Mods;
use unicorn::sim::{Event, Outcome, PLAY_RATE, Sim};

const HP: i32 = 5;

fn small(ground: &str) -> Arc<Level> {
    Arc::new(Level::parse("99", &format!("name Test\nbiome pinelight\ntags t\n{ground}")).unwrap())
}

/// What there is to say about a run.
struct Ran {
    sim: Sim,
    gave_up: bool,
    /// Every jump off the ground: the column, and for how many seconds it was held on the way up.
    jumps: Vec<(f64, f64)>,
    turns: u32,
    events: Vec<Event>,
    /// Ticks played ahead for each one played.
    thought: f64,
}

impl Ran {
    fn seconds(&self) -> f64 {
        self.sim.ticks as f64 / PLAY_RATE.hz() as f64
    }

    #[track_caller]
    fn finished(self, within: f64) -> Self {
        let at = self.sim.player.body.pos / 64.0;
        let (outcome, t) = (self.sim.outcome, self.seconds());
        assert_eq!(outcome, Outcome::Finished, "after {t:.1} s at {:.1},{:.1}, gave up: {}", at.x, at.y, self.gave_up);
        assert!(t <= within, "it took {t:.1} s, not {within}");
        self
    }

    #[track_caller]
    fn unhurt(self) -> Self {
        assert_eq!(self.sim.hp, HP, "it was hurt");
        self
    }

    fn happened(&self, what: impl Fn(&Event) -> bool) -> bool {
        self.events.iter().any(what)
    }
}

fn run(level: &Arc<Level>, seconds: u32) -> Ran {
    let mut sim = Sim::new(level.clone(), PLAY_RATE, HP, Mods::default());
    let mut bot = Bot::new(level, Style::Runner);
    let mut ran = Ran { sim: sim.clone(), gave_up: false, jumps: Vec::new(), turns: 0, events: Vec::new(), thought: 0.0 };
    let (mut way, mut rising) = (0.0, false);
    while sim.outcome == Outcome::Playing && !bot.gave_up() && sim.ticks < PLAY_RATE.hz() * seconds {
        let c = bot.play();
        sim.step(&c);
        bot.watch(&sim);
        ran.events.extend(sim.events.iter().copied());
        if sim.events.contains(&Event::Jump) {
            ran.jumps.push((sim.player.body.pos.x / 64.0, 0.0));
            rising = true;
        }
        rising &= c.jump && sim.player.body.vel.y < 0.0;
        if let Some(j) = ran.jumps.last_mut().filter(|_| rising) {
            j.1 += PLAY_RATE.dt();
        }
        if c.x != 0.0 && c.x != way {
            (ran.turns, way) = (ran.turns + 1, c.x);
        }
    }
    ran.gave_up = bot.gave_up();
    ran.thought = bot.thought() as f64 / sim.ticks as f64;
    ran.sim = sim;
    ran
}

/// All the way up takes this long.
const FULL: f64 = 0.36;

#[test]
fn it_runs_along_the_flat_without_a_hop() {
    let ran = run(&small("size 60 20\nspawn 4 14\ngoal 50 14\nrock 0 14 60 6"), 20).finished(8.0).unhurt();
    assert_eq!((ran.jumps.len(), ran.turns), (0, 1), "nothing to jump over and nowhere else to go: {:?}", ran.jumps);
}

#[test]
fn it_clears_gaps_with_one_big_jump() {
    // So close to the start a run is all there is, and further on it is a gallop.
    for (edge, widest) in [(12, 5), (30, 6)] {
        for gap in 1..=widest {
            let far = edge + gap;
            let level = small(&format!("size 70 24\nspawn 3 14\ngoal {} 14\nrock 0 14 {edge} 1\nrock {far} 14 {} 1", far + 16, 70 - far));
            let ran = run(&level, 20).finished(12.0).unhurt();
            let over: Vec<_> = ran.jumps.iter().filter(|j| j.0 > edge as f64 - 6.0).collect();
            assert!(over.len() == 1 && over[0].1 > FULL, "gap of {gap} at {edge}: {:?}", ran.jumps);
            assert_eq!((ran.jumps.len(), ran.turns), (1, 1), "gap of {gap} at {edge}: {:?}", ran.jumps);
        }
    }
}

#[test]
fn it_catches_the_far_side_of_a_gap_too_wide_to_jump() {
    let level = small("size 60 30\nspawn 3 14\ngoal 40 14\nrock 0 14 14 16\nrock 22 14 38 16");
    let ran = run(&level, 20).finished(9.0).unhurt();
    assert!(ran.happened(|e| *e == Event::Stick), "by the horn");
}

#[test]
fn it_goes_up_and_down_steps() {
    let up = "rock 0 14 12 6\nrock 12 13 4 7\nrock 16 12 4 8\nrock 20 10 6 10\nrock 26 12 5 8\nrock 31 14 29 6";
    let ran = run(&small(&format!("size 60 20\nspawn 3 14\ngoal 50 14\n{up}")), 20).finished(9.0).unhurt();
    assert_eq!(ran.turns, 1);
}

#[test]
fn it_goes_over_hills() {
    let ground = "rock 0 24 10 6\nup26 10 24 6\nrock 22 18 6 12\ndown45 28 18 6\nrock 34 24 36 6";
    let ran = run(&small(&format!("size 70 30\nspawn 3 24\ngoal 60 24\n{ground}")), 20).finished(10.0).unhurt();
    assert_eq!(ran.turns, 1);
}

#[test]
fn it_climbs_a_wall() {
    for tall in [3, 5, 8, 14, 22] {
        let level = small(&format!("size 50 34\nspawn 3 30\ngoal 40 30\nrock 0 30 50 4\nrock 16 {} 6 {tall}", 30 - tall));
        let ran = run(&level, 30).finished(8.0 + tall as f64 * 0.3).unhurt();
        assert!(tall < 3 || ran.happened(|e| *e == Event::Stick), "{tall} tiles up");
    }
}

#[test]
fn it_blinks_up_through_a_floor_and_down_again() {
    // The walls are out of reach of the floor above, so there is no climbing round.
    let level = small("size 40 40\nspawn 18 34\ngoal 30 22\nrock 0 34 40 6\nrock 8 28 24 2\nrock 4 22 36 1\nrubber 0 0 4 34\nrubber 39 0 1 34");
    let ran = run(&level, 40).finished(20.0).unhurt();
    assert!(ran.happened(|e| matches!(e, Event::Blink { down: false, .. })));

    let level = small("size 40 30\nspawn 5 10\ngoal 30 16\nrock 0 10 40 2\nrock 0 16 40 4");
    let ran = run(&level, 20).finished(9.0).unhurt();
    assert!(ran.happened(|e| matches!(e, Event::Blink { down: true, .. })));
}

#[test]
fn it_jumps_thorns() {
    let level = small("size 70 20\nspawn 3 14\ngoal 60 14\nrock 0 14 70 6\nbramble 14 14 1\nbramble 24 14 3\nbramble 36 14 4\nanemone 48 14 3");
    let ran = run(&level, 20).finished(11.0).unhurt();
    assert_eq!(ran.turns, 1);
}

#[test]
fn it_climbs_out_of_a_pit() {
    let level = small("size 60 34\nspawn 12 28\ngoal 45 14\nrock 0 14 10 20\nrock 22 14 38 20\nrock 10 28 12 6");
    run(&level, 30).finished(12.0).unhurt();
}

#[test]
fn it_goes_left_if_that_is_the_way() {
    let ran = run(&small("size 60 20\nspawn 50 14\ngoal 4 14\nrock 0 14 60 6\ncut 20 14 4 6"), 20).finished(8.5).unhurt();
    assert_eq!((ran.jumps.len(), ran.turns), (1, 1));
}

#[test]
fn it_goes_up_a_shaft() {
    let level = small("size 40 50\nspawn 8 46\ngoal 24 8\nrock 0 46 40 4\nrock 0 0 6 46\nrock 14 8 26 36");
    run(&level, 40).finished(18.0).unhurt();
}

#[test]
fn it_takes_springs() {
    let level = small("size 60 34\nspawn 3 28\ngoal 50 16\nrock 0 28 24 6\nwood 24 20 8 1\nwood 37 16 20 1\nspring 20 28 9\nspring 30 20 7");
    let ran = run(&level, 30).finished(12.0).unhurt();
    assert!(ran.happened(|e| *e == Event::Spring));
}

#[test]
fn it_hurries_over_what_crumbles() {
    let level = small("size 60 30\nspawn 3 14\ngoal 50 14\nrock 0 14 10 6\ncrumble 14 14 3\ncrumble 21 13 2\ncrumble 27 12 3\ncrumble 34 14 2\nrock 40 14 20 6");
    let ran = run(&level, 20).finished(10.0).unhurt();
    assert!(ran.happened(|e| *e == Event::Crumble));
}

#[test]
fn it_waits_for_anemones() {
    // Too low a roof to jump over them, and too thick to blink through.
    let roof = "rock 12 6 18 6";
    for offset in [0, 60, 110] {
        let level = small(&format!("size 50 20\nspawn 3 14\ngoal 40 14\nrock 0 14 50 6\n{roof}\nanemone 18 14 5 {offset}"));
        run(&level, 30).finished(12.0).unhurt();
    }
}

#[test]
fn it_rings_the_bell_if_there_is_no_other_way() {
    let level = small("size 50 30\nspawn 9 14\ngoal 36 14\nrock 0 14 14 1\nbell 7 11\nchime 17 14 3\nrock 23 14 27 1");
    let ran = run(&level, 30).finished(16.0).unhurt();
    assert!(ran.happened(|e| matches!(e, Event::Ring(_))));
}

#[test]
fn it_launches_off_a_low_roof() {
    // Twelve tiles: nobody runs over that, whatever the run-up, and there is no wall on the far side to catch.
    let level = small("size 80 20\nspawn 3 14\ngoal 60 14\nrock 0 14 26 1\nwood 14 10 6 1\nrock 38 14 42 1");
    let ran = run(&level, 30).finished(12.0).unhurt();
    assert!(ran.happened(|e| *e == Event::Kick));
}

#[test]
fn it_goes_back_for_a_run_up() {
    // Four tiles of thorns take a gallop to clear, and it starts too close to them for that.
    let level = small("size 80 20\nspawn 24 14\ngoal 60 14\nrock 0 14 80 6\nbramble 32 14 4");
    let ran = run(&level, 30).finished(16.0).unhurt();
    assert!((3..=5).contains(&ran.turns), "right, back and right again: {}", ran.turns);
}

#[test]
fn it_gets_through_paper_and_past_rubber() {
    let level = small("size 60 20\nspawn 3 14\ngoal 50 14\nrock 0 14 60 6\nrock 24 0 1 11\npaper 24 11 1 3\nrubber 36 12 1 2");
    let ran = run(&level, 30).finished(16.0).unhurt();
    assert!(ran.happened(|e| matches!(e, Event::Tear(_))));
}

#[test]
fn it_swings_across() {
    let level = small("size 70 30\nspawn 3 16\ngoal 55 18\nrock 0 16 14 2\nswing 19 10 5\nrock 34 18 36 2");
    let ran = run(&level, 30).finished(12.0).unhurt();
    assert!(ran.happened(|e| matches!(e, Event::Hook(_))));
}

#[test]
fn it_flies_from_a_cannon() {
    let level = small("size 80 40\nspawn 3 30\ngoal 66 30\nrock 0 30 16 2\ncannon 13 29 45 0.8\nrock 30 30 50 2");
    let ran = run(&level, 30).finished(14.0).unhurt();
    assert!(ran.happened(|e| matches!(e, Event::Fire { .. })));
}

#[test]
fn it_goes_up_on_balloons_and_air() {
    let level = small("size 40 40\nspawn 6 34\ngoal 30 14\nrock 0 34 14 6\nballoon 12 31 5\nballoon 14 26 5\nballoon 16 21 6\nwood 20 14 20 1");
    let ran = run(&level, 30).finished(12.0).unhurt();
    assert!(ran.happened(|e| matches!(e, Event::Pop(_))));

    let level = small("size 40 40\nspawn 6 34\ngoal 30 12\nrock 0 34 40 6\nwind 16 6 5 28 up\nwood 22 12 18 1");
    run(&level, 30).finished(14.0).unhurt();
}

#[test]
fn it_takes_a_kicker_and_a_wire() {
    // Too far to jump, and a kicker behind it that throws just far enough.
    let level = small("size 60 30\nspawn 20 16\ngoal 40 18\nrock 4 16 20 2\nrock 0 4 4 14\nkicker 4 10 right 6\nrock 12 0 2 12\nrock 33 18 27 2");
    run(&level, 40).finished(20.0).unhurt();
    let level = small("size 80 40\nspawn 3 10\ngoal 60 26\nrock 0 10 12 2\nwire 12.5 8.8 44 22\nrock 48 26 32 2");
    let ran = run(&level, 30).finished(12.0).unhurt();
    assert!(ran.happened(|e| matches!(e, Event::Hook(_))));
    let level = small("size 60 40\nspawn 3 34\ngoal 40 12\nrock 0 34 30 6\nwire 12 32 34 8 gold\nwood 34 12 26 1");
    let ran = run(&level, 30).finished(12.0).unhurt();
    assert!(ran.happened(|e| matches!(e, Event::Hook(_))));
}

#[test]
fn it_finds_every_firefly_before_the_goal() {
    let level = small("size 80 24\nspawn 30 16\ngoal 34 16\nrock 0 16 80 8\nfirefly 60 14\nfirefly 8 15\nfirefly 72 13");
    let ran = run(&level, 60).finished(40.0).unhurt();
    assert_eq!(ran.events.iter().filter(|e| matches!(e, Event::Firefly(_))).count(), 3);
}

#[test]
fn it_blinks_to_change_the_time_of_day() {
    // A bridge that is only there by night, and a wall that is only there by day.
    let level = small("size 70 30\nspawn 3 18\ngoal 60 18\nrock 0 18 20 12\nnight 20 18 14 1\nrock 34 18 36 12");
    let ran = run(&level, 60).finished(25.0).unhurt();
    assert!(ran.happened(|e| matches!(e, Event::Blink { .. })) && ran.sim.gadgets.night);
}

#[test]
fn it_gets_away_from_the_dark() {
    let level = small("size 140 20\nspawn 14 14\ngoal 130 14\nrock 0 14 140 6\nrock 40 13 1 1\nrock 70 12 2 2\ndark right 5 2");
    run(&level, 40).finished(24.0).unhurt();
}

/// It stops in good time where there is no way, whatever is the matter, and stands still.
#[test]
fn it_gives_up_where_there_is_no_way() {
    let shut_in = "size 60 30\nspawn 8 20\ngoal 45 20\nrock 0 20 60 10\nrock 0 0 60 6\nrubber 20 6 12 14";
    let abyss = "size 90 20\nspawn 3 14\ngoal 80 14\nrock 0 14 12 1\nrock 72 14 18 1";
    let sky = "size 40 60\nspawn 5 54\ngoal 20 6\nrock 0 54 40 6\nwood 16 6 12 1";
    let island = "size 60 20\nspawn 30 10\ngoal 3 4\nrock 29 10 3 1\nrock 0 4 7 1";
    for (what, ground) in [("shut in", shut_in), ("abyss", abyss), ("sky", sky), ("island", island)] {
        let level = small(ground);
        let ran = run(&level, 60);
        println!("{what}: {:?} after {:.1} s, gave up {}, hp {}", ran.sim.outcome, ran.seconds(), ran.gave_up, ran.sim.hp);
        assert!(ran.gave_up, "{what}: {:?}", ran.sim.outcome);
        assert!(ran.seconds() < 20.0, "{what}: it took {:.1} s to see that", ran.seconds());
        assert_eq!(ran.sim.hp, HP, "{what}: it was hurt");

        let (mut sim, mut bot) = (ran.sim.clone(), Bot::new(&level, Style::Runner));
        assert!(!bot.gave_up(), "every run starts with hope");
        while !bot.gave_up() {
            sim.step(&bot.play());
            bot.watch(&sim);
        }
        for _ in 0..240 {
            sim.step(&bot.play());
            bot.watch(&sim);
        }
        assert!(bot.gave_up() && sim.player.body.vel.x == 0.0 && sim.outcome == Outcome::Playing, "{what}: it should stand still");
        assert!(!bot.again().gave_up());
    }
}

/// Somebody builds a bridge, puts up a wall, and moves the goal, all while it runs.
#[test]
fn it_carries_on_when_the_level_changes() {
    let grounds = [
        "size 90 24\nspawn 3 18\ngoal 80 18\nrock 0 18 20 1\nrock 60 18 30 1",
        "size 90 24\nspawn 3 18\ngoal 80 18\nrock 0 18 20 1\nrock 60 18 30 1\nwood 24 18 6 1\nwood 35 17 6 1\nwood 46 18 9 1",
        "size 90 24\nspawn 3 18\ngoal 80 18\nrock 0 18 20 1\nrock 60 18 30 1\nwood 24 18 6 1\nwood 35 17 6 1\nwood 46 18 9 1\nrock 66 10 3 8",
        "size 90 24\nspawn 3 18\ngoal 6 18\nrock 0 18 20 1\nrock 60 18 30 1\nwood 24 18 6 1\nwood 35 17 6 1\nwood 46 18 9 1\nrock 66 10 3 8",
    ];
    let levels = grounds.map(small);
    let go = |told: bool| {
        let mut sim = Sim::new(levels[0].clone(), PLAY_RATE, HP, Mods::default());
        let mut bot = Bot::new(&levels[0], Style::Runner);
        let (mut now, mut gave_up, mut path) = (0, false, Vec::new());
        while sim.outcome == Outcome::Playing && sim.ticks < PLAY_RATE.hz() * 80 {
            let c = bot.play();
            sim.step(&c);
            bot.watch(&sim);
            path.push(sim.player.body.pos);
            gave_up |= now == 0 && bot.gave_up();
            let next = match now {
                0 => bot.gave_up(),
                1 => sim.player.body.pos.x > 50.0 * 64.0,
                2 => sim.player.body.pos.x > 74.0 * 64.0,
                _ => false,
            };
            if next {
                now += 1;
                let fresh = Sim::new(levels[now].clone(), PLAY_RATE, HP, Mods::default());
                (sim.level, sim.gadgets, sim.solids) = (fresh.level, fresh.gadgets, fresh.solids);
                if told {
                    bot.relearn(&levels[now]);
                    assert!(!bot.gave_up(), "there is hope again");
                }
            }
        }
        assert!(gave_up, "the first gap is far too wide");
        assert_eq!((sim.outcome, now), (Outcome::Playing, 3), "the finish line is where it was when the attempt began");
        path
    };
    let path = go(true);
    assert_eq!(path, go(true), "the same every time");
    assert_eq!(path, go(false), "it sees for itself that it is somewhere else");
    let last = path.last().unwrap().x / 64.0;
    assert!((4.0..9.0).contains(&last), "it should have turned round for the new goal: {last}");
}

/// Only the runner loses heart.
#[test]
fn the_other_bots_never_give_up() {
    let level = &levels()[0];
    for style in [Style::Safe(32.0), Style::Fast] {
        let mut sim = Sim::new(level.clone(), PLAY_RATE, HP, Mods::default());
        let mut bot = Bot::new(level, style);
        while sim.outcome == Outcome::Playing {
            sim.step(&bot.play());
            bot.watch(&sim);
            bot.relearn(level);
            assert!(!bot.gave_up());
        }
        assert_eq!((sim.outcome, bot.thought()), (Outcome::Finished, 0));
    }
}

#[test]
fn the_same_level_gives_the_same_run() {
    let mut levels = levels();
    levels.truncate(8);
    levels.extend(levels_in("assets/courses").into_iter().skip(7).take(2));
    let bad = parallel(&levels, |level| {
        let go = || bot::run(level, Style::Runner, HP, &Mods::default(), PLAY_RATE.hz() * 40, |_| ());
        let ((sim, tape), (_, twice)) = (go(), go());
        // Starting over is as good as starting.
        let (mut sim_too, mut bot) = (Sim::new(level.clone(), PLAY_RATE, HP, Mods::default()), Bot::new(level, Style::Runner));
        for _ in 0..500 {
            sim_too.step(&bot.play());
            bot.watch(&sim_too);
        }
        (sim_too, bot) = (Sim::new(level.clone(), PLAY_RATE, HP, Mods::default()), bot.again());
        while sim_too.outcome == Outcome::Playing && sim_too.ticks < sim.ticks {
            sim_too.step(&bot.play());
            bot.watch(&sim_too);
        }
        // And the tape of it holds up without the bot.
        let replay = tape.play(level, HP, &Mods::default(), |_| ());
        let end = |s: &Sim| (s.ticks, s.outcome, s.player.body.pos);
        let same = tape == twice && end(&replay) == end(&sim) && end(&sim_too) == end(&sim);
        (!same).then(|| level.id.clone())
    });
    let bad: Vec<_> = bad.into_iter().flatten().collect();
    assert!(bad.is_empty(), "different the second time: {bad:?}");
}

/// Nobody tells it anything about these: it looks at neither the waypoints nor the fast line.
#[test]
fn it_finishes_most_of_the_game() {
    let mut levels = levels();
    let story = levels.len();
    levels.extend(levels_in("assets/courses"));
    // To be quite sure of that.
    let blind = |l: &Arc<Level>| {
        let mut l = Level::clone(l);
        (l.ways, l.fast) = (Vec::new(), Vec::new());
        Arc::new(l)
    };
    let times: BTreeMap<String, BTreeMap<String, u32>> =
        serde_json::from_str(&std::fs::read_to_string("assets/levels/times.json").unwrap()).unwrap();
    let ran = parallel(&levels, |l| run(&blind(l), 90));
    let mut done = [0, 0];
    for (i, (level, r)) in levels.iter().zip(&ran).enumerate() {
        let safe = times.get(&level.id).map_or(String::new(), |t| format!("cautious bot {:5.1} s", t["safe"] as f64 / 60.0));
        let at = r.sim.player.body.pos / 64.0;
        let what = match r.sim.outcome {
            Outcome::Finished => String::new(),
            o => format!("{o:?} at {:.0},{:.0} of {}x{}, goal {:?}", at.x, at.y, level.w, level.h, level.goal),
        };
        println!("{:4} {:5.1} s, {safe:19} hurt {}, {:2} jumps, thought {:4.1} times as far {what}", level.id, r.seconds(), HP - r.sim.hp, r.jumps.len(), r.thought);
        done[(i >= story) as usize] += (r.sim.outcome == Outcome::Finished) as usize;
    }
    println!("{} of {story} levels and {} of {} courses", done[0], done[1], levels.len() - story);
    // What people draw is most like the first ones.
    let first = ran.iter().take(10).filter(|r| r.sim.outcome == Outcome::Finished).count();
    assert_eq!(first, 10, "the first ten levels");
    assert!(done[0] >= 43 && done[1] >= 4, "{done:?} is worse than it was");
    // It has to share the machine with a game that is being played.
    let average = ran.iter().take(story).map(|r| r.thought).sum::<f64>() / story as f64;
    assert!(average < 16.0, "it thinks too much: {average:.1} ticks for each one played");
}

/// A wall behind the start is there to be launched off, and it knows. But only where that gets it there sooner.
#[test]
fn it_kicks_off_the_wall_behind_the_start() {
    let first_launch = |level: &Arc<Level>| {
        let mut first = None;
        let (end, _) = bot::run(level, Style::Runner, 5, &Mods::default(), PLAY_RATE.hz() * 100, |s| {
            if first.is_none() && s.events.contains(&Event::Kick) {
                first = Some(s.ticks as f64 / PLAY_RATE.hz() as f64);
            }
        });
        (first.unwrap_or(f64::INFINITY), end.outcome, end.ticks as f64 / PLAY_RATE.hz() as f64)
    };
    let level = |more: &str, spawn: i32, goal: i32| Arc::new(Level::parse("99", &format!("name x\nbiome pinelight\nsize 120 24\nspawn {spawn} 18\ngoal {goal} 18\nrock 0 18 120 6\n{more}")).unwrap());
    let plain = first_launch(&level("", 10, 110));
    let post = first_launch(&level("wood 8 13 1 5", 10, 110));
    assert!(plain.0.is_infinite() && post.0 < 0.7, "{plain:?} {post:?}");
    assert!(post.2 < plain.2 * 0.6, "it is worth doing: {} s against {}", post.2, plain.2);
    // The other way round, and with a few steps to the wall.
    assert!(first_launch(&level("wood 112 13 1 5", 110, 10)).0 < 0.7);
    assert!(first_launch(&level("wood 5 13 1 5", 10, 110)).0 < 1.0);
    // Not off what the horn does not stick to, what is too low, or where there is a hole in between.
    for no in ["rubber 8 13 1 5", "wood 8 16 1 2", "wood 7 13 1 5\ncut 8 18 2 6"] {
        let (first, outcome, _) = first_launch(&level(no, 10, 110));
        assert!(first.is_infinite() && outcome == Outcome::Finished, "{no}");
    }
    // Nor into something nasty.
    let (_, outcome, _) = first_launch(&level("wood 8 13 1 5\nbramble 16 18 3\nbramble 24 18 3\nbramble 32 18 3", 10, 110));
    assert_eq!(outcome, Outcome::Finished);

    // In the story, wherever that is any use, and it still gets there every time.
    let some = levels();
    let with_post: Vec<_> = some.iter().filter(|l| ["01", "02", "03", "05", "08", "10", "12", "16", "18", "23", "27b"].contains(&l.id.as_str())).collect();
    for (l, (first, outcome, _)) in with_post.iter().zip(parallel(&with_post, |l| first_launch(l))) {
        assert!(first < 0.7 && outcome == Outcome::Finished, "level {}: {first} {outcome:?}", l.id);
    }
}

/// Somebody rubs out the wall just as it runs back to it.
#[test]
fn a_wall_that_goes_missing_does_not_hold_it_up() {
    let level = |more: &str| Arc::new(Level::parse("99", &format!("name x\nbiome pinelight\nsize 80 24\nspawn 10 18\ngoal 70 18\nrock 0 18 80 6\n{more}")).unwrap());
    let (with, without) = (level("wood 5 13 1 5"), level(""));
    let mut sim = Sim::new(with.clone(), PLAY_RATE, 5, Mods::default());
    let mut bot = Bot::new(&with, Style::Runner);
    while sim.outcome == Outcome::Playing && sim.ticks < PLAY_RATE.hz() * 20 {
        if sim.ticks == 40 {
            sim.level = without.clone();
            bot.relearn(&without);
        }
        sim.step(&bot.play());
        bot.watch(&sim);
    }
    assert_eq!(sim.outcome, Outcome::Finished, "after {} ticks at {:?}", sim.ticks, sim.player.body.pos / 64.0);
}
