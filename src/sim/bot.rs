//! Automatic players: a cautious one that follows a level's waypoints, and one that plays the
//! `[fast]` script. They prove that levels can be finished, and drive `--autoplay`.
//!
//! They decide 60 times a second whatever the game's rate, because the scripts count in those ticks.
//!
//! A third knows neither waypoints nor script, and finds its own way: see [`super::runner`].

use super::collide::RayHit;
use super::level::{Blow, How, Level, Material, TILE};
use super::mods::Mods;
use super::player::Hold;
use super::runner::Runner;
use super::tape::Tape;
use super::{Controls, Outcome, PLAY_RATE, Sim, V2};
use std::sync::Arc;

const BODY_LEFT: f64 = -3.0;
const BODY_RIGHT: f64 = 41.0;
const BODY_CENTRE: f64 = 19.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Style {
    /// Runs and jumps, reacting this many pixels before each obstacle.
    Safe(f64),
    Fast,
    /// Finds its own way, in a level it has never seen.
    Runner,
}

#[derive(Debug, Clone)]
pub struct Bot {
    style: Style,
    script: Vec<String>,
    /// A fast line can also be a recording, which is simply played.
    tape: Option<Arc<Tape>>,
    runner: Option<Runner>,
    /// What the runner does before it starts to think: a launch off the wall behind the start.
    opening: Option<Box<Bot>>,
    /// The script of that, for another go.
    first: Option<Vec<String>>,
    played: u32,
    key: usize,
    held: Controls,
    /// What was held when the last tick was played.
    before: Controls,
    fine: u32,
    tick: i32,
    release_jump: i32,
    heading: f64,
    way: usize,
    act: u32,
    act_tick: i32,
    line: usize,
    wait_until: i32,
    auto: bool,
    /// How many ticks ahead `auto` looks for something to jump.
    look: f64,
    /// How many ticks ahead it looks for a step to jump.
    reach: f64,
    /// Unsteady hands: a number to roll dice with, and about how many seconds it is early or late with everything.
    hands: Option<(u32, f64)>,
    /// How early or late it is with the line of the script it is at, once that is decided.
    off: Option<f64>,
}

/// Shorthand for the launches every fast line is built from.
pub fn expand(line: &str) -> Vec<String> {
    let parts = match line {
        "ceiling" => "kick on,jump 30,until stuck,kick off,jump off,wait 1,kick on,wait 1,kick off",
        "restick left" => "right,wait 5,left,wait 3",
        "restick right" => "left,wait 5,right,wait 3",
        "wallkick left" => "kick on,until stuck,kick off,left,wait 1,kick on,wait 1,kick off",
        "wallkick right" => "kick on,until stuck,kick off,right,wait 1,kick on,wait 1,kick off",
        "wallkick up" => "kick on,until stuck,kick off,jump off,wait 1,jump 30,wait 1",
        "jumpblink" => "jump 14,wait 17,jump 4,wait 4",
        "blinkdown" => "down on,jump 2,wait 3,down off",
        "rekick up" => "wait 5,away,wait 4,back,kick on,until stuck,kick off,jump off,wait 1,jump 30,wait 1",
        "switch" => "wait 4,away,kick on,until stuck,kick off,jump off,wait 1,jump 30,wait 1",
        other => return vec![other.into()],
    };
    parts.split(',').map(String::from).collect()
}

/// Has a bot play a level for at most `limit` ticks, looking at the start and after every tick.
pub fn run(level: &Arc<Level>, style: Style, hp: i32, mods: &Mods, limit: u32, mut look: impl FnMut(&Sim)) -> (Sim, Tape) {
    let mut sim = Sim::new(level.clone(), PLAY_RATE, hp, mods.clone());
    let (mut bot, mut tape) = (Bot::new(level, style), Tape::default());
    look(&sim);
    while sim.outcome == Outcome::Playing && sim.ticks < limit {
        let c = bot.play();
        tape.note(&c);
        sim.step(&c);
        bot.watch(&sim);
        look(&sim);
    }
    (sim, tape)
}

