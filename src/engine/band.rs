//! A band that plays the songs in `assets/songs`, live. Nothing it plays is recorded: what comes next is
//! decided a few beats before it is heard, so no two playings are the same and the music can follow
//! the game.
//!
//! What keeps it from wearing thin: the tune rests about as often as it plays, and is never given
//! twice in a row to the same instrument or in the same way; every song ends, and is followed by a
//! few seconds of quiet and then a different one; and the longer somebody is stuck in one place, the
//! less the band asks to be listened to.

use super::records::{self, Records};
use super::song::{Chord, Note, Run, Song, WAYS, Way, songbook, vary};
use super::synth::{Place, Player, Synth, drum};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};

/// Samples made at a time, and how many lots are kept ready: about a fifth of a second.
pub const LOT: usize = 512;
const READY: usize = 20;
/// How loud the music is kept, near enough, whoever is playing.
const LOUD: f32 = 0.053;
/// Seconds before a new level may bring a new song with it, and before the band knows somebody is stuck.
const SETTLED: f32 = 100.0;
const STUCK: f32 = 240.0;

pub enum Ask {
    /// Play a set of songs, or stop. "set/Name" is one song of a set.
    Play(Option<String>),
    /// How much is going on, from 0 to 1.
    Heat(f32),
    /// Somewhere new.
    Fresh,
    /// Another song, now.
    Next,
}

/// What notes would fit the music at the moment, in semitones from C.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Harmony {
    /// The home note, and the one a cheerful jingle should start on.
    pub home: i32,
    pub jingle: i32,
    pub ladder: [i32; 8],
}

impl Default for Harmony {
    fn default() -> Self {
        Self { home: 0, jingle: 0, ladder: [0, 2, 4, 7, 9, 12, 14, 16] }
    }
}

pub struct Lot {
    pub sound: Vec<[f32; 2]>,
    pub harmony: Harmony,
}

impl Default for Lot {
    fn default() -> Self {
        Self { sound: vec![[0.0; 2]; LOT], harmony: Harmony::default() }
    }
}

/// Numbers out of a hat.
struct Hat(u64);

impl Hat {
    fn draw(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    fn chance(&mut self, p: f32) -> bool {
        self.draw() < p
    }

    fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.draw()
    }

    fn below(&mut self, n: usize) -> usize {
        ((self.draw() * n as f32) as usize).min(n.saturating_sub(1))
    }

    /// Any but the last one, if there is another.
    fn other<T: PartialEq + Copy>(&mut self, all: &[T], last: Option<T>) -> T {
        let left: Vec<T> = all.iter().copied().filter(|v| Some(*v) != last).collect();
        if left.is_empty() { all[0] } else { left[self.below(left.len())] }
    }
}

/// Somebody carrying the tune, and the notes they have.
struct Line {
    who: Player,
    notes: Vec<Note>,
    lift: f32,
    gain: f32,
    pan: f32,
}

struct Runner {
    who: Player,
    run: Run,
    lift: f32,
}

/// Eight bars or so with the same people playing.
#[derive(Default)]
struct Section {
    part: usize,
    fullness: f32,
    lines: Vec<Line>,
    held: Option<Player>,
    struck: Option<(Player, Vec<f32>)>,
    runner: Option<Runner>,
    /// Which of the patterns to use at each level of busyness.
    walks: [usize; 3],
    drums: [usize; 3],
    fill: Option<usize>,
    bass: bool,
    beat: bool,
    last: bool,
}

/// One playing of one song.
struct Show {
    set: usize,
    index: usize,
    song: &'static Song,
    key: i32,
    /// Samples to an eighth.
    step: f64,
    plan: Vec<f32>,
    /// Sections begun, and eighths played of this one.
    begun: usize,
    now: Section,
    at: usize,
    /// Samples until there is more to write.
    due: f64,
    seconds: f32,
    leaving: bool,
    over: bool,
    bass: Player,
    chord_at: Vec<f32>,
    /// Who and what was heard last, so as not to do it again.
    lead: Option<Player>,
    way: Option<Way>,
    chords: Option<Player>,
    runner: Option<Player>,
    heard: Vec<bool>,
    again: bool,
    led: usize,
    unled: usize,
    busy: usize,
}

pub struct Band {
    synth: Synth,
    rate: f32,
    hat: Hat,
    wanted: Option<usize>,
    harmony: Harmony,
    show: Option<Show>,
    /// Songs not yet played this time round, for each set, and how often each has been.
    bags: Vec<Vec<usize>>,
    played: Vec<Vec<usize>>,
    volume: f32,
    heat: f32,
    heat_wanted: f32,
    since_new: f32,
    loudness: f32,
    level: f32,
    levels: bool,
    pause: f32,
    skip: bool,
    /// The mixing desk: how loud the tune, the chords, the runner, the bass and the drums are.
    pub desk: [f32; 5],
    /// The only song of the set to play, if one was asked for.
    insist: Option<usize>,
    /// What it decided, for anyone who wants to read along.
    pub notes: Option<Vec<String>>,
}

