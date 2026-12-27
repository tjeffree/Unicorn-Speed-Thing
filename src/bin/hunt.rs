//! Hunts for shortcuts nobody planned.
//!
//! ```text
//! cargo run --release --bin hunt -- [--width N] [--gifts 0110] [--out FOLDER] [LEVEL...]
//! ```
//!
//! Tries every combination of moves from every situation it can reach, always carrying on from the
//! earliest, and reports the first way it finds to the goal. It does this twice:
//!
//! - with every move, against the author's time. It plays better than people do, so 85% is normal.
//!   Much less means a route that skips the level.
//! - without launches, just running, jumping and blinking, against the time for gold. Any route at
//!   all means a skip anybody can do.
//!
//! `--gifts` hunts with those story gifts: 0 or 1 for each scene, in order. Levels before a gift is
//! given do without it.
//!
//! Lines marked `CHEESE?` want a look. Skips are fine when they are the level played well.
//!
//! `--tape` prints the best route as a `[fast]` line that can be put into the level.
//!
//! `--prove FILE` does something else: for every level and every set of gifts that can reach it, if no
//! bot can finish, it hunts for a way and keeps a recording. The tests play those back. An `e` after the
//! gifts is for the easiest difficulty, where the levels are kinder and a recording may not come out the same.
//!
//! With `--out` it also draws a map of each level: blue is the cautious bot, green the fast line,
//! red the best with every move, orange the best without launches.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use unicorn::game::app::TRIAL_HP;
use unicorn::game::map::draw;
use unicorn::game::story::{EASY_HP, Story};
use unicorn::sim::bot::Style;
use unicorn::sim::hunt::{Found, bot_path, hunt};
use unicorn::sim::level::{Level, id_of, two_digits};
use unicorn::sim::tape::Tape;
use unicorn::sim::{Outcome, V2};

/// Finds a way through for every unicorn the bots cannot help, and writes them all down.
fn prove(levels: &[Arc<Level>], story: &Story, ids: &[String], width: usize, file: &std::path::Path) {
    let old = std::fs::read_to_string(file).unwrap_or_default();
    let mut told = 0;
    let mut lines = Vec::new();
    for level in levels {
        told += story.before(&level.id).is_some() as u32;
        for (n, hp) in (0..1u32 << told).flat_map(|n| [(n, TRIAL_HP), (n, EASY_HP)]) {
            let gifts: Vec<usize> = (0..told).map(|i| (n >> i & 1) as usize).collect();
            let name: String = gifts.iter().map(|g| g.to_string()).collect();
            let key = format!("{} {name}{} ", level.id, if hp == EASY_HP { "e" } else { "" });
            let mods = story.rules(hp, &gifts);
            let kept = old.lines().find(|l| l.starts_with(&key));
            if !ids.is_empty() && !ids.contains(&level.id) {
                lines.extend(kept.map(String::from));
                continue;
            }
            let looks = [Style::Safe(32.0), Style::Safe(16.0), Style::Safe(48.0), Style::Fast];
            if looks.iter().any(|s| bot_path(level, &mods, *s).is_some()) {
                continue;
            }
            let works = |t: &str| Tape::from_text(t).is_some_and(|t| t.play(level, 5, &mods, |_| ()).outcome == Outcome::Finished);
            // On the easiest difficulty the usual recording may do as well.
            let usual = format!("{} {name} ", level.id);
            let same = lines.iter().find_map(|l: &String| l.strip_prefix(&usual));
            if let Some(t) = kept.map(|l| &l[key.len()..]).into_iter().chain(same).find(|t| works(t)) {
                lines.push(format!("{key}{t}"));
                continue;
            }
            // Wider and wider, because the first try is usually enough.
            let found = [width / 6, width / 2, width * 2].into_iter().find_map(|w| hunt(level, &mods, true, 3600.0, w.max(60)));
            match found {
                Some(f) => {
                    println!("{key}{:.1} s", f.ticks / 60.0);
                    lines.push(format!("{key}{}", f.tape.to_text()));
                    // Kept as it goes, so stopping loses nothing.
                    let rest = old.lines().filter(|l| !lines.iter().any(|m| m.split(' ').take(2).eq(l.split(' ').take(2))));
                    let text: String = lines.iter().map(String::as_str).chain(rest).map(|l| format!("{l}\n")).collect();
                    std::fs::write(file, text).expect("somewhere to write");
                }
                None => println!("{key}NO WAY FOUND"),
            }
        }
    }
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    std::fs::write(file, text).expect("somewhere to write");
    println!("{} recordings", lines.len());
}