fn stuck(sim: &Sim) -> bool {
    sim.player.body.vel == V2::ZERO && !sim.player.body.on_floor || sim.player.hold == Hold::Ground
}

/// How far behind the start a wall may be to go back to, in tiles, and how high it has to be to be hit in a jump.
const BEHIND: i32 = 6;
const HIGH: i32 = 3;
/// An opening is over by now, or it has gone wrong.
const OPENING_MOST: u32 = PLAY_RATE.0 * 60 * 2;
/// How long to look at how it goes on from there, and how many seconds have to come of it.
const TRIED_FOR: u32 = PLAY_RATE.0 * 60 * 7 / 2;
const WORTH_IT: f64 = 0.25;

/// The script of a launch towards the goal off the wall behind the start, if there is one with a clear way to it.
fn opening(level: &Level) -> Option<Vec<String>> {
    let ((x, y), right) = (level.spawn, level.goal.0 >= level.spawn.0);
    let dir = if right { -1 } else { 1 };
    let sticks = |c: i32, r: i32| level.cell(c, r).is_some_and(|c| c.slope.is_none() && !matches!(c.material, Material::Pool | Material::Rubber));
    let away = (1..=BEHIND).find(|d| (1..=HIGH).any(|k| level.solid(x + dir * d, y - k)))?;
    let wall = x + dir * away;
    let whole = (1..=HIGH).all(|k| sticks(wall, y - k));
    let clear = (1..away).all(|d| level.is_floor(x + dir * d, y) && level.headroom(x + dir * d, y) >= HIGH);
    if !whole || !clear {
        return None;
    }
    let mut script = vec!["wait 2".to_string(), if right { "left" } else { "right" }.into()];
    if away > 3 {
        // Near enough to reach it in one jump.
        script.push(if right { format!("until x<={}", wall + 3) } else { format!("until x>={}", wall - 3) });
    }
    script.push("jump 12".into());
    script.extend(expand(if right { "wallkick right" } else { "wallkick left" }));
    Some(script)
}

/// Whether the runner gets further if it begins by launching off the wall behind the start. It tries both ways, by the
/// real rules, for a few seconds each. Without such a wall that takes no time at all.
pub fn pays_to_kick_off(level: &Level) -> bool {
    if opening(level).is_none() {
        return false;
    }
    let level = Arc::new(level.clone());
    let (hearts, mods) = level.terms();
    // In seconds, until it is there.
    let takes = |kicks: bool| {
        let mut sim = Sim::new(level.clone(), PLAY_RATE, hearts, mods.clone());
        let mut bot = Bot::runner(&level, kicks);
        while sim.outcome == Outcome::Playing && sim.ticks < TRIED_FOR {
            sim.step(&bot.play());
            bot.watch(&sim);
        }
        let hurt = (hearts - sim.hp) as f64 * 4.0;
        match sim.outcome {
            Outcome::Died => f64::INFINITY,
            // It is all over sooner than the other can be.
            Outcome::Finished => sim.ticks as f64 / PLAY_RATE.hz() as f64 - 1000.0,
            Outcome::Playing => bot.runner.as_ref().map_or(0.0, |r| r.far(&sim)) + hurt,
        }
    };
    takes(true) + WORTH_IT < takes(false)
}

impl Bot {
    pub fn new(level: &Level, style: Style) -> Self {
        if style == Style::Runner {
            return Self::runner(level, pays_to_kick_off(level));
        }
        Self::with(level.fast.iter().flat_map(|l| expand(l)).collect(), style)
    }

    /// One that finds its own way. If `kicks_off`, it begins with a launch off the wall behind the start, if there is one:
    /// [`pays_to_kick_off`] says whether that is any use, but takes a moment.
    pub fn runner(level: &Level, kicks_off: bool) -> Self {
        let first = opening(level).filter(|_| kicks_off);
        let opening = first.clone().map(|o| Box::new(Self::with(o, Style::Fast)));
        Self { runner: Some(Runner::new(level)), opening, first, ..Self::with(Vec::new(), Style::Runner) }
    }