impl Band {
    pub fn new(rate: f32, seed: u64) -> Self {
        let book = songbook();
        Self {
            synth: Synth::new(rate),
            rate,
            hat: Hat(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            wanted: None,
            harmony: Harmony::default(),
            show: None,
            bags: book.iter().map(|_| vec![]).collect(),
            played: book.iter().map(|s| vec![0; s.songs.len()]).collect(),
            volume: 0.0,
            heat: 0.3,
            heat_wanted: 0.3,
            since_new: 0.0,
            loudness: LOUD * LOUD,
            level: 1.0,
            levels: true,
            pause: 0.0,
            skip: false,
            desk: [0.26, 0.078, 0.12, 0.25, 0.36],
            insist: None,
            notes: None,
        }
    }

    /// Leaves everything as loud as it is played, for measuring one part against another.
    pub fn level_off(&mut self) {
        self.levels = false;
    }

    pub fn ask(&mut self, a: Ask) {
        match a {
            Ask::Play(what) => {
                let what = what.unwrap_or_default();
                let (set, song) = what.split_once('/').map_or((&what[..], None), |(a, b)| (a, Some(b)));
                self.wanted = songbook().iter().position(|b| b.name == set);
                self.insist = self.wanted.zip(song).and_then(|(set, n)| songbook()[set].songs.iter().position(|s| s.name == n));
            }
            Ask::Heat(h) => self.heat_wanted = h.clamp(0.0, 1.0),
            Ask::Fresh => {
                self.since_new = 0.0;
                if let Some(s) = &mut self.show {
                    s.leaving |= s.seconds > SETTLED;
                }
            }
            Ask::Next => self.skip = self.show.is_some(),
        }
    }

    /// The song being played: its place in the songbook.
    pub fn playing(&self) -> Option<(usize, usize)> {
        self.show.as_ref().filter(|_| self.wanted.is_some()).map(|s| (s.set, s.index))
    }

    /// Whether nothing of the band is to be heard any more, nor wanted.
    pub fn is_done(&self) -> bool {
        self.wanted.is_none() && (self.show.is_none() || self.volume == 0.0)
    }

    /// How many notes are sounding.
    pub fn busy(&self) -> usize {
        self.synth.busy()
    }

    /// Makes the next lot of sound.
    pub fn play(&mut self, lot: &mut Lot) {
        let n = lot.sound.len();
        let dt = n as f32 / self.rate;
        let toward = |now: f32, to: f32, takes: f32| to + (now - to) * (-dt / takes).exp();
        self.heat = toward(self.heat, self.heat_wanted, if self.heat_wanted > self.heat { 1.2 } else { 6.0 });
        self.since_new += dt;

        // Fade out before anything else is played.
        let fits = |s: &Show| Some(s.set) == self.wanted && self.insist.is_none_or(|i| i == s.index);
        let right = self.show.as_ref().is_some_and(fits) && !self.skip;
        let up = right || self.show.is_none();
        let before = self.volume;
        self.volume = (self.volume + if up { dt / 0.25 } else { -dt / 0.7 }).clamp(0.0, 1.0);
        if !up && before > 0.0 && self.volume == 0.0 {
            self.synth.hush();
        }
        if !right && self.volume == 0.0 && self.wanted.is_some() {
            self.show = None;
            self.pause = 0.0;
            self.skip = false;
        }
        if let (None, Some(set)) = (&self.show, self.wanted) {
            self.pause -= dt;
            if self.pause <= 0.0 {
                self.start(set);
            }
        }

        if self.wanted.is_some() && self.show.is_some() && (right || self.volume > 0.0) {
            let mut show = self.show.take().unwrap();
            show.seconds += dt;
            while show.due < n as f64 && !show.over {
                self.write(&mut show);
            }
            show.due -= n as f64;
            if show.over && show.due <= 0.0 {
                // A little quiet, for the next song to begin in.
                self.pause = self.hat.between(2.0, 5.0);
            } else {
                self.show = Some(show);
            }
        }

        lot.sound.fill([0.0; 2]);
        self.synth.render(&mut lot.sound);
        let size = lot.sound.iter().map(|s| s[0] * s[0] + s[1] * s[1]).sum::<f32>() / (2 * n) as f32;
        if size > LOUD * LOUD * 0.05 && self.volume > 0.9 {
            self.loudness = toward(self.loudness, size, 4.0);
        }
        // Most of the way to being always as loud, but quiet passages should still be quieter.
        let level = (LOUD / self.loudness.sqrt()).powf(0.7).clamp(0.5, 2.0);
        let was = self.level;
        self.level = if self.levels { toward(self.level, level, 3.0) } else { 1.0 };
        for (i, s) in lot.sound.iter_mut().enumerate() {
            let x = i as f32 / n as f32;
            let gain = (before + (self.volume - before) * x) * (was + (self.level - was) * x);
            for v in s {
                let y = *v * gain * 2.2;
                *v = y.tanh() / 2.2;
            }
        }
        if let Some(s) = &self.show {
            // Up or down from C, whichever is nearer to it.
            let key = s.song.key + s.key;
            // Jingles are in the major, so in a sad key they start on its third.
            let bright = key + if s.song.scale.ladder[1] == 3 { 3 } else { 0 };
            self.harmony = Harmony {
                home: (key + 10).rem_euclid(12) - 10,
                jingle: (bright + 7).rem_euclid(12) - 7,
                ladder: s.song.scale.ladder,
            };
        }
        lot.harmony = self.harmony;
    }

    /// Picks a song that has not been played for a while and gets ready to play it.
    fn start(&mut self, set: usize) {
        let songs = &songbook()[set].songs;
        if self.bags[set].is_empty() {
            self.bags[set] = (0..songs.len()).collect();
        }
        let last = (0..songs.len()).max_by_key(|i| self.played[set][*i]).filter(|i| self.played[set][*i] > 0);
        let newest = last.filter(|_| self.bags[set].len() == songs.len());
        let index = self.hat.other(&self.bags[set].clone(), newest);
        let index = self.insist.unwrap_or(index);
        self.bags[set].retain(|i| *i != index);
        let round = self.played[set].iter().filter(|p| **p > 0).count() >= songs.len();
        let stamp = self.played[set].iter().max().unwrap() + 1;
        self.played[set][index] = stamp;
        let song = &songs[index];
        // It comes back in another key, and not quite as fast or as slow.
        let key = if round { self.hat.other(&[-3, -2, 0, 2, 3], None) } else { 0 };
        let bpm = song.bpm * self.hat.between(0.97, 1.03);
        let eighth = self.rate as f64 * 30.0 / bpm as f64;
        self.synth.space(song.space.0 * 30.0 / bpm, song.space.1, song.space.2);
        let bars = song.parts.iter().map(|p| p.chords.len()).sum::<usize>() as f32 / song.parts.len() as f32;
        let long = bars * song.bar as f32 * 30.0 / bpm;
        let plan = self.plan(((160.0 / long).round() as usize).clamp(6, 13));
        let bass = song.basses[self.hat.below(song.basses.len())];
        let mut show = Show {
            set,
            index,
            song,
            key,
            step: eighth,
            plan,
            begun: 0,
            now: Section::default(),
            at: 0,
            due: 0.1 * self.rate as f64,
            seconds: 0.0,
            leaving: false,
            over: false,
            bass,
            chord_at: vec![],
            lead: None,
            way: None,
            chords: None,
            runner: None,
            heard: vec![false; song.parts.len() * 4],
            again: false,
            led: 0,
            unled: 0,
            busy: 0,
        };
        if let Some(notes) = &mut self.notes {
            notes.push(format!("{} ({bpm:.0} bpm, {key:+})", song.name));
        }
        self.section(&mut show);
        self.show = Some(show);
    }

    /// How full each section of a song should be: it grows, stands back, grows further, and goes.
    fn plan(&mut self, sections: usize) -> Vec<f32> {
        let mut plan = vec![0.12];
        while plan.len() < sections - 1 {
            let climbs: &[f32] = [&[0.42, 0.62, 0.82][..], &[0.5, 0.74], &[0.4, 0.55, 0.72, 0.92], &[0.6, 0.85]][self.hat.below(4)];
            plan.extend(climbs);
            plan.push(self.hat.between(0.2, 0.32));
        }
        plan.truncate(sections - 1);
        plan.iter_mut().skip(1).for_each(|p| *p += self.hat.between(-0.06, 0.06));
        plan.push(0.14);
        plan
    }

    /// Decides who plays what for the next eight bars or so.
    fn section(&mut self, s: &mut Show) {
        let hat = &mut self.hat;
        let song = s.song;
        let first = s.begun == 0;
        let last = s.leaving && !first || s.begun + 1 >= s.plan.len();
        let mut fullness = if last { *s.plan.last().unwrap() } else { s.plan[s.begun] };
        let tired = (self.since_new / STUCK).min(1.0);
        fullness *= 1.0 - 0.15 * tired;
        let want = fullness * 0.75 + self.heat * 0.25;

        let parts: Vec<usize> = (0..song.parts.len()).collect();
        let part = match s.begun {
            0 | 1 => 0,
            // The same again, but never a third time.
            _ if !s.again && hat.chance(0.3) => s.now.part,
            _ => hat.other(&parts, Some(s.now.part)),
        };
        s.again = s.now.part == part;
        let what = &song.parts[part];

        // The tune.
        let mut lines = Vec::new();
        let mut told = String::new();
        let may = !first && !last && !what.tunes.is_empty() && s.led < 2;
        let should = s.begun == 1 || s.unled >= 2 && tired < 0.6 || hat.chance(0.58 - 0.38 * tired);
        if may && should {
            let which = hat.below(what.tunes.len());
            let heard = &mut s.heard[part * 4 + which.min(3)];
            let way = if *heard { hat.other(&WAYS, s.way) } else { Way::Plain };
            *heard = true;
            s.way = Some(way);
            let notes = vary(&what.tunes[which], way, song.bar, &mut || hat.draw());
            let who = hat.other(&song.leads, s.lead);
            s.lead = Some(who);
            told = format!("{} plays it {way:?}", who.name());
            let line = |who: Player, notes: Vec<Note>, gain: f32, pan: f32| {
                let heights = || what.tunes[which].iter().map(|n| (60 + song.key + s.key + song.semitones(n.step)) as f32);
                let lift = who.octaves(heights().fold(f32::MAX, f32::min), heights().fold(f32::MIN, f32::max));
                Line { who, notes, lift, gain, pan }
            };
            let gain = 0.85 + 0.25 * want;
            if hat.chance(0.33) && way != Way::Hinted {
                // Two of them take turns.
                let phrase = song.bar * if hat.chance(0.5) { 2 } else { 4 };
                let friend = hat.other(&song.leads, Some(who));
                let (a, b) = notes.into_iter().partition(|n| (n.at / phrase).is_multiple_of(2));
                told += &format!(", turn about with {}", friend.name());
                lines.push(line(who, a, gain, -0.12));
                lines.push(line(friend, b, gain, 0.22));
                s.lead = Some(friend);
            } else {
                if want > 0.55 && hat.chance(0.45) {
                    let friend = hat.other(&song.leads, Some(who));
                    let under = beneath(&notes, what, song);
                    told += &format!(", {} beneath", friend.name());
                    lines.push(line(friend, under, gain * 0.5, 0.3));
                }
                lines.push(line(who, notes, gain, -0.1));
            }
            s.led += 1;
            s.unled = 0;
        } else {
            s.led = 0;
            s.unled += 1;
        }

        // The chords: held, struck, or both.
        let (holds, strikes): (Vec<Player>, Vec<Player>) = song.chords.iter().partition(|p| p.holds());
        let one = |list: &[Player], last: Option<Player>, hat: &mut Hat| (!list.is_empty()).then(|| hat.other(list, last));
        let mut held = one(&holds, s.chords, hat);
        let mut struck = one(&strikes, s.chords, hat);
        if held.is_some() && struck.is_some() && want < 0.6 {
            if hat.chance(0.5) { held = None } else { struck = None }
        }
        if !first && !last && want > 0.6 && hat.chance(0.18) {
            // Bare for once: only the runner and the bass to say what the chord is.
            (held, struck) = (None, None);
        }
        s.chords = held.or(struck).or(s.chords);
        let struck = struck.map(|p| {
            let whole = (0..song.bar).map(|i| if i == 0 { 1.0 } else { 0.0 }).collect();
            let strum = if want > 0.3 && !song.strums.is_empty() { song.strums[hat.below(song.strums.len())].clone() } else { whole };
            (p, strum)
        });

        // The runner.
        let odds = if lines.is_empty() { 1.0 } else { 0.6 };
        let runner = (hat.chance(odds) || held.is_none() && struck.is_none()).then(|| {
            let who = hat.other(&song.runners, s.runner);
            s.runner = Some(who);
            let fit: Vec<&Run> = song.runs.iter().filter(|r| r.quick == 1 || want > 0.5 && song.bpm < 135.0 || want > 0.75).collect();
            let mut run = fit[hat.below(fit.len())].clone();
            shuffle(&mut run, song.bar, want, hat);
            let notes = || what.chords.iter().flat_map(|c| run.notes.iter().flatten().map(|n| c.up(*n, song.scale.octave())));
            let height = |n: i32| (60 + song.key + s.key + song.semitones(n)) as f32;
            let lift = who.octaves(height(notes().min().unwrap_or(1)), height(notes().max().unwrap_or(8)));
            Runner { who, run, lift }
        });
        if fullness < 0.4 && !first && hat.chance(0.5) {
            s.bass = song.basses[hat.below(song.basses.len())];
        }

        let mut pick = |n: usize| hat.below(n);
        let walks = [0, 1, 2].map(|i| pick(song.walks[i].len()));
        let drums = [0, 1, 2].map(|i| pick(song.drums[i].len()));
        let fill = (!last && !first).then(|| pick(song.fills.len()));
        let bass = !first && !last || first && hat.chance(0.2);
        let beat = !last && (!first || hat.chance(0.35));
        if let Some(notes) = &mut self.notes {
            let name = |p: Option<Player>| p.map_or("-", |p| p.name());
            notes.push(format!(
                "   part {:<3} full {fullness:.2} heat {:.2}  chords {}/{}  runner {}  bass {}  {told}",
                what.name,
                self.heat,
                name(held),
                name(struck.as_ref().map(|s| s.0)),
                name(runner.as_ref().map(|r| r.who)),
                if bass { s.bass.name() } else { "-" },
            ));
        }
        s.now = Section { part, fullness, lines, held, struck, runner, walks, drums, fill, bass, beat, last };
        s.begun += 1;
        s.at = 0;
    }

    /// Plays the next half bar.
    fn write(&mut self, s: &mut Show) {
        let song = s.song;
        let bar = song.bar;
        let half = bar / 2;
        let bars = song.parts[s.now.part].chords.len();
        if s.at >= bars * bar {
            if s.now.last {
                // The last chord is left to ring.
                s.over = true;
                s.due += 2.5 * self.rate as f64;
                return;
            }
            self.section(s);
        }
        let now = &s.now;
        let part = &song.parts[now.part];
        let (b, e0) = (s.at / bar, s.at % bar);
        let ending = now.last && b + 1 == part.chords.len();
        let home = Chord { foot: 1, notes: vec![1, 3, 5] };
        let chord = if ending { &home } else { &part.chords[b] };
        let (synth, hat, rate) = (&mut self.synth, &mut self.hat, self.rate);
        let [tune, chords, runner, bass, drums] = self.desk;
        let eighth = s.step as f32 / rate;
        let base = (60 + song.key + s.key) as f32;
        let height = |step: i32| base + song.semitones(step) as f32;
        let due = s.due;
        let step = s.step;
        // Samples until a moment counted in eighths of this bar, give or take a hair.
        let when = |e: f32, hat: &mut Hat| {
            let late = if (e as usize) % 2 == 1 { song.swing } else { e.fract() * song.swing };
            (due + ((e - e0 as f32 + late) as f64) * step + (hat.draw() * 0.006 * rate) as f64).max(0.0) as usize
        };

        // How busy the drums and bass are follows the player from moment to moment.
        let busy = now.fullness * 0.62 + self.heat * 0.5;
        let marks = [0.24, 0.50, 0.76];
        while s.busy < 3 && busy > marks[s.busy] + 0.03 {
            s.busy += 1;
        }
        while s.busy > 0 && busy < marks[s.busy - 1] - 0.03 {
            s.busy -= 1;
        }
        let tier = s.busy;

        if e0 == 0 {
            let notes = voicing(chord, |n| song.semitones(n) + song.key + s.key, &s.chord_at);
            if let Some(who) = now.held {
                let long = bar as f32 * eighth * if ending { 1.2 } else { 1.0 };
                let gain = chords * 0.95 * (1.0 - 0.25 * (now.fullness - 0.3).max(0.0));
                for (i, n) in notes.iter().enumerate() {
                    let pan = (i as f32 / (notes.len() - 1).max(1) as f32 - 0.5) * 1.1;
                    synth.play(who, *n, long, when(0.0, hat), Place { gain, pan, echo: 0.15, room: 0.5 });
                }
            }
            s.chord_at = notes;
        }
        if let Some((who, strum)) = &now.struck {
            for e in e0..e0 + half {
                let hard = if ending { (e == 0) as u8 as f32 } else { strum[e] };
                if hard == 0.0 {
                    continue;
                }
                let gap = strum[e + 1..].iter().position(|v| *v > 0.0).map_or(bar - e, |g| g + 1);
                let long = if ending { 3.0 } else { gap as f32 * eighth * 0.96 };
                let up = hard < 1.0;
                let count = s.chord_at.len();
                for (i, n) in s.chord_at.iter().enumerate() {
                    let order = if up { count - 1 - i } else { i };
                    let roll = (order as f32 * hat.between(0.007, 0.013) * rate) as usize;
                    let pan = -0.25 + i as f32 * 0.12;
                    let gain = chords * (0.55 + 0.45 * hard) * hat.between(0.85, 1.05);
                    synth.play(*who, *n, long, when(e as f32, hat) + roll, Place { gain, pan, echo: 0.2, room: 0.35 });
                }
            }
        }
        if let Some(r) = &now.runner {
            let count = half * r.run.quick;
            for i in 0..count {
                let e = e0 as f32 + i as f32 / r.run.quick as f32;
                let k = (s.at % (bar * 2)) * r.run.quick + i;
                let Some(n) = r.run.notes[k % r.run.notes.len()] else { continue };
                if ending && i > 3 {
                    break;
                }
                let strong = if i == 0 { 1.0 } else if i % (2 * r.run.quick) == 0 { 0.86 } else { 0.72 };
                let gain = runner * strong * hat.between(0.82, 1.08) * (0.7 + 0.35 * busy.min(1.0)) * if now.lines.is_empty() { 1.0 } else { 0.72 };
                let pan = if i % 2 == 0 { -0.42 } else { 0.42 };
                let note = height(chord.up(n, song.scale.octave())) + r.lift;
                synth.play(r.who, note, eighth * 1.1, when(e, hat), Place { gain, pan, echo: 0.4, room: 0.4 });
            }
        }
        for l in &now.lines {
            for n in l.notes.iter().filter(|n| (s.at..s.at + half).contains(&n.at)) {
                let e = (n.at % bar) as f32;
                let gain = tune * l.gain * if n.at % half == 0 { 1.0 } else { 0.88 } * hat.between(0.92, 1.05);
                let long = n.long as f32 * eighth * 0.95;
                synth.play(l.who, height(n.step) + l.lift, long, when(e, hat), Place { gain, pan: l.pan, echo: 0.38, room: 0.45 });
            }
        }
        if (now.bass || ending) && (tier > 0 || e0 == 0) {
            let walk = &song.walks[tier.saturating_sub(1)][now.walks[tier.saturating_sub(1)]];
            let (lo, _) = s.bass.range();
            let foot = height(chord.foot);
            let down = ((foot - lo) / 12.0).floor() * 12.0;
            for e in e0..e0 + half {
                let Some(w) = walk[e] else { continue };
                if (ending || tier == 0) && e > 0 {
                    break;
                }
                let gap = walk[e + 1..].iter().position(|v| v.is_some()).map_or(bar - e, |g| g + 1);
                let gap = if tier == 0 || ending { bar } else { gap };
                let note = height(chord.foot + w - 1) - down;
                let gain = bass * if e == 0 { 1.0 } else { 0.84 } * hat.between(0.92, 1.04);
                synth.play(s.bass, note, (gap as f32 * eighth * 0.88).min(2.6), when(e as f32, hat), Place { gain, pan: 0.0, echo: 0.0, room: 0.08 });
            }
        }
        if now.beat && tier > 0 {
            let closing = b + 1 == part.chords.len() && e0 > 0;
            let fill = now.fill.filter(|_| closing && tier > 1);
            let kit = match fill {
                Some(f) => &song.fills[f],
                None => &song.drums[tier - 1][now.drums[tier - 1]],
            };
            for (d, hits) in kit {
                for i in 0..half * 2 {
                    let hard = hits[e0 * 2 + i];
                    // The softest taps come and go.
                    if hard == 0.0 || hard < 1.0 && hat.chance(0.16) {
                        continue;
                    }
                    let Some(what) = drum(*d) else { continue };
                    let gain = drums * hard * what.weight * hat.between(0.86, 1.06);
                    let place = Place { gain, pan: what.side, echo: 0.05, room: 0.14 };
                    synth.hit(*d, when(e0 as f32 + i as f32 / 2.0, hat), hat.between(0.985, 1.015), place);
                }
            }
        }
        s.at += half;
        s.due += half as f64 * s.step;
    }
}

/// A second voice: for each note, the nearest note of the chord a third or more below.
fn beneath(notes: &[Note], part: &super::song::Part, song: &Song) -> Vec<Note> {
    let octave = song.scale.octave();
    let gap = if octave == 5 { 1 } else { 2 };
    let under = |n: &Note| {
        let c = &part.chords[(n.at / song.bar).min(part.chords.len() - 1)];
        let of_chord = |s: i32| c.notes.iter().any(|m| (m - s).rem_euclid(octave) == 0);
        let step = (gap..=octave).map(|d| n.step - d).find(|s| of_chord(*s))?;
        (n.long >= 2).then_some(Note { step, ..*n })
    };
    notes.iter().filter_map(under).collect()
}

/// Turns a run about, so the same one is seldom heard twice.
fn shuffle(r: &mut Run, bar: usize, want: f32, hat: &mut Hat) {
    let n = r.notes.len();
    match hat.below(5) {
        0 => r.notes[1..].reverse(),
        1 => r.notes.rotate_left(2 * hat.below((n / 2).max(1))),
        2 => {
            // The second time through goes somewhere else.
            let mut more = r.notes.clone();
            for v in more.iter_mut().skip(n / 2).flatten() {
                *v += 1;
            }
            r.notes.extend(more);
        }
        _ => {}
    }
    // Leave gaps when there should not be so much going on.
    let gaps = if want < 0.3 { 0.35 } else { 0.10 };
    for i in 1..r.notes.len() {
        if i % (bar / 2 * r.quick) != 0 && hat.chance(gaps) {
            r.notes[i] = None;
        }
    }
}

/// Where to play a chord so that it moves as little as it can from the last one.
fn voicing(chord: &Chord, semitones: impl Fn(i32) -> i32, last: &[f32]) -> Vec<f32> {
    const MIDDLE: f32 = 64.0;
    let mut own: Vec<i32> = chord.notes.iter().map(|n| semitones(*n).rem_euclid(12)).collect();
    // With four or more, the bass has the foot.
    if own.len() > 3 {
        let foot = semitones(chord.foot).rem_euclid(12);
        own.retain(|p| *p != foot);
    }
    own.sort();
    own.dedup();
    let mut best = (f32::MAX, vec![]);
    for floor in 53..65 {
        if !own.contains(&(floor % 12)) {
            continue;
        }
        let notes: Vec<f32> = (floor..floor + 12).filter(|n| own.contains(&(n % 12))).map(|n| n as f32).collect();
        let mean = notes.iter().sum::<f32>() / notes.len() as f32;
        let moved: f32 = notes.iter().map(|n| last.iter().map(|l| (l - n).abs()).fold(12.0, f32::min)).sum();
        let score = (mean - MIDDLE).abs() * 0.6 + if last.is_empty() { 0.0 } else { moved };
        if score < best.0 {
            best = (score, notes);
        }
    }
    best.1
}

// ---------------------------------------------------------------- playing alongside the game

/// The band on a thread of its own, some way ahead of what is being heard.
pub struct Stage {
    pub lots: Receiver<Lot>,
    /// Where to send lots back once they have been heard.
    pub spent: SyncSender<Lot>,
}

/// Set in `Leader::playing` when it is a recording that plays.
const RECORDED: usize = 1 << 31;

/// What the game has to talk to the band with.
pub struct Leader {
    asks: Sender<Ask>,
    playing: Arc<AtomicUsize>,
}

impl Leader {
    pub fn ask(&self, a: Ask) {
        let _ = self.asks.send(a);
    }

