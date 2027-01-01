//! Recordings of what was pressed. The rules depend on nothing else, so playing a tape back gives
//! exactly the same run again: that is what ghosts, saved runs and the review after a trial are.

use super::level::Level;
use super::mods::Mods;
use super::{Controls, Outcome, PLAY_RATE, RULES, Sim};
use std::sync::Arc;

/// How finely a stick is read: this many steps from the middle to the edge. It is done before the
/// rules see it, so that a tape says all there is to say.
pub const STEPS: f64 = 16.0;

/// Longer than any attempt that will ever finish, so a damaged tape cannot run for ever.
const LONGEST: u32 = 60 * 60 * 240;

/// Every change in what is held, and the tick it came with.
#[derive(Debug, Clone, PartialEq)]
pub struct Tape {
    keys: Vec<(u32, u16)>,
    /// Ticks recorded.
    len: u32,
    /// Whether it starts with the hooves already on the ground, as every attempt by a player does.
    pub settled: bool,
    /// The version of the rules it was recorded by, if it is from before the newest. Its text does not say: who keeps one
    /// that long has to.
    pub rules: u32,
}

impl Default for Tape {
    fn default() -> Self {
        Self { keys: Vec::new(), len: 0, settled: false, rules: RULES }
    }
}

fn pack(c: &Controls) -> u16 {
    let x = (c.x.clamp(-1.0, 1.0) * STEPS).round() as i32 + STEPS as i32;
    let bits = [c.down, c.jump, c.kick, c.jump_pressed, c.jump_released, c.kick_pressed];
    bits.iter().enumerate().fold(x as u16, |all, (i, b)| all | (*b as u16) << (6 + i))
}

fn unpack(v: u16) -> Controls {
    let bit = |i: u16| v >> (6 + i) & 1 == 1;
    Controls {
        x: ((v & 63) as f64 - STEPS).clamp(-STEPS, STEPS) / STEPS,
        down: bit(0),
        jump: bit(1),
        kick: bit(2),
        jump_pressed: bit(3),
        jump_released: bit(4),
        kick_pressed: bit(5),
    }
}

/// What goes on being held on the ticks after a change.
fn steady(v: u16) -> u16 {
    v & 0x1ff
}

const NOTHING: u16 = STEPS as u16;

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

impl Tape {
    /// Adds the next tick.
    pub fn note(&mut self, c: &Controls) {
        let now = pack(c);
        if now != self.keys.last().map_or(NOTHING, |k| steady(k.1)) {
            self.keys.push((self.len, now));
        }
        self.len += 1;
    }

    pub fn ticks(&self) -> u32 {
        self.len
    }

    /// How often anything changed.
    pub fn presses(&self) -> usize {
        self.keys.len()
    }