    /// One that plays a script written in the words of a fast line.
    pub fn scripted<'a>(lines: impl Iterator<Item = &'a str>) -> Self {
        Self::with(lines.flat_map(expand).collect(), Style::Fast)
    }

    /// Gives it unsteady hands: it does everything about so many seconds early or late, but sees where that got it, and
    /// goes by that from there on. A recording played with every press off, as [`super::review::shake`] does it, drifts
    /// further and further from where it was made, and nobody plays like that. No two seeds go the same way.
    pub fn unsteady(mut self, seed: u32, seconds: f64) -> Self {
        self.hands = Some((seed.wrapping_mul(0xC2B2_AE35) ^ 0x2545_F491, seconds));
        self
    }

    /// One that plays a recording.
    pub fn by_tape(tape: Arc<Tape>) -> Self {
        Self { tape: Some(tape), ..Self::with(Vec::new(), Style::Fast) }
    }

    /// Whether it is playing a recording, and so knows nothing of the level.
    pub fn has_tape(&self) -> bool {
        self.tape.is_some()
    }

    /// Whether the rest of its recording still gets to the goal from here. The level may have changed since it was made.
    pub fn still_gets_there(&self, sim: &Sim) -> bool {
        let Some(tape) = &self.tape else { return false };
        let (mut sim, mut at, mut key) = (sim.clone(), self.played, self.key);
        while sim.outcome == Outcome::Playing && at < tape.ticks() {
            sim.step(&tape.at(at, &mut key));
            at += 1;
        }
        sim.outcome == Outcome::Finished
    }

    /// Goes on from somebody else, who was holding this.
    pub fn take_over(&mut self, held: Controls) {
        (self.held, self.before) = (held, held);
        if held.x != 0.0 {
            self.heading = held.x;
        }
    }

    /// What it is holding.
    pub fn holds(&self) -> Controls {
        self.held
    }

    /// Reads the beginning of its script at once, and not only after the first few ticks.
    pub fn watch_all(&mut self, sim: &Sim) {
        self.fast(sim);
    }

    /// About how many seconds the runner thinks it is to the goal from there.
    pub fn far(&self, sim: &Sim) -> f64 {
        self.runner.as_ref().map_or(0.0, |r| r.far(sim))
    }

    /// One that takes a run-up and jumps as far as it can that way, whether or not there is anywhere to land.
    pub fn leap(right: bool) -> Self {
        let (back, on) = if right { ("left", "right") } else { ("right", "left") };
        Self::with(["auto on 3 9.5", back, "wait 45", on].map(String::from).to_vec(), Style::Fast)
    }

    /// The same bot, ready to start over.
    pub fn again(&self) -> Self {
        let opening = self.first.clone().map(|o| Box::new(Self::with(o, Style::Fast)));
        Self { runner: self.runner.as_ref().map(Runner::again), opening, first: self.first.clone(), ..Self::with(self.script.clone(), self.style) }
    }

    /// Whether the runner has got no nearer to the goal for some seconds, and has nothing left to try. It stands still
    /// then. The others never give up.
    pub fn gave_up(&self) -> bool {
        self.runner.as_ref().is_some_and(Runner::gave_up)
    }

    /// The level has just been changed under the runner: it forgets what it knew of the old one and carries on from
    /// where it is, with new hope. The others take no notice.
    ///
    /// It reads the new one from the attempt it next watches, and no more than ten times a second, so there is no harm in
    /// saying so at every stroke of the pen.
    pub fn relearn(&mut self, _level: &Level) {
        if let Some(r) = &mut self.runner {
            r.relearn();
        }
    }

    /// How many ticks the runner has played in its head so far, which is what it costs.
    pub fn thought(&self) -> u64 {
        self.runner.as_ref().map_or(0, |r| r.thought)
    }

    fn with(script: Vec<String>, style: Style) -> Self {
        let tape = script.first().and_then(|l| l.strip_prefix("tape ")).and_then(Tape::from_text);
        Self {
            style,
            tape: tape.filter(|_| style == Style::Fast).map(Arc::new),
            runner: None,
            opening: None,
            first: None,
            played: 0,
            key: 0,
            script,
            held: Controls::default(),
            before: Controls::default(),
            fine: 0,
            tick: 0,
            release_jump: -1,
            heading: 0.0,
            way: 0,
            act: 0,
            act_tick: 0,
            line: 0,
            wait_until: 0,
            auto: false,
            look: 3.0,
            reach: 9.5,
            hands: None,
            off: None,
        }
    }

    /// How many seconds too late it does what the script says next, or too early if it is less than nothing.
    fn slip(&mut self) -> f64 {
        let Some((seed, seconds)) = &mut self.hands else { return 0.0 };
        *self.off.get_or_insert_with(|| {
            // Near enough to a bell curve.
            let sum: f32 = (0..6).map(|_| crate::chance::roll(seed) - 0.5).sum();
            sum as f64 * 1.41 * *seconds
        })
    }

    /// How far through the `[fast]` script it is.
    pub fn line(&self) -> usize {
        self.line
    }

    /// Whether it has come to the end of that script.
    pub fn is_over(&self) -> bool {
        self.line >= self.script.len()
    }

    pub fn progress(&self) -> String {
        format!("waypoint {}, script line {}", self.way, self.line)
    }

    /// What to hold for the next tick.
    pub fn play(&mut self) -> Controls {
        if let Some(tape) = &self.tape {
            let c = tape.at(self.played, &mut self.key);
            self.played += 1;
            (self.held, self.before) = (c.held(), c.held());
            return c;
        }
        if let Some(o) = &mut self.opening {
            // The one that takes over has to know what was held.
            let c = o.play();
            (self.held, self.before) = (o.held, o.before);
            return c;
        }
        let c = self.held.after(&self.before);
        self.before = self.held;
        c
    }

    /// Looks at the result of the tick just played and decides what to do next.
    pub fn watch(&mut self, sim: &Sim) {
        if let Some(o) = &mut self.opening {
            o.watch(sim);
            self.held = o.held;
            // Somebody may have rubbed out the wall meanwhile.
            if !o.is_over() && sim.ticks < OPENING_MOST {
                return;
            }
            self.opening = None;
        }
        if let Some(r) = &mut self.runner {
            self.held = r.watch(sim, &self.held);
            return;
        }
        self.fine += 1;
        if self.tape.is_some() || !self.fine.is_multiple_of(sim.rate.0) {
            return;
        }
        self.tick += 1;
        // In rising air, letting go of jump halves the climb, so hold on until it's over.
        if self.tick == self.release_jump && sim.player.body.vel.y < 0.0 && in_updraft(sim) {
            self.release_jump += 1;
        }
        if self.tick == self.release_jump {
            self.held.jump = false;
        }
        match self.style {
            Style::Safe(look) => self.safe(sim, look),
            Style::Fast => self.fast(sim),
            Style::Runner => {}
        }
    }

    fn steer(&mut self, dir: f64) {
        self.heading = dir;
        self.held.x = dir;
    }

    fn jump(&mut self, hold: i32) {
        self.held.jump = true;
        self.release_jump = self.tick + hold.max(1);
    }

    // ------------------------------------------------------------ the cautious one

    fn safe(&mut self, sim: &Sim, look: f64) {
        let p = &sim.player.body;
        let ways = &sim.level.ways;
        let centre = p.pos.x + BODY_CENTRE;
        let feet = p.pos.y;
        let x_of = |i: usize| (ways[i].0 + 0.5) * TILE;
        let y_of = |i: usize| ways[i].1 as f64 * TILE;

        // A spring launches on contact, so touching one counts as having been there.
        let last = ways.len() - 1;
        let above = y_of(self.way) - feet;
        if self.way < last
            && ways[self.way].2 == How::Spring
            && p.vel.y < -700.0
            && (centre - x_of(self.way)).abs() < 70.0
            && above > -8.0
            && above < 90.0
        {
            self.way += 1;
        }
        if self.way < last && ways[self.way].2 == How::Ring && self.act == 1 && sim.gadgets.ringing() > 0.0 {
            // Struck: get off across the chimes while they last.
            self.way += 1;
            self.act = 0;
        }
        while self.way < last && p.on_floor && !matches!(ways[self.way].2, How::Spring | How::Ring) {
            let leap = ways[self.way].2 == How::Leap;
            let near = (centre - x_of(self.way)).abs() < if leap { 24.0 } else { 56.0 };
            if !near || (feet - y_of(self.way)).abs() >= 12.0 {
                break;
            }
            if leap && !self.held.jump {
                self.jump(24);
            }
            self.way += 1;
            self.act = 0;
            self.held.kick = false;
            self.held.down = false;
        }

        let (tx, ty, how) = (x_of(self.way), y_of(self.way), ways[self.way].2);
        let dir = if tx > centre { 1.0 } else { -1.0 };
        let busy = match how {
            How::BlinkUp | How::BlinkDown => self.blink(sim, how == How::BlinkUp, tx - centre),
            How::Ring => self.ring(sim, tx - centre),
            How::Climb => self.climb(sim, dir),
            _ => false,
        };
        if busy {
            return;
        }
        self.steer(dir);
        let below = ty - feet;
        let descending = below > 96.0 && (tx - centre).abs() < 6.0 * TILE;
        self.hop(sim, dir, look, below > 10.0, descending);
    }

    /// Goes to the spot and waits for the bell to be quiet, so as to have its whole ring to use, then
    /// jumps up at it.
    fn ring(&mut self, sim: &Sim, dx: f64) -> bool {
        let p = &sim.player;
        if self.act == 0 {
            if dx.abs() > 20.0 || !p.body.on_floor {
                return false;
            }
            self.steer(0.0);
            if p.body.vel.x.abs() > 5.0 || sim.gadgets.ringing() > 0.0 {
                return true;
            }
            self.act = 1;
            self.act_tick = self.tick;
            self.jump(24);
            return true;
        }
        if self.tick - self.act_tick > 60 {
            self.act = 0;
        }
        true
    }

    /// Walks under or over the spot, waits for the cooldown if it must, then blinks.
    fn blink(&mut self, sim: &Sim, up: bool, dx: f64) -> bool {
        let p = &sim.player;
        if self.act == 0 {
            if dx.abs() > 26.0 || !p.body.on_floor {
                return false;
            }
            self.steer(0.0);
            if p.blink_cooldown_left() > 0.0 || p.body.vel.x.abs() > 5.0 {
                return true;
            }
            self.act = 1;
            self.act_tick = self.tick;
            if up {
                self.jump(16);
            } else {
                self.held.down = true;
                self.jump(2);
            }
            return true;
        }
        let t = self.tick - self.act_tick;
        if up && t == 18 {
            self.jump(3);
        }
        if !up && t == 3 {
            self.held.down = false;
        }
        if t > 60 {
            self.act = 0; // missed: go round again
        }
        true
    }

    /// Jumps at the wall ahead, sticks, and kicks up it until it can step onto the top.
    fn climb(&mut self, sim: &Sim, dir: f64) -> bool {
        let p = &sim.player.body;
        let t = self.tick - self.act_tick;
        let mut next = None;
        match self.act {
            0 => {
                if !p.on_floor {
                    return false;
                }
                let front = p.pos.x + if dir > 0.0 { BODY_RIGHT } else { BODY_LEFT };
                let chest = p.pos.y - 90.0;
                let wall = sim.space().ray(V2::new(front - dir * 4.0, chest), V2::new(front + dir * 60.0, chest), false);
                if wall.is_none() {
                    return false;
                }
                self.steer(dir);
                self.held.kick = true;
                self.jump(24);
                next = Some(1);
            }
            1 => {
                self.steer(dir);
                if stuck(sim) {
                    next = Some(2);
                } else if t > 8 && p.on_floor {
                    self.held.kick = false;
                    next = Some(0);
                }
            }
            2 => {
                if t >= 2 {
                    self.jump(30);
                    next = Some(3);
                }
            }
            _ => {
                self.steer(if t > 5 && t < 10 { -dir } else { dir });
                if t == 11 {
                    self.held.kick = true;
                }
                if stuck(sim) && t > 11 {
                    next = Some(2);
                } else if t > 6 && p.on_floor {
                    self.held.kick = false;
                    next = Some(0);
                }
            }
        }
        if let Some(n) = next {
            if n == 2 {
                self.held.kick = false;
                self.held.jump = false;
                self.release_jump = -1;
            }
            self.act = n;
            self.act_tick = self.tick;
        }
        true
    }

    /// Jumps thorns, steps and gaps that are `look` pixels ahead. Never kicks or blinks.
    fn hop(&mut self, sim: &Sim, dir: f64, look: f64, going_down: bool, descending: bool) {
        let p = &sim.player.body;
        if !p.on_floor || self.held.jump {
            return;
        }
        let space = sim.space();
        let feet = p.pos.y;
        let front = p.pos.x + if dir > 0.0 { BODY_RIGHT } else { BODY_LEFT };
        let speed = p.vel.x.abs().max(420.0);
        let ahead = |from: f64, to: f64, up: f64| (V2::new(front + dir * from, feet - up), V2::new(front + dir * to, feet - up));

        let (a, b) = ahead(0.0, look + 20.0 + (speed - 420.0) * 0.10, 16.0);
        if space.hazard_ray(a, b).is_some() {
            self.jump(if speed > 700.0 { 14 } else { 24 });
            return;
        }

        // A step or wall. Leave early enough to be above a 1-tile step on arrival.
        let reach = look.max(if speed < 500.0 { 0.0 } else { speed * self.reach / 60.0 });
        let (a, b) = ahead(-6.0, reach, 20.0);
        if space.ray(a, b, false).is_some_and(|h: RayHit| h.normal.x.abs() > 0.95) {
            self.jump(11);
            return;
        }

        let drop = drop_at(sim, front + dir * look, feet);
        if drop <= 56.0 || descending || going_down && drop.is_finite() {
            return;
        }
        // Find the far side: first the edge of this floor, then the next floor within a full jump.
        let (mut past_edge, mut over_void) = (false, false);
        let mut landing = None;
        let mut d = 0.0;
        while d <= speed * 0.8 {
            let here = drop_at(sim, front + dir * d, feet);
            over_void |= here.is_infinite();
            if !past_edge {
                past_edge = here > 56.0;
            } else if here < 30.0 || over_void && here < 140.0 {
                landing = Some((d, here));
                break;
            }
            d += 8.0;
        }
        match landing {
            None if drop.is_finite() => {}
            None => self.jump(24),
            Some((d, below)) => self.jump(hold_for(d / speed * 60.0, -below)),
        }
    }

    // ------------------------------------------------------------ the fast line

    fn fast(&mut self, sim: &Sim) {
        self.script_step(sim);
        if self.auto && self.held.x != 0.0 {
            let look = (sim.player.body.vel.x.abs() * self.look / 60.0).max(20.0);
            self.hop(sim, self.held.x, look, false, false);
        }
    }

    fn script_step(&mut self, sim: &Sim) {
        while let Some(line) = self.script.get(self.line).cloned() {
            let mut words = line.split_whitespace();
            let op = words.next().unwrap_or("");
            let arg = words.next().unwrap_or("");
            let on = arg == "on";
            let slip = self.slip();
            let ticks = match arg.parse::<i32>().unwrap_or(0) {
                n if n > 1 => (n + (slip * 60.0).round() as i32).max(1),
                n => n,
            };
            match op {
                "auto" => {
                    self.auto = on;
                    self.look = words.next().and_then(|w| w.parse().ok()).unwrap_or(3.0);
                    self.reach = words.next().and_then(|w| w.parse().ok()).unwrap_or(9.5);
                }
                "right" => self.steer(1.0),
                "left" => self.steer(-1.0),
                "stop" => self.steer(0.0),
                "away" | "back" => self.steer(-self.heading),
                "kick" => self.held.kick = on,
                "down" => self.held.down = on,
                "jump" if arg == "off" => {
                    self.held.jump = false;
                    self.release_jump = -1;
                }
                "jump" => self.jump(ticks),
                "wait" => {
                    if self.wait_until == 0 {
                        self.wait_until = self.tick + ticks;
                    }
                    if self.tick < self.wait_until {
                        return;
                    }
                    self.wait_until = 0;
                }
                "until" => {
                    // What is seen coming can be too early as well. What just happens can only be noticed late.
                    if self.wait_until == 0 {
                        if !line.split_whitespace().skip(1).all(|t| holds(sim, t, slip)) {
                            return;
                        }
                        let seen = line.contains(['<', '>']);
                        self.wait_until = self.tick + if seen { 0 } else { (slip.max(0.0) * 60.0).round() as i32 };
                    }
                    if self.tick < self.wait_until {
                        return;
                    }
                    self.wait_until = 0;
                }
                other => {
                    log::warn!("level {}: unknown fast-line command '{other}'", sim.level.id);
                }
            }
            self.line += 1;
            self.off = None;
        }
    }
}

