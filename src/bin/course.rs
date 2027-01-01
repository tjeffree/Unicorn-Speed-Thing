//! For making the courses of the carnival and the stars of the night sky: finds a line through one, sharpens it, and says
//! how hard it is.
//!
//! ```text
//! cargo run --release --bin course -- [--width N] [--seconds N] [--fresh] [--map FOLDER] [--save] [--story] FILE...
//! ```
//!
//! FILE is a `.lvl` file, or its name, such as c3 or s12. It is checked for mistakes first. If it has a
//! `[fast]` line that works, that is where it starts; else, or with `--fresh`, it hunts for one, carrying on
//! from up to `--width` situations at a time (900 if not said). Then it moves presses about for `--seconds` (20)
//! and prints
//!
//! - how long the line takes, what it does on the way, and how fast it gets;
//! - how a plainer line fares in unsteady hands, one that gives up a seventh of the time for far fewer presses:
//!   the share of runs that still finish when every press is off by about 8, 16 and 32 thousandths of a second,
//!   and how long they take. People who practise are at about 16.
//!
//! `--try` only plays the script that stands for how a level is meant to be played, and searches for nothing, so it is done
//! at once. The script is in `tests/sky/s12.txt` for s12, or else in the file. It says how that went, and how often it
//! still gets there in the hands of somebody who is about so many thousandths of a second early or late with everything,
//! but sees where they are. Without `--try` the search starts from that script if it works.
//!
//! `--story` tells what happens on the way and when, and which presses of the plainer line are the hardest: those that spoil
//! it if they are 30 thousandths of a second early or late.
//!
//! `--map` draws the course with the line on it, or with everywhere it got to if it found none. `--save` puts the line into the
//! file, and its times into the `times.json` beside it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use unicorn::game::map::draw;
use unicorn::sim::bot::{Bot, Style};
use unicorn::sim::hunt::{Found, bot_path, explore};
use unicorn::sim::level::{Level, id_of, two_digits};
use unicorn::sim::mods::Mods;
use unicorn::sim::review::{polish, shake, tidy};
use unicorn::sim::tape::Tape;
use unicorn::sim::{Outcome, PLAY_RATE, Sim};

const COURSES: &str = "assets/courses";
const STARS: &str = "assets/sky";
const LAKES: &str = "assets/water";
/// How far off a press has to work to count as an easy one, in ticks.
const EASY: i64 = 7;
/// The author's time, as a share of the best line found, which nobody but a machine will play; and what stands in for
/// the cautious bot's time, as a share of the author's. Gold comes to 11% over the author, silver to 42% and bronze to
/// 89%.
const AUTHOR: f64 = 1.06;
const SAFE: f64 = 1.35;
/// Where a level has a script of how it is meant to be played, that way without a mistake is worth gold, with this much to
/// spare. The best lines take the shortcuts, and those are for the author's medal.
const CLEAN: f64 = 1.03;
/// How far gold is from the author's time to the cautious one: see `Medals` in `src/game/save.rs`.
const GOLD: f64 = 0.3;

fn find(what: &str) -> PathBuf {
    let path = PathBuf::from(what);
    if path.exists() {
        return path;
    }
    let id = two_digits(what);
    let folder = match what.chars().next() {
        Some('s') => STARS,
        Some('w') => LAKES,
        _ => COURSES,
    };
    let files = std::fs::read_dir(folder).expect("run this from the project folder");
    let files = files.map(|f| f.unwrap().path());
    files.into_iter().find(|p| id_of(&p.file_name().unwrap().to_string_lossy()) == id).unwrap_or_else(|| panic!("there is no course {what}"))
}

/// What happens on the way, and the greatest speed.
fn tell(level: &Arc<Level>, tape: &Tape) -> (String, f64, i32, Vec<unicorn::sim::V2>) {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let (mut fastest, mut path): (f64, _) = (0.0, vec![]);
    let end = tape.play(level, 5, &Mods::default(), |s| {
        for e in &s.events {
            *seen.entry(format!("{e:?}").split([' ', '(']).next().unwrap().to_lowercase()).or_default() += 1;
        }
        fastest = fastest.max(s.player.body.vel.length()).max(s.player.launch_speed());
        if s.ticks.is_multiple_of(8) {
            path.push(s.player.body.pos);
        }
    });
    (seen.iter().map(|(k, n)| format!("{n} {k}")).collect::<Vec<_>>().join(", "), fastest, end.hp, path)
}

