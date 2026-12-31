//! A player that has never seen the level: it finds its own way from the start to the goal, so that whoever is
//! drawing a level can watch a unicorn try it.
//!
//! It goes by two things. Its [`Map`] says for every tile about how long it is from there to the goal, and which way. That is
//! only a guess. The rules are the other: they are exact and cheap, so it plays its next moves out in its head, always
//! carrying on from the most promising place it has got to, and does what came out best. While it does that, it thinks
//! about what comes after, a little every tick.
//!
//! Where nothing gets it any nearer it stops to think. If that does not help, it marks the way on as worse than
//! it looked, and takes whatever is the best way then. Sooner or later it gives up.
//!
//! There are no clocks in it and nothing random, so the same level always gives the same run.

use super::level::{Level, TILE};
use super::mods::Ability;
use super::player::{GRAVITY, Hold};
use super::{Controls, Event, Outcome, PLAY_RATE, Sim, V2};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::Arc;

mod map;
use map::{Map, Stand, stand};

/// Ticks in a second. Everything here is counted in the ticks the game is played at.
const SECOND: u32 = PLAY_RATE.0 * 60;

// ------------------------------------------------------------ moves

/// What to do with a button.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Press {
    Off,
    /// Held, pressed first if it was not.
    On,
    /// Let go of if it was held, and pressed.
    Again,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Move {
    /// Holds these for a tenth of a second, or until something happens.
    Hold { x: f64, jump: Press, kick: Press, down: bool },
    /// Away from the wall beside it and back at it with the horn out, on the way up. That is how a wall is climbed.
    Back { side: f64 },
    /// A full jump that way after so many more ticks on the ground, and all the way down, with the horn out or not.
    Leap { dir: f64, after: u32, kick: bool },
    /// Waits on a lantern for the end of the swing that way, and jumps.
    Swing { dir: f64 },
    /// Waits in a cannon for the mark, and fires.
    Fire,
    /// Stands still for so many ticks, or for as long as it takes to stop.
    Wait(u32),
    Stop,
    /// Stands still until blink is back.
    Rest,
    /// Goes back for so many ticks and turns round, to be galloping by the time it is here again.
    RunUp { dir: f64, back: u32 },
}

/// Ticks a move is held for before thinking again.
const STRIDE: u32 = 24;
/// Longer than any move takes.
const LONGEST: u32 = SECOND * 8;

fn hold(x: f64, jump: Press, kick: Press) -> Move {
    Move::Hold { x, jump, kick, down: false }
}

impl Press {
    fn at(self, t: u32, was: bool) -> bool {
        match self {
            Press::Off => false,
            Press::On => true,
            Press::Again => t > 0 || !was,
        }
    }
}

/// How far a [`Move::RunUp`] has got.
#[derive(Default)]
struct Along {
    from: f64,
    turned: bool,
}

impl Move {
    /// What to hold for tick `t` of it, or nothing if it is over.
    fn at(self, t: u32, sim: &Sim, was: &Controls, along: &mut Along) -> Option<Controls> {
        let p = &sim.player;
        let still = Controls::default();
        match self {
            Move::Hold { x, jump, kick, down } => {
                (t < STRIDE).then(|| Controls { x, down, jump: jump.at(t, was.jump), kick: kick.at(t, was.kick), ..still })
            }
            Move::Back { side } => (t < 96).then(|| Controls { x: if t < 20 { -side } else { side }, jump: was.jump, kick: t >= 22, ..still }),
            Move::Leap { dir, after, kick } => {
                let up = t >= after.max(was.jump as u32);
                (t < 480).then_some(Controls { x: dir, jump: up, kick: kick && up, ..still })
            }
            Move::Swing { dir } => {
                let s = p.swing()?;
                let ripe = s.ripe() && s.angle * dir > 0.0;
                (t < 600).then_some(Controls { x: dir, jump: ripe, ..still })
            }
            Move::Fire => {
                let b = p.loaded()?;
                (t < 900).then_some(Controls { jump: b.ready() && b.since > 0.09, ..still })
            }
            Move::Wait(n) => (t < n).then_some(still),
            Move::Stop => (t < STRIDE || t < SECOND && p.body.vel.x != 0.0).then_some(still),
            Move::Rest => (p.blink_cooldown_left() > 0.0 && t < SECOND * 6).then_some(still),
            Move::RunUp { dir, back } => {
                if t == 0 {
                    along.from = p.body.pos.x;
                }
                along.turned |= t >= back || t > 30 && p.body.vel.x.abs() < 200.0;
                let there = along.turned && (p.run_up() >= 1.0 && p.body.vel.x * dir > 500.0 || (p.body.pos.x - along.from) * dir > -64.0);
                (!there).then_some(Controls { x: if along.turned { dir } else { -dir }, ..still })
            }
        }
    }

    /// Whether what has just happened ends it.
    fn ends(self, t: u32, sim: &Sim, was_on_floor: bool) -> bool {
        let happened = |e: &Event| {
            matches!(
                e,
                Event::Stick
                    | Event::Blink { .. }
                    | Event::Spring
                    | Event::Hook(_)
                    | Event::LetGo(_)
                    | Event::Bounce { .. }
                    | Event::Load(_)
                    | Event::Fire { .. }
                    | Event::Pop(_)
                    | Event::Hurt
                    | Event::Laugh
                    | Event::Rip(_)
            )
        };
        let on_floor = sim.player.body.on_floor;
        if sim.outcome != Outcome::Playing || sim.events.iter().any(happened) {
            return true;
        }
        match self {
            Move::RunUp { .. } => !on_floor,
            // Down again, and not just off.
            Move::Leap { .. } => on_floor && !was_on_floor,
            // Coming down, and running off an edge, from where it can still jump.
            _ => t >= 1 && on_floor != was_on_floor && !sim.events.contains(&Event::Jump),
        }
    }
}

