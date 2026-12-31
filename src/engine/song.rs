//! Tunes as they are written down in `assets/songs`, one folder to a set, and what can be done to a
//! tune without spoiling it.
//!
//! Notes are steps of the song's scale: 1 is the home note, 8 the same an octave up, 0 the step below
//! 1. In a tune each word is an eighth: a number starts a note, `-` holds it and `.` is silence.
//!
//! `docs/MUSIC.md` explains the rest.

use super::assets;
use super::synth::{Player, drum};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    /// Eighths from the start, and how many it lasts.
    pub at: usize,
    pub long: usize,
    pub step: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chord {
    pub foot: i32,
    pub notes: Vec<i32>,
}

pub struct Part {
    pub name: String,
    /// One to a bar.
    pub chords: Vec<Chord>,
    pub tunes: Vec<Vec<Note>>,
}

/// Something with patterns for quiet, middling and busy playing. Each has some to choose from.
pub type Tiers<T> = [Vec<T>; 3];

/// A run of notes through the chord: which of its notes, counting on up the octaves.
#[derive(Clone, Debug)]
pub struct Run {
    pub notes: Vec<Option<i32>>,
    /// To each eighth: 1 or 2.
    pub quick: usize,
}

pub struct Song {
    pub name: String,
    pub bpm: f32,
    /// The home note, 0 to 11 from C.
    pub key: i32,
    pub scale: &'static Scale,
    /// Eighths to a bar.
    pub bar: usize,
    pub swing: f32,
    /// Echo in eighths, how much comes back, and the seconds the room rings.
    pub space: (f32, f32, f32),
    pub leads: Vec<Player>,
    pub chords: Vec<Player>,
    pub runners: Vec<Player>,
    pub basses: Vec<Player>,
    pub runs: Vec<Run>,
    /// Rhythms for chords that are struck instead of held: which eighths, and how hard.
    pub strums: Vec<Vec<f32>>,
    /// The bass, as steps above the foot of the chord.
    pub walks: Tiers<Vec<Option<i32>>>,
    /// Each a list of drums with how hard to hit on every sixteenth.
    pub drums: Tiers<Vec<(char, Vec<f32>)>>,
    pub fills: Vec<Vec<(char, Vec<f32>)>>,
    pub parts: Vec<Part>,
}

pub struct Scale {
    name: &'static str,
    steps: &'static [i32],
    /// Eight notes to climb, in semitones, no two of which clash.
    pub ladder: [i32; 8],
}

const BRIGHT: [i32; 8] = [0, 2, 4, 7, 9, 12, 14, 16];
const SAD: [i32; 8] = [0, 3, 5, 7, 10, 12, 15, 17];

static SCALES: [Scale; 8] = [
    Scale { name: "major", steps: &[0, 2, 4, 5, 7, 9, 11], ladder: BRIGHT },
    Scale { name: "lydian", steps: &[0, 2, 4, 6, 7, 9, 11], ladder: BRIGHT },
    Scale { name: "mixolydian", steps: &[0, 2, 4, 5, 7, 9, 10], ladder: BRIGHT },
    Scale { name: "dorian", steps: &[0, 2, 3, 5, 7, 9, 10], ladder: SAD },
    Scale { name: "minor", steps: &[0, 2, 3, 5, 7, 8, 10], ladder: SAD },
    // The minor with its seventh raised, which is what makes a fairground sound like one.
    Scale { name: "harmonic", steps: &[0, 2, 3, 5, 7, 8, 11], ladder: [0, 3, 5, 7, 12, 15, 17, 19] },
    Scale { name: "desert", steps: &[0, 1, 4, 5, 7, 8, 10], ladder: [0, 4, 5, 7, 10, 12, 16, 17] },
    // Five notes, none of them a semitone or a tritone from another.
    Scale { name: "bells", steps: &[0, 2, 4, 7, 9], ladder: BRIGHT },
];

impl Scale {
    /// Semitones above the home note.
    pub fn semitones(&self, step: i32) -> i32 {
        let n = self.steps.len() as i32;
        self.steps[(step - 1).rem_euclid(n) as usize] + 12 * (step - 1).div_euclid(n)
    }

    /// Steps to the octave.
    pub fn octave(&self) -> i32 {
        self.steps.len() as i32
    }
}

impl Chord {
    fn stacked(foot: i32, seventh: bool) -> Self {
        Self { foot, notes: (0..if seventh { 4 } else { 3 }).map(|i| foot + i * 2).collect() }
    }

    /// Note `i` counting up through the chord and on into the next octaves.
    pub fn up(&self, i: i32, octave: i32) -> i32 {
        let n = self.notes.len() as i32;
        self.notes[i.rem_euclid(n) as usize] + octave * i.div_euclid(n)
    }
}

