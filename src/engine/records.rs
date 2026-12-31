//! Recordings for the title screen and the menus, where the band does not play. Each is played whole, with a little
//! quiet after it, and then the next. Whoever goes off to a level and comes back hears the rest of the one they left.
//!
//! They are decoded a little at a time on the band's thread, and go into the same lots of sound.

use super::assets;
use super::band::{Ask, Harmony, Lot};
use lewton::inside_ogg::OggStreamReader;
use lewton::samples::InterleavedSamples;
use std::borrow::Cow;
use std::io::Cursor;

/// What to ask for to hear them, in place of a set of songs.
pub const MENU: &str = "menu";

struct Record {
    file: &'static str,
    title: &'static str,
    /// Its home note in semitones from C, for the effects that are in tune with the music.
    home: i32,
}

/// In the order they are played. The game's own tune comes first.
const RECORDS: [Record; 3] = [
    Record { file: "audio/menu/eight_notes.ogg", title: "Eight Notes", home: 0 },
    Record { file: "audio/menu/starlight.ogg", title: "Starlight", home: -6 },
    Record { file: "audio/menu/meadow.ogg", title: "Meadow", home: -5 },
];

/// Seconds of quiet between two, and how long one takes to come in and to go.
const QUIET: f32 = 4.0;
const COMING: f32 = 1.0;
const GOING: f32 = 0.5;

pub fn title(which: usize) -> Option<&'static str> {
    RECORDS.get(which).map(|r| r.title)
}

struct Reader {
    ogg: OggStreamReader<Cursor<Cow<'static, [u8]>>>,
    /// Decoded and not all heard yet, and how far into it we are.
    ready: Vec<[f32; 2]>,
    at: f64,
}

impl Reader {
    fn open(file: &str) -> Result<Self, String> {
        let bytes = assets::get(file).ok_or("it is missing")?;
        let ogg = OggStreamReader::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
        if ogg.ident_hdr.audio_channels != 2 {
            return Err("only stereo is supported".into());
        }
        Ok(Self { ogg, ready: vec![], at: 0.0 })
    }

    fn rate(&self) -> f32 {
        self.ogg.ident_hdr.audio_sample_rate as f32
    }

    /// Decodes until there are this many samples from where we are, or no more to be had.
    fn fetch(&mut self, many: usize) {
        self.ready.drain(..(self.at as usize).min(self.ready.len()));
        self.at = self.at.fract();
        while self.ready.len() < many {
            match self.ogg.read_dec_packet_generic::<InterleavedSamples<f32>>() {
                Ok(Some(p)) => self.ready.extend(p.samples.chunks_exact(2).map(|s| [s[0], s[1]])),
                Ok(None) => break,
                Err(e) => {
                    log::error!("a recording broke off: {e}");
                    break;
                }
            }
        }
    }
}

pub struct Records {
    rate: f32,
    wanted: bool,
    skip: bool,
    volume: f32,
    which: usize,
    reader: Option<Reader>,
    quiet: f32,
}

impl Records {
    pub fn new(rate: f32) -> Self {
        Self { rate, wanted: false, skip: false, volume: 0.0, which: 0, reader: None, quiet: 0.0 }
    }

    pub fn ask(&mut self, a: &Ask) {
        match a {
            Ask::Play(what) => self.wanted = what.as_deref() == Some(MENU),
            Ask::Next => self.skip = self.wanted,
            Ask::Heat(_) | Ask::Fresh => {}
        }
    }

    /// The one being played.
    pub fn playing(&self) -> Option<usize> {
        self.wanted.then_some(self.which)
    }

    /// Whether one is on its way out. The band waits for that.
    pub fn going(&self) -> bool {
        !self.wanted && self.volume > 0.0
    }

    fn next(&mut self, quiet: f32) {
        (self.reader, self.quiet, self.volume, self.skip) = (None, quiet, 0.0, false);
        self.which = (self.which + 1) % RECORDS.len();
    }

