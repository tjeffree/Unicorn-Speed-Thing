//! Livelier pictures of things that have always been there, which move as the tail and the water do: pools, springs, the ground,
//! small plants and wires. They are only for show, and nothing here touches the rules.

mod ground;
mod plants;
mod pools;
mod springs;
mod wires;

pub use plants::Stand;
pub use pools::Pools;

use crate::sim::level::Level;
use crate::sim::{Sim, V2};

/// All of it in a level. Whatever it has none of is not there, and costs nothing.
pub struct Lively {
    pub pools: Option<pools::Pools>,
    pub springs: Option<springs::Springs>,
    pub ground: ground::Ground,
    pub plants: plants::Plants,
    pub wires: Option<wires::Wires>,
}

/// Does the same with each that is there.
macro_rules! each {
    ($all:expr, $one:ident => $what:expr) => {
        if let Some($one) = &mut $all.pools { $what }
        if let Some($one) = &mut $all.springs { $what }
        { let $one = &mut $all.ground; $what }
        { let $one = &mut $all.plants; $what }
        if let Some($one) = &mut $all.wires { $what }
    };
}

impl Lively {
    pub fn new(level: &Level) -> Self {
        Self {
            pools: pools::Pools::new(level),
            springs: springs::Springs::new(level),
            ground: ground::Ground::new(),
            plants: plants::Plants::default(),
            wires: wires::Wires::new(level),
        }
    }

    /// Everything still, as at the start of an attempt.
    pub fn restart(&mut self) {
        each!(self, one => one.restart());
    }

    /// Takes in what has just happened, after every tick.
    pub fn feel(&mut self, sim: &Sim) {
        each!(self, one => one.feel(sim));
    }

    /// Moves on by `dt` seconds, to how it looks when the unicorn is drawn at `at`.
    pub fn animate(&mut self, sim: &Sim, at: V2, dt: f32) {
        each!(self, one => one.animate(sim, at, dt));
    }
}
