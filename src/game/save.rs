//! What is kept between games: settings, personal bests and the runs that set them, and whole runs,
//! finished or not. And medals, which are fixed.

use crate::engine::canvas::Colour;
use crate::engine::gfx::VSync;
use crate::engine::input::Bindings;
use crate::sim::level::Level;
use crate::sim::mods::Mods;
use crate::sim::tape::Tape;
use crate::sim::{Outcome, PLAY_RATE, RULES};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Frame rate limits on offer; 0 is none.
pub const CAPS: [u32; 9] = [0, 60, 120, 144, 165, 240, 360, 500, 1000];

/// How much of the ground watches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Audience {
    Full,
    Few,
    Off,
}

/// Who to race in time trials.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rival {
    Best,
    Author,
    Nobody,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub fullscreen: bool,
    pub vsync: VSync,
    pub frame_cap: u32,
    pub show_fps: bool,
    /// Time slows as the goal is touched.
    pub slow_finish: bool,
    pub audience: Audience,
    pub ghost: Rival,
    pub sfx: f32,
    pub music: f32,
    pub bindings: Bindings,
    /// Whose name goes on the levels they make.
    pub maker: String,
    /// Whether to ask for a newer version as the game starts.
    pub updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fullscreen: true,
            vsync: VSync::Fast,
            // Past this there is nothing left to gain but heat.
            frame_cap: 1000,
            show_fps: false,
            slow_finish: true,
            audience: Audience::Full,
            ghost: Rival::Best,
            sfx: 1.0,
            music: 1.0,
            bindings: Bindings::default(),
            maker: String::new(),
            updates: true,
        }
    }
}

/// Personal bests in time trials, in game ticks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Records {
    /// Ticks a second when these were set, so they still make sense if it ever changes.
    rate: u32,
    best: BTreeMap<String, u32>,
}

impl Default for Records {
    fn default() -> Self {
        Self { rate: PLAY_RATE.hz(), best: BTreeMap::new() }
    }
}

impl Records {
    pub fn best(&self, level: &str) -> Option<u32> {
        self.best.get(level).copied()
    }

    /// How many of these levels have been finished.
    pub fn finished(&self, levels: &[Arc<Level>]) -> usize {
        levels.iter().filter(|l| self.best(&l.id).is_some()).count()
    }

    /// Keeps the time if it is the best yet, and says whether it was.
    pub fn submit(&mut self, level: &str, ticks: u32) -> bool {
        let better = ticks > 0 && self.best(level).is_none_or(|b| ticks < b);
        if better {
            self.best.insert(level.into(), ticks);
        }
        better
    }

    fn at_todays_rate(mut self) -> Self {
        let now = PLAY_RATE.hz();
        if self.rate != now && self.rate > 0 {
            for t in self.best.values_mut() {
                *t = (*t as u64 * now as u64).div_ceil(self.rate as u64) as u32;
            }
            self.rate = now;
        }
        self
    }
}

/// A recording, and what it was recorded on. If the level or the rules have changed since, it may come
/// out differently, so then it only counts if it still ends on the very same tick.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    mark: u64,
    rules: u32,
    tape: String,
}

impl Kept {
    pub fn new(level: &Level, tape: &Tape) -> Self {
        Self { mark: level.mark, rules: tape.rules, tape: tape.to_text() }
    }

    /// The recording, if it is still true: a finish in this many ticks.
    pub fn finish(&self, level: &Arc<Level>, hp: i32, mods: &Mods, ticks: u32) -> Option<Tape> {
        let tape = Tape::from_text(&self.tape)?.by_rules(self.rules);
        if self.mark == level.mark && self.rules == RULES {
            return Some(tape);
        }
        let end = tape.play(level, hp, mods, |_| ());
        (end.outcome == Outcome::Finished && end.ticks == ticks).then_some(tape)
    }

    /// The recording of an attempt that failed, which is only for show.
    pub fn failure(&self, level: &Level) -> Option<Tape> {
        (self.mark == level.mark && self.rules == RULES).then(|| Tape::from_text(&self.tape)).flatten()
    }
}

/// The run behind each personal best, by level.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Ghosts(BTreeMap<String, Kept>);

impl Ghosts {
    /// The run behind the best time on a level. Whether it is still true takes [`Kept::finish`].
    pub fn kept(&self, level: &Level) -> Option<&Kept> {
        self.0.get(&level.id)
    }