const KEYS: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];

fn number<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("'{s}' is not a number"))
}

fn tune(words: &str) -> Result<Vec<Note>, String> {
    let mut out: Vec<Note> = Vec::new();
    let mut held = false;
    for (at, w) in words.split_whitespace().filter(|w| *w != "|").enumerate() {
        match w {
            "-" if held => out.last_mut().unwrap().long += 1,
            "-" => return Err("'-' with no note to hold".into()),
            "." => held = false,
            n => {
                out.push(Note { at, long: 1, step: number(n)? });
                held = true;
            }
        }
    }
    Ok(out)
}

/// Numbers, or `.` for silence.
fn steps(words: &[&str]) -> Result<Vec<Option<i32>>, String> {
    words.iter().map(|w| if *w == "." { Ok(None) } else { number(w).map(Some) }).collect()
}

fn length(words: &str) -> usize {
    words.split_whitespace().filter(|w| *w != "|").count()
}

/// `x` is loud, `o` is soft, and anything else is silence.
fn beats(s: &str) -> Vec<f32> {
    s.chars().map(|c| if c == 'x' { 1.0 } else if c == 'o' { 0.45 } else { 0.0 }).collect()
}

impl Song {
    pub fn read(text: &str) -> Result<Song, String> {
        let mut s = Song {
            name: String::new(),
            bpm: 120.0,
            key: 0,
            scale: &SCALES[0],
            bar: 8,
            swing: 0.0,
            space: (3.0, 0.35, 1.6),
            leads: vec![],
            chords: vec![],
            runners: vec![],
            basses: vec![],
            runs: vec![],
            strums: vec![],
            walks: Default::default(),
            drums: Default::default(),
            fills: vec![],
            parts: vec![],
        };
        let mut named: Vec<(String, Chord)> = Vec::new();
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            s.line(word, rest.trim(), &mut named).map_err(|e| format!("line {}: {e}", i + 1))?;
        }
        s.check()?;
        Ok(s)
    }

    fn line(&mut self, word: &str, rest: &str, named: &mut Vec<(String, Chord)>) -> Result<(), String> {
        let words: Vec<&str> = rest.split_whitespace().collect();
        let players = || words.iter().map(|w| Player::named(w).ok_or(format!("there is no instrument called '{w}'"))).collect::<Result<Vec<_>, _>>();
        let tier = || match words.first().copied() {
            Some("1") => Ok(0),
            Some("2") => Ok(1),
            Some("3") => Ok(2),
            _ => Err("it should start with 1, 2 or 3".to_string()),
        };
        let bar = self.bar;
        let kit = |words: &[&str]| {
            let one = |w: &&str| {
                let (d, p) = w.split_once(':').ok_or(format!("'{w}' should be like k:x---"))?;
                let d = d.chars().next().filter(|d| drum(*d).is_some()).ok_or(format!("there is no drum called '{d}'"))?;
                if p.len() != bar * 2 {
                    return Err(format!("'{w}' has {} sixteenths, not {}", p.len(), bar * 2));
                }
                Ok((d, beats(p)))
            };
            words.iter().map(one).collect::<Result<Vec<_>, String>>()
        };
        match word {
            "name" => self.name = rest.into(),
            "bpm" => self.bpm = number(rest)?,
            "key" => {
                let [k, m] = words[..] else { return Err("a key is like 'Eb major'".into()) };
                self.key = KEYS.iter().position(|n| *n == k).ok_or(format!("there is no key of {k}"))? as i32;
                self.scale = SCALES.iter().find(|s| s.name == m).ok_or(format!("there is no {m} scale"))?;
            }
            "bar" => self.bar = number(rest)?,
            "swing" => self.swing = number(rest)?,
            "space" => {
                let [a, b, c] = words[..] else { return Err("space needs three numbers".into()) };
                self.space = (number(a)?, number(b)?, number(c)?);
            }
            "lead" => self.leads = players()?,
            "chords" if self.parts.is_empty() => self.chords = players()?,
            "runner" => self.runners = players()?,
            "bass" => self.basses = players()?,
            "run" | "quick" => self.runs.push(Run { notes: steps(&words)?, quick: if word == "quick" { 2 } else { 1 } }),
            "strum" => {
                if rest.len() != self.bar {
                    return Err(format!("a strum needs {} eighths", self.bar));
                }
                self.strums.push(beats(rest));
            }
            "walk" => {
                let tier = tier()?;
                let notes = steps(&words[1..])?;
                if notes.len() != self.bar {
                    return Err(format!("a walk needs {} eighths, not {}", self.bar, notes.len()));
                }
                self.walks[tier].push(notes);
            }
            "drums" => {
                let k = kit(&words[1..])?;
                self.drums[tier()?].push(k);
            }
            "fill" => {
                let k = kit(&words)?;
                self.fills.push(k);
            }
            "chord" => {
                let steps = words[1..].iter().map(|w| number(w)).collect::<Result<Vec<i32>, _>>()?;
                let [foot, notes @ ..] = &steps[..] else { return Err("a chord needs a foot and some notes".into()) };
                named.push((words[0].into(), Chord { foot: *foot, notes: notes.into() }));
            }
            "part" => self.parts.push(Part { name: rest.into(), chords: vec![], tunes: vec![] }),
            "chords" => {
                let one = |w: &&str| {
                    if let Some((_, c)) = named.iter().find(|n| n.0 == *w) {
                        return Ok(c.clone());
                    }
                    let (w, foot) = w.split_once('/').map_or((*w, None), |(a, b)| (a, Some(b)));
                    let (w, seventh) = w.strip_suffix("+7").map_or((w, false), |w| (w, true));
                    let mut c = Chord::stacked(number(w)?, seventh);
                    if let Some(f) = foot {
                        c.foot = number(f)?;
                    }
                    Ok::<_, String>(c)
                };
                self.parts.last_mut().unwrap().chords = words.iter().map(one).collect::<Result<_, _>>()?;
            }
            "tune" => {
                let part = self.parts.last_mut().ok_or("a tune belongs in a part")?;
                if length(rest) != part.chords.len() * bar {
                    return Err(format!("the tune is {} eighths long, not {}", length(rest), part.chords.len() * bar));
                }
                part.tunes.push(tune(rest)?);
            }
            other => return Err(format!("'{other}' means nothing here")),
        }
        Ok(())
    }

    fn check(&self) -> Result<(), String> {
        let needed = [
            ("name", self.name.is_empty()),
            ("lead", self.leads.len() < 2),
            ("chords", self.chords.is_empty()),
            ("runner", self.runners.len() < 2),
            ("bass", self.basses.is_empty()),
            ("run", self.runs.len() < 3),
            ("walk", self.walks.iter().any(|t| t.is_empty())),
            ("drums", self.drums.iter().any(|t| t.is_empty())),
            ("fill", self.fills.is_empty()),
            ("part", self.parts.len() < 2),
        ];
        match needed.iter().find(|n| n.1) {
            Some((what, _)) => Err(format!("it needs more '{what}' lines")),
            None => Ok(()),
        }
    }

    /// Semitones from the home note's own octave.
    pub fn semitones(&self, step: i32) -> i32 {
        self.scale.semitones(step)
    }
}