    /// The name of the song being played.
    pub fn title(&self) -> Option<&'static str> {
        let at = self.playing.load(Ordering::Relaxed).checked_sub(1)?;
        if at & RECORDED != 0 {
            return records::title(at & !RECORDED);
        }
        Some(&songbook().get(at >> 8)?.songs.get(at & 255)?.name)
    }
}

pub fn set_up(rate: f32, seed: u64) -> (Leader, Stage) {
    let (asks, asked) = channel();
    // Room for them all and the one being heard, made once: the sound must never wait for memory.
    let (send, lots) = sync_channel(READY + 1);
    let (spent, empty) = sync_channel::<Lot>(READY + 1);
    let playing = Arc::new(AtomicUsize::new(0));
    let sign = playing.clone();
    (0..READY).for_each(|_| drop(spent.send(Lot::default())));
    std::thread::Builder::new()
        .name("band".into())
        .spawn(move || {
            let mut band = Band::new(rate, seed);
            let mut records = Records::new(rate);
            // Ends when the sound does.
            while let Ok(mut lot) = empty.recv() {
                for a in asked.try_iter() {
                    records.ask(&a);
                    band.ask(a);
                }
                // One goes before the other comes: they are hardly ever in the same key.
                if records.going() {
                    lot.sound.fill([0.0; 2]);
                } else {
                    band.play(&mut lot);
                }
                if band.is_done() || records.going() {
                    records.play(&mut lot);
                }
                let what = band.playing().map(|(set, song)| set << 8 | song).or(records.playing().map(|i| RECORDED | i));
                sign.store(what.map_or(0, |w| w + 1), Ordering::Relaxed);
                if send.send(lot).is_err() {
                    break;
                }
            }
        })
        .expect("could not start the band");
    (Leader { asks, playing }, Stage { lots, spent })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays a set for a while at a low rate, which is quicker, and gives the sound and what was decided.
    fn listen(set: &str, seed: u64, seconds: f32, heat: impl Fn(f32) -> f32) -> (Vec<[f32; 2]>, Vec<String>) {
        let rate = 11_025.0;
        let mut b = Band::new(rate, seed);
        b.notes = Some(vec![]);
        b.ask(Ask::Play(Some(set.into())));
        let mut lot = Lot::default();
        let mut all = Vec::new();
        while (all.len() as f32) < seconds * rate {
            b.ask(Ask::Heat(heat(all.len() as f32 / rate)));
            b.play(&mut lot);
            all.extend_from_slice(&lot.sound);
        }
        (all, b.notes.unwrap())
    }

    fn size(s: &[[f32; 2]]) -> f32 {
        (s.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum::<f32>() / (2 * s.len()) as f32).sqrt()
    }

    #[test]
    fn every_set_plays_on_and_keeps_changing() {
        std::thread::scope(|t| {
            for set in songbook() {
                t.spawn(|| {
                    let (sound, notes) = listen(set.name, 7, 600.0, |t| 0.5 + 0.5 * (t * 0.1).sin());
                    assert!(sound.iter().all(|s| s[0].is_finite() && s[0].abs() < 0.5 && s[1].abs() < 0.5), "{}", set.name);
                    // Never too long without music, and never much louder at one time than another.
                    let second = 11_025;
                    let quiet: Vec<bool> = sound.chunks(second).map(|s| size(s) < 0.002).collect();
                    let longest = quiet.split(|q| !q).map(|r| r.len()).max().unwrap();
                    assert!(longest <= 7, "{} is silent for {longest} seconds", set.name);
                    for (i, s) in sound.chunks_exact(second * 20).enumerate().skip(1) {
                        let v = size(s);
                        assert!((0.012..0.11).contains(&v), "{} is {v} loud after {} seconds", set.name, i * 20);
                    }
                    // No two songs running the same, and no two sections alike.
                    let songs: Vec<&String> = notes.iter().filter(|n| !n.starts_with(' ')).collect();
                    assert!(songs.len() >= 3, "{} played {songs:?}", set.name);
                    let name = |s: &str| s.split(" (").next().unwrap().to_string();
                    assert!(songs.windows(2).all(|w| name(w[0]) != name(w[1])), "{songs:?}");
                    // How far to one side the wall of sound leans.
                    let lean = sound.iter().map(|s| (s[0] - s[1]) as f64).sum::<f64>() / sound.len() as f64;
                    assert!(lean.abs() < 0.001);
                });
            }
        });
    }

    #[test]
    fn two_playings_are_never_the_same() {
        let set = songbook()[0].name;
        let (a, na) = listen(set, 1, 60.0, |_| 0.5);
        let (b, nb) = listen(set, 2, 60.0, |_| 0.5);
        assert_ne!(na, nb);
        assert_ne!(a, b);
        assert_eq!(a, listen(set, 1, 60.0, |_| 0.5).0, "though the same seed gives the same music");
    }

    #[test]
    fn it_does_as_it_is_asked() {
        let rate = 11_025.0;
        let mut b = Band::new(rate, 5);
        let mut lot = Lot::default();
        let mut go = |b: &mut Band, seconds: f32| {
            let mut out = Vec::new();
            for _ in 0..(seconds * rate / LOT as f32) as usize {
                b.play(&mut lot);
                out.extend_from_slice(&lot.sound);
            }
            out
        };
        assert!(size(&go(&mut b, 1.0)) < 1e-9, "nothing until it is asked");
        let sets: Vec<_> = songbook().iter().map(|s| s.name).collect();
        b.ask(Ask::Play(Some(sets[0].into())));
        assert!(size(&go(&mut b, 6.0)) > 0.005, "it starts at once");
        let first = b.playing().unwrap();
        b.ask(Ask::Next);
        go(&mut b, 2.0);
        assert_ne!(b.playing().unwrap(), first, "another song when told");
        b.ask(Ask::Play(Some(sets[1].into())));
        go(&mut b, 2.0);
        assert_eq!(b.playing().unwrap().0, 1);
        let name = &songbook()[2].songs[1].name;
        b.ask(Ask::Play(Some(format!("{}/{name}", sets[2]))));
        go(&mut b, 2.0);
        assert_eq!(b.playing().unwrap(), (2, 1), "one song by name");
        b.ask(Ask::Play(Some(sets[1].into())));
        go(&mut b, 2.0);
        b.ask(Ask::Play(None));
        go(&mut b, 1.5);
        assert!(b.playing().is_none() && size(&go(&mut b, 1.0)) < 1e-9, "and it stops");
        b.ask(Ask::Play(Some(sets[1].into())));
        assert!(size(&go(&mut b, 5.0)) > 0.005, "and starts again");
        assert_eq!(b.playing().unwrap().0, 1);
    }

    #[test]
    fn chords_move_no_further_than_they_must() {
        let (one, four) = (Chord { foot: 1, notes: vec![1, 3, 5] }, Chord { foot: 4, notes: vec![4, 6, 8] });
        let major = |s: i32| [0, 2, 4, 5, 7, 9, 11][(s - 1).rem_euclid(7) as usize] + 12 * (s - 1).div_euclid(7);
        let a = voicing(&one, major, &[]);
        let b = voicing(&four, major, &a);
        assert_eq!((a.len(), b.len()), (3, 3));
        let moved: f32 = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum();
        assert!(moved <= 4.0, "{a:?} to {b:?}");
    }
}
