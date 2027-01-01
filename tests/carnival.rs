//! What the carnival's tricks do, each on a small level made for it.

mod common;

use common::{LAUNCH, play_small};
use std::sync::Arc;
use unicorn::game::save::{Medal, Medals};
use unicorn::sim::bot::{self, Style};
use unicorn::sim::level::Level;
use unicorn::sim::mods::Mods;
use unicorn::sim::{Controls, Event, Outcome, PLAY_RATE, Sim, V2};

fn courses() -> Vec<Arc<Level>> {
    unicorn::game::courses().unwrap()
}

/// What each act is for: a course that hardly uses it is in the wrong one.
fn trick(act: usize, e: &Event) -> bool {
    match act {
        0 => matches!(e, Event::Bounce { .. }),
        1 => matches!(e, Event::Pop(_)),
        2 => matches!(e, Event::Fire { .. }),
        3 => matches!(e, Event::Hook(_)),
        _ => matches!(e, Event::Tear(_)),
    }
}

/// Every course can be finished, unhurt, in the author's time, and by way of its trick.
#[test]
fn every_course_has_a_line_worth_the_name() {
    let times = Medals::all(&std::fs::read_to_string("assets/courses/times.json").unwrap()).unwrap();
    let mut bad: Vec<String> = Vec::new();
    for (i, level) in courses().iter().enumerate() {
        bad.extend(level.problems().into_iter().map(|p| format!("{}: {p}", level.id)));
        assert_eq!(level.id, format!("c{:02}", i + 1), "one after another");
        let run = || {
            let (mut tricks, mut path) = (0, vec![]);
            let (end, tape) = bot::run(level, Style::Fast, 5, &Mods::default(), PLAY_RATE.hz() * 100, |s| {
                tricks += s.events.iter().filter(|e| trick(i / 3, e)).count();
                path.push(s.player.body.pos);
            });
            (end.outcome, end.ticks, end.hp, tricks, tape, path)
        };
        let (outcome, ticks, hp, tricks, tape, path) = run();
        let again = run();
        assert_eq!((&tape, &path), (&again.4, &again.5), "{} is the same every time", level.id);
        let author = times.get(&level.id).map_or(0, |m| m.time(Medal::Author));
        println!("{} {:26} {:5.1} s, author {:5.1} s, its trick {tricks} times", level.id, level.name, ticks as f64 / 240.0, author as f64 / 240.0);
        if outcome != Outcome::Finished || hp < 5 {
            bad.push(format!("{}: {outcome:?} with {hp} health after {ticks} ticks", level.id));
        } else if ticks > author || (author as f64) > ticks as f64 * 1.12 {
            bad.push(format!("{}: the author's time is {author} ticks, and the line takes {ticks}", level.id));
        }
        if tricks < 3 {
            bad.push(format!("{}: its trick comes up only {tricks} times", level.id));
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// Plays a small level made of `ground` with a script, looking after every tick.
fn try_out(ground: &str, script: &str, look: impl FnMut(&Sim)) -> Sim {
    play_small(&format!("size 120 60\nspawn 5 40\ngoal 110 55\n{ground}"), script, &Mods::default(), 12, look)
}

const ROOF: &str = "rock 0 40 60 20\nrock 12 36 6 2\n";

fn tiles(sim: &Sim) -> (f64, f64) {
    (sim.player.body.pos.x / 64.0, sim.player.body.pos.y / 64.0)
}

/// How many tiles over the start it gets, at the most.
fn highest(ground: &str, script: &str) -> f64 {
    let mut top: f64 = 99.0;
    try_out(ground, script, |s| top = top.min(tiles(s).1));
    40.0 - top
}

/// How often something happened, over a whole run.
fn count(ground: &str, script: &str, what: fn(&Event) -> bool) -> usize {
    let mut n = 0;
    try_out(ground, script, |s| n += s.events.iter().filter(|e| what(e)).count());
    n
}

#[test]
fn a_rubber_wall_turns_a_launch_round() {
    // Speeds a sixth and a third of a second after the bounce.
    let after = |then: &str| {
        let (mut bounced, mut speeds) = (None, Vec::new());
        try_out(&format!("{ROOF}rubber 40 20 2 20"), &format!("{LAUNCH}{then}"), |s| {
            if s.events.iter().any(|e| matches!(e, Event::Bounce { .. })) {
                bounced.get_or_insert(s.ticks);
            }
            if bounced.is_some_and(|b| s.ticks == b + 40 || s.ticks == b + 80) {
                speeds.push(s.player.body.vel.x);
            }
        });
        speeds
    };
    assert_eq!(after("until x>=39\nleft"), [-1040.0; 2], "turning as it is touched");
    assert_eq!(after("until x>=38.2\nleft"), [-1040.0; 2], "or a moment before");
    assert!(after("until x>=36\nleft").iter().all(|v| *v > -700.0), "but not long before");
    assert_eq!(after("until vx<=0\nwait 12\nleft"), [-1040.0; 2], "or a moment after");
    let late = after("until vx<=0\nwait 40\nleft");
    assert_eq!(late[0], -1040.0, "for a moment it does not matter what is held");
    assert!(late[1] > -960.0, "and then it does: {}", late[1]);
}

#[test]
fn two_rubber_walls_can_be_climbed() {
    let highest = |script: &str| highest("rock 0 40 60 20\nrubber 12 4 2 34\nrubber 18 4 2 36", script);
    let held = highest("right\nuntil x>=14.4\njump 400");
    let tapped = highest("right\nuntil x>=14.4\njump 14");
    assert!(held > 20.0, "holding jump climbs: {held} tiles");
    assert!(tapped < held * 0.6, "not holding it hardly does: {tapped}");
}

#[test]
fn a_rubber_floor_gives_back_a_fall() {
    // Off a ledge 14 tiles up.
    let bounces = |script: &str| {
        let (mut last, mut tops) = (0.0, vec![]);
        try_out("rock 0 40 20 20\nrubber 20 54 40 6", script, |s| {
            let v = s.player.body.vel.y;
            if last < 0.0 && v >= 0.0 && tiles(s).0 > 21.0 {
                tops.push(54.0 - tiles(s).1);
            }
            last = v;
        });
        tops
    };
    let low = bounces("right");
    assert!(low[0] < 13.0 && low[0] > 8.0 && low.windows(2).all(|w| w[1] < w[0]), "each lower than the last: {low:?}");
    let high = bounces("right\nuntil y>=45\njump 600");
    assert!(high[0] > low[0] + 1.0 && high.iter().all(|t| *t < 14.0), "higher with jump held, but only so high: {high:?} against {low:?}");
    // From next to nothing, a few bounces with jump held go twice as high as a jump.
    let top = highest("rubber 0 40 60 6", "wait 2\njump 480");
    assert!(top > 4.0, "it gets {top} tiles up");
}

/// Nothing in the carnival takes a fast run for a launch, and nothing sends it further than an ordinary one.
#[test]
fn a_gallop_is_not_a_launch() {
    let gallop = |ground: &str, script: &str| {
        let (mut fastest, mut launched, mut after): (f64, _, _) = (0.0, false, Vec::new());
        try_out(ground, script, |s| {
            fastest = fastest.max(s.player.run_up());
            launched |= s.player.launched();
            if s.events.iter().any(|e| matches!(e, Event::Bounce { .. } | Event::Pop(_) | Event::Rip(_) | Event::Hook(_))) {
                after.push(s.player.body.vel);
            }
        });
        assert_eq!(fastest, 1.0, "it was galloping");
        (launched, after)
    };
    let (launched, after) = gallop("rock 0 40 24 20\nrubber 24 40 60 6", "right\nuntil x>=23\njump 400");
    assert!(!launched && after.len() > 3 && after.iter().all(|v| v.x == 420.0), "rubber floors: {after:?}");
    let (launched, after) = gallop("rock 0 40 100 20\nballoon 26 38 4", "right\nuntil x>=22\nkick on\nuntil x>=30\nkick off");
    assert!(!launched && after.len() == 1 && after[0].x == 420.0, "balloons: {after:?}");
    let (launched, after) = gallop("rock 0 40 100 20\npaper 26 36 1 4", "right\nuntil x>=25\nwait 10\nstop");
    assert!(!launched && after[0].x < 0.0 && after[0].x > -420.0, "paper is a wall to it: {after:?}");
    // The small charge, like everybody who comes on foot.
    let mut shot: f64 = 0.0;
    try_out("rock 0 40 40 20\ncannon 27 39 0", "right", |s| {
        if s.events.iter().any(|e| matches!(e, Event::Fire { .. })) {
            shot = shot.max(s.player.body.vel.length());
        }
    });
    assert!((1499.0..1501.0).contains(&shot), "{shot}");
}

#[test]
fn a_rubber_slope_has_two_ways_out() {
    let after = |ground: &str, script: &str| {
        let mut v = None;
        try_out(ground, script, |s| {
            if s.events.iter().any(|e| matches!(e, Event::Bounce { .. })) {
                v.get_or_insert(s.player.body.vel);
            }
        });
        v.expect("it bounces")
    };
    // Down a shaft onto one that faces right: level, with all the speed of the fall.
    let fall = after("rock 0 40 8 20\nrock 11 20 2 26\nrock 8 54 60 6\ndown45 8 50 4 rubber\n", "right");
    assert!((1700.0..2000.0).contains(&fall.x) && fall.y.abs() < 1.0, "{fall}");
    // Pressed against the wall it starts from, too.
    let fall = after("rock 0 40 8 20\nrock 11 20 2 26\nrock 8 54 60 6\ndown45 8 50 4 rubber\n", "right\nuntil x>=8.5\nleft");
    assert!(fall.x > 1700.0 && fall.y.abs() < 1.0, "{fall}");
    // A launch into one that faces left: straight up, rising or falling at the time.
    for x in [26, 30, 34] {
        let up = after(&format!("rock 0 40 {x} 20\nrock 12 36 6 2\nrock {x} 42 40 18\nup45 {x} 42 6 rubber"), LAUNCH);
        assert!(up.x == 0.0 && (-1300.0..-1039.0).contains(&up.y), "at {x}: {up}");
    }
}

#[test]
fn endless_rubber_adds_no_speed() {
    // A roof over a rubber floor: bounce, catch, launch, again and again.
    let ground = "rock 0 40 10 20\nrubber 10 40 100 3\nrock 8 36 100 2";
    let mut fastest: f64 = 0.0;
    let script = format!("right\nuntil x>=8.5\nceiling\n{}", "kick on\nuntil stuck\nkick off\nwait 1\njump 3\nwait 1\n".repeat(20));
    let mut catches = 0;
    try_out(ground, &script, |s| {
        fastest = fastest.max(s.player.launch_speed());
        catches += s.events.iter().filter(|e| matches!(e, Event::Stick)).count();
    });
    assert!(catches >= 5, "only {catches} catches");
    assert!(fastest < 1200.0, "{fastest}");
}

#[test]
fn a_lantern_catches_by_itself_and_throws_where_it_was_going() {
    // Off a ledge with a launch, under a lantern over a gap.
    let ground = "rock 0 40 24 20\nrock 12 36 6 2\nswing 30 37 5\nrock 60 50 40 10";
    let far = |release: &str| {
        let (mut hooks, mut before, mut turned, mut out, mut last) = (0, V2::ZERO, 0.0, None, V2::ZERO);
        try_out(ground, &format!("{LAUNCH}until hooked\n{release}\njump 2"), |s| {
            let v = s.player.body.vel;
            for e in &s.events {
                match e {
                    Event::Hook(_) => {
                        (hooks, before) = (hooks + 1, last);
                        let w = s.player.swing().unwrap();
                        turned = w.way().angle_to(before * w.speed.signum()).abs().to_degrees();
                    }
                    Event::LetGo(_) => out = Some(v),
                    _ => {}
                }
            }
            last = v;
        });
        (hooks, before.length(), turned, out.unwrap())
    };
    let (hooks, before, turned, flat) = far("until angle>=5");
    assert_eq!(hooks, 1, "no button, and once only");
    assert!(turned < 3.0, "the way it flies hardly changes: {turned} degrees");
    assert!(flat.x > before * 0.95 && flat.y.abs() < 250.0, "let go of early, far and flat: {flat}");
    let (.., high) = far("until ripe");
    assert!(high.y < -600.0 && high.x > 420.0 && high.x < flat.x - 200.0, "let go of late, high: {high}");
    // A gold one lets go the way it is going round.
    let gold = ground.replace("37 5", "37 5 gold");
    let mut out = V2::ZERO;
    try_out(&gold, &format!("{LAUNCH}until hooked\nuntil angle>=80\njump 2"), |s| {
        if s.events.iter().any(|e| matches!(e, Event::LetGo(_))) {
            out = s.player.body.vel;
        }
    });
    assert!(out.y < -500.0 && out.x < -out.y * 0.25, "nearly straight up: {out}");
    // Falling straight past one, it is caught on coming level.
    for x in [27.0, 27.6] {
        let past = format!("rock 0 40 {} 20\nswing {x} 50 5\nrock 0 58 60 2", 25);
        let mut at = None;
        try_out(&past, "right\nuntil x>=25.4\nstop", |s| {
            if s.events.iter().any(|e| matches!(e, Event::Hook(_))) {
                at.get_or_insert(tiles(s).1);
            }
        });
        let at = at.expect("it is caught");
        assert!((50.0..53.0).contains(&at), "at {x}: level with it, or a little below: {at}");
    }
    // With down held it flies past.
    assert_eq!(count(ground, &format!("{LAUNCH}down on"), |e| matches!(e, Event::Hook(_))), 0);
}

/// The later the unicorn lets go of a trapeze, the further it flies: the end of the swing is the place to jump from,
/// and a moment late is as good.
#[test]
fn the_end_of_a_swing_is_the_place_to_jump_from() {
    // How far to the right of the lantern it comes down, level with the bottom of the swing, for letting go after so many
    // ticks; and whether it was ripe.
    let far = |way_in: &str, wait: u32| {
        let ground = format!("rock 0 40 {way_in}\nswing 30 40 5\nrock 60 58 40 2");
        let (mut x, mut flying, mut ripe, mut angle, mut turned) = (0.0, false, false, 0.0, false);
        let mut waited = 0;
        let level = format!("size 120 60\nspawn 5 40\ngoal 110 55\n{ground}");
        play_small(&level, &format!("right\nuntil hooked\nstop\nwait {wait}\njump 2"), &Mods::default(), 12, |s| {
            if let Some(w) = s.player.swing() {
                waited += 1;
                (ripe, angle, turned) = (w.ripe(), w.angle.to_degrees(), turned || waited > 1 && w.speed < 0.0);
            }
            flying |= s.events.iter().any(|e| matches!(e, Event::LetGo(_)));
            if flying && x == 0.0 && tiles(s).1 > 45.0 {
                x = tiles(s).0 - 30.5;
            }
        });
        (x, ripe, angle, turned)
    };
    // Running off a ledge beside it, and out of a cannon, which used to go right over the top.
    for way_in in ["26 20", "24 20\ncannon 14 39 10"] {
        let all: Vec<_> = (1..60).map(|t| far(way_in, t)).collect();
        let up: Vec<_> = all.iter().filter(|a| a.2 > 5.0 && !a.3).collect();
        assert!(up.len() > 8, "{way_in}: time to see it coming: {} ticks", up.len());
        // A fast one goes about as far let go of early and flat, only lower.
        let fast = way_in.contains("cannon");
        assert!(fast || up.windows(2).all(|w| w[1].0 > w[0].0 - 0.05), "{way_in}: later is further: {:?}", up.iter().map(|a| a.0).collect::<Vec<_>>());
        assert!(all.iter().all(|a| a.2 < 101.0), "{way_in}: it never goes over the top");
        let best = all.iter().map(|a| a.0).fold(0.0, f64::max);
        let ripe: Vec<_> = all.iter().filter(|a| a.1 && a.2 > 0.0).collect();
        assert!(best > 13.0 && ripe.iter().all(|a| a.0 > best * 0.85), "{way_in}: {best}, and when it says so nearly as far");
        let first = all.iter().position(|a| a.1).unwrap();
        let long = all[first..].iter().take_while(|a| a.1).count();
        assert!(long >= 15, "{way_in}: a quarter of a second to press in, at least: {long} ticks");
        assert!(ripe.iter().any(|a| a.3), "{way_in}: and just after it has turned back is not too late");
    }
}

/// A trapeze that ran into something is soon as fast as ever.
#[test]
fn a_swing_mends() {
    let (mut knocked, mut slow, mut last) = (false, false, 0.0f64);
    try_out("rock 0 40 26 20\nswing 30 40 5\nrock 32 42 2 4", "right\nuntil hooked\nstop", |s| {
        if let Some(w) = s.player.swing() {
            knocked |= s.ticks > 0 && last > 300.0 && w.speed < 0.0 && w.angle.to_degrees() < 60.0;
            slow |= knocked && w.speed.abs() < 700.0 && w.angle.abs() < 0.1;
            last = w.speed;
        }
    });
    assert!(knocked, "it hits the block");
    let mut fastest: f64 = 0.0;
    try_out("rock 0 40 26 20\nswing 30 40 5\nrock 32 42 2 4", "right\nuntil hooked\nstop", |s| {
        if s.ticks > PLAY_RATE.hz() * 8 {
            fastest = fastest.max(s.player.swing().map_or(0.0, |w| w.speed.abs()));
        }
    });
    assert!(fastest > 950.0, "after a while: {fastest}");
}

/// Whoever knows nothing but to hold on until the rope turns green, and then to jump, gets through every course of the
/// act, even a little late each time, whether they hold jump for long or not.
#[test]
fn jumping_on_green_gets_through_the_flying_trapeze() {
    // R and L let go to the right and to the left. A number runs on along the floor that far, and jumps.
    let plans = [
        ("c10", "11 R 34.5 R 57.5 R 80.5 R R R R 155.5 R"),
        ("c11", "11 R R R R R R R L L -104 L -81 L -58 L"),
        ("c12", "13 R L R L R L R R L R 40 R R R R"),
    ];
    let mut bad = Vec::new();
    for (id, plan) in plans {
        let level = courses().into_iter().find(|l| l.id == id).unwrap();
        for (late, held) in [(1, 24), (4, 24), (8, 24), (1, 10), (4, 10), (8, 10)] {
            let mut script = String::new();
            for word in plan.split(' ') {
                script += &match word {
                    "R" => format!("until hooked\nuntil ripe angle>=20\nwait {late}\njump 3\nwait 4\n"),
                    "L" => format!("until hooked\nuntil ripe angle<=-20\nwait {late}\njump 3\nwait 4\n"),
                    x if x.starts_with('-') => format!("left\nuntil floor\nuntil x<={}\njump {held}\n", &x[1..]),
                    x => format!("right\nuntil floor\nuntil x>={x}\njump {held}\n"),
                };
            }
            let mut mine = Level::clone(&level);
            mine.fast = script.lines().map(String::from).collect();
            let (end, _) = bot::run(&Arc::new(mine), Style::Fast, 5, &Mods::default(), PLAY_RATE.hz() * 60, |_| ());
            println!("{id}, {:3.0} ms late, jump held for {held}: {:?} after {:.1} s", late as f64 / 0.06, end.outcome, end.ticks as f64 / 240.0);
            if end.outcome != Outcome::Finished {
                bad.push(format!("{id}, {:.0} ms late, jump held for {held}: stuck at {:?}", late as f64 / 0.06, tiles(&end)));
            }
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

#[test]
fn a_swing_keeps_going_and_a_gold_one_goes_right_round() {
    let swing = |ground: &str| {
        let (mut widest, mut fastest, mut turns, mut last): (f64, f64, _, f64) = (0.0, 0.0, 0, 0.0);
        try_out(ground, "right", |s| {
            if let Some(w) = s.player.swing() {
                (widest, fastest) = (widest.max(w.angle.abs().to_degrees()), fastest.max(w.speed.abs()));
                turns += (last > 2.5 && w.angle < -2.5 || last < -2.5 && w.angle > 2.5) as i32;
                last = w.angle;
            }
        });
        (widest, fastest, turns)
    };
    // Stepping off a ledge beside a lantern, before the run turns into a gallop: slow, but at the bottom no swing
    // is slower than a launch.
    let (widest, fastest, turns) = swing("rock 0 40 12 20\nswing 17 40 5");
    assert!(turns == 0 && (1030.0..1200.0).contains(&fastest) && widest > 70.0, "{widest} degrees, {fastest}, {turns} times round");
    // Out of a cannon it goes over the top.
    let (.., turns) = swing("rock 0 40 24 20\ncannon 14 39 20\nswing 27 37 4 gold\n");
    assert!(turns >= 1);
    let (widest, _, turns) = swing("rock 0 40 24 20\ncannon 14 39 20\nswing 27 37 4\n");
    assert!(turns == 0 && widest < 100.0, "unless it is an ordinary one: {widest} degrees");
}

#[test]
fn balloons_burst_on_the_horn_and_go_higher_for_a_stab() {
    let ground = "rock 0 40 60 20\nballoon 14 38 4";
    let popped = |e: &Event| matches!(e, Event::Pop(_));
    assert_eq!(count(ground, "right", popped), 0, "nothing happens without the horn");
    let top = |script: &str| highest(ground, script);
    let held = top("right\nuntil x>=11\nkick on\nuntil x>=14\nstop");
    assert!((3.9..4.1).contains(&held), "exactly as high as it says: {held} tiles");
    let stabbed = top("right\nuntil x>=13.7\nkick on\nuntil x>=14\nstop");
    assert!((5.9..6.1).contains(&stabbed), "half as high again: {stabbed} tiles");
    // One after another.
    let ladder = "rock 0 40 60 20\nballoon 14 38 4\nballoon 15.6 35 4";
    assert!(count(ladder, "right\nuntil x>=11\nkick on\nuntil x>=14\nstop", popped) >= 2);
}

/// How a cannon at 24,39 on flat ground fires, after walking into it.
fn shot(aim: &str, script: &str) -> Option<V2> {
    let mut v = None;
    try_out(&format!("rock 0 40 60 20\ncannon 24 39 {aim}"), script, |s| {
        if s.events.iter().any(|e| matches!(e, Event::Fire { .. })) {
            v = Some(s.player.body.vel);
        }
    });
    v
}

#[test]
fn a_cannon_fires_where_it_points() {
    // The way it is left in includes the tick that follows, so gravity has had a moment.
    let near = |v: V2, x: f64, y: f64| (v.x - x).abs() < 30.0 && (v.y - y).abs() < 30.0;
    let by_itself = shot("45", "right").expect("with no bar it fires by itself");
    assert!(near(by_itself, 1060.7, -1060.7), "{by_itself}");
    assert!(shot("45 0.6", "right").is_none(), "with one it waits to be told");
    let well = shot("45 0.6", "right\nuntil ready\njump 2").unwrap();
    assert!(near(well, 1060.7, -1060.7), "{well}");
    let gold = shot("0 0.6 gold", "right\nuntil ready\njump 2").unwrap();
    assert!((gold.length() - 1900.0).abs() < 20.0, "{gold}");
    // However fast somebody comes in.
    let mut fast = None;
    try_out("rock 0 40 60 20\nrock 12 36 6 2\ncannon 24 39 45 0.6", &format!("{LAUNCH}until ready\njump 2"), |s| {
        if s.events.iter().any(|e| matches!(e, Event::Fire { .. })) {
            fast = Some(s.player.body.vel);
        }
    });
    assert_eq!(fast.map(|v| v.length().round()), Some(well.length().round()));
}

/// The further off the mark, the weaker, on either side of it and every time the marker comes by.
#[test]
fn a_shot_off_the_mark_falls_short() {
    // In 60ths of a second. The marker takes 0.8 s, and is in the middle after 0.4.
    let power = |wait: u32| shot("45 0.8", &format!("right\nuntil loaded\nwait {wait}\njump 2")).unwrap().length();
    let (sooner, soon, well, late, later) = (power(6), power(12), power(24), power(36), power(42));
    assert!(sooner < soon - 100.0 && soon < well - 100.0 && late < well - 100.0 && later < late - 100.0, "{sooner}, {soon}, {well}, {late}, {later}");
    assert!((well - 1500.0).abs() < 20.0 && sooner > 750.0, "from half the power to all of it: {sooner} to {well}");
    assert!((power(24 + 48) - well).abs() < 1.0, "it comes round again");
    // A press left over from flying in is not a shot.
    assert!(shot("45 0.8", "right\nuntil loaded\njump 2").is_none());
}

/// A good shot comes down in the same place whatever is held, until the player steers against it on purpose.
#[test]
fn a_good_shot_needs_no_steering() {
    // Where it comes down.
    let landing = |script: &str| {
        let (mut x, mut flying) = (0.0, false);
        try_out("rock 0 40 118 20\ncannon 24 39 45 0.8", script, |s| {
            flying |= s.events.iter().any(|e| matches!(e, Event::Fire { .. }));
            if flying && x == 0.0 && s.player.body.on_floor {
                x = tiles(s).0;
            }
        });
        x
    };
    let far = |good: bool, then: &str| landing(&format!("right\n{}\njump 2\n{then}", if good { "until ready" } else { "until loaded\nwait 7" }));
    let held = far(true, "right");
    assert!(held > 40.0, "{held}");
    assert_eq!((far(true, "stop"), far(true, "wait 30\nstop")), (held, held));
    assert!(far(true, "wait 20\nleft") < held - 3.0, "steering against it is a way out");
    // Off the mark it is up to the player, who may want to come down somewhere else.
    assert!(far(false, "stop") < far(false, "right") - 1.0);
    // Held before it fires, the other way does not count until it is pressed again.
    let back = |after: &str| landing(&format!("right\nuntil loaded\nleft\nuntil ready\njump 2\n{after}"));
    assert_eq!(back("left"), held);
    assert!(back("wait 10\nstop\nwait 2\nleft") < held - 3.0);
}

/// A good shot with nowhere left to go gives the steering back: flat against a wall, or straight up.
#[test]
fn a_good_shot_can_be_steered_once_it_is_stopped() {
    // How far it has got sideways as it lands.
    let landing = |ground: &str, script: &str| {
        let (mut x, mut flying) = (0.0, false);
        try_out(ground, &format!("right\nuntil ready\nstop\njump 2\n{script}"), |s| {
            flying |= s.events.iter().any(|e| matches!(e, Event::Fire { .. }));
            if flying && x == 0.0 && !s.player.body.on_floor && s.player.body.vel.y > 0.0 {
                flying = s.player.body.pos.y < 38.5 * 64.0;
                x = if flying { 0.0 } else { tiles(s).0 };
            }
        });
        x
    };
    let mut bad = Vec::new();
    for angle in [45, 75] {
        let wall = format!("rock 0 40 118 20\nrock 30 0 4 40\ncannon 24 39 {angle} 0.8");
        let (still, away) = (landing(&wall, "stop"), landing(&wall, "until falling\nleft"));
        if away > still - 1.0 {
            bad.push(format!("against a wall from {angle} degrees: {still:.2}, and {away:.2} pressing away from it"));
        }
    }
    let up = "rock 0 40 118 20\ncannon 24 39 90 0.8";
    let (left, right) = (landing(up, "wait 20\nleft"), landing(up, "wait 20\nright"));
    if right - left < 2.0 {
        bad.push(format!("straight up: {left:.2} pressing left, and {right:.2} pressing right"));
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// Storeys as in Ticker Tape: three tiles high, on floors two thick, with rubber at the end.
const STOREYS: &str = "rock 0 0 60 60\ncut 5 17 30 3\ncut 5 22 30 3\ncut 5 27 30 33\nrubber 35 14 1 40\nrubber 4 14 1 40";

/// Where a blink goes from and to, in tiles, for a script that makes one.
fn blink_down(ground: &str, script: &str) -> Option<(f64, f64, V2)> {
    let mut seen = None;
    play_small(&format!("size 60 60\nspawn 20 20\ngoal 55 55\n{ground}"), script, &Mods::default(), 6, |s| {
        for e in &s.events {
            if let Event::Blink { from, to, down: true, .. } = e {
                seen.get_or_insert((from.y / 64.0, to.y / 64.0, s.player.body.vel));
            }
        }
    });
    seen
}

/// Down and jump goes down through the floor from the air as well, all the time that a wall has thrown the unicorn up.
#[test]
fn a_blink_down_goes_through_the_floor_from_the_air() {
    for jump in ["", "jump 40\n"] {
        let mut highest: f64 = 20.0;
        for wait in 0..44 {
            let script = format!("right\nuntil x>=31\n{jump}until x>=33\nuntil vx<=-100\nleft\nwait {wait}\njump off\nwait 1\ndown on\njump 2");
            let (from, to, v) = blink_down(STOREYS, &script).expect("it blinks");
            highest = highest.min(from);
            assert!((to - 25.0).abs() < 0.1, "{jump:?}, {wait}/60 s after the bounce: from {from:.2} it goes to {to:.2}");
            assert!(v.y >= 0.0 && v.x < -300.0, "it is not still going up, and runs on: {v}");
        }
        assert!(highest < 19.4, "it was in the air: {highest}");
    }
    // With nothing to reach below, it comes down on the floor underneath, as ever.
    let (from, to, _) = blink_down("rock 0 20 60 40", "right\nwait 20\njump 10\nwait 14\ndown on\njump 2").unwrap();
    assert!(from < 19.0 && (to - 20.0).abs() < 0.1, "from {from} to {to}");
    // High up, the first floor below is the one that is meant.
    let tower = "rock 0 20 24 40\nrock 24 30 36 2\nrock 24 35 36 25";
    let (from, to, _) = blink_down(tower, "right\nuntil x>=25\nuntil y>=25.5\ndown on\njump 2").unwrap();
    assert!((25.0..27.0).contains(&from) && (to - 30.0).abs() < 0.1, "from {from} to {to}");
    let (from, to, _) = blink_down(tower, "right\nuntil x>=25\nuntil y>=28.2\ndown on\njump 2").unwrap();
    assert!((28.0..29.9).contains(&from) && (to - 35.0).abs() < 0.1, "from {from} to {to}");
}

/// Jump in the air blinks, but not when it is plainly meant for what is about to happen.
#[test]
fn a_press_a_moment_too_soon_is_not_a_blink() {
    // Off a ledge into a cannon that hangs in the air, with a platform overhead to blink up to.
    let ground = "rock 0 40 24 20\nrock 12 36 6 2\nwood 25 38 5 1\ncannon 31 42 0";
    let blinks = |e: &Event| matches!(e, Event::Blink { .. });
    let fired = |e: &Event| matches!(e, Event::Fire { .. });
    let soon = format!("{LAUNCH}until x>=29.4\njump 3");
    assert_eq!((count(ground, &soon, blinks), count(ground, &soon, fired)), (0, 1), "it fires as soon as it is loaded");
    let far = format!("{LAUNCH}until x>=26\njump 3");
    assert_eq!(count(ground, &far, blinks), 1, "further off it is a blink");
    // With a bar to watch it is neither a blink nor a shot.
    let timed = ground.replace("42 0", "42 0 0.8");
    assert_eq!((count(&timed, &soon, blinks), count(&timed, &soon, fired)), (0, 0), "too soon to be a shot");
    // On the ground it is not a jump either.
    let ground = "rock 0 40 60 20\ncannon 24 39 0";
    assert_eq!(count(ground, "right\nuntil x>=22.9\njump 3", |e| matches!(e, Event::Jump)), 0);
}

#[test]
fn paper_gives_way_to_a_launch_and_in_the_end_to_anybody() {
    let past = |ground: &str, script: &str| {
        let (mut tears, mut rips, mut blink) = (0, 0, 9.0);
        let end = try_out(ground, script, |s| {
            for e in &s.events {
                match e {
                    Event::Tear(_) => (tears, blink) = (tears + 1, s.player.blink_cooldown_left()),
                    Event::Rip(_) => rips += 1,
                    _ => {}
                }
            }
        });
        (tears, rips, tiles(&end).0, end.player.body.vel.x, blink)
    };
    let hoop = format!("{ROOF}paper 30 34 1 6");
    let (tears, rips, x, v, blink) = past(&hoop, LAUNCH);
    assert!((tears, rips) == (1, 0) && x > 50.0 && v == 1040.0 && blink == 0.0, "{tears} torn, at {x}, going {v}, blink in {blink}");
    let (tears, rips, x, ..) = past(&hoop, "right");
    assert!((tears, rips) == (1, 2) && x > 30.0, "thrown back twice and then through: {rips} rips, {tears} torn, at {x}");
    let gold = format!("{ROOF}paper 30 34 1 6 1487");
    assert_eq!(past(&gold, LAUNCH).1, 2, "gold needs more");
    assert_eq!(past("rock 0 40 60 20\ncannon 14 39 0\npaper 30 34 1 6 1487", "right").1, 0, "and a cannon has it");
    // A drum to fall through, and running along one is not falling.
    let drum = "rock 0 40 12 20\npaper 12 50 10 1\nrock 0 58 60 2";
    assert_eq!(past(drum, "right").1, 0, "a long fall goes through");
    assert_eq!(past(&drum.replace("12 50", "12 42"), "right").1, 2, "a short one does not");
    let (tears, rips, ..) = past(drum, "right\nuntil vy>=1100\ndown\njump 3");
    assert_eq!((tears, rips), (1, 0), "a blink on to it does not stop the fall");
}

#[test]
fn a_launch_from_right_in_front_of_paper_tears_it() {
    let mut launches = 0;
    for step in 0..60 {
        let x = 12.0 + step as f64 / 20.0;
        let (mut from, mut tears, mut rips, mut far, mut stood) = (99.0, 0, 0, 0.0, 0);
        try_out(&format!("{ROOF}paper 15 38 1 2"), &format!("right\nuntil x>={x}\nceiling"), |s| {
            for e in &s.events {
                match e {
                    Event::Stick if from == 99.0 => from = tiles(s).0,
                    Event::Tear(_) => tears += 1,
                    Event::Rip(_) => rips += 1,
                    _ => {}
                }
            }
            stood += (!s.player.stuck() && s.player.launch_speed() > 1000.0 && (tiles(s).0 - far).abs() < 0.001) as u32;
            far = tiles(s).0;
        });
        // Only those that got to the roof before they got to the paper.
        if from < 14.7 && rips == 0 {
            launches += 1;
            assert!(tears == 1 && far > 40.0 && stood < 3, "from {from}: {tears} torn, stood still for {stood} ticks, got to {far}");
        }
    }
    assert!(launches > 20, "only {launches}");
}

#[test]
fn flying_past_a_lantern_can_still_blink_down() {
    let ground = |swing: &str| format!("rock 0 40 24 20\nrock 12 36 6 2\nrock 24 46 60 10\n{swing}");
    let blinks = |swing: &str, x: i32| count(&ground(swing), &format!("{LAUNCH}down on\nuntil x>={x}\njump 2"), |e| matches!(e, Event::Blink { .. }));
    for x in [28, 29, 30] {
        assert_eq!((blinks("", x), blinks("swing 30 40 5", x)), (1, 1), "at {x}");
    }
}

#[test]
fn a_balloon_does_not_make_rubber_worth_keeping() {
    // Off a ledge, off a net, and into a low roof with the horn out, past balloons that throw no higher than it is going.
    let kept = |balloons: &str| {
        let (mut pops, mut speed) = (0, 0.0);
        let ground = format!("rock 0 40 10 20\nrubber 10 50 40 4\nrock 16 42 30 2\n{balloons}");
        try_out(&ground, "right\nuntil y>=49\nuntil vy<=-500\nkick on", |s| {
            pops += s.events.iter().filter(|e| matches!(e, Event::Pop(_))).count();
            if s.events.iter().any(|e| matches!(e, Event::Stick)) && speed == 0.0 {
                speed = s.player.launch_speed();
            }
        });
        (pops, speed)
    };
    let (none, plain) = kept("");
    let (pops, past) = kept("balloon 15.5 48 1\nballoon 16 47 1\nballoon 16.5 46 1");
    assert!(none == 0 && pops > 0 && plain > 0.0, "{pops} popped, {plain} kept without");
    assert_eq!(past, plain, "what it keeps is only what goes sideways");
}

/// Being thrown is not jumping: letting go of jump cuts nothing short, and holding it adds nothing.
#[test]
fn a_throw_goes_as_high_for_a_tap_as_for_a_hold() {
    let top = |script: &str| highest("rock 0 40 60 20\ncannon 14 39 60 1.0", &format!("right\nuntil ready\n{script}"));
    let (tap, held, kick) = (top("jump 2"), top("jump 60"), top("kick on\nwait 2\nkick off"));
    assert!((tap - held).abs() < 0.05 && (tap - kick).abs() < 0.3, "{tap}, {held}, {kick}");
}

/// Paper let into a floor used to lie a little lower than it. Whoever ran over it dropped on to it and was stopped dead by the
/// edge at the far end.
#[test]
fn paper_in_a_floor_can_be_run_over() {
    use unicorn::sim::tape::Tape;
    let level = Arc::new(Level::parse("99", "name T\nbiome dunes\nsize 60 40\nspawn 5 20\ngoal 55 20\nrock 0 20 60 2\ncut 28 20 5 2\npaper 28 20 5 1 1487\nrock 0 30 60 10").unwrap());
    // Runs over it from one side or the other. Whether it got across, and how many rips and tears that made.
    let run = |by: &Tape, way: f64, speed: f64, from: f64| {
        let mut sim = by.start(&level, 5, &Mods::default());
        sim.player.body.pos = V2::new(30.0 - way * (5.0 + from), 20.0) * 64.0;
        sim.player.body.vel = V2::new(way * speed, 0.0);
        let mut harm = 0;
        for _ in 0..PLAY_RATE.hz() * 3 {
            sim.step(&Controls { x: way, ..Controls::default() });
            harm += sim.events.iter().filter(|e| matches!(e, Event::Rip(_) | Event::Tear(_))).count();
            if (sim.player.body.pos.x / 64.0 - 30.0) * way > 5.0 {
                return (true, harm);
            }
        }
        (false, harm)
    };
    let (now, before) = (Tape::blank(true), Tape::blank(true).by_rules(8));
    for way in [-1.0, 1.0] {
        for speed in [200.0, 420.0, 525.0, 1040.0, 2000.0] {
            for from in 0..8 {
                assert_eq!(run(&now, way, speed, from as f64 / 8.0), (true, 0), "at {speed}, {from} eighths of a tile further off");
            }
        }
        assert!(run(&before, way, 420.0, 0.0).1 > 0, "a recording from before gets the paper as it was");
    }
    // A fall still breaks it, at the third touch or with enough speed.
    for (speed, rips) in [(0.0, 2), (1700.0, 0)] {
        let mut sim = now.start(&level, 5, &Mods::default());
        // In the air first, for on the ground a fall ends at once.
        sim.player.body.pos = V2::new(30.0, 16.0) * 64.0;
        sim.step(&Controls::default());
        sim.player.body.vel = V2::new(0.0, speed);
        let mut seen = Vec::new();
        for _ in 0..PLAY_RATE.hz() * 4 {
            sim.step(&Controls::default());
            seen.extend(sim.events.iter().filter(|e| matches!(e, Event::Rip(_) | Event::Tear(_))).copied());
        }
        assert!(seen.len() == rips + 1 && seen.last() == Some(&Event::Tear(0)) && sim.player.body.pos.y > 23.0 * 64.0, "{seen:?}, down to {}", sim.player.body.pos.y / 64.0);
    }
}