// ------------------------------------------------------------ thinking ahead

/// A place it can get to.
#[derive(Debug, Clone)]
struct Place {
    from: u32,
    /// How things stand there.
    sim: Box<Sim>,
    held: Controls,
    /// What to hold to get there, and for how many ticks.
    keys: Vec<(u32, Controls)>,
    /// How long it is to the goal, and everything against going there but the time it takes, in seconds.
    far: f64,
    against: f64,
    /// What to try from here, best first, and what is against each. Not worked out before it is its turn.
    moves: Vec<(f64, Move)>,
    tried: u32,
    /// How much sooner than its turn to try the first of them.
    eager: f64,
    /// Whether it can stop here in one piece. Worked out if anybody asks.
    safe: Option<bool>,
    /// It has just run off an edge, and can still jump.
    late: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Hope {
    /// The best comes first: the least still to go, then the furthest on, then the newest.
    cost: Reverse<i64>,
    ticks: u32,
    place: u32,
    /// Which of its moves that is. Out of date if another has been tried since.
    tried: u32,
}

/// Ticks it may play in its head for every tick of the game, and how many at once if it has to decide.
const THINKS: i32 = 60;
const HURRIES: i32 = 2000;
/// It stops thinking once it knows what to do for this long.
const AHEAD: u32 = SECOND * 3;
/// It carries on from solid ground at least every so many times. There are far more places in the air, and without this it
/// would never see past the next jump.
const FIRM_EVERY: u32 = 8;
/// How much the map counts for next to the time already spent.
const TRUST: f64 = 1.15;
/// How much better a way is, in seconds, for every second it has been followed ahead.
const SURER: f64 = 0.2;
/// Costs are compared in steps of 5 ms, so that ways as good as each other are told apart by what comes next.
const FINE: f64 = 200.0;
/// It tries a launch this much sooner than anything else, in seconds, or it would forget about it on the way to a gap.
const EAGER: f64 = 0.5;
/// What being hurt once is worth avoiding, in seconds.
const PAIN: f64 = 4.0;
/// It gives up after this long without getting any nearer. If it has thought better of the way it was going, that is by its
/// new idea of what is near, but it has only this long altogether, or this long if it still sees something to try.
const PATIENCE: u32 = SECOND * 7;
const DETOUR: u32 = SECOND * 8;
const LAST_HOPE: u32 = SECOND * 10;
/// How long it stops to think, one after the other, before it decides that there is no way on here.
const PONDERS: [u32; 3] = [48, 96, 192];
/// How many places it remembers at once, and in how many bytes at the most: in a level full of things there is a lot to
/// each of them.
const MOST_PLACES: usize = 6000;
const MOST_BYTES: usize = 24 << 20;
/// What trying anything costs, next to playing a tick of it, and how much more a tick is where the unicorn is stuck in
/// something.
const OVERHEAD: u32 = 10;
const WALLED_IN: u32 = 15;
/// How many places it looks over at once for whether it could stop there.
const LOOKS: i32 = 12;

#[derive(Debug, Clone)]
pub struct Runner {
    /// What it thought at first, and what it has learned since.
    first: Arc<Map>,
    map: Arc<Map>,
    /// The same for every other way things have stood so far. Only levels with fireflies or winking blocks have any: see
    /// [`stand`].
    others: Vec<(Stand, Arc<Map>)>,
    places: Vec<Place>,
    /// How many of them there is room for.
    room: usize,
    /// Where it is, or will be when it has done what it is doing.
    root: u32,
    /// Where it finishes, if it has found that.
    finish: Option<u32>,
    hopes: BinaryHeap<Hope>,
    /// Those of them where it stands on something, or holds on to it.
    stones: BinaryHeap<Hope>,
    turn: u32,
    /// The cheapest way found to every kind of situation: the place, and what it took to get there.
    seen: HashMap<u64, (u32, f64)>,
    /// What it is doing, and how far it has got with that.
    keys: Vec<(u32, Controls)>,
    key: usize,
    since: u32,
    credit: i32,
    /// The nearest it has been, and when; and the same by what it thought at first.
    nearest: (f64, u32),
    nearest_yet: (f64, u32),
    /// The nearest it has got to in its head since it last had to change its mind, with the tile.
    reached: (f64, usize, bool),
    /// How things stood there, which says what map that tile is on.
    reached_as: Stand,
    pondered: usize,
    worn: u16,
    /// Ticks it has stood still for without anything changing, so that all it has worked out still holds.
    idle: u32,
    gave_up: bool,
    /// The level is not the one it knows, and when it last had a good look at one.
    stale: bool,
    looked: u32,
    /// Ticks played ahead altogether.
    pub thought: u64,
}

impl Runner {
    pub fn new(level: &Level) -> Self {
        Self::with(Arc::new(Map::new(level)))
    }

    /// The same, about to start over.
    pub fn again(&self) -> Self {
        Self { stale: self.stale, ..Self::with(self.first.clone()) }
    }