    pub fn keep(&mut self, level: &Level, tape: &Tape) {
        self.0.insert(level.id.clone(), Kept::new(level, tape));
    }
}

/// What of the game's own a run is through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Which {
    #[default]
    Story,
    /// The carnival's whole show.
    Show,
    /// The whole night sky.
    Sky,
    /// The whole chapter on water.
    Lake,
}

impl Which {
    /// All of them, in the order their levels are in the game's list.
    pub const ALL: [Self; 4] = [Self::Story, Self::Show, Self::Sky, Self::Lake];

    /// Where its levels are, and the times to beat on them.
    pub fn folder(self) -> &'static str {
        match self {
            Self::Story => "levels/",
            Self::Show => "courses/",
            Self::Sky => "sky/",
            Self::Lake => "water/",
        }
    }
}

/// A finished run of the story, or of everything in one of the chapters besides it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Done {
    pub hp: i32,
    pub ticks: u64,
    /// The gift taken at each story screen.
    pub gifts: Vec<usize>,
    /// Every level, and everything it took.
    pub splits: Vec<(String, u64)>,
}

/// One level of a run that is not finished yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Leg {
    pub level: String,
    pub split: u32,
    pub ticks: u64,
    pub tries: u32,
    pub run: Kept,
    pub failed: Vec<Kept>,
}

/// A run to go back to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Open {
    pub hp: i32,
    pub gifts: Vec<usize>,
    pub legs: Vec<Leg>,
}

/// A run through a group of the player's own levels, put aside, and the files of the levels it has been through.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Aside {
    pub files: Vec<String>,
    pub run: Open,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Runs {
    /// The story, put aside.
    pub open: Option<Open>,
    /// The same for the carnival's whole show.
    pub show: Option<Open>,
    /// And for the night sky.
    pub sky: Option<Open>,
    /// And for the chapter on water.
    pub lake: Option<Open>,
    pub done: Vec<Done>,
    /// Runs through groups of the player's own levels, and the best through each. They are no business of the story's, so
    /// they are not among the others.
    pub groups: Vec<Aside>,
    pub groups_done: Vec<Done>,
}

impl Runs {
    /// The place for a run that is put aside.
    pub fn aside(&mut self, which: Which) -> &mut Option<Open> {
        match which {
            Which::Story => &mut self.open,
            Which::Show => &mut self.show,
            Which::Sky => &mut self.sky,
            Which::Lake => &mut self.lake,
        }
    }

    /// The quickest finished run through these levels with this much health. It goes by how many there are and by the first
    /// one, for some may have got another name or place since.
    pub fn best(&self, hp: i32, levels: &[Arc<Level>]) -> Option<&Done> {
        let these = |d: &&Done| d.splits.len() == levels.len() && d.splits.first().zip(levels.first()).is_some_and(|(s, l)| s.0 == l.id);
        self.done.iter().filter(|d| d.hp == hp).filter(these).min_by_key(|d| d.ticks)
    }
}

/// The folder saves live in, or nowhere, for runs that must not touch them.
pub struct Shelf(Option<PathBuf>);

impl Shelf {
    pub fn nowhere() -> Self {
        Self(None)
    }

    pub fn at(folder: PathBuf) -> Self {
        Self(Some(folder))
    }

    pub fn open() -> Self {
        let base = std::env::var_os("UNICORN_SAVES").map(PathBuf::from).or_else(|| {
            let home = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_DATA_HOME"));
            Some(PathBuf::from(home?).join("Unicorn Speed Thing"))
        });
        if let Some(b) = &base
            && let Err(e) = std::fs::create_dir_all(b)
        {
            log::warn!("nothing will be saved: {}: {e}", b.display());
            return Self(None);
        }
        Self(base)
    }

    /// A folder of its own beside the saves, made if it is not there yet.
    pub fn folder(&self, name: &str) -> Option<PathBuf> {
        let path = self.0.as_ref()?.join(name);
        if let Err(e) = std::fs::create_dir_all(&path) {
            log::warn!("nothing will be saved in {}: {e}", path.display());
            return None;
        }
        Some(path)
    }