/// The script that stands for how a level is meant to be played, if there is one.
fn meant(level: &Level) -> Option<Vec<String>> {
    let lines = |t: &str| t.lines().map(|l| l.split('#').next().unwrap().trim().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>();
    let folder = if level.is_lake() { "water" } else { "sky" };
    let script = std::fs::read_to_string(format!("tests/{folder}/{}.txt", level.id)).map(|t| lines(&t)).ok();
    script.or_else(|| (!level.fast.is_empty() && !level.fast[0].starts_with("tape ")).then(|| level.fast.clone()))
}

/// Has somebody play that script.
fn act(level: &Arc<Level>, script: &[String], hands: Option<(u32, f64)>, mut look: impl FnMut(&Sim)) -> (Sim, Tape, Bot) {
    let mut bot = Bot::scripted(script.iter().map(String::as_str));
    if let Some((seed, seconds)) = hands {
        bot = bot.unsteady(seed, seconds);
    }
    let (mut sim, mut tape) = (Sim::new(level.clone(), PLAY_RATE, 5, Mods::default()), Tape::default());
    while sim.outcome == Outcome::Playing && sim.ticks < PLAY_RATE.hz() * 60 {
        let c = bot.play();
        tape.note(&c);
        sim.step(&c);
        bot.watch(&sim);
        look(&sim);
        // Nothing more is coming, and it is going nowhere.
        if bot.is_over() && sim.player.body.vel == unicorn::sim::V2::ZERO && sim.player.loaded().is_none() {
            break;
        }
    }
    (sim, tape, bot)
}

/// Plays the script, tells how it went, and how it goes for others.
fn rehearse(level: &Arc<Level>, script: &[String]) -> Vec<unicorn::sim::V2> {
    let mut path = Vec::new();
    let (end, tape, bot) = act(level, script, None, |s| path.extend((s.ticks % 8 == 0).then_some(s.player.body.pos)));
    let at = end.player.body.pos / 64.0;
    let secs = end.ticks as f64 / PLAY_RATE.hz() as f64;
    println!("   the script: {:?} after {secs:.2} s at {:.1},{:.1} with {} health, {}", end.outcome, at.x, at.y, end.hp, bot.progress());
    timeline(level, &tape);
    if end.outcome == Outcome::Finished {
        let tries: Vec<u32> = (1..=300).collect();
        let shares = [12.0, 20.0, 30.0].map(|ms| {
            let ends = unicorn::threads::parallel(&tries, unicorn::threads::spare(), |_, seed| {
                let end = act(level, script, Some((*seed, ms / 1000.0)), |_| ()).0;
                (end.outcome == Outcome::Finished).then_some(end.hp)
            });
            let done = ends.iter().flatten().count();
            let hurt = ends.iter().flatten().filter(|hp| **hp < 5).count();
            format!("{ms} ms: {}%{}", done / 3, if hurt > 0 { format!(" ({} of them hurt)", hurt) } else { String::new() })
        });
        println!("   steady hands: {}", shares.join(", "));
        let mut stops: BTreeMap<(i32, i32), usize> = BTreeMap::new();
        for seed in &tries {
            let end = act(level, script, Some((*seed, 0.020)), |_| ()).0;
            if end.outcome != Outcome::Finished {
                let p = end.player.body.pos / 640.0;
                *stops.entry((p.x as i32 * 10, p.y as i32 * 10)).or_default() += 1;
            }
        }
        let mut stops: Vec<_> = stops.into_iter().collect();
        stops.sort_by_key(|s| std::cmp::Reverse(s.1));
        if !stops.is_empty() {
            let all: Vec<String> = stops.iter().take(6).map(|((x, y), n)| format!("{n} near {x},{y}")).collect();
            println!("   of 300 at 20 ms, those who did not make it ended up: {}", all.join(", "));
        }
    }
    path
}

/// The same as a timeline: every event that matters, and where it was.
fn timeline(level: &Arc<Level>, tape: &Tape) {
    let mut line = String::new();
    tape.play(level, 5, &Mods::default(), |s| {
        for e in &s.events {
            let word = format!("{e:?}").split([' ', '(']).next().unwrap().to_lowercase();
            if matches!(word.as_str(), "pickup" | "hop") {
                continue;
            }
            let (at, v) = (s.player.body.pos / 64.0, s.player.body.vel);
            line += &format!("{:.2} {word} @{:.0},{:.0} v{:.0},{:.0} | ", s.ticks as f64 / PLAY_RATE.hz() as f64, at.x, at.y, v.x, v.y);
        }
    });
    println!("   {}", line.trim_end_matches(" | "));
}

/// Moves every change of what is held a little by itself, and says which of them spoil the run.
fn hardest(level: &Arc<Level>, tape: &Tape) {
    let keys = tape.changes().to_vec();
    let settled = tape.to_text().starts_with('~');
    let mut bad = Vec::new();
    for i in 0..keys.len() {
        let works = |by: i64| {
            let mut k = keys.clone();
            let (from, to) = (if i > 0 { k[i - 1].0 as i64 } else { 0 }, k.get(i + 1).map_or(tape.ticks() as i64 - 1, |n| n.0 as i64));
            k[i].0 = (k[i].0 as i64 + by).clamp(from, to) as u32;
            // Some time to spare, for somebody who is a little late.
            let t = Tape::from_changes(k, tape.ticks() + PLAY_RATE.hz(), settled);
            t.is_some_and(|t| t.play(level, 5, &Mods::default(), |_| ()).outcome == Outcome::Finished)
        };
        let (mut early, mut late) = (0, 0);
        while early < EASY && works(-early - 1) {
            early += 1;
        }
        while late < EASY && works(late + 1) {
            late += 1;
        }
        if early < EASY || late < EASY {
            bad.push((early + late, keys[i].0, early, late));
        }
    }
    bad.sort();
    let ms = |t: i64| t * 1000 / PLAY_RATE.hz() as i64;
    let all: Vec<String> = bad.iter().take(12).map(|(_, at, e, l)| format!("{:.2} s (-{} +{} ms)", *at as f64 / PLAY_RATE.hz() as f64, ms(*e), ms(*l))).collect();
    println!("   {} of {} changes are tight{}{}", bad.len(), keys.len(), if all.is_empty() { "" } else { ": " }, all.join(", "));
}

fn save(file: &Path, text: &str, id: &str, tape: &Tape, meant: Option<f64>) {
    let (course, _) = text.split_once("[fast]").unwrap_or((text, ""));
    std::fs::write(file, format!("{}\n\n[fast]\ntape {}\n", course.trim_end(), tape.to_text())).unwrap();
    let folder = file.parent().unwrap();
    let times = folder.join("times.json");
    // Several of these may be at work at once, and each has to read what the last one wrote.
    let lock = folder.join("times.lock");
    let mut waited = 0;
    while std::fs::OpenOptions::new().write(true).create_new(true).open(&lock).is_err() && waited < 500 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        waited += 1;
    }
    let mut all: BTreeMap<String, BTreeMap<String, u32>> =
        std::fs::read_to_string(&times).ok().map_or_else(BTreeMap::new, |t| serde_json::from_str(&t).expect("times.json should be readable"));
    let fast = (tape.ticks() as f64 / PLAY_RATE.0 as f64 * AUTHOR).ceil();
    let clean = meant.map_or(0.0, |ticks| fast + (ticks * CLEAN - fast) / GOLD);
    all.insert(id.into(), BTreeMap::from([("fast".into(), fast as u32), ("safe".into(), (fast * SAFE).max(clean) as u32)]));
    std::fs::write(&times, serde_json::to_string_pretty(&all).unwrap() + "\n").unwrap();
    let _ = std::fs::remove_file(&lock);
}