fn path(way: &Option<Found>) -> &[V2] {
    way.as_ref().map_or(&[], |f| &f.path)
}

fn main() {
    let (mut width, mut gifts, mut out, mut ids) = (900, Vec::new(), None::<PathBuf>, Vec::new());
    let mut proofs = None;
    let mut show_tape = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--width" => width = args.next().and_then(|v| v.parse().ok()).expect("a number"),
            "--gifts" => gifts = args.next().unwrap_or_default().bytes().map(|b| (b == b'1') as usize).collect(),
            "--tape" => show_tape = true,
            "--prove" => proofs = args.next().map(PathBuf::from),
            "--out" => out = args.next().map(PathBuf::from),
            _ => ids.push(two_digits(&a)),
        }
    }
    let story = Story::parse(&std::fs::read_to_string("assets/story.json").expect("run this from the project folder")).unwrap();
    let times: HashMap<String, HashMap<String, f64>> =
        serde_json::from_str(&std::fs::read_to_string("assets/levels/times.json").unwrap()).unwrap();
    let mut files: Vec<PathBuf> = std::fs::read_dir("assets/levels").unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    files.retain(|f| f.extension().is_some_and(|e| e == "lvl"));
    let read = |f: &PathBuf| {
        let id = id_of(f.file_name().unwrap().to_str().unwrap());
        Arc::new(Level::parse(id, &std::fs::read_to_string(f).unwrap()).unwrap())
    };
    if let Some(file) = proofs {
        return prove(&files.iter().map(read).collect::<Vec<_>>(), &story, &ids, width, &file);
    }
    let mut told = 0;
    println!("level                    author   best   %    |   gold  no launches  %     (60ths of a second)");
    for file in &files {
        let level = read(file);
        let id = level.id.as_str();
        told += story.before(id).is_some() as usize;
        let mods = story.mods(&gifts[..told.min(gifts.len())]);
        if !ids.is_empty() && !ids.iter().any(|i| i == id) {
            continue;
        }
        let safe = bot_path(&level, &mods, Style::Safe(32.0));
        let fast = bot_path(&level, &mods, Style::Fast);
        let author = times[id]["fast"];
        let gold = author + 0.3 * (times[id]["safe"] - author);
        let any = hunt(&level, &mods, true, author, width);
        let plain = hunt(&level, &mods, false, gold, width);
        let cheese = any.as_ref().is_some_and(|f| f.ticks < author * 0.75) || plain.is_some();
        let show = |f: &Option<Found>, of: f64| f.as_ref().map_or("     -    -".into(), |f| format!("{:6.0} {:3.0}%", f.ticks, f.ticks / of * 100.0));
        let mark = if cheese { "  CHEESE?" } else { "" };
        println!("{id} {:20} {author:6.0} {} | {gold:6.0}   {}{mark}", level.name, show(&any, author), show(&plain, gold));
        if let Some(f) = any.as_ref().filter(|_| show_tape) {
            println!("[fast]\ntape {}", f.tape.to_text());
        }
        if let Some(folder) = &out {
            std::fs::create_dir_all(folder).unwrap();
            let routes = [(path(&safe), [40, 90, 230]), (path(&fast), [20, 160, 60]), (path(&plain), [240, 140, 20]), (path(&any), [225, 20, 30])];
            if let Err(e) = draw(&level, &[], &routes, &folder.join(format!("{id}.png"))) {
                eprintln!("{e}");
            }
        }
    }
}