    fn load<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        let Some(path) = self.0.as_ref().map(|f| f.join(name)) else { return T::default() };
        let Ok(text) = std::fs::read_to_string(&path) else { return T::default() };
        serde_json::from_str(&text).unwrap_or_else(|e| {
            // Keep the unreadable file, so a later save cannot silently wipe someone's records.
            let kept = path.with_extension("json.bad");
            let _ = std::fs::copy(&path, &kept);
            log::warn!("{} could not be read ({e}); a copy is in {}", path.display(), kept.display());
            T::default()
        })
    }

    fn save<T: Serialize>(&self, name: &str, what: &T) {
        let Some(folder) = &self.0 else { return };
        let (path, half) = (folder.join(name), folder.join(format!("{name}.new")));
        let text = serde_json::to_string_pretty(what).expect("saves are plain data");
        // Written beside and then swapped in, so a crash cannot leave half a file.
        if let Err(e) = std::fs::write(&half, text).and_then(|()| std::fs::rename(&half, &path)) {
            log::warn!("could not save {}: {e}", path.display());
        }
    }

    pub fn settings(&self) -> Settings {
        let mut s: Settings = self.load("settings.json");
        s.bindings.complete();
        s
    }

    pub fn records(&self) -> Records {
        self.load::<Records>("records.json").at_todays_rate()
    }

    pub fn ghosts(&self) -> Ghosts {
        self.load("ghosts.json")
    }

    pub fn keep_ghosts(&self, g: &Ghosts) {
        self.save("ghosts.json", g);
    }

    pub fn runs(&self) -> Runs {
        self.load("runs.json")
    }

    pub fn keep_runs(&self, r: &Runs) {
        self.save("runs.json", r);
    }

    pub fn keep_settings(&self, s: &Settings) {
        self.save("settings.json", s);
    }

    pub fn keep_records(&self, r: &Records) {
        self.save("records.json", r);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Medal {
    Bronze,
    Silver,
    Gold,
    Author,
}

impl Medal {
    pub const ALL: [Medal; 4] = [Medal::Bronze, Medal::Silver, Medal::Gold, Medal::Author];

    pub fn name(self) -> &'static str {
        match self {
            Medal::Bronze => "Bronze",
            Medal::Silver => "Silver",
            Medal::Gold => "Gold",
            Medal::Author => "Author",
        }
    }

    pub fn colour(medal: Option<Medal>) -> Colour {
        Colour::hex(match medal {
            Some(Medal::Bronze) => 0xCD8B52,
            Some(Medal::Silver) => 0xD5DCE6,
            Some(Medal::Gold) => 0xFFD24A,
            Some(Medal::Author) => 0x6BE8C8,
            None => 0xC9B79C,
        })
    }
}

/// Times to beat for one level, in game ticks: bronze, silver, gold, author.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Medals([u32; 4]);

/// How long the bots took, in 60ths of a second.
#[derive(Debug, Clone, Copy, Deserialize)]
struct Measured {
    safe: f64,
    fast: f64,
}

impl Medals {
    fn new(m: Measured) -> Self {
        // Rounded up to a tenth of a second.
        let tenth = |t: f64| (t.round() / 6.0).ceil() * 6.0;
        let times = [tenth(m.safe * 1.4), tenth(m.safe * 1.05), tenth(m.fast + 0.3 * (m.safe - m.fast)), m.fast];
        Self(times.map(|t| t as u32 * PLAY_RATE.0))
    }

    pub fn all(times: &str) -> Result<BTreeMap<String, Medals>, String> {
        let m: BTreeMap<String, Measured> = serde_json::from_str(times).map_err(|e| format!("times.json: {e}"))?;
        Ok(m.into_iter().map(|(k, v)| (k, Self::new(v))).collect())
    }

    /// For a level somebody has made, from the best run that came with it.
    pub fn against(author: u32) -> Self {
        let tenth = |share: f64| (author as f64 * share / 24.0).ceil() as u32 * 24;
        Self([tenth(1.8), tenth(1.35), tenth(1.12), author])
    }

    pub fn time(&self, m: Medal) -> u32 {
        self.0[m as usize]
    }

    pub fn won(&self, ticks: u32) -> Option<Medal> {
        Medal::ALL.into_iter().rev().find(|m| ticks <= self.time(*m))
    }

    /// The next medal above this time, or none once the author's is beaten.
    pub fn next(&self, best: Option<u32>) -> Option<Medal> {
        Medal::ALL.into_iter().find(|m| best.is_none_or(|b| b > self.time(*m)))
    }
}