// ---------------------------------------------------------------- other ways to play a tune

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Plain,
    /// Long notes turn, and gaps are filled in.
    Adorned,
    /// Only the notes that matter, held.
    Spare,
    /// The first half of each phrase, and then room to listen.
    Hinted,
    /// Each note a little late, leaning on the beat before.
    Late,
}

pub const WAYS: [Way; 5] = [Way::Plain, Way::Adorned, Way::Spare, Way::Hinted, Way::Late];

/// Plays a tune another way. `chance` gives numbers from 0 to 1.
pub fn vary(notes: &[Note], way: Way, bar: usize, chance: &mut dyn FnMut() -> f32) -> Vec<Note> {
    let beat = if bar == 6 { 3 } else { 2 };
    match way {
        Way::Plain => notes.to_vec(),
        Way::Adorned => {
            let mut out = Vec::new();
            for (i, n) in notes.iter().enumerate() {
                let next = notes.get(i + 1).filter(|m| m.at == n.at + n.long).map(|m| m.step - n.step);
                match next {
                    // A gap of a third or a fourth is walked across.
                    Some(d) if (2..=3).contains(&d.abs()) && n.long >= 2 && chance() < 0.55 => {
                        out.push(Note { long: n.long - 1, ..*n });
                        out.push(Note { at: n.at + n.long - 1, long: 1, step: n.step + d - d.signum() });
                    }
                    _ if n.long >= 4 && chance() < 0.6 => {
                        let to = if chance() < 0.6 { 1 } else { -1 };
                        out.push(Note { long: 2, ..*n });
                        out.push(Note { at: n.at + 2, long: 1, step: n.step + to });
                        out.push(Note { at: n.at + 3, long: n.long - 3, step: n.step });
                    }
                    _ => out.push(*n),
                }
            }
            out
        }
        Way::Spare => {
            let half = if bar == 6 { 3 } else { 4 };
            let mut out: Vec<Note> = notes.iter().filter(|n| n.at % half == 0 && n.long > 1).copied().collect();
            for i in 0..out.len() {
                let until = out.get(i + 1).map_or(usize::MAX, |m| m.at);
                out[i].long = (until - out[i].at).min(bar - out[i].at % bar).max(1);
            }
            out
        }
        Way::Hinted => notes.iter().filter(|n| n.at / bar % 4 < 2).copied().collect(),
        Way::Late => {
            let mut out = notes.to_vec();
            for i in 0..out.len() {
                let free = i + 1 >= out.len() || out[i + 1].at > out[i].at + 1;
                if out[i].long > beat && free && chance() < 0.4 {
                    out[i].at += 1;
                    out[i].long -= 1;
                }
            }
            out
        }
    }
}

