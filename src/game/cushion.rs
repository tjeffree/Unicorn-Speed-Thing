//! Takes the jolt out of a horn catching at speed. It is only for show: nothing here touches the rules.
//!
//! The horn stops the unicorn dead, and has to: that is what makes a catch exact. But the camera leans ahead of fast
//! movement, so with the speed gone it stopped as dead and then swung backwards, only to shoot off again with the
//! launch. Three frames of that is a shake.
//!
//! So the camera carries on by itself for a moment, slows down, and stays leaning the way it was. What it is ahead by is
//! made up for during the launch, when nobody can tell. The body takes its share too: it swings forward from the
//! horn, or is squashed against a wall, and springs back.

use crate::engine::gfx::Quad;
use crate::sim::V2;
use crate::sim::player::{Hold, Player};

/// The camera comes to rest in about three times this many seconds.
const COASTS: f64 = 0.08;
/// How quickly it makes up for that once the unicorn is off again, and the most there may be to make up.
const MAKES_UP: f64 = 7.0;
const MOST_SLIP: f64 = 260.0;

/// Radians a second of swing for each pixel a second of speed, and the most.
const TURNS: f64 = 0.0085;
const MOST_TURNING: f64 = 16.0;
/// The body swings about this fast, and this much of it is lost each time.
const SPRING: f64 = 17.0;
const DAMPING: f64 = 0.32;
/// The same for being squashed.
const SQUASHES: f64 = 0.0045;
const MOST_SQUASHING: f64 = 8.0;
/// And how soon the body is itself again after letting go.
const STRAIGHTENS: f64 = 45.0;

/// Where the horn is in whatever it stuck in, from where the unicorn is.
const HORN: V2 = V2::new(19.0, -62.0);

#[derive(Debug, Clone, Default)]
pub struct Cushion {
    /// How far the camera is ahead of where it belongs, and how fast that changes.
    slip: V2,
    drift: V2,
    /// How far the body has swung, in radians, and how flat it is, as a share. And how fast those change.
    turn: f64,
    turning: f64,
    squash: f64,
    squashing: f64,
    held: bool,
    /// How fast the unicorn was at the last tick, and where.
    was: V2,
    at: V2,
}

/// Whether the horn is in something.
pub fn caught(p: &Player) -> bool {
    matches!(p.hold, Hold::Ceiling | Hold::Wall)
}

impl Cushion {
    pub fn restart(&mut self) {
        *self = Self::default();
    }

    /// Where the camera is, from where it belongs.
    pub fn slip(&self) -> V2 {
        self.slip
    }

    /// One tick.
    pub fn feel(&mut self, p: &Player, dt: f64) {
        let (held, v) = (caught(p), p.body.vel);
        if held && !self.held {
            self.drift += self.was;
            if p.hold == Hold::Ceiling {
                self.turning += (self.was.x * TURNS).clamp(-MOST_TURNING, MOST_TURNING);
            } else {
                self.squashing += (self.was.x.abs() * SQUASHES).min(MOST_SQUASHING);
            }
        } else if self.held && !held {
            // Off at once, and with a head start. The camera goes on as it was, and then after it.
            self.slip += self.drift * dt - (p.body.pos - self.at);
            self.drift -= v;
        } else if held {
            self.slip += self.drift * dt;
            self.drift *= (-dt / COASTS).exp();
        } else {
            self.drift -= (self.drift * 2.0 + self.slip * MAKES_UP) * MAKES_UP * dt;
            self.slip += self.drift * dt;
        }
        self.slip = self.slip.clamp_length_max(MOST_SLIP);
        let (spring, damping) = if held { (SPRING, DAMPING) } else { (STRAIGHTENS, 1.0) };
        for (at, going) in [(&mut self.turn, &mut self.turning), (&mut self.squash, &mut self.squashing)] {
            *going -= (*going * 2.0 * damping + *at * spring) * spring * dt;
            *at += *going * dt;
        }
        (self.held, self.was, self.at) = (held, v, p.body.pos);
    }