/// Ticks as m:ss.mmm.
pub fn clock(ticks: u32) -> String {
    let ms = (ticks as u64 * 1000 + PLAY_RATE.hz() as u64 / 2) / PLAY_RATE.hz() as u64;
    format!("{}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

/// Ticks as mm:ss.cc, with hours when there are any.
pub fn long_clock(ticks: u64) -> String {
    let cs = ticks * 100 / PLAY_RATE.hz() as u64;
    let (h, m, s, c) = (cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100);
    if h > 0 { format!("{h}:{m:02}:{s:02}.{c:02}") } else { format!("{m:02}:{s:02}.{c:02}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medals_are_the_originals() {
        // Level 01 in the original's manifest, in 60ths: 2118, 1584, 1044, 837.
        let m = Medals::new(Measured { safe: 1509.0, fast: 837.0 });
        assert_eq!(m.0.map(|t| t / PLAY_RATE.0), [2118, 1584, 1044, 837]);
        assert_eq!(m.won(837 * 4), Some(Medal::Author));
        assert_eq!(m.won(837 * 4 + 1), Some(Medal::Gold));
        assert_eq!(m.won(2118 * 4 + 1), None);
        assert_eq!(m.next(None), Some(Medal::Bronze));
        assert_eq!(m.next(Some(1584 * 4)), Some(Medal::Gold));
        assert_eq!(m.next(Some(1)), None);
    }

    #[test]
    fn times_read_well() {
        assert_eq!(clock(0), "0:00.000");
        assert_eq!(clock(1), "0:00.004");
        assert_eq!(clock(240 * 61 + 120), "1:01.500");
        assert_eq!(long_clock(240 * 3661 + 12), "1:01:01.05");
    }

    #[test]
    fn only_better_times_are_kept_and_old_rates_are_understood() {
        let mut r = Records::default();
        assert!(r.submit("01", 500) && !r.submit("01", 500) && r.submit("01", 499) && !r.submit("01", 0));
        assert_eq!(r.best("01"), Some(499));
        let old: Records = serde_json::from_str(r#"{"rate":60,"best":{"01":100}}"#).unwrap();
        assert_eq!(old.at_todays_rate().best("01"), Some(400));
    }

    #[test]
    fn recordings_are_only_used_on_what_they_were_made_on() {
        let text = "name A\nbiome dunes\nsize 60 20\nspawn 10 17\ngoal 30 17\nrock 0 17 60 3";
        let read = |text: &str| Arc::new(Level::parse("01", text).unwrap());
        let level = read(text);
        // Straight to the goal.
        let mut tape = Tape::blank(true);
        (0..2000).for_each(|_| tape.note(&crate::sim::Controls { x: 1.0, ..Default::default() }));
        let ticks = tape.play(&level, 5, &Mods::default(), |_| ()).ticks;
        let mut g = Ghosts::default();
        g.keep(&level, &tape);
        let still = |l: &Arc<Level>| g.kept(l).and_then(|k| k.finish(l, 5, &Mods::default(), ticks));
        assert_eq!(still(&level), Some(tape));
        // A sign says something else, or the file came from another system: still the same level.
        let same = read(&format!("{text}\nhint 5 17 Hello").replace('\n', "\r\n"));
        assert_eq!(same.mark, level.mark);
        // Something new behind the start makes no difference to this run, so it still counts.
        let post = read(&format!("{text}\nwood 8 12 1 5"));
        assert!(post.mark != level.mark && still(&post).is_some());
        // Something in the way does.
        assert!(still(&read(&format!("{text}\nwood 20 16 1 1"))).is_none());
    }

    #[test]
    fn unreadable_saves_are_set_aside_not_lost() {
        let dir = std::env::temp_dir().join(format!("unicorn-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shelf = Shelf(Some(dir.clone()));
        let mut r = Records::default();
        r.submit("07", 1234);
        shelf.keep_records(&r);
        assert_eq!(shelf.records(), r);
        std::fs::write(dir.join("records.json"), "{ not json").unwrap();
        assert_eq!(shelf.records(), Records::default());
        assert_eq!(std::fs::read_to_string(dir.join("records.json.bad")).unwrap(), "{ not json");
        std::fs::write(dir.join("settings.json"), r#"{"music":0.25}"#).unwrap();
        let s = shelf.settings();
        assert_eq!((s.music, s.sfx), (0.25, 1.0), "missing settings get their defaults");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
