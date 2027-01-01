//! Finds ways to the goal nobody has thought of: every combination of moves from every situation it can
//! reach, always carrying on from the earliest. The tools use it to look for shortcuts, to prove that a level
//! can be finished, and to find a first line through a new course.

use super::bot::{self, Style};
use super::level::Level;
use super::mods::Mods;
use super::player::Hold;
use super::tape::Tape;
use super::{Controls, Event, Outcome, PLAY_RATE, Sim, V2};
use crate::threads::{parallel, spare};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Ticks a move is held for before thinking again: a tenth of a second.
const STRIDE: u32 = 24;

#[derive(Clone, Copy)]
enum Jump {
    Off,
    Hold,
    Again,
}

#[derive(Clone, Copy)]
struct Move {
    x: f64,
    jump: Jump,
    kick: bool,
    down: bool,
}

fn moves(launches: bool) -> Vec<Move> {
    let mut out = Vec::new();
    for x in [1.0, -1.0, 0.0] {
        for jump in [Jump::Off, Jump::Hold, Jump::Again] {
            for kick in [false, true] {
                if launches || !kick {
                    out.push(Move { x, jump, kick, down: false });
                }
            }
        }
        out.push(Move { x, jump: Jump::Again, kick: false, down: true });
    }
    out
}

struct Node {
    sim: Sim,
    held: Controls,
    step: u32,
}

/// Plays one move, noting it on a tape if there is one. `None` if it killed the unicorn.
fn play(from: &Node, m: Move, mut tape: Option<&mut Tape>) -> Option<Node> {
    let mut sim = from.sim.clone();
    let mut held = from.held;
    let was_on_floor = sim.player.body.on_floor;
    for t in 0..STRIDE {
        let want = match m.jump {
            Jump::Off => false,
            Jump::Hold => true,
            Jump::Again => t > 0 || !from.held.jump,
        };
        let now = Controls { x: m.x, down: m.down, jump: want, kick: m.kick, ..Controls::default() };
        let c = now.after(&held);
        held = now;
        if let Some(t) = &mut tape {
            t.note(&c);
        }
        sim.step(&c);
        match sim.outcome {
            Outcome::Died => return None,
            Outcome::Finished => break,
            Outcome::Playing => {}
        }
        // Think again at once when something changes.
        let changed = sim.events.iter().any(|e| matches!(e, Event::Stick | Event::Blink { .. } | Event::Spring | Event::Hook(_) | Event::Bounce { .. } | Event::Load(_) | Event::Pop(_) | Event::Kicked { .. } | Event::Firefly(_) | Event::Splash { .. } | Event::Climb))
            || sim.player.body.on_floor && !was_on_floor;
        if changed && t >= 1 {
            break;
        }
    }
    Some(Node { sim, held, step: 0 })
}

/// Situations alike enough that only the first to get there matters.
fn kind(n: &Node) -> u64 {
    let p = &n.sim.player;
    let b = &p.body;
    let cell = |v: f64, by: f64| (v / by).round() as i64 as u64 & 0x3fff;
    let (hold, trick) = match p.hold {
        // On the water it matters how big the wave is, and in it not much does.
        Hold::Free => (b.on_floor as u64, if p.wet().under { 8 << 2 } else { ((p.wet().wave * 4.0).ceil() as u64) << 2 }),
        Hold::Ceiling => (2, 0),
        Hold::Wall => (3, 0),
        Hold::Swing(_) => (0, 1),
        // In a cannon, all that changes is where the marker is.
        Hold::Barrel(b) => (0, 2 | ((b.since * 12.0) as u64 & 0x3f) << 2),
        Hold::Wire(_) => (0, 3),
        Hold::Ground => (1, 3),
    };
    let g = &n.sim.gadgets;
    // Which fireflies it has, and whether it is night.
    let got = g.fireflies.iter().fold(g.night as u64, |all, f| all << 1 | f.got.is_some() as u64);
    let blink = (p.blink_cooldown_left() <= 0.0) as u64 | (p.air_blink_used() as u64) << 1;
    cell(b.pos.x, 32.0)
        | cell(b.pos.y, 32.0) << 14
        | (cell(b.vel.x, 160.0) & 0x3f) << 28
        | (cell(b.vel.y, 250.0) & 0x3f) << 34
        | hold << 40
        | blink << 42
        | (n.held.jump as u64) << 44
        // How much of a bell's ring is left, in half seconds.
        | ((n.sim.gadgets.ringing().max(0.0) / 30.0).ceil() as u64 & 7) << 45
        | trick << 48
        | got << 56
}

/// A way to the goal.
pub struct Found {
    /// In 60ths of a second.
    pub ticks: f64,
    pub path: Vec<V2>,
    pub tape: Tape,
}