    fn with(map: Arc<Map>) -> Self {
        Self {
            first: map.clone(),
            map,
            others: Vec::new(),
            places: Vec::new(),
            room: MOST_PLACES,
            root: 0,
            finish: None,
            hopes: BinaryHeap::new(),
            stones: BinaryHeap::new(),
            turn: 0,
            seen: HashMap::new(),
            keys: Vec::new(),
            key: 0,
            since: 0,
            credit: 0,
            nearest: (f64::MAX, 0),
            nearest_yet: (f64::MAX, 0),
            reached: (f64::MAX, 0, false),
            reached_as: 0,
            pondered: 0,
            worn: 0,
            idle: 0,
            gave_up: false,
            stale: false,
            looked: 0,
            thought: 0,
        }
    }

    /// The level has changed. It takes that in at the next opportunity.
    pub fn relearn(&mut self) {
        (self.stale, self.gave_up) = (true, false);
    }

    pub fn gave_up(&self) -> bool {
        self.gave_up
    }

    /// About how many seconds it is to the goal from where somebody is, as far as the map can tell.
    pub fn far(&self, sim: &Sim) -> f64 {
        self.chart(sim).far(sim).0
    }

    /// The map that goes with how things stand there. If there is none yet, the first will have to do.
    fn chart(&self, sim: &Sim) -> &Arc<Map> {
        match stand(sim) {
            0 => &self.map,
            s => self.others.iter().find(|o| o.0 == s).map_or(&self.map, |o| &o.1),
        }
    }

    /// Draws that map if this is the first time that things stand like that.
    fn survey(&mut self, sim: &Sim) {
        let s = stand(sim);
        if s != 0 && self.others.iter().all(|o| o.0 != s) {
            self.others.push((s, Arc::new(Map::of(&sim.level, s))));
        }
    }

    /// Looks at the tick just played and says what to hold for the next one.
    pub fn watch(&mut self, sim: &Sim, held: &Controls) -> Controls {
        if sim.outcome != Outcome::Playing {
            return *held;
        }
        let known = self.places.get(self.root as usize).is_none_or(|r| Arc::ptr_eq(&r.sim.level, &sim.level));
        if !known && !self.stale {
            self.relearn();
        }
        if self.stale {
            // Whoever is drawing changes it many times a second, and to look at all of it takes a moment.
            if self.looked > 0 && (self.looked..self.looked + STRIDE).contains(&sim.ticks) {
                return *held;
            }
            *self = Self { looked: sim.ticks, thought: self.thought, ..Self::new(&sim.level) };
        }
        if self.gave_up {
            return Controls::default();
        }
        self.since += 1;
        while self.keys.get(self.key).is_some_and(|k| self.since >= k.0) {
            self.key += 1;
            self.since = 0;
        }
        if self.key >= self.keys.len() {
            // It has come out as foreseen, unless somebody has been drawing or it has only just begun.
            let body = |s: &Sim| (s.player.body.pos, s.player.body.vel, s.hp);
            if self.places.get(self.root as usize).is_none_or(|r| r.sim.ticks + self.idle != sim.ticks || body(&r.sim) != body(sim)) {
                self.begin(sim, held);
            }
            self.note(sim);
            self.decide(sim);
        }
        self.think(self.ticks(self.root));
        self.keys.get(self.key).map_or(Controls::default(), |k| k.1)
    }

    /// Starts from where it is with nothing worked out.
    fn begin(&mut self, sim: &Sim, held: &Controls) {
        self.survey(sim);
        self.places.clear();
        self.hopes.clear();
        self.stones.clear();
        self.seen.clear();
        (self.root, self.finish, self.idle) = (0, None, 0);
        self.room = (MOST_BYTES / weight(sim)).clamp(300, MOST_PLACES);
        let place = Place {
            from: u32::MAX,
            sim: Box::new(sim.clone()),
            held: *held,
            keys: Vec::new(),
            far: self.chart(sim).far(sim).0,
            against: 0.0,
            moves: Vec::new(),
            tried: 0,
            eager: 0.0,
            safe: None,
            late: false,
        };
        self.add(place);
    }

    /// Keeps track of whether it is getting anywhere.
    fn note(&mut self, sim: &Sim) {
        let far = self.places[self.root as usize].far;
        if far < self.nearest.0 - 0.15 {
            (self.nearest, self.pondered) = ((far, sim.ticks), 0);
        }
        let first = if stand(sim) == 0 { &self.first } else { self.chart(sim) }.look(sim).0;
        if first < self.nearest_yet.0 - 0.15 {
            self.nearest_yet = (first, sim.ticks);
        }
    }

    fn ticks(&self, n: u32) -> u32 {
        self.places[n as usize].sim.ticks
    }

    /// About when it would finish by way of that place, in seconds, with everything against it.
    fn cost(&self, n: u32) -> f64 {
        let p = &self.places[n as usize];
        self.ticks(n) as f64 / SECOND as f64 + p.against + p.far * TRUST
    }

    fn add(&mut self, p: Place) {
        let n = self.places.len() as u32;
        let over = p.sim.outcome == Outcome::Finished;
        self.places.push(p);
        if !over {
            self.hope(n);
        } else if self.finish.is_none_or(|f| self.cost(n) < self.cost(f)) {
            self.finish = Some(n);
        }
    }

