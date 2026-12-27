//! The finish: exactly when the unicorn touches the goal.
//!
//! Both are shapes the player can see. The goal is a solid block with a hard edge, and the unicorn
//! touches it when any of its pixels does, not when some invisible box does. So the picture at the
//! finish and the time on the clock can never disagree.

use super::V2;
use super::collide::Rect;
use super::level::{Level, TILE};
use super::player::Player;

/// The goal is two tiles wide and stands on the floor.
pub const GOAL: V2 = V2::new(128.0, 112.0);

/// Every picture of the unicorn, a bit for each pixel, the leftmost in the highest bit. A test
/// checks them against the real picture.
#[rustfmt::skip]
pub const PIXELS: [[u16; 16]; 8] = [
    [0x0000, 0x0000, 0x0000, 0x01c0, 0x03e0, 0x07e0, 0x0fe0, 0x1fe0, 0x1fe0, 0x1fe0, 0x1fe0, 0x1fe0, 0x1cf0, 0x0ce0, 0x04c0, 0x0080],
    [0x0000, 0x0000, 0x01c0, 0x03e0, 0x07e0, 0x0fe0, 0x1fe0, 0x1fe0, 0x0ff0, 0x0ff0, 0x0ff0, 0x0670, 0x0260, 0x0020, 0x0000, 0x0000],
    [0x0000, 0x0000, 0x0000, 0x01c0, 0x03e0, 0x07e0, 0x0fe0, 0x1fe0, 0x1fe0, 0x1fe0, 0x1fe0, 0x1fe0, 0x1cf0, 0x0ce0, 0x04c0, 0x0400],
    [0x0000, 0x0700, 0x0f80, 0x0100, 0x0100, 0x0780, 0x0fc0, 0x1fe0, 0x1fe0, 0x1fe0, 0x1fe0, 0x1fe0, 0x1cf0, 0x0ce0, 0x04c0, 0x0000],
    [0x0000, 0x0000, 0x0000, 0x0070, 0x00f8, 0x0010, 0x0710, 0x0f90, 0x1fd0, 0x1fd0, 0x1ff0, 0x1ff0, 0x1fd0, 0x1cf0, 0x1ce0, 0x04c0],
    [0x0000, 0x0000, 0x0000, 0x3800, 0xf800, 0x4000, 0x4700, 0x4f80, 0x5fc0, 0x5fc0, 0x7fc0, 0x7fc0, 0x5fc0, 0x79c0, 0x3980, 0x1200],
    [0x0000, 0x0000, 0x0000, 0x0000, 0x01c0, 0x03e0, 0x07e0, 0x0fe0, 0x1fe0, 0x1fe0, 0x1fe0, 0x1fe0, 0x1fe0, 0x1c70, 0x0c30, 0x0400],
    [0x0000, 0x0000, 0x0000, 0x0000, 0x00e0, 0x01f0, 0x03f0, 0x07f0, 0x0ff0, 0x0ff0, 0x0ff0, 0x0ff0, 0x0ff0, 0x0e78, 0x0438, 0x0008],
];
/// Screen pixels to each of those, and where the picture sits on the body.
pub const PX: f64 = 4.0;
pub const CORNER: V2 = V2::new(-11.0, -60.0);

pub fn goal(level: &Level) -> Rect {
    let foot = V2::new(level.goal.0 as f64, level.goal.1 as f64) * TILE;
    Rect::new(foot.x + 32.0 - GOAL.x / 2.0, foot.y - GOAL.y, GOAL.x, GOAL.y)
}

/// Whether any pixel of the unicorn is over the goal, if it were at `pos`.
fn over(p: &Player, pos: V2, goal: &Rect) -> bool {
    let corner = pos + CORNER;
    if !Rect::new(corner.x, corner.y, 16.0 * PX, 16.0 * PX).overlaps(goal) {
        return false;
    }
    let rows = &PIXELS[p.picture()];
    (0..16).any(|y| {
        let row = if p.facing < 0.0 { rows[y].reverse_bits() } else { rows[y] };
        row != 0
            && (0..16).filter(|x| row >> (15 - x) & 1 == 1).any(|x| {
                Rect::new(corner.x + x as f64 * PX, corner.y + y as f64 * PX, PX, PX).overlaps(goal)
            })
    })
}

/// If the unicorn, having just moved from `before`, is touching the goal: how far through that move
/// it first did, from 0 to 1.
pub fn touch(p: &Player, before: V2, goal: &Rect) -> Option<f64> {
    if !over(p, p.body.pos, goal) {
        return None;
    }
    let (mut out, mut on) = (0.0, 1.0);
    for _ in 0..20 {
        let t = (out + on) * 0.5;
        if over(p, before.lerp(p.body.pos, t), goal) { on = t } else { out = t }
    }
    Some(on)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::art::Art;
    use crate::sim::bot::{Bot, Style};
    use crate::sim::mods::Mods;
    use crate::sim::{Outcome, PLAY_RATE, Sim};

    #[test]
    fn the_pixels_are_the_pictures() {
        let art = Art::load();
        let sheet = art.get("sprites/unicorn_sprites");
        assert_eq!((sheet.w(), sheet.h()), (128.0, 16.0));
        for (n, rows) in PIXELS.iter().enumerate() {
            for (y, row) in rows.iter().enumerate() {
                for x in 0..16 {
                    let solid = art.alpha(&sheet, n as u32 * 16 + x, y as u32) > 0;
                    assert_eq!(solid, row >> (15 - x) & 1 == 1, "picture {n}, pixel {x},{y}");
                }
            }
        }
    }

    /// In every level, the tick that ends it is the first with a pixel on the goal, and at the
    /// moment of touching the two are in contact but not into each other.
    #[test]
    fn every_finish_is_pixel_perfect() {
        for level in crate::game::levels().unwrap() {
            let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
            let mut bot = Bot::new(&level, Style::Fast);
            let goal = goal(&level);
            let mut before = sim.player.body.pos;
            while sim.outcome == Outcome::Playing && sim.ticks < 60 * PLAY_RATE.hz() {
                assert!(!over(&sim.player, sim.player.body.pos, &goal), "level {} should have ended", level.id);
                before = sim.player.body.pos;
                sim.step(&bot.play());
                bot.watch(&sim);
            }
            assert_eq!(sim.outcome, Outcome::Finished, "level {}", level.id);
            let at = |t: f64| over(&sim.player, before.lerp(sim.player.body.pos, t), &goal);
            assert!(at(sim.touched) && (sim.touched < 1e-5 || !at(sim.touched - 1e-5)), "level {}: {}", level.id, sim.touched);
        }
    }
}
