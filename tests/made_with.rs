//! Levels go on playing the way they did when they were made. `tests/made_with/` has a file for each version of the rules,
//! with a code for every one of the game's levels as it was then, and a run that finished it. They have to be read,
//! played by their own rules, and finish on the very same tick, in every version of the game there will ever be.
//!
//! If this fails, a rule that people have built levels on has changed. Do not write the file again: put the change behind
//! `level.rules`, as it says at `RULES` in `src/sim/mod.rs`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use unicorn::game::build::code;
use unicorn::game::build::plan::Plan;
use unicorn::sim::bot::{self, Style};
use unicorn::sim::mods::Mods;
use unicorn::sim::tape::Tape;
use unicorn::sim::{FIRST_RULES, HEARTS, Outcome, PLAY_RATE, RULES};
use unicorn::threads;

fn file(rules: u32) -> PathBuf {
    format!("tests/made_with/rules_{rules}.txt").into()
}

#[test]
fn every_level_plays_as_it_did_when_it_was_made() {
    for rules in FIRST_RULES..=RULES {
        let text = std::fs::read_to_string(file(rules)).unwrap_or_else(|e| panic!("{}: {e}", file(rules).display()));
        let lines: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
        assert!(lines.len() >= 55, "only {} levels", lines.len());
        let players = AtomicUsize::new(0);
        let kinds = threads::parallel(&lines, threads::spare(), |_, line| {
            let [name, ticks, id, code] = line.split(' ').collect::<Vec<_>>()[..] else { panic!("{line}") };
            let plan = code::read(code).unwrap_or_else(|e| panic!("rules {rules}, level {name}: {e}"));
            assert_eq!((plan.rules, plan.id().as_str(), plan.may_be_shared()), (rules, id, Ok(ticks.parse().unwrap())), "rules {rules}, level {name}");
            players.fetch_add(plan.finish.as_ref().is_some_and(|f| f.tape.settled) as usize, Ordering::Relaxed);
            plan.things.iter().map(|t| t.kind).collect::<BTreeSet<_>>()
        });
        let kinds: BTreeSet<_> = kinds.into_iter().flatten().collect();
        println!("rules {rules}: {} levels, {} kinds of things", lines.len(), kinds.len());
        assert!(rules < 9 || players.into_inner() >= 20, "taps launch at once since version 9, for players");
        assert!(kinds.len() >= 17, "not everything is in one of them: {kinds:?}");
    }
}

/// Writes the file for the newest rules, if there is none yet. An old one is never written over.
#[test]
#[ignore = "only for a new version of the rules"]
fn write() {
    let path = file(RULES);
    assert!(!path.exists(), "{} is there, and stays as it is", path.display());
    let mut levels = unicorn::game::levels().unwrap();
    levels.extend(unicorn::game::courses().unwrap());
    let lines = threads::parallel(&levels, threads::spare(), |_, l| {
        let mut plan = Plan::from_level(l);
        let runs = [Style::Fast, Style::Safe(32.0)].into_iter().filter(|s| *s == Style::Fast || !l.ways.is_empty());
        let done = runs.map(|s| bot::run(l, s, HEARTS, &Mods::default(), PLAY_RATE.hz() * 100, |_| ())).find(|(end, _)| end.outcome == Outcome::Finished);
        let (_, tape) = done?;
        // As a player's if it gets there like that as well, for some of the rules are only for them.
        let ticks = Tape::from_changes(tape.changes().to_vec(), tape.ticks(), true).and_then(|t| plan.finished_by(&t)).or_else(|| plan.finished_by(&tape))?;
        Some(format!("{} {ticks} {} {}\n", l.id, plan.id(), code::share(&plan).unwrap()))
    });
    let lines: Vec<String> = lines.into_iter().flatten().collect();
    println!("{} of {} levels", lines.len(), levels.len());
    let head = format!("# Runs by version {RULES} of the rules: level, ticks, id, code. Never to be changed: see tests/made_with.rs.\n");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, head + &lines.concat()).unwrap();
}