    /// Puts a place in line for the next thing to try from it.
    fn hope(&mut self, n: u32) {
        let p = &self.places[n as usize];
        let against = match p.moves.get(p.tried as usize) {
            _ if p.tried == 0 => -p.eager,
            Some(m) => m.0,
            None => return,
        };
        // Halfway over a gap it looks as if the worst were behind it. But nothing is gained before it has landed.
        let mut last = n;
        while !is_held(&self.places[last as usize].sim) && last != self.root {
            last = self.places[last as usize].from;
        }
        let cost = Reverse(((self.cost(n).max(self.cost(last)) + against) * FINE) as i64);
        let hope = Hope { cost, ticks: self.ticks(n), place: n, tried: p.tried };
        self.hopes.push(hope);
        if is_held(&p.sim) {
            self.stones.push(hope);
        }
    }

    /// Plays ahead a little, unless it already knows enough.
    fn think(&mut self, now: u32) {
        if self.is_settled(now) {
            self.credit = 0;
            return;
        }
        self.credit = (self.credit + THINKS).min(THINKS * 4);
        while self.credit > 0 {
            self.credit = self.try_one().map_or(0, |cost| self.credit - cost as i32);
        }
    }

    fn is_settled(&self, now: u32) -> bool {
        self.finish.is_some() || self.hopes.peek().is_none_or(|h| h.ticks > now + AHEAD)
    }

    /// Tries the most promising thing not yet tried. Says what that cost, in ticks, or nothing if there is nothing left to
    /// try.
    fn try_one(&mut self) -> Option<u32> {
        if self.places.len() >= self.room {
            return None;
        }
        self.turn += 1;
        let firm = self.turn.is_multiple_of(FIRM_EVERY);
        let at = loop {
            let h = if firm { self.stones.pop() } else { None };
            let h = h.or_else(|| self.hopes.pop()).or_else(|| self.stones.pop())?;
            if self.places[h.place as usize].tried == h.tried {
                break h.place;
            }
        };
        if self.places[at as usize].tried == 0 {
            self.places[at as usize].moves = self.moves(&self.places[at as usize]);
        }
        let p = &mut self.places[at as usize];
        let (against, mv) = p.moves[p.tried as usize];
        p.tried += 1;
        self.hope(at);
        let p = &self.places[at as usize];
        let Played { sim, held, keys, late } = play(&p.sim, &p.held, mv);
        let took = sim.ticks - p.sim.ticks;
        // Somebody who has been drawn into a wall is hard work for the rules.
        let cost = if sim.space().blocked(&sim.player.rect()) { took * WALLED_IN } else { took } + OVERHEAD;
        self.thought += took as u64;
        if sim.outcome == Outcome::Died || took == 0 {
            return Some(cost);
        }
        let pain = (p.sim.hp - sim.hp) as f64 * PAIN;
        if stand(&sim) != 0 {
            self.survey(&sim);
        }
        let p = &self.places[at as usize];
        let (far, tile) = if sim.outcome == Outcome::Finished { (0.0, 0) } else { self.chart(&sim).far(&sim) };
        if far < self.reached.0 {
            self.reached = (far, tile, self.chart(&sim).rings(&sim));
            self.reached_as = stand(&sim);
        }
        // A run-up is not time wasted, or nobody would ever think of taking one.
        let excused = if matches!(mv, Move::RunUp { .. }) { took as f64 / SECOND as f64 * 0.85 } else { 0.0 };
        let against = p.against + against + pain - excused;
        let spent = sim.ticks as f64 / SECOND as f64 + against;
        if sim.outcome != Outcome::Finished {
            let kind = kind(&sim, &held, late);
            if self.seen.get(&kind).is_some_and(|s| s.1 <= spent + 0.03) {
                return Some(cost);
            }
            self.seen.insert(kind, (self.places.len() as u32, spent));
        }
        let eager = if invites_launch(&sim) { EAGER } else { 0.0 };
        self.add(Place { from: at, sim: Box::new(sim), held, keys, far, against, moves: Vec::new(), tried: 0, eager, safe: None, late });
        Some(cost)
    }

    // ------------------------------------------------------------ deciding

    /// Whether it could stop there in one piece.
    fn is_safe(&mut self, n: u32) -> bool {
        let p = &self.places[n as usize];
        if let Some(safe) = p.safe {
            return safe;
        }
        let safe = p.sim.outcome == Outcome::Finished || is_held(&p.sim) && {
            let then = play(&p.sim, &p.held, Move::Stop).sim;
            self.thought += (then.ticks - p.sim.ticks) as u64;
            is_unharmed(&then, &p.sim)
        };
        self.places[n as usize].safe = Some(safe);
        safe
    }

    /// The most promising place to head for, and whether it can stop there.
    fn best(&mut self) -> Option<(u32, bool)> {
        if let Some(n) = self.finish {
            return Some((n, true));
        }
        let (root, now) = (self.root, self.ticks(self.root));
        let current = self.hopes.iter().filter(|h| h.place != root && self.places[h.place as usize].tried == h.tried);
        // The further on it has looked, the better it knows.
        let known = |h: &Hope| (h.ticks - now).min(SECOND * 4) as f64 / SECOND as f64 * SURER;
        let mut list: Vec<(i64, u32)> = current.map(|h| (h.cost.0 - (known(h) * FINE) as i64, h.place)).collect();
        list.sort_unstable_by_key(|l| (l.0, Reverse(l.1)));
        if let Some(n) = self.first_safe(&list) {
            return Some((n, true));
        }
        // Better a place where everything has been tried than a leap into the dark.
        let mut all: Vec<(i64, u32)> = (0..self.places.len() as u32).filter(|n| *n != root).map(|n| ((self.cost(n) * FINE) as i64, n)).collect();
        all.sort_unstable_by_key(|l| (l.0, Reverse(l.1)));
        match self.first_safe(&all) {
            Some(n) => Some((n, true)),
            None => list.first().map(|l| (l.1, false)),
        }
    }