/// Whether something in a script is so, for somebody who is `slip` seconds late with it.
fn holds(sim: &Sim, test: &str, slip: f64) -> bool {
    let p = &sim.player.body;
    match test {
        "floor" => p.on_floor,
        "air" => !p.on_floor,
        "stuck" => stuck(sim),
        "slow" => p.vel.x.abs() < 40.0,
        "falling" => p.vel.y > 0.0 && !p.on_floor,
        "hooked" => sim.player.swing().is_some(),
        "loaded" => sim.player.loaded().is_some(),
        "ready" => sim.player.loaded().is_some_and(|b| b.ready()),
        "ripe" => sim.player.swing().is_some_and(|s| s.ripe()),
        "riding" => sim.player.slide().is_some(),
        "night" => sim.gadgets.night,
        "day" => !sim.gadgets.night,
        "blink" => sim.player.blink_cooldown_left() <= 0.0 && !sim.player.air_blink_used(),
        "lit" => sim.gadgets.lit(),
        _ => {
            let (what, n) = test.split_at(test.find(['<', '>']).unwrap_or(test.len()));
            let v = match what {
                "x" => (p.pos.x - p.vel.x * slip) / TILE,
                "vx" => p.vel.x,
                "vy" => p.vel.y,
                // Of a swing, from straight down.
                "angle" => sim.player.swing().map_or(0.0, |s| (s.angle - s.speed / s.rope * slip).to_degrees()),
                // Fireflies found so far.
                "got" => sim.gadgets.fireflies.iter().filter(|f| f.got.is_some()).count() as f64,
                _ => (p.pos.y - p.vel.y * slip) / TILE,
            };
            let over = n.starts_with('>');
            let n: f64 = n.trim_start_matches(['<', '>', '=']).parse().unwrap_or(0.0);
            if over { v >= n } else { v <= n }
        }
    }
}