    /// What is pressed on a tick. `key` remembers the place between calls, which must go in order.
    pub fn at(&self, tick: u32, key: &mut usize) -> Controls {
        while self.keys.get(*key).is_some_and(|k| k.0 <= tick) {
            *key += 1;
        }
        match key.checked_sub(1).map(|k| self.keys[k]) {
            Some((at, v)) if at == tick => unpack(v),
            Some((_, v)) => unpack(steady(v)),
            None => Controls::default(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// A blank one, for an attempt that starts on the ground or a hair above it.
    pub fn blank(settled: bool) -> Self {
        Self { settled, ..Self::default() }
    }

    /// The same, recorded by this version of the rules.
    pub fn by_rules(self, rules: u32) -> Self {
        Self { rules, ..self }
    }

    /// A blank one, for an attempt that starts like this one and goes by the same rules.
    pub fn blank_like(&self) -> Self {
        Self { settled: self.settled, rules: self.rules, ..Self::default() }
    }

    /// The attempt this is a recording of, about to begin.
    pub fn start(&self, level: &Arc<Level>, hp: i32, mods: &Mods) -> Sim {
        // What a level has in it goes by its rules too, so a recording from before gets the level as it was then.
        let level = if self.rules < level.rules { Arc::new(level.by_rules(self.rules)) } else { level.clone() };
        let by = level.rules;
        let mut sim = Sim::new(level, PLAY_RATE, hp, mods.clone());
        if self.settled {
            sim.settle();
            // Since version 9 a tap of the horn launches at once, for people. Bots let go of a roof within a tick anyway, and
            // the lines they play were made without it.
            sim.player.taps = by >= 9;
        }
        sim
    }

    /// Plays it through, looking after every tick. Returns how it ended.
    pub fn play(&self, level: &Arc<Level>, hp: i32, mods: &Mods, mut look: impl FnMut(&Sim)) -> Sim {
        let mut sim = self.start(level, hp, mods);
        let mut key = 0;
        look(&sim);
        while sim.outcome == Outcome::Playing && sim.ticks < self.len {
            sim.step(&self.at(sim.ticks, &mut key));
            look(&sim);
        }
        sim
    }

    /// As text that survives being pasted anywhere.
    pub fn to_text(&self) -> String {
        let mut bytes = Vec::with_capacity(self.keys.len() * 3 + 4);
        let mut number = |mut n: u32| {
            while n >= 128 {
                bytes.push(n as u8 | 128);
                n >>= 7;
            }
            bytes.push(n as u8);
        };
        number(self.len);
        let mut last = 0;
        for (tick, v) in &self.keys {
            number(tick - last);
            number(*v as u32);
            last = *tick;
        }
        let six = bytes.chunks(3).flat_map(|c| {
            let n = c.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - c.len()));
            (0..=c.len()).map(move |i| LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char)
        });
        let start = if self.settled { "~" } else { "" };
        start.chars().chain(six).collect()
    }

    /// Nothing, if that is not a tape.
    pub fn from_text(text: &str) -> Option<Self> {
        let text = text.trim();
        let settled = text.starts_with('~');
        let mut bytes = Vec::with_capacity(text.len());
        for c in text.trim_start_matches('~').as_bytes().chunks(4) {
            let mut n = 0u32;
            for i in 0..4 {
                let v = c.get(i).map_or(Some(0), |b| LETTERS.iter().position(|l| l == b))?;
                n = n << 6 | v as u32;
            }
            bytes.extend((0..c.len().checked_sub(1).filter(|n| *n > 0)?).map(|i| (n >> (16 - 8 * i)) as u8));
        }
        let mut at = bytes.into_iter();
        let mut number = || {
            let (mut n, mut shift) = (0u32, 0);
            loop {
                let b = at.next()?;
                n |= ((b & 127) as u32).checked_shl(shift)?;
                if b < 128 {
                    return Some(n);
                }
                shift += 7;
            }
        };
        let len = number()?;
        let mut keys: Vec<(u32, u16)> = Vec::new();
        while let Some(wait) = number() {
            let tick = keys.last().map_or(0, |k| k.0).checked_add(wait)?;
            keys.push((tick, u16::try_from(number()?).ok()?));
        }
        Self::from_changes(keys, len, settled)
    }

    /// Every change in what is held, and the tick it came with, for those who write it down in a way of their own.
    pub fn changes(&self) -> &[(u32, u16)] {
        &self.keys
    }

    /// The beginning of it, this long.
    pub fn up_to(&self, ticks: u32) -> Self {
        let keys = self.keys.iter().copied().take_while(|k| k.0 < ticks).collect();
        Self { keys, len: self.len.min(ticks), ..self.blank_like() }
    }

    /// From its changes and its length in ticks. Nothing, if no attempt can have gone like that.
    pub fn from_changes(keys: Vec<(u32, u16)>, len: u32, settled: bool) -> Option<Self> {
        let in_order = keys.windows(2).all(|k| k[0].0 <= k[1].0);
        let fits = keys.iter().all(|(tick, v)| *tick < len && *v < 1 << 12);
        (len <= LONGEST && in_order && fits).then(|| Self { keys, len, ..Self::blank(settled) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::assets;
    use crate::sim::bot::{self, Style};

    #[test]
    fn playing_a_tape_gives_the_same_run_again() {
        for (name, style) in [("levels/08_dune_surfing.lvl", Style::Fast), ("levels/20_sparkle_trail.lvl", Style::Safe(32.0))] {
            let level = Arc::new(Level::parse("08", &assets::text(name)).unwrap());
            let mut path = Vec::new();
            let (sim, tape) = bot::run(&level, style, 5, &Mods::default(), LONGEST, |s| path.push(s.player.body.pos));
            let text = tape.to_text();
            let back = Tape::from_text(&text).unwrap();
            assert_eq!(back, tape);
            let ready = Tape { settled: true, ..tape.clone() };
            assert_eq!(Tape::from_text(&ready.to_text()), Some(ready));
            assert!(text.len() < 600, "{} letters", text.len());
            let mut again = Vec::new();
            let end = back.play(&level, 5, &Mods::default(), |s| again.push(s.player.body.pos));
            assert_eq!((end.outcome, end.ticks), (Outcome::Finished, sim.ticks));
            assert_eq!(again, path);
        }
    }

    #[test]
    fn quick_taps_and_half_leans_are_kept() {
        let tap = Controls { x: 0.5, jump_pressed: true, jump_released: true, ..Controls::default() };
        let lean = Controls { x: -0.3125, kick: true, ..Controls::default() };
        let mut t = Tape::default();
        let all = [Controls::default(), tap, Controls { x: 0.5, ..Controls::default() }, lean, lean];
        all.iter().for_each(|c| t.note(c));
        let (mut key, mut tick) = (0, 0);
        assert_eq!(all.map(|_| (t.at(tick, &mut key), tick += 1).0), all);
        assert_eq!(t.presses(), 2, "one for the tap, one for the lean");
    }

    #[test]
    fn rubbish_is_refused() {
        for bad in ["", "A", "!!!!", "____", "_____________", "AQ"] {
            let t = Tape::from_text(bad);
            assert!(t.is_none_or(|t| t.keys.is_empty()), "{bad}");
        }
    }
}