    /// Bends what has been drawn of the unicorn, which is at `at`.
    pub fn bend(&self, quads: &mut [Quad], at: V2) {
        if self.turn.abs() < 0.002 && self.squash.abs() < 0.002 {
            return;
        }
        let about = [(at.x + HORN.x) as f32, (at.y + HORN.y) as f32];
        let (s, c) = (self.turn as f32).sin_cos();
        let flat = 1.0 - self.squash as f32;
        // Hanging down and swung to the right is further round, the way angles go on a trapeze.
        let turned = |v: [f32; 2]| [(v[0] * c + v[1] * s) * flat, v[1] * c - v[0] * s];
        for q in quads {
            let from = turned([q.centre[0] - about[0], q.centre[1] - about[1]]);
            q.centre = [about[0] + from[0], about[1] + from[1]];
            (q.right, q.down) = (turned(q.right), turned(q.down));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::audio::Audio;
    use crate::engine::input::{Bindings, Hands};
    use crate::game::play::Play;
    use crate::sim::Event;
    use crate::sim::bot::Style;
    use crate::sim::level::Level;
    use crate::sim::mods::Mods;
    use std::collections::VecDeque;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// Plays a script on flat ground with a ceiling to stick to, a gold cannon, and another ceiling. Gives where the
    /// camera and the unicorn were after each tick, what happened, and how far the body was bent.
    fn play(script: &str) -> Vec<(V2, V2, Vec<Event>, f64)> {
        let text = format!(
            "name T\nbiome dunes\nsize 260 60\nspawn 20 40\ngoal 250 39\nrock 0 40 260 20\nrock 27 36 9 2\n\
             cannon 60 39 8 0 gold\nrock 104 36 18 2\nrock 150 20 4 20\n[fast]\n{script}"
        );
        let start = Instant::now();
        let mut p = Play::new(Arc::new(Level::parse("99", &text).unwrap()), 0, 5, Mods::default(), start);
        p.autoplay(Style::Fast);
        (1..240 * 11)
            .map(|t| {
                let now = start + Duration::from_micros(t * 4167);
                p.advance(now, &mut VecDeque::new(), &mut Hands::default(), &Bindings::default(), &mut Audio::silent());
                let bent = p.cushion.turn.abs() + p.cushion.squash.abs();
                (p.camera_at(1.0), p.sim.player.body.pos, p.sim.events.clone(), bent)
            })
            .collect()
    }

    fn catch(wait: u32, then: &str) -> String {
        format!("kick on\njump 30\nuntil stuck\nwait {wait}\nkick off\njump off\nwait 1\n{then}\n")
    }

    const OFF: &str = "kick on\nwait 1\nkick off";

    fn ticks(run: &[(V2, V2, Vec<Event>, f64)], what: fn(&Event) -> bool) -> Vec<usize> {
        run.iter().enumerate().filter(|(_, r)| r.2.iter().any(what)).map(|(i, _)| i).collect()
    }

    /// However long the horn stays in, the camera never swings back, and never changes speed all at once.
    #[test]
    fn a_catch_does_not_shake_the_camera() {
        for wait in [1, 3, 12, 40] {
            let run = play(&format!("right\nuntil x>=27\n{}until x>=104.5 floor\n{}wait 20", catch(wait, OFF), catch(wait, OFF)));
            let catches = ticks(&run, |e| matches!(e, Event::Stick));
            assert_eq!(catches.len(), 2, "waiting {wait}: it catches twice");
            for c in catches {
                // Pixels a second, a tick at a time.
                let speed = |i: usize| (run[i].0.x - run[i - 1].0.x) * 240.0;
                let near: Vec<f64> = (c - 2..c + wait as usize * 4 + 60).map(speed).collect();
                let back = near.iter().copied().fold(f64::MAX, f64::min);
                assert!(back > -60.0, "waiting {wait}, at {c}: it goes back at {back}");
                let jolt = near.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
                // A launch from a slow catch has some speeding up to do. Without a cushion this is well over 2000.
                assert!(jolt < 700.0, "waiting {wait}, at {c}: it changes by {jolt} in a tick");
                let lost = (c..c + wait as usize * 4 + 60).map(|i| (run[i].0.x - run[i].1.x).abs()).fold(0.0, f64::max);
                assert!(lost < 800.0, "waiting {wait}, at {c}: the unicorn stays in the picture: {lost}");
            }
        }
    }

    /// The body swings, more for a faster catch, and is straight again soon after letting go.
    #[test]
    fn the_body_swings_and_straightens() {
        let run = play(&format!("right\nuntil x>=27\n{}until x>=104.5 floor\n{}wait 20", catch(12, OFF), catch(12, OFF)));
        let catches = ticks(&run, |e| matches!(e, Event::Stick));
        let most = |c: usize| run[c..c + 40].iter().map(|r| r.3).fold(0.0, f64::max);
        let (slow, fast) = (most(catches[0]), most(catches[1]));
        assert!(slow > 0.08 && fast > slow * 1.5 && fast < 0.9, "{slow} and {fast} radians");
        assert!(run[catches[1] + 48 + 60].3 < 0.01, "a quarter of a second after letting go");
        assert!(run[..catches[0]].iter().all(|r| r.3 == 0.0), "and nothing before");
        // Against a wall it is squashed.
        let run = play("right\nuntil x>=138\nkick on\njump 14\nuntil stuck\nwait 60");
        let c = ticks(&run, |e| matches!(e, Event::Stick))[0];
        let flat = run[c..c + 40].iter().map(|r| r.3).fold(0.0, f64::max);
        assert!((0.05..0.6).contains(&flat), "{flat}");
        assert!(run[c + 200].3 < 0.02, "and springs back while it hangs there");
    }
}