/// The quickest way to the goal it can find, carrying on from up to `width` situations at a time, and giving
/// up at `limit` 60ths of a second.
pub fn hunt(level: &Arc<Level>, mods: &Mods, launches: bool, limit: f64, width: usize) -> Option<Found> {
    explore(level, mods, launches, limit, width).0
}

/// The same, and everywhere it got to on the way.
pub fn explore(level: &Arc<Level>, mods: &Mods, launches: bool, limit: f64, width: usize) -> (Option<Found>, Vec<V2>) {
    explore_watched(level, mods, launches, limit, width, spare(), &Watch::default())
}

/// For following a hunt from another thread, and for calling it off.
#[derive(Debug, Default)]
pub struct Watch {
    /// Set this and it comes back empty-handed a moment later.
    pub stop: AtomicBool,
    /// About how far into the level it has looked so far, in 60ths of a second.
    pub reached: AtomicU32,
}

impl Watch {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// The same again on so many threads, with somebody watching. How many makes no difference to what it finds. If it is
/// stopped there is no way to the goal, only the places it had got to. It has the hearts the level gives everybody.
pub fn explore_watched(
    level: &Arc<Level>,
    mods: &Mods,
    launches: bool,
    limit: f64,
    width: usize,
    threads: usize,
    watch: &Watch,
) -> (Option<Found>, Vec<V2>) {
    let moves = moves(launches);
    let mut steps: Vec<(u32, V2, usize)> = Vec::new();
    let start = || Sim::new(level.clone(), PLAY_RATE, level.terms().0, mods.clone());
    let sim = start();
    steps.push((0, sim.player.body.pos, 0));
    let mut waiting: BTreeMap<u32, Vec<Node>> = BTreeMap::new();
    waiting.insert(0, vec![Node { sim, held: Controls::default(), step: 0 }]);
    let mut seen: HashSet<u64> = HashSet::new();
    let mut best: Option<(u32, u32)> = None;

    while let Some((slot, nodes)) = waiting.pop_first() {
        let now = slot * STRIDE;
        watch.reached.store(now / PLAY_RATE.0, Ordering::Relaxed);
        if now as f64 / PLAY_RATE.0 as f64 > limit || best.is_some_and(|b| b.0 <= now) {
            break;
        }
        // Too many to follow them all, so follow some from every part of the level: shortcuts often
        // start out in the wrong direction. The fastest in each part go first.
        let mut parts: HashMap<(i32, i32), Vec<Node>> = HashMap::new();
        for n in nodes {
            let p = n.sim.player.body.pos;
            parts.entry(((p.x / 256.0) as i32, (p.y / 256.0) as i32)).or_default().push(n);
        }
        let share = (width / parts.len()).max(4);
        let mut chosen = Vec::new();
        let mut parts: Vec<_> = parts.into_iter().collect();
        parts.sort_by_key(|p| p.0);
        for (_, mut list) in parts {
            list.sort_by(|a, b| {
                // Somebody in a cannon is as good as on the way.
                let speed = |n: &Node| {
                    let p = &n.sim.player;
                    if p.loaded().is_some() { p.launch_speed() } else { p.body.vel.length() }
                };
                speed(b).total_cmp(&speed(a)).then(a.step.cmp(&b.step))
            });
            let fast = share / 2;
            let skip = (list.len().saturating_sub(fast) / (share - fast)).max(1);
            chosen.extend(list.into_iter().enumerate().filter(|(i, _)| *i < fast || (i - fast).is_multiple_of(skip)).map(|(_, n)| n).take(share));
        }

        let tries = parallel(&chosen, threads.max(1), |_, n| {
            let going_on = moves.iter().enumerate().take_while(|_| !watch.stopped());
            let mut got: Vec<_> = going_on.filter_map(|(k, m)| Some((n.step, k, play(n, *m, None)?))).collect();
            got.sort_by_key(|r| r.2.sim.ticks);
            got
        });
        for (parent, how, mut n) in tries.into_iter().flatten() {
            if n.sim.outcome == Outcome::Finished {
                if best.is_none_or(|b| n.sim.ticks < b.0) {
                    steps.push((parent, n.sim.player.body.pos, how));
                    best = Some((n.sim.ticks, steps.len() as u32 - 1));
                }
                continue;
            }
            if seen.insert(kind(&n)) {
                n.step = steps.len() as u32;
                steps.push((parent, n.sim.player.body.pos, how));
                waiting.entry((n.sim.ticks / STRIDE).max(slot + 1)).or_default().push(n);
            }
        }
        if watch.stopped() {
            break;
        }
    }
    let best = best.filter(|_| !watch.stopped());
    let found = best.map(|(ticks, mut at)| {
        let (mut path, mut how) = (vec![steps[at as usize].1], Vec::new());
        while at != 0 {
            how.push(steps[at as usize].2);
            at = steps[at as usize].0;
            path.push(steps[at as usize].1);
        }
        path.reverse();
        let mut tape = Tape::default();
        let mut node = Node { sim: start(), held: Controls::default(), step: 0 };
        for k in how.into_iter().rev() {
            node = play(&node, moves[k], Some(&mut tape)).expect("it worked the first time");
        }
        Found { ticks: ticks as f64 / PLAY_RATE.0 as f64, path, tape }
    });
    (found, steps.into_iter().map(|s| s.1).collect())
}

/// The way a bot takes.
pub fn bot_path(level: &Arc<Level>, mods: &Mods, style: Style) -> Option<Found> {
    let mut path = Vec::new();
    let (sim, tape) = bot::run(level, style, 5, mods, PLAY_RATE.hz() * 80, |s| {
        if s.ticks > 0 && s.ticks.is_multiple_of(STRIDE) {
            path.push(s.player.body.pos);
        }
    });
    (sim.outcome == Outcome::Finished).then_some(Found { ticks: sim.ticks as f64 / PLAY_RATE.0 as f64, path, tape })
}

#[cfg(test)]
mod tests {
    /// A tunnel too low to jump in, with thorns all along its floor.
    #[test]
    fn it_has_no_more_hearts_than_the_level_gives() {
        let way = |hearts: i32| {
            let text = format!("size 40 17\nspawn 3 12\ngoal 30 12\nhearts {hearts}\nrock 0 12 40 5\nrock 8 0 18 10\nbramble 10 12 14");
            let level = Arc::new(Level::parse("my0", &text).unwrap());
            let (found, _) = explore(&level, &level.terms().1, true, 900.0, 40);
            if let Some(f) = &found {
                let end = f.tape.play(&level, hearts, &level.terms().1, |_| ());
                assert_eq!(end.outcome, Outcome::Finished, "{hearts} hearts: the way it found is one");
            }
            found.is_some()
        };
        assert_eq!([way(1), way(10)], [false, true]);
    }