fn in_updraft(sim: &Sim) -> bool {
    let p = sim.player.body.pos / TILE;
    sim.level.winds.iter().any(|w| w.blow == Blow::Up && w.covers(p))
}

/// Distance from feet level down to the floor at x, or infinity if there's none within 3.4 tiles.
/// Toxic pools look like ground, but nobody plans to stand on one.
fn drop_at(sim: &Sim, x: f64, feet: f64) -> f64 {
    let Some(h) = sim.space().ray(V2::new(x, feet - 76.0), V2::new(x, feet + 218.0), false) else {
        return f64::INFINITY;
    };
    let pool = sim.level.cell_at(h.point + V2::new(0.0, 4.0)).is_some_and(|c| c.material == Material::Pool);
    if pool { f64::INFINITY } else { h.point.y - feet }
}

/// Shortest jump that is still in the air after this many ticks, at this height.
fn hold_for(ticks: f64, rise: f64) -> i32 {
    for (hold, apex, to_apex) in [(5, 66.0, 13.0), (8, 86.5, 15.5), (12, 106.0, 18.0)] {
        let down: f64 = 2.0 * (apex - rise) / 2295.0;
        if apex > rise + 18.0 && to_apex + down.sqrt() * 60.0 > ticks + 4.0 {
            return hold;
        }
    }
    24
}
