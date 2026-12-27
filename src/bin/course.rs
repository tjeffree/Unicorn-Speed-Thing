//! For making the carnival's courses: finds a line through one, sharpens it, and says how hard it is.
//!
//! ```text
//! cargo run --release --bin course -- [--width N] [--seconds N] [--fresh] [--map FOLDER] [--save] FILE...
//! ```
//!
//! FILE is a `.lvl` file, or a course's name, such as c3. It is checked for mistakes first. If it has a
//! `[fast]` line that works, that is where it starts; else, or with `--fresh`, it hunts for one, carrying on
//! from up to `--width` situations at a time (900 if not said). Then it moves presses about for `--seconds` (20)
//! and prints
//!
//! - how long the line takes, what it does on the way, and how fast it gets;
//! - how a plainer line fares in unsteady hands, one that gives up a seventh of the time for far fewer presses:
//!   the share of runs that still finish when every press is off by about 8, 16 and 32 thousandths of a second,
//!   and how long they take. People who practise are at about 16.
//!
//! `--map` draws the course with the line on it, or with everywhere it got to if it found none. `--save` puts the line into the file, and its times into
//! `assets/courses/times.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use unicorn::game::map::draw;
use unicorn::sim::bot::Style;
use unicorn::sim::hunt::{bot_path, explore};
use unicorn::sim::level::{Level, id_of, two_digits};
use unicorn::sim::mods::Mods;
use unicorn::sim::review::{polish, shake, tidy};
use unicorn::sim::tape::Tape;
use unicorn::sim::PLAY_RATE;

const COURSES: &str = "assets/courses";
/// The author's time, as a share of the best line found, which nobody but a machine will play; and what stands in for
/// the cautious bot's time, as a share of the author's. Gold comes to 11% over the author, silver to 42% and bronze to
/// 89%.
const AUTHOR: f64 = 1.06;
const SAFE: f64 = 1.35;

fn find(what: &str) -> PathBuf {
    let path = PathBuf::from(what);
    if path.exists() {
        return path;
    }
    let id = two_digits(what);
    let files = std::fs::read_dir(COURSES).expect("run this from the project folder");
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

fn save(file: &Path, text: &str, id: &str, tape: &Tape) {
    let (course, _) = text.split_once("[fast]").unwrap_or((text, ""));
    std::fs::write(file, format!("{}\n\n[fast]\ntape {}\n", course.trim_end(), tape.to_text())).unwrap();
    let times = Path::new(COURSES).join("times.json");
    let mut all: BTreeMap<String, BTreeMap<String, u32>> =
        std::fs::read_to_string(&times).ok().map_or_else(BTreeMap::new, |t| serde_json::from_str(&t).expect("times.json should be readable"));
    let fast = (tape.ticks() as f64 / PLAY_RATE.0 as f64 * AUTHOR).ceil();
    all.insert(id.into(), BTreeMap::from([("fast".into(), fast as u32), ("safe".into(), (fast * SAFE) as u32)]));
    std::fs::write(&times, serde_json::to_string_pretty(&all).unwrap() + "\n").unwrap();
}

fn main() {
    let (mut width, mut seconds, mut fresh, mut map, mut keep, mut files) = (900, 20.0, false, None::<PathBuf>, false, Vec::new());
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut number = || args.next().and_then(|v| v.parse::<f64>().ok()).expect("a number");
        match a.as_str() {
            "--width" => width = number() as usize,
            "--seconds" => seconds = number(),
            "--fresh" => fresh = true,
            "--save" => keep = true,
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
        let try_it = !fresh && !level.fast.is_empty();
        let had = if try_it { bot_path(&level, &none, Style::Fast).map(|f| f.tape) } else { None };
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
        let line = tidy(&level, 5, &none, &line, 12);
        let line = polish(&level, 5, &none, &line, seconds);
        let line = tidy(&level, 5, &none, &line, 1);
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
        if let Some(folder) = &map {
            std::fs::create_dir_all(folder).unwrap();
            if let Err(e) = draw(&level, &[], &[(&path, [225, 20, 30])], &folder.join(format!("{id}.png"))) {
                eprintln!("{e}");
            }
        }
        if keep {
            save(&file, &text, &id, &line);
        }
    }
}