    use super::*;
    use crate::engine::assets;
    use std::time::{Duration, Instant};

    /// Over a wall, which takes a jump and a launch or a blink.
    fn wall(high: i32) -> Arc<Level> {
        let text = format!("size 40 24\nspawn 3 20\ngoal 30 20\nrock 0 20 40 4\nrock 16 {} 2 {high}", 20 - high);
        Arc::new(Level::parse("99", &text).unwrap())
    }

    #[test]
    fn watching_makes_no_difference_to_what_is_found() {
        let level = wall(4);
        let (found, been) = explore(&level, &Mods::default(), true, 600.0, 60);
        let found = found.expect("there is a way over");
        let end = found.tape.play(&level, 5, &Mods::default(), |_| ());
        assert_eq!((end.outcome, end.ticks as f64 / PLAY_RATE.0 as f64), (Outcome::Finished, found.ticks));
        for threads in [0, 1, 5] {
            let watch = Watch::default();
            let (again, there) = explore_watched(&level, &Mods::default(), true, 600.0, 60, threads, &watch);
            let again = again.unwrap();
            assert_eq!((again.ticks, &again.tape, &again.path), (found.ticks, &found.tape, &found.path), "{threads} threads");
            assert_eq!(there, been);
            let reached = watch.reached.load(Ordering::Relaxed);
            assert!(reached > 300 && reached <= 600, "looked as far as {reached}, found one at {}", found.ticks);
        }
        assert!(explore_watched(&wall(20), &Mods::default(), true, 300.0, 60, 2, &Watch::default()).0.is_none(), "nobody gets over that");
    }

    /// The builder calls it off whenever the level changes, and then waits for it.
    #[test]
    fn a_hunt_can_be_called_off() {
        // This takes many seconds if nobody does.
        let level = Arc::new(Level::parse("23", &assets::text("levels/23_the_knot.lvl")).unwrap());
        let watch = Watch::default();
        std::thread::scope(|s| {
            let hunt = s.spawn(|| explore_watched(&level, &Mods::default(), true, 3600.0, 400, 2, &watch));
            while watch.reached.load(Ordering::Relaxed) < 40 {
                assert!(!hunt.is_finished());
                std::thread::sleep(Duration::from_millis(1));
            }
            let asked = Instant::now();
            watch.stop.store(true, Ordering::Relaxed);
            let (found, been) = hunt.join().unwrap();
            // It is a few hundredths of a second, unless the machine is busy with something else.
            assert!(asked.elapsed() < Duration::from_millis(1000), "it took {:?}", asked.elapsed());
            assert!(found.is_none() && been.len() > 100);
        });
        // Called off before it begins, it does not.
        let (found, been) = explore_watched(&level, &Mods::default(), true, 3600.0, 400, 2, &watch);
        assert!(found.is_none() && been == [level.spawn_px()]);
    }
}