    fn first_safe(&mut self, list: &[(i64, u32)]) -> Option<u32> {
        let mut looks = LOOKS;
        for (_, n) in list {
            let p = &self.places[*n as usize];
            if !is_held(&p.sim) {
                continue;
            }
            looks -= p.safe.is_none() as i32;
            if (p.safe.is_some() || looks >= 0) && self.is_safe(*n) {
                return Some(*n);
            }
        }
        None
    }

    /// Chooses what to do next.
    fn decide(&mut self, sim: &Sim) {
        let hold = sim.player.hold;
        let rests = sim.player.body.on_floor && sim.player.body.vel.x == 0.0 || matches!(hold, Hold::Wall | Hold::Ceiling | Hold::Ground);
        let cools = |s: &Sim| s.player.blink_cooldown_left() > 0.0;
        if self.idle > 0 && !cools(sim) && cools(&self.places[self.root as usize].sim) {
            // Blink has come back in the meantime, and that changes everything.
            let held = self.places[self.root as usize].held;
            self.begin(sim, &held);
        }
        let astray = |by: u32| sim.ticks > self.nearest_yet.1 + by;
        if astray(LAST_HOPE) && is_held(sim) {
            return self.despair();
        }
        let lost = astray(DETOUR) || sim.ticks > self.nearest.1 + PATIENCE;

        // Changing its mind takes long enough by itself.
        let mut spare = if self.pondered < PONDERS.len() { HURRIES } else { 0 };
        loop {
            let best = self.best();
            let nearer = self.places[self.root as usize].far.min(self.nearest.0 + 1.0) - 0.05;
            let good = self.finish.is_some() || best.is_some_and(|(n, safe)| safe && self.places[n as usize].far < nearer);
            let clear = self.finish.is_some() || good && best.is_some_and(|(n, _)| self.ticks(n) >= self.ticks(self.root) + STRIDE * 3);
            if clear || spare <= 0 {
                match best {
                    Some((n, _)) if good || !is_held(sim) => return self.go(n),
                    _ => break,
                }
            }
            let enough = (spare - HURRIES / 4).max(0);
            while spare > enough {
                spare = self.try_one().map_or(0, |cost| spare - cost as i32);
            }
        }
        if lost && (rests || hold != Hold::Free) {
            return self.despair();
        }
        // Nothing gets it any nearer, as far as it can see. It stops to think, and then tries its best idea.
        let hangs = matches!(hold, Hold::Swing(_) | Hold::Barrel(_) | Hold::Wire(_));
        if hangs && self.pondered < 12 && !self.best().is_some_and(|b| b.1) && self.is_safe(self.root) {
            // It is not going anywhere, and later may be better.
            self.pondered += 1;
            return self.wait(STRIDE);
        }
        let can_wait = !hangs && self.is_safe(self.root);
        if can_wait && self.pondered < PONDERS.len() {
            let wait = PONDERS[self.pondered];
            self.pondered += 1;
            if rests && stands_still(sim) {
                self.idle += wait;
                return self.set_off(vec![(wait, Controls::default())]);
            }
            if self.can_stay(wait) {
                return self.wait(wait);
            }
        }
        if can_wait && self.reached.0 < f64::MAX {
            // There is no way on where it thought. That is worth remembering, and then there may be another.
            self.worn = (self.worn * 2).clamp(200, 800);
            let (_, tile, ringing) = self.reached;
            let s = self.reached_as;
            let map = self.others.iter_mut().find(|o| s != 0 && o.0 == s).map_or(&mut self.map, |o| &mut o.1);
            Arc::make_mut(map).wear(tile, ringing, self.worn);
            self.reached.0 = f64::MAX;
            self.pondered = 1;
            if rests && stands_still(sim) {
                self.look_again();
                self.idle += STRIDE;
                self.set_off(vec![(STRIDE, Controls::default())]);
            } else {
                self.wait(STRIDE);
            }
            self.nearest.0 = self.places[self.root as usize].far;
            return;
        }
        match self.best() {
            Some((n, safe)) if safe || !can_wait => self.go(n),
            _ => self.wait(STRIDE),
        }
    }

    fn despair(&mut self) {
        self.gave_up = true;
        self.keys.clear();
    }

    /// Whether nothing happens to it if it stays here for so many ticks.
    fn can_stay(&self, ticks: u32) -> bool {
        let root = &self.places[self.root as usize];
        is_unharmed(&play(&root.sim, &root.held, Move::Wait(ticks)).sim, &root.sim)
    }

    /// Stands still and starts thinking afresh from where that ends.
    fn wait(&mut self, ticks: u32) {
        let root = &self.places[self.root as usize];
        let then = play(&root.sim, &root.held, Move::Wait(ticks));
        self.begin(&then.sim, &then.held);
        self.set_off(then.keys);
    }

    /// The map has changed, and nothing else: all the places it knows are worth something else now.
    fn look_again(&mut self) {
        (self.hopes, self.stones) = Default::default();
        for n in 0..self.places.len() {
            if self.places[n].sim.outcome != Outcome::Playing {
                continue;
            }
            self.places[n].far = self.chart(&self.places[n].sim).far(&self.places[n].sim).0;
            self.hope(n as u32);
        }
    }

    fn set_off(&mut self, keys: Vec<(u32, Controls)>) {
        (self.keys, self.key, self.since) = (keys, 0, 0);
    }

