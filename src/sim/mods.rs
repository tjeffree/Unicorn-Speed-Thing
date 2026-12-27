//! Temporary and run-long changes to what the unicorn can do: story choices, wind and pick-ups.

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Ability {
    WallStick,
    CeilingStick,
    Blink,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Stat {
    MaxRunSpeed,
    RunAccel,
    RunFriction,
    Gravity,
    MaxFallSpeed,
    JumpVelocity,
    CoyoteTime,
    JumpBufferTime,
    JumpCutMultiplier,
    KickMinSpeed,
    BlinkCooldown,
    BlinkMaxUpDistance,
    BlinkMaxDownDistance,
    BlinkHorizontalOffset,
    /// How much faster each launch is that follows soon after another, as a share.
    Rhythm,
    /// Above zero, running without a break builds up to launch speed.
    Stampede,
    /// Seconds a launch lasts after its direction is let go of.
    LaunchGrace,
    /// Seconds each launch takes off the wait for blink.
    LaunchRest,
    /// Hurts laughed off in each attempt.
    Laughs,
    /// Above zero, passing close to thorns at launch speed brings blink back.
    Daring,
    /// How long bells ring.
    RingTime,
}

/// What put a change there. A second change from the same source replaces the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A story choice: which gift it is, and which of its effects.
    Story(u8, u8),
    WindRun,
    WindUp,
    Boost,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    Add(f64),
    Mul(f64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatMod {
    pub source: Source,
    pub stat: Stat,
    pub change: Change,
    /// Seconds left, or infinity.
    pub left: f64,
    /// Seconds it had to begin with.
    pub lasts: f64,
}

impl StatMod {
    pub fn new(source: Source, stat: Stat, change: Change, lasts: f64) -> Self {
        Self { source, stat, change, left: lasts, lasts }
    }

    /// Whether this is good for the player.
    pub fn helps(&self) -> bool {
        let raises = match self.change {
            Change::Add(v) => v > 0.0,
            Change::Mul(v) => v > 1.0,
        };
        match (self.stat, self.change) {
            (Stat::Gravity | Stat::MaxFallSpeed | Stat::BlinkCooldown, _) => !raises,
            (Stat::JumpVelocity, Change::Add(_)) => !raises, // up is negative
            _ => raises,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Mods {
    pub stats: Vec<StatMod>,
    /// Abilities a story choice took away.
    pub lost: Vec<Ability>,
    /// The easiest difficulty, on which levels are kinder. It is kept here because whatever plays a run again
    /// starts from these.
    pub easy: bool,
}

impl Mods {
    pub fn tick(&mut self, dt: f64) {
        for m in &mut self.stats {
            m.left -= dt;
        }
        self.stats.retain(|m| m.left > 0.0);
    }

    pub fn apply(&mut self, m: StatMod) {
        match self.stats.iter_mut().find(|o| o.source == m.source) {
            Some(o) => *o = m,
            None => self.stats.push(m),
        }
    }

    /// Of a pair of numbers, the usual one or the one for the easiest difficulty.
    pub fn pick<T: Copy>(&self, [usual, easy]: [T; 2]) -> T {
        if self.easy { easy } else { usual }
    }

    pub fn has(&self, a: Ability) -> bool {
        !self.lost.contains(&a)
    }

    pub fn stat(&self, stat: Stat, base: f64) -> f64 {
        let (mut add, mut mul) = (0.0, 1.0);
        for m in self.stats.iter().filter(|m| m.stat == stat) {
            match m.change {
                Change::Add(v) => add += v,
                Change::Mul(v) => mul *= v,
            }
        }
        (base + add) * mul
    }
}