    /// Adds what is heard of them to a lot.
    pub fn play(&mut self, lot: &mut Lot) {
        if !self.wanted && self.volume == 0.0 {
            return;
        }
        let n = lot.sound.len();
        let dt = n as f32 / self.rate;
        if self.skip && self.volume == 0.0 {
            self.next(0.0);
        }
        if self.quiet > 0.0 {
            self.quiet -= dt;
            return;
        }
        let record = &RECORDS[self.which];
        if self.reader.is_none() {
            match Reader::open(record.file) {
                Ok(r) => self.reader = Some(r),
                Err(e) => {
                    log::error!("{}: {e}", record.file);
                    return self.next(QUIET);
                }
            }
        }
        let Some(r) = &mut self.reader else { return };
        let step = (r.rate() / self.rate) as f64;
        r.fetch((n as f64 * step) as usize + 3);

        let before = self.volume;
        self.volume = (before + if self.wanted && !self.skip { dt / COMING } else { -dt / GOING }).clamp(0.0, 1.0);
        for (i, to) in lot.sound.iter_mut().enumerate() {
            let k = r.at as usize;
            let Some(a) = r.ready.get(k) else { break };
            let b = r.ready.get(k + 1).unwrap_or(&[0.0; 2]);
            let f = (r.at - k as f64) as f32;
            let gain = before + (self.volume - before) * i as f32 / n as f32;
            for c in 0..2 {
                to[c] += (a[c] + (b[c] - a[c]) * f) * gain;
            }
            r.at += step;
        }
        lot.harmony = Harmony { home: record.home, jingle: record.home, ..Harmony::default() };
        if r.at as usize >= r.ready.len() {
            self.next(QUIET);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::band::{LOT, set_up};

    const RATE: f32 = 48_000.0;

    fn listen(r: &mut Records, seconds: f32) -> Vec<[f32; 2]> {
        let mut all = Vec::new();
        for _ in 0..(seconds * RATE) as usize / LOT {
            let mut lot = Lot::default();
            r.play(&mut lot);
            all.extend(lot.sound);
        }
        all
    }

    fn size(s: &[[f32; 2]]) -> f32 {
        (s.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum::<f32>() / (2 * s.len().max(1)) as f32).sqrt()
    }

    #[test]
    fn every_recording_is_whole_and_no_louder_than_the_band() {
        for record in &RECORDS {
            let mut r = Reader::open(record.file).unwrap_or_else(|e| panic!("{}: {e}", record.file));
            assert_eq!(r.rate(), RATE, "{}", record.title);
            r.fetch(usize::MAX);
            let long = r.ready.len() as f32 / RATE;
            assert!((40.0..120.0).contains(&long), "{} lasts {long} s", record.title);
            let loud = size(&r.ready);
            assert!((0.03..0.12).contains(&loud), "{} is {loud} loud", record.title);
            let end = size(&r.ready[r.ready.len() - 4800..]);
            assert!(end < 0.003, "{} stops dead, at {end}", record.title);
        }
        assert_eq!(assets::names("audio/menu/").count(), RECORDS.len(), "one is never played");
    }

    #[test]
    fn they_come_and_go_with_the_menus_and_carry_on_where_they_were() {
        let mut r = Records::new(RATE);
        assert_eq!(size(&listen(&mut r, 1.0)), 0.0, "nobody asked");
        r.ask(&Ask::Play(Some(MENU.into())));
        assert!(size(&listen(&mut r, 5.0)[4 * RATE as usize..]) > 0.01);
        assert_eq!(r.playing().and_then(title), Some("Eight Notes"));
        r.ask(&Ask::Play(Some("pinelight".into())));
        assert!(r.going() && r.playing().is_none());
        listen(&mut r, GOING + 0.1);
        assert!(!r.going());
        assert_eq!(size(&listen(&mut r, 1.0)), 0.0, "the band has the stage");
        r.ask(&Ask::Play(Some(MENU.into())));
        let all = listen(&mut r, 3.0);
        // A place it had not come to yet, but no more than that: it goes on, and does not begin again.
        let mut whole = Reader::open(RECORDS[0].file).unwrap();
        whole.fetch(10 * RATE as usize);
        let from = (0..10 * RATE as usize).find(|k| (0..200).all(|i| (whole.ready[k + i][0] - all[2 * RATE as usize + i][0]).abs() < 1e-4));
        let from = from.expect("it is the same recording") as f32 / RATE - 2.0;
        assert!((5.0..5.7).contains(&from), "it went on from {from} s");
    }

    #[test]
    fn the_band_and_the_recordings_take_turns() {
        let (leader, stage) = set_up(RATE, 5);
        let hear = |seconds: f32| {
            let mut all = Vec::new();
            for _ in 0..(seconds * RATE) as usize / LOT {
                let lot = stage.lots.recv().unwrap();
                all.extend_from_slice(&lot.sound);
                let _ = stage.spent.try_send(lot);
            }
            all
        };
        for _ in 0..2 {
            leader.ask(Ask::Play(Some(MENU.into())));
            hear(2.5);
            assert_eq!(leader.title(), Some("Eight Notes"));
            assert!(size(&hear(2.0)) > 0.01, "the recording is heard");
            leader.ask(Ask::Play(Some("deep/Slow Light".into())));
            // What was ready when it was asked for, and then half a second of going.
            hear(1.0);
            assert_eq!(leader.title(), Some("Slow Light"));
            assert!(size(&hear(4.0)) > 0.001, "the band is heard");
        }
        leader.ask(Ask::Play(None));
        hear(2.0);
        assert_eq!((leader.title(), size(&hear(1.0))), (None, 0.0), "and nothing is, if nothing is wanted");
    }

    #[test]
    fn one_follows_another_without_a_click() {
        let mut r = Records::new(44_100.0);
        r.ask(&Ask::Play(Some(MENU.into())));
        let mut titles = vec![0];
        let (mut last, mut jump) = ([0.0f32; 2], 0.0f32);
        for i in 0..(270.0 * 44_100.0) as usize / LOT {
            // The third is asked for early, by somebody who has had enough of the second.
            if i == (110.0 * 44_100.0) as usize / LOT {
                r.ask(&Ask::Next);
            }
            let mut lot = Lot::default();
            let before = last;
            r.play(&mut lot);
            for s in lot.sound {
                jump = jump.max((s[0] - last[0]).abs());
                last = s;
            }
            if titles.last() != Some(&r.which) {
                titles.push(r.which);
                let edge = before[0].abs().min(last[0].abs());
                assert!(edge < 0.005, "number {} begins at {edge}", r.which);
            }
        }
        assert_eq!(titles, [0, 1, 2, 0], "all in turn, and round again");
        // Plucked notes are sharp too, so nothing may be sharper than what is in the recordings.
        let sharpest = RECORDS.iter().map(|record| {
            let mut whole = Reader::open(record.file).unwrap();
            whole.fetch(usize::MAX);
            whole.ready.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max)
        });
        let sharpest = sharpest.fold(0.0, f32::max) * RATE / 44_100.0;
        assert!(jump <= sharpest, "a jump of {jump}, and the recordings have none over {sharpest}");
    }
}