    /// Takes the first step towards a place, and forgets everything that can no longer happen.
    fn go(&mut self, mut n: u32) {
        while self.places[n as usize].from != self.root {
            n = self.places[n as usize].from;
        }
        self.root = n;
        let keys = std::mem::take(&mut self.places[n as usize].keys);
        self.set_off(keys);

        // What comes after is always further down the list, so one look at each is enough.
        let mut to = vec![u32::MAX; self.places.len()];
        let mut kept = Vec::new();
        for (i, mut p) in std::mem::take(&mut self.places).into_iter().enumerate() {
            let from = to.get(p.from as usize).copied().unwrap_or(u32::MAX);
            if i as u32 == n || from != u32::MAX {
                to[i] = kept.len() as u32;
                p.from = from;
                kept.push(p);
            }
        }
        self.places = kept;
        self.root = 0;
        self.finish = self.finish.map(|f| to[f as usize]).filter(|f| *f != u32::MAX);
        for list in [&mut self.hopes, &mut self.stones] {
            let old = std::mem::take(list);
            *list = old.into_iter().filter(|h| to[h.place as usize] != u32::MAX).map(|h| Hope { place: to[h.place as usize], ..h }).collect();
        }
        self.seen.retain(|_, s| {
            s.0 = to[s.0 as usize];
            s.0 != u32::MAX
        });
    }

    // ------------------------------------------------------------ ideas