fn main() {
    let (mut width, mut seconds, mut fresh, mut map, mut keep, mut files) = (900, 20.0, false, None::<PathBuf>, false, Vec::new());
    let (mut story, mut only_try) = (false, false);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut number = || args.next().and_then(|v| v.parse::<f64>().ok()).expect("a number");
        match a.as_str() {
            "--width" => width = number() as usize,
            "--seconds" => seconds = number(),
            "--fresh" => fresh = true,
            "--save" => keep = true,
            "--story" => story = true,
            "--try" => only_try = true,
            "--map" => map = args.next().map(PathBuf::from),
            _ => files.push(find(&a)),
        }
    }
    let none = Mods::default();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let id = id_of(&file.file_name().unwrap().to_string_lossy()).to_string();
        let level = match Level::parse(&id, &text) {
            Ok(l) => Arc::new(l),
            Err(e) => {
                println!("{id}: {e}");
                continue;
            }
        };
        println!("{id} {}", level.name);
        level.problems().iter().filter(|p| !p.contains("fast line")).for_each(|p| println!("   mistake: {p}"));
        let script = meant(&level);
        if only_try {
            match &script {
                Some(s) => {
                    let path = rehearse(&level, s);
                    if let Some(folder) = &map {
                        std::fs::create_dir_all(folder).unwrap();
                        let _ = draw(&level, &[], &[(&path, [225, 20, 30])], &folder.join(format!("{id}.png")));
                    }
                }
                None => println!("   there is no script to try"),
            }
            continue;
        }
        let try_it = !fresh && !level.fast.is_empty();
        let had = if try_it { bot_path(&level, &none, Style::Fast) } else { None };
        let acted = script.filter(|_| !fresh).map(|s| act(&level, &s, None, |_| ())).filter(|a| a.0.outcome == Outcome::Finished);
        let clean = acted.as_ref().map(|a| a.0.ticks as f64 / PLAY_RATE.0 as f64);
        let acted = acted.map(|a| Found { ticks: a.0.ticks as f64 / PLAY_RATE.0 as f64, path: Vec::new(), tape: a.1 });
        let had = had.into_iter().chain(acted).min_by(|a, b| a.ticks.total_cmp(&b.ticks)).map(|f| f.tape);
        if try_it && had.is_none() {
            println!("   the line in the file no longer gets there, so this is a new one, and may be slower");
        }
        let mut spots = Vec::new();
        let line = had.or_else(|| {
            // Wider and wider, because the first try is usually enough.
            [width / 4, width, width * 3].into_iter().find_map(|w| {
                let (found, reached) = explore(&level, &none, true, 3600.0, w);
                spots = reached;
                found.map(|f| f.tape)
            })
        });
        let Some(line) = line else {
            let far = |v: fn(&unicorn::sim::V2) -> f64| spots.iter().map(v).fold(f64::MIN, f64::max) / 64.0;
            println!("   no way to the goal was found; it got as far right as {:.0} and as high as {:.0}", far(|p| p.x), -far(|p| -p.y));
            if let Some(folder) = &map {
                let _ = draw(&level, &spots, &[], &folder.join(format!("{id}.png")));
            }
            continue;
        };
        // Most of the polish goes on what is left once the pointless presses are gone.
        // On the water nobody has to be hurt to be quick, so there a hurt spoils a line.
        let hearts = if level.is_lake() { 1 } else { 5 };
        let line = tidy(&level, hearts, &none, &line, 12);
        let line = polish(&level, hearts, &none, &line, seconds);
        let line = tidy(&level, hearts, &none, &line, 1);
        let (does, fastest, hp, path) = tell(&level, &line);
        let secs = |t: u32| t as f64 / PLAY_RATE.hz() as f64;
        println!("   {:.2} s, {} presses, health {hp} of 5, fastest {fastest:.0}: {does}", secs(line.ticks()), line.presses());
        // People do not press as much as the best line does, so how hard it is shows better in a plainer one.
        let plain = tidy(&level, 5, &none, &line, line.ticks() / 7);
        let hands: Vec<String> = [8.0, 16.0, 32.0].iter().map(|ms| {
            let (share, ticks) = shake(&level, 5, &none, &plain, *ms, 400);
            format!("{ms} ms: {:.0}% in {:.1} s", share * 100.0, secs(ticks))
        }).collect();
        println!("   a plain line: {:.2} s, {} presses; still finishing when off by about {}", secs(plain.ticks()), plain.presses(), hands.join(", "));
        if story {
            timeline(&level, &plain);
            hardest(&level, &plain);
        }
        if let Some(folder) = &map {
            std::fs::create_dir_all(folder).unwrap();
            if let Err(e) = draw(&level, &[], &[(&path, [225, 20, 30])], &folder.join(format!("{id}.png"))) {
                eprintln!("{e}");
            }
        }
        if keep {
            save(&file, &text, &id, &line, clean);
        }
    }
}
