//! Searches for better timings for a level's `[fast]` script.
//!
//! ```text
//! cargo run --release --bin tune -- [--seconds N] [--goal TICKS] LEVEL...
//! ```
//!
//! Nudges the numbers in the script at random, keeps what is faster and unhurt, and prints the best
//! script found. With a goal in 60ths of a second it stops as soon as that is reached, so the
//! script stays as close as it can to what was written. Nothing is saved: paste what you like.

use std::sync::Arc;
use std::time::{Duration, Instant};
use unicorn::sim::bot::{Bot, Style, expand};
use unicorn::sim::level::{Level, id_of, two_digits};
use unicorn::sim::mods::Mods;
use unicorn::sim::{Outcome, PLAY_RATE, Sim};
use unicorn::threads::spare;

/// A small fast random number generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 33) as usize % n
    }

    /// From -1 to 1, mostly small.
    fn nudge(&mut self) -> f64 {
        let u = (self.next() >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
        u * u * u
    }
}

/// How good a run was, lower is better: finished unhurt by time, then hurt, then by how far short.
fn score(level: &Arc<Level>, script: &[String], limit: f64) -> f64 {
    let mut l = Level::clone(level);
    l.fast = script.to_vec();
    let mut sim = Sim::new(level.clone(), PLAY_RATE, 5, Mods::default());
    let mut bot = Bot::new(&l, Style::Fast);
    let rate = PLAY_RATE.0 as f64;
    let mut still = 0;
    let mut last = sim.player.body.pos;
    while sim.outcome == Outcome::Playing {
        sim.step(&bot.play());
        bot.watch(&sim);
        if sim.player.body.pos.distance(last) > 60.0 {
            (still, last) = (sim.ticks, sim.player.body.pos);
        }
        if sim.ticks as f64 / rate > limit || sim.ticks - still > PLAY_RATE.hz() * 3 {
            break;
        }
    }
    let ticks = sim.ticks as f64 / rate;
    let hurt = (5 - sim.hp) as f64;
    match sim.outcome {
        Outcome::Finished => ticks + hurt * 400.0,
        _ => 1e6 - bot.line() as f64 * 1000.0 + ticks,
    }
}

/// Every number in a script line that is worth changing: byte range, and the size of a big nudge.
fn numbers(line: &str) -> Vec<(usize, usize, f64)> {
    let mut out = Vec::new();
    let op = line.split(' ').next().unwrap_or("");
    let size = match op {
        "wait" => 10.0,
        "jump" => 16.0,
        "until" | "auto" => 3.0,
        _ => return out,
    };
    let mut at = 0;
    for word in line.split(' ') {
        let start = if op == "until" && word.len() > 3 && word.contains('=') { at + 3 } else { at };
        if line[start..at + word.len()].parse::<f64>().is_ok() {
            out.push((start, at + word.len(), size));
        }
        at += word.len() + 1;
    }
    out
}

fn mutate(script: &[String], rng: &mut Rng, reshape: bool) -> Vec<String> {
    let mut s = script.to_vec();
    if reshape && rng.below(6) == 0 {
        // Try hopping differently from here on, an extra jump, or doing without a line.
        let at = rng.below(s.len());
        match rng.below(4) {
            0 => drop(s.remove(at)),
            1 => s.insert(at, format!("jump {}", 3 + rng.below(22))),
            2 => s.insert(at, format!("wait {}", 1 + rng.below(20))),
            _ => s.insert(at, format!("auto on {:.1} {:.1}", 3.0 + rng.nudge() * 3.0, 8.0 + rng.nudge() * 6.0)),
        }
    }
    let spots: Vec<(usize, usize, usize, f64)> =
        s.iter().enumerate().flat_map(|(i, l)| numbers(l).into_iter().map(move |n| (i, n.0, n.1, n.2))).collect();
    if spots.is_empty() {
        return s;
    }
    for _ in 0..1 + rng.below(3) {
        let (i, from, to, size) = spots[rng.below(spots.len())];
        let whole = s[i].starts_with("wait") || s[i].starts_with("jump");
        // An earlier nudge may have changed this line's length.
        let Some((from, to, _)) = numbers(&s[i]).into_iter().min_by_key(|n| n.0.abs_diff(from) + n.1.abs_diff(to)) else {
            continue;
        };
        let v: f64 = s[i][from..to].parse().unwrap_or(0.0);
        let new = if whole {
            let step = (rng.nudge() * size).round();
            format!("{:.0}", (v + if step == 0.0 { 1.0 } else { step }).max(1.0))
        } else {
            format!("{:.1}", (v + rng.nudge() * size).max(0.0))
        };
        s[i].replace_range(from..to, &new);
    }
    s
}

/// Shorthand hides numbers worth changing, so spell some of it out.
fn spell_out(script: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for l in script {
        match l.as_str() {
            "ceiling" | "jumpblink" => out.extend(expand(l)),
            "auto on" => out.push("auto on 3 9.5".into()),
            _ => out.push(l.clone()),
        }
    }
    out
}

fn main() {
    let (mut seconds, mut goal, mut ids, mut spell) = (20.0, 0.0, Vec::new(), false);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut num = || args.next().and_then(|v| v.parse::<f64>().ok()).expect("a number");
        match a.as_str() {
            "--seconds" => seconds = num(),
            "--goal" => goal = num(),
            "--spell-out" => spell = true,
            _ => ids.push(two_digits(&a)),
        }
    }
    for id in ids {
        let file = std::fs::read_dir("assets/levels")
            .expect("run this from the project folder")
            .filter_map(|f| Some(f.ok()?.path()))
            .find(|p| p.file_name().is_some_and(|n| id_of(&n.to_string_lossy()) == id))
            .expect("no such level");
        let text = std::fs::read_to_string(&file).expect("readable");
        let level = Arc::new(Level::parse(&id, &text).expect("a valid level"));
        let first = if spell { spell_out(&level.fast) } else { level.fast.clone() };
        let began = score(&level, &first, 6000.0);
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        // Each thread climbs on its own; now and then all carry on from the best.
        let best = std::sync::Mutex::new((began, first));
        std::thread::scope(|s| {
            for t in 0..spare() {
                let (best, level) = (&best, &level);
                s.spawn(move || {
                    let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (t as u64 + 1).wrapping_mul(0xD1B5_4A32_D192_ED03));
                    let mut mine = best.lock().unwrap().clone();
                    for round in 1.. {
                        if Instant::now() > until || mine.0 <= goal {
                            break;
                        }
                        let next = mutate(&mine.1, &mut rng, spell);
                        let limit = if mine.0 < 6000.0 { mine.0 + 1.0 } else { 6000.0 };
                        let got = score(level, &next, limit);
                        if got <= mine.0 {
                            mine = (got, next);
                        }
                        if round % 64 == 0 {
                            let mut b = best.lock().unwrap();
                            if mine.0 < b.0 {
                                *b = mine.clone();
                            } else if mine.0 > b.0 + if spell { 120.0 } else { 20.0 } || b.0 <= goal {
                                mine = b.clone();
                            }
                        }
                    }
                    let mut b = best.lock().unwrap();
                    if mine.0 < b.0 {
                        *b = mine;
                    }
                });
            }
        });
        let (got, script) = best.into_inner().unwrap();
        println!("# {id} {}: {began:.1} -> {got:.1}", level.name);
        println!("[fast]\n{}\n", script.join("\n"));
    }
}