    /// What to try from a place, best first, with what is against each, in seconds. That is little for whatever somebody
    /// playing would do there: run on, jump as high as it goes, climb where the way leads up.
    fn moves(&self, p: &Place) -> Vec<(f64, Move)> {
        use Press::*;
        let sim = &*p.sim;
        let player = &sim.player;
        let b = &player.body;
        let way = self.way(sim);
        let dir = way.dir;
        let mut out = Vec::with_capacity(20);
        let mut add = |against: f64, m: Move| out.push((against, m));
        let blink = player.mods.has(Ability::Blink) && !player.air_blink_used();
        let cooling = player.blink_cooldown_left();
        let ready = blink && cooling <= 0.0;
        let now = |on: bool| if on { On } else { Off };
        match player.hold {
            Hold::Free if b.on_floor || p.late => {
                let (ahead, behind) = (feels(sim, dir), feels(sim, -dir));
                if b.on_floor {
                    add(0.0, hold(dir, Off, Off));
                    add(0.45, hold(-dir, Off, Off));
                    add(if way.waits { 0.1 } else { 0.5 }, hold(0.0, Off, Off));
                    if ready {
                        let d = |x: f64| Move::Hold { x, jump: Again, kick: Off, down: true };
                        add(if way.under { 0.1 } else { 0.8 }, d(dir));
                        add(if way.under { 0.2 } else { 1.2 }, d(-dir));
                    } else if blink {
                        add(if way.under || way.over { 0.3 } else { 1.0 }, Move::Rest);
                    }
                    if b.vel.x == 0.0 {
                        add(0.6, Move::RunUp { dir, back: 400 });
                        add(1.0, Move::RunUp { dir, back: 200 });
                    }
                } else {
                    add(0.0, hold(p.held.x, now(p.held.jump), now(p.held.kick)));
                }
                add(0.05, hold(dir, Again, Off));
                add(0.15, Move::Leap { dir, after: 0, kick: true });
                add(0.2, Move::Leap { dir, after: 0, kick: false });
                if b.on_floor && b.vel.x != 0.0 {
                    add(0.25, Move::Leap { dir, after: 12, kick: true });
                    add(0.3, Move::Leap { dir, after: 6, kick: true });
                    add(0.3, Move::Leap { dir, after: 18, kick: true });
                }
                add(if ahead { 0.07 } else { 0.5 }, hold(dir, Again, Again));
                add(0.5, hold(-dir, Again, Off));
                add(if behind { 0.45 } else { 0.8 }, hold(-dir, Again, Again));
                add(0.6, hold(0.0, Again, Off));
            }
            Hold::Free => {
                let h = p.held;
                let (jump, kick) = (now(h.jump), now(h.kick));
                add(0.0, hold(h.x, jump, kick));
                for (x, c) in [(dir, 0.1), (-dir, 0.25), (0.0, 0.25)] {
                    if x != h.x {
                        add(if player.launched() { c + 0.1 } else { c }, hold(x, jump, kick));
                    }
                }
                let rising = b.vel.y < 0.0;
                if h.jump && rising {
                    add(0.12, hold(h.x, Off, kick));
                } else if b.vel.y < -300.0 && !player.thrown() {
                    // Off a spring: holding jump goes higher.
                    add(0.1, hold(h.x, Again, kick));
                }
                let near = feels(sim, if h.x != 0.0 { h.x } else { dir });
                if !h.kick {
                    add(if near { 0.08 } else { 0.4 }, hold(h.x, jump, On));
                } else {
                    add(0.3, hold(h.x, jump, Off));
                }
                if ready {
                    add(if way.over { 0.05 } else { 0.35 }, hold(dir, Again, kick));
                    add(if way.over { 0.15 } else { 0.6 }, hold(-dir, Again, kick));
                    add(if way.under { 0.1 } else { 0.5 }, Move::Hold { x: dir, jump: Again, kick, down: true });
                }
                for side in [-1.0, 1.0].into_iter().filter(|s| is_beside(sim, *s)) {
                    add(if way.up { 0.05 } else { 0.4 }, Move::Back { side });
                }
            }
            Hold::Wall => {
                let side = player.facing;
                add(if way.up { 0.0 } else { 0.2 }, hold(side, Again, Off));
                add(if way.up || dir == side { 0.25 } else { 0.0 }, hold(-side, Again, Off));
                add(0.3, hold(-side, Again, On));
                add(0.3, hold(0.0, Again, Off));
                add(0.6, if cooling > 0.0 { Move::Rest } else { hold(0.0, Off, Off) });
            }
            Hold::Ceiling => {
                add(0.0, hold(dir, Off, Again));
                add(0.1, hold(dir, Again, Off));
                add(0.3, hold(-dir, Off, Again));
                add(0.3, Move::Hold { x: dir, jump: Off, kick: Again, down: true });
                add(0.6, if cooling > 0.0 { Move::Rest } else { hold(0.0, Off, Off) });
            }
            Hold::Swing(_) => {
                add(0.0, Move::Swing { dir });
                add(0.2, hold(dir, Off, Off));
                add(0.25, hold(dir, Again, Off));
                add(0.35, hold(-dir, Again, Off));
                add(0.4, Move::Swing { dir: -dir });
            }
            Hold::Ground => {
                add(if way.up { 0.15 } else { 0.0 }, hold(dir, Again, Off));
                add(if way.up { 0.0 } else { 0.3 }, hold(0.0, Again, Off));
                add(0.3, hold(-dir, Again, Off));
                add(0.6, Move::Hold { x: 0.0, jump: Off, kick: Again, down: true });
            }
            Hold::Wire(_) => {
                add(0.0, hold(dir, Off, Off));
                add(0.15, hold(dir, Again, Off));
                add(0.3, Move::Hold { x: dir, jump: Off, kick: Off, down: true });
                add(0.4, hold(-dir, Again, Off));
            }
            Hold::Barrel(_) => {
                add(0.0, Move::Fire);
                add(0.1, hold(p.held.x, Off, Off));
                add(0.2, hold(dir, Again, Off));
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        if p.eager > 0.0 {
            out.insert(0, (0.07, hold(dir, Again, Again)));
        }
        out
    }

    /// Which way the map points from here.
    fn way(&self, sim: &Sim) -> Way {
        let (_, start, layer) = self.chart(sim).look(sim);
        let w = self.map.w as usize;
        let at = (sim.player.body.pos.x + 19.0) / TILE - 0.5;
        let (mut i, mut dir, mut top) = (start, 0.0, start / w);
        let (mut under, mut over) = (false, false);
        for step in 0..14 {
            let across = (i % w) as f64 - at;
            if dir == 0.0 && across.abs() > if step < 6 { 0.8 } else { 0.4 } {
                dir = across.signum();
            }
            let Some(n) = layer.next(i) else { break };
            let (from, to) = (i / w, n / w);
            over |= from > to + 1;
            under |= to > from + 1;
            top = top.min(to);
            i = n;
        }
        if dir == 0.0 {
            dir = if sim.player.facing != 0.0 { sim.player.facing } else { 1.0 };
        }
        let waits = sim.gadgets.anemones.iter().any(|a| is_near(sim, a.at)) || sim.gadgets.shards.iter().any(|s| is_near(sim, s.at));
        Way { dir, up: top + 1 < start / w, over, under, waits }
    }
}

/// Whether it stands on something, or something has hold of it.
fn is_held(sim: &Sim) -> bool {
    sim.player.body.on_floor || sim.player.stuck()
}

fn is_unharmed(then: &Sim, now: &Sim) -> bool {
    then.outcome != Outcome::Died && then.hp == now.hp && is_held(then)
}

fn horn(sim: &Sim, side: f64) -> V2 {
    sim.player.body.pos + V2::new(19.0 + side * 26.0, -55.0)
}

/// Whether the horn could catch something that way soon: a ceiling over it, or a wall in the way.
fn feels(sim: &Sim, dir: f64) -> bool {
    let (b, space, horn) = (&sim.player.body, sim.space(), horn(sim, dir));
    let up = match b.vel.y {
        _ if b.on_floor => 150.0,
        v if v < 0.0 => (v * v / (2.0 * GRAVITY)).min(320.0) + 20.0,
        _ => 20.0,
    };
    let across = V2::new(dir * b.vel.x.abs().max(420.0) * 0.5, 0.0);
    // It goes on moving on the way up.
    let over = |from: V2| space.ray(from, from - V2::new(0.0, up), false).is_some();
    over(horn) || over(horn + across * 0.25) || space.ray(horn, horn + across, false).is_some()
}

/// Whether there is a roof low enough to launch off. That gets it further than anything else.
fn invites_launch(sim: &Sim) -> bool {
    let p = &sim.player;
    let from = horn(sim, p.facing) + V2::new(p.body.vel.x * 0.25, 0.0);
    p.hold == Hold::Free && p.body.on_floor && !p.launched() && sim.space().ray(from, from - V2::new(0.0, 145.0), false).is_some()
}

/// Close enough to matter to what it does next.
fn is_near(sim: &Sim, at: V2) -> bool {
    (at - sim.player.body.pos).abs().cmplt(V2::new(8.0, 5.0) * TILE).all()
}

/// Whether there is a wall right there.
fn is_beside(sim: &Sim, side: f64) -> bool {
    let middle = horn(sim, 0.0);
    sim.space().ray(middle, middle + V2::new(side * 40.0, 0.0), false).is_some()
}

/// About how many bytes it takes to remember a situation.
fn weight(sim: &Sim) -> usize {
    let g = &sim.gadgets;
    let things = g.anemones.len() + g.shards.len() + g.springs.len() + g.crumbles.len() + g.sparkles.len() + g.bells.len() + g.chimes.len();
    let more = g.lanterns.len() + g.cannons.len() + g.balloons.len() + g.papers.len() + sim.level.winds.len();
    let more = more + g.kickers.len() + g.wires.len() + g.winks.len() + g.fireflies.len();
    size_of::<Sim>() + size_of::<Place>() + (sim.solids.len() + things + more) * 72 + 512
}

/// Whether nothing is about to change by itself, so that it makes no difference when a move starts.
fn stands_still(sim: &Sim) -> bool {
    let g = &sim.gadgets;
    let far = |at: V2| (at - sim.player.body.pos).abs().cmpgt(V2::new(14.0, 10.0) * TILE).any();
    let shards = g.shards.iter().all(|s| s.broken || s.shake == 0.0);
    shards && g.ringing() <= 0.0 && g.anemones.iter().all(|a| far(a.at)) && g.crumbles.iter().all(|c| c.offset == V2::ZERO)
}

/// What the map says about the next few tiles.
struct Way {
    dir: f64,
    up: bool,
    /// Through something overhead, and through the floor.
    over: bool,
    under: bool,
    /// There are things near that open and shut.
    waits: bool,
}

/// How a move came out: how things stand then, what is held, how it was done, and whether it ended by running off an edge.
struct Played {
    sim: Sim,
    held: Controls,
    keys: Vec<(u32, Controls)>,
    late: bool,
}

fn play(from: &Sim, held: &Controls, mv: Move) -> Played {
    let mut sim = from.clone();
    let mut was = *held;
    let mut keys: Vec<(u32, Controls)> = Vec::new();
    let mut along = Along::default();
    let mut late = false;
    for t in 0..LONGEST {
        let on_floor = sim.player.body.on_floor;
        let Some(now) = mv.at(t, &sim, &was, &mut along) else { break };
        sim.step(&now.after(&was));
        match keys.last_mut() {
            Some(k) if k.1 == now => k.0 += 1,
            _ => keys.push((1, now)),
        }
        was = now;
        if mv.ends(t, &sim, on_floor) {
            late = on_floor && !sim.player.body.on_floor && sim.player.hold == Hold::Free && sim.player.body.vel.y >= 0.0;
            break;
        }
    }
    Played { sim, held: was, keys, late }
}

/// Situations alike enough that only the quickest way there matters.
fn kind(sim: &Sim, held: &Controls, late: bool) -> u64 {
    let p = &sim.player;
    let b = &p.body;
    let cell = |v: f64, by: f64| (v / by).round() as i64 as u64;
    let hold = match p.hold {
        Hold::Free => b.on_floor as u64 | (late as u64) << 1,
        Hold::Ceiling => 4,
        Hold::Wall => 5,
        Hold::Swing(s) => 6 | ((s.angle.to_degrees() / 10.0).round() as i64 as u64 & 63) << 3 | ((s.speed > 0.0) as u64) << 9,
        Hold::Barrel(b) => 7 | ((b.since * 12.0) as u64 & 63) << 3,
        Hold::Wire(_) => 8 << 10,
        Hold::Ground => 9 << 10,
    };
    let near = |at: V2| is_near(sim, at);
    let mut world = (sim.gadgets.ringing().max(0.0) / 30.0).ceil() as u64;
    if sim.gadgets.anemones.iter().any(|a| near(a.at)) {
        world = world * 31 + (sim.ticks / 48) as u64 % 14;
    }
    for (i, c) in sim.gadgets.crumbles.iter().enumerate().filter(|c| near(c.1.at)) {
        world = world.wrapping_mul(31).wrapping_add((c.offset != V2::ZERO) as u64 * (i as u64 + 1));
    }
    // What has been used up near here, for now or for good.
    let mut used = |on: bool, i: usize| world = world.wrapping_mul(31).wrapping_add(on as u64 * (i as u64 + 1));
    sim.gadgets.balloons.iter().enumerate().filter(|b| near(b.1.at)).for_each(|(i, b)| used(!b.there(), i));
    sim.gadgets.sparkles.iter().enumerate().filter(|s| near(s.1.at)).for_each(|(i, s)| used(!s.there(), i));
    for (i, s) in sim.gadgets.papers.iter().enumerate().filter(|s| near(s.1.rect.centre())) {
        used(s.torn, i);
        used(s.rips > 0, s.rips as usize);
    }
    for f in &sim.gadgets.fireflies {
        world = world << 1 | f.got.is_some() as u64;
    }
    world = world << 1 | sim.gadgets.night as u64;
    let blink = (p.blink_cooldown_left() <= 0.0) as u64 | (p.air_blink_used() as u64) << 1;
    let parts = [
        cell(b.pos.x, 32.0),
        cell(b.pos.y, 32.0),
        cell(b.vel.x, 160.0),
        cell(b.vel.y, 250.0),
        hold,
        world,
        blink | ((held.jump && b.vel.y < 0.0) as u64) << 2 | (held.kick as u64) << 3 | ((held.x + 1.0) as u64) << 4 | (sim.hp as u64) << 8,
        (p.run_up() * 3.0) as u64,
    ];
    parts.iter().fold(0xcbf2_9ce4_8422_2325, |h, v| (h ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23))
}