// ---------------------------------------------------------------- the songbook

pub struct Set {
    pub name: &'static str,
    pub songs: Vec<Song>,
}

/// Every song there is, a set to each folder of `assets/songs`.
pub fn songbook() -> &'static [Set] {
    static BOOK: OnceLock<Vec<Set>> = OnceLock::new();
    BOOK.get_or_init(|| {
        let mut sets: Vec<Set> = Vec::new();
        for file in assets::names("songs/") {
            let set = file.split('/').nth(1).unwrap_or("");
            let song = match Song::read(&assets::text(file)) {
                Ok(s) => s,
                Err(e) => {
                    log::error!("{file}: {e}");
                    continue;
                }
            };
            match sets.iter_mut().find(|s| s.name == set) {
                Some(s) => s.songs.push(song),
                None => sets.push(Set { name: set, songs: vec![song] }),
            }
        }
        sets
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> impl Iterator<Item = (&'static str, Song)> {
        assets::names("songs/").map(|f| (f, Song::read(&assets::text(f)).unwrap_or_else(|e| panic!("{f}: {e}"))))
    }

    #[test]
    fn every_song_can_be_read_and_each_has_a_name_of_its_own() {
        let mut names: Vec<String> = all().map(|s| s.1.name).collect();
        assert!(names.len() >= 21, "{} songs", names.len());
        names.sort();
        let n = names.len();
        names.dedup();
        assert_eq!(names.len(), n);
        assert_eq!(songbook().len(), 12);
        assert!(songbook().iter().all(|s| s.songs.len() >= 3));
    }

    /// A note that is held against the chord a semitone above one of its notes sounds like a mistake.
    fn sour(song: &Song, chord: &Chord, step: i32) -> bool {
        let pc = |s: i32| song.semitones(s).rem_euclid(12);
        let own = chord.notes.iter().any(|c| pc(*c) == pc(step));
        !own && chord.notes.iter().any(|c| (pc(step) - pc(*c)).rem_euclid(12) == 1)
    }

    #[test]
    fn no_tune_leans_on_a_note_its_chord_cannot_bear() {
        let mut bad = Vec::new();
        for (file, song) in all() {
            for part in &song.parts {
                for t in &part.tunes {
                    for way in WAYS {
                        for seed in 1..6u32 {
                            let mut s = seed;
                            let mut chance = || crate::chance::roll(&mut s);
                            for n in vary(t, way, song.bar, &mut chance) {
                                // Quick notes and notes between beats may pass through anything.
                                if n.long < 2 || n.at % 2 == 1 && n.long < 3 {
                                    continue;
                                }
                                let bar = n.at / song.bar;
                                assert!(bar < part.chords.len());
                                if sour(&song, &part.chords[bar], n.step) {
                                    bad.push(format!("{file} part {} bar {}: {} {way:?}", part.name, bar + 1, n.step));
                                }
                            }
                        }
                    }
                }
            }
        }
        bad.sort();
        bad.dedup();
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
    }

    #[test]
    fn tunes_fit_the_instruments_that_play_them() {
        for (file, song) in all() {
            for part in &song.parts {
                for t in &part.tunes {
                    let notes = || t.iter().map(|n| (60 + song.key + song.semitones(n.step)) as f32);
                    let (lo, hi) = (notes().fold(f32::MAX, f32::min), notes().fold(f32::MIN, f32::max));
                    assert!(hi - lo <= 21.0, "{file} part {} spans {} semitones", part.name, hi - lo);
                    for &who in &song.leads {
                        let by = who.octaves(lo, hi);
                        let (a, b) = who.range();
                        assert!(lo + by >= a - 7.0 && hi + by <= b + 7.0, "{file} part {}: {} at {}..{}", part.name, who.name(), lo + by, hi + by);
                    }
                }
            }
        }
    }

    #[test]
    fn mistakes_are_explained() {
        let e = |t: &str| Song::read(t).err().unwrap();
        assert!(e("lead kazoo").contains("kazoo"));
        assert!(e("part A\nchords 1 4\ntune 1 - - -").contains("4 eighths"));
        assert!(e("drums 1 k:x---").contains("4 sixteenths"));
        assert!(e("name Nothing").contains("more"));
    }
}
