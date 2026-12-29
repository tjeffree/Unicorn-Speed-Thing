//! How far a jump goes, for whoever is about to draw a gap. The arcs are not worked out: a unicorn jumped them, once, by
//! the real rules, on a very long floor.

use crate::sim::bot::{self, Style};
use crate::sim::level::Level;
use crate::sim::mods::Mods;
use crate::sim::{Event, PLAY_RATE, V2};
use std::sync::{Arc, OnceLock};

pub struct Arc3 {
    pub name: &'static str,
    /// In tiles from where the hooves left the ground, down to well below it.
    pub path: Vec<V2>,
    /// How far across it comes down level with where it began.
    pub far: f64,
    pub high: f64,
}

/// How far below its start an arc is followed.
const DOWN: f64 = 7.0;

fn jump(name: &'static str, ground: &str, script: &str) -> Arc3 {
    // Once to see where it jumps, and again with the floor ending there, so that nothing is in the way of the fall.
    let edge = jump_from(name, ground, script, 120).0.x.ceil() as i32 + 1;
    jump_from(name, ground, script, edge).1
}

/// Where it jumped, and how it went, on a floor this long.
fn jump_from(name: &'static str, ground: &str, script: &str, floor: i32) -> (V2, Arc3) {
    let text = format!("name x\nbiome pinelight\nsize 200 30\nspawn 5 15\ngoal 190 15\nrock 0 15 {floor} 15\n{ground}\n[fast]\n{script}\njump 24");
    let level = Arc::new(Level::parse("99", &text).expect("it is written down here"));
    let (mut path, mut from) = (Vec::new(), None);
    bot::run(&level, Style::Fast, 5, &Mods::default(), PLAY_RATE.hz() * 12, |s| {
        let at = s.player.body.pos / 64.0;
        // The last jump of the script is the one that counts.
        if s.events.contains(&Event::Jump) {
            (from, path) = (Some(at), Vec::new());
        }
        if let Some(from) = from
            && s.ticks.is_multiple_of(4)
            && at.y - from.y < DOWN
        {
            path.push(at - from);
        }
    });
    let far = path.windows(2).filter(|w| w[0].y < 0.0 && w[1].y >= 0.0).map(|w| w[1].x).next_back().unwrap_or(0.0);
    let high = path.iter().fold(0.0f64, |h, p| h.max(-p.y));
    (from.unwrap_or_default(), Arc3 { name, path, far, high })
}

/// A run, a gallop and a launch, in that order.
pub fn arcs() -> &'static [Arc3; 3] {
    static ARCS: OnceLock<[Arc3; 3]> = OnceLock::new();
    ARCS.get_or_init(|| {
        [
            jump("Run", "", "right\nwait 40"),
            jump("Gallop", "", "right\nuntil x>=52"),
            // Off a low roof, and off the ground again.
            jump("Launch", "wood 22 11 6 1", "right\nuntil x>=22\nceiling\nuntil floor\nuntil x>=45"),
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faster_is_further() {
        let [run, gallop, launch] = arcs();
        println!("run {:.2} x {:.2}, gallop {:.2} x {:.2}, launch {:.2} x {:.2}", run.far, run.high, gallop.far, gallop.high, launch.far, launch.high);
        assert!((4.0..6.0).contains(&run.far) && (1.8..2.3).contains(&run.high));
        assert!(gallop.far > run.far * 1.15 && gallop.far < run.far * 1.35, "a quarter further");
        assert!(launch.far > run.far * 2.2 && launch.far < 14.0);
        for a in arcs() {
            let level = a.path.iter().skip(4).filter(|p| p.y == 0.0).count();
            assert_eq!(level, 0, "{} ran on along the floor", a.name);
            assert!(a.path.windows(2).all(|w| w[1].x >= w[0].x) && a.path.last().unwrap().y > DOWN - 1.0, "{}", a.name);
        }
    }
}
