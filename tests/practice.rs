//! Practising a level makes it go quicker, whatever is learnt can really be done, and it is learnt the same way every time.

mod common;

use common::*;
use std::sync::Arc;
use unicorn::sim::level::Level;
use unicorn::sim::mods::Mods;
use unicorn::sim::practice::{Came, Practice};
use unicorn::sim::{HEARTS, Outcome};

fn some(ids: &[&str]) -> Vec<Arc<Level>> {
    levels().into_iter().filter(|l| ids.contains(&l.id.as_str())).collect()
}

/// Plays the best run by itself, to see that it is one.
fn holds(level: &Arc<Level>, p: &Practice) -> u32 {
    let best = p.best.as_ref().expect("it gets there");
    let end = best.tape.play(level, HEARTS, &Mods::default(), |_| ());
    assert_eq!((end.outcome, end.ticks, best.tape.ticks()), (Outcome::Finished, best.ticks, best.ticks), "level {}", level.id);
    best.ticks
}

#[test]
fn it_gets_quicker_with_practice() {
    let levels = some(&["01", "02", "04", "05", "07", "10", "16", "31"]);
    let rows = parallel(&levels, |l| {
        let mut p = Practice::new(l.clone(), None);
        let first = holds(l, &p);
        let mut last = first;
        for _ in 0..150 {
            let came = p.try_one();
            let now = p.best.as_ref().unwrap().ticks;
            assert_eq!(now < last, matches!(came, Came::Better(_)), "level {}", l.id);
            assert!(now <= last, "it never forgets a better way");
            last = now;
        }
        (first, holds(l, &p))
    });
    let mut all = 0.0;
    for (l, (first, last)) in levels.iter().zip(&rows) {
        println!("{} {:6.2} s, then {:6.2} s", l.id, *first as f64 / 240.0, *last as f64 / 240.0);
        all += *last as f64 / *first as f64 / rows.len() as f64;
    }
    assert!(all < 0.90, "on average only down to {:.0}%", all * 100.0);
}

#[test]
fn it_learns_the_same_every_time() {
    let level = &some(&["07"])[0];
    let learn = || {
        let mut p = Practice::new(level.clone(), None);
        (0..60).for_each(|_| _ = p.try_one());
        p.best
    };
    assert_eq!(learn(), learn());
}

/// Somebody has put something in the way, a good way in. What comes before that is still known.
#[test]
fn what_it_knows_outlives_a_change() {
    let text = std::fs::read_to_string("assets/levels/07_tailwind.lvl").unwrap();
    let level = Arc::new(Level::parse("07", &text).unwrap());
    let mut p = Practice::new(level.clone(), None);
    let first = holds(&level, &p);
    (0..120).for_each(|_| _ = p.try_one());
    let best = p.best.clone().unwrap();
    assert!(best.ticks < first);
    // Right where the best run is two thirds of the way through.
    let mut at = None;
    best.tape.play(&level, HEARTS, &Mods::default(), |s| {
        if s.ticks >= best.ticks * 2 / 3 && at.is_none() {
            at = Some(s.player.body.pos / 64.0);
        }
    });
    let (x, y) = at.map(|p| (p.x as i32 + 2, p.y as i32 - 1)).unwrap();
    let (rules, script) = text.split_once("[fast]").unwrap();
    let changed = Arc::new(Level::parse("07", &format!("{rules}\nwood {x} {y} 1 1\n[fast]{script}")).unwrap());
    let end = best.tape.play(&changed, HEARTS, &Mods::default(), |_| ());
    assert_ne!((end.outcome, end.ticks), (Outcome::Finished, best.ticks), "it was put in the way");
    let anew = holds(&changed, &Practice::new(changed.clone(), None));
    let known = holds(&changed, &Practice::new(changed.clone(), Some(&best)));
    println!("first {first}, best {best}, after the change {known}, or {anew} from nothing", best = best.ticks);
    assert!(known < anew, "it was no help to know the way");
}

/// A level nobody can finish is practised as well, and nothing goes wrong.
#[test]
fn there_is_nothing_to_learn_where_there_is_no_way() {
    let text = "name x\nbiome pinelight\nsize 60 24\nspawn 5 18\ngoal 50 18\nrock 0 18 14 6\nrock 40 18 20 6";
    let level = Arc::new(Level::parse("99", text).unwrap());
    let mut p = Practice::new(level, None);
    for _ in 0..40 {
        assert_eq!(p.try_one(), Came::Nothing);
    }
    assert!(p.best.is_none());
}
