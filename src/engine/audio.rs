//! Sound: a small mixer that owns the audio device's callback. The game sends it messages and never
//! waits for it. Without an audio device the game runs silent.

use super::assets;
use super::band::{self, Ask, Leader, Lot, Stage};
use crate::chance;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{SystemTime, UNIX_EPOCH};

/// Sound effects playing at once; the oldest gives way.
const VOICES: usize = 14;
const SFX_GAIN: f32 = 0.631; // -4 dB
const MUSIC_GAIN: f32 = 0.355; // -9 dB

/// A recording, as left and right pairs.
struct Clip {
    data: Vec<[i16; 2]>,
    rate: f32,
}

impl Clip {
    fn at(&self, pos: f64) -> [f32; 2] {
        let i = pos as usize;
        let f = (pos - i as f64) as f32;
        let s = |k: usize, c: usize| self.data.get(k).map_or(0.0, |v| v[c] as f32 / 32768.0);
        [0, 1].map(|c| s(i, c) + (s(i + 1, c) - s(i, c)) * f)
    }
}

/// How high to play an effect.
enum Pitch {
    /// As a multiple of how it was recorded.
    By(f32),
    /// A step up the scale the band is playing in.
    Step(usize),
    /// Semitones above the band's home note.
    Home(f32),
}

enum Msg {
    Play(Arc<Clip>, Pitch),
    Volumes(f32, f32),
    Tempo(f32),
}

struct Voice {
    clip: Arc<Clip>,
    pos: f64,
    step: f64,
}

struct Mixer {
    rx: Receiver<Msg>,
    rate: f32,
    voices: Vec<Voice>,
    /// The band, what of its playing is being heard, and how far through that we are.
    stage: Option<Stage>,
    lot: Lot,
    at: f64,
    before: [f32; 2],
    /// Effects and music, moving smoothly to where they were set.
    volumes: [f32; 2],
    wanted: [f32; 2],
    /// How fast everything plays, as when a tape is slowed by hand.
    tempo: f32,
    tempo_wanted: f32,
}

impl Mixer {
    fn new(rx: Receiver<Msg>, rate: f32, stage: Option<Stage>) -> Self {
        let voices = Vec::with_capacity(VOICES + 1);
        Self { rx, rate, voices, stage, lot: Lot::default(), at: 0.0, before: [0.0; 2], volumes: [0.0; 2], wanted: [1.0; 2], tempo: 1.0, tempo_wanted: 1.0 }
    }

    /// The band's next moment. If it has fallen behind there is silence, and nobody waits for it.
    fn band(&mut self, tempo: f64) -> [f32; 2] {
        let Some(stage) = &self.stage else { return [0.0; 2] };
        while self.at >= self.lot.sound.len() as f64 {
            let Ok(next) = stage.lots.try_recv() else { return [0.0; 2] };
            self.at -= self.lot.sound.len() as f64;
            self.before = self.lot.sound.last().copied().unwrap_or_default();
            let _ = stage.spent.try_send(std::mem::replace(&mut self.lot, next));
        }
        let i = self.at as usize;
        let f = (self.at - i as f64) as f32;
        let (a, b) = (if i == 0 { self.before } else { self.lot.sound[i - 1] }, self.lot.sound[i]);
        self.at += tempo;
        [0, 1].map(|c| a[c] + (b[c] - a[c]) * f)
    }

    fn fill<T: SizedSample + FromSample<f32>>(&mut self, out: &mut [T], channels: usize) {
        while let Ok(m) = self.rx.try_recv() {
            let rate = self.rate;
            match m {
                Msg::Play(clip, pitch) => {
                    let of = |semitones: f32| 2f32.powf(semitones / 12.0);
                    let tune = &self.lot.harmony;
                    let pitch = match pitch {
                        Pitch::By(p) => p,
                        Pitch::Step(i) => of((tune.home + tune.ladder[i.min(7)]) as f32),
                        Pitch::Home(s) => of(tune.jingle as f32 + s),
                    };
                    if self.voices.len() >= VOICES {
                        self.voices.remove(0);
                    }
                    self.voices.push(Voice { step: (clip.rate * pitch / rate) as f64, pos: 0.0, clip });
                }
                Msg::Volumes(sfx, music) => self.wanted = [sfx, music],
                Msg::Tempo(t) => self.tempo_wanted = t,
            }
        }
        for frame in out.chunks_mut(channels) {
            for (v, w) in self.volumes.iter_mut().zip(self.wanted) {
                *v += (w - *v) * 0.002;
            }
            self.tempo += (self.tempo_wanted - self.tempo) * 0.0006;
            let tempo = self.tempo as f64;
            let mut mix = [0.0f32; 2];
            let gain = SFX_GAIN * self.volumes[0];
            for v in &mut self.voices {
                let s = v.clip.at(v.pos);
                mix = [mix[0] + s[0] * gain, mix[1] + s[1] * gain];
                v.pos += v.step * tempo;
            }
            let music = self.band(tempo);
            let gain = MUSIC_GAIN * self.volumes[1];
            mix = [mix[0] + music[0] * gain, mix[1] + music[1] * gain];
            for (i, to) in frame.iter_mut().enumerate() {
                let v = if channels == 1 { (mix[0] + mix[1]) * 0.5 } else { mix.get(i).copied().unwrap_or(0.0) };
                *to = T::from_sample(soften(v));
            }
        }
        self.voices.retain(|v| v.pos < v.clip.data.len() as f64);
    }
}

/// Leaves ordinary levels alone and rounds off peaks instead of clipping them.
fn soften(v: f32) -> f32 {
    let a = v.abs();
    if a <= 0.8 { v } else { v.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh()) }
}

pub struct Audio {
    tx: Option<Sender<Msg>>,
    _stream: Option<cpal::Stream>,
    effects: HashMap<&'static str, Arc<Clip>>,
    leader: Option<Leader>,
    wanted: Option<String>,
    heat: f32,
    seed: u32,
    tempo: f32,
}

impl Audio {
    pub fn silent() -> Self {
        Self {
            tx: None,
            _stream: None,
            effects: HashMap::new(),
            leader: None,
            wanted: None,
            heat: 0.0,
            seed: 1,
            tempo: 1.0,
        }
    }

    pub fn open() -> Self {
        let (tx, rx) = channel();
        let (stream, leader) = match open_stream(rx) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("no sound: {e}");
                return Self::silent();
            }
        };
        let stem = |n: &'static str| n.rsplit('/').next().unwrap_or(n).split('.').next().unwrap_or(n);
        let mut effects = HashMap::new();
        for name in assets::names("audio/sfx/") {
            let Some(bytes) = assets::get(name) else { continue };
            match read_wav(&bytes) {
                Ok(c) => drop(effects.insert(stem(name), Arc::new(c))),
                Err(e) => log::error!("{name}: {e}"),
            }
        }
        Self { tx: Some(tx), _stream: Some(stream), effects, leader: Some(leader), ..Self::silent() }
    }

    fn send(&self, m: Msg) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(m);
        }
    }

    /// Volumes run from 0 to 1, and halving one sounds about half as loud.
    pub fn set_volumes(&self, sfx: f32, music: f32) {
        self.send(Msg::Volumes(sfx * sfx, music * music));
    }

    /// Plays an effect, its pitch strayed by up to `spread` either way so repeats do not grate.
    pub fn play(&mut self, name: &str, spread: f32) {
        let stray = chance::roll(&mut self.seed) * 2.0 - 1.0;
        self.play_at(name, 1.0 + stray * spread);
    }

    /// Plays an effect higher or lower than it was recorded; 2 is an octave up.
    pub fn play_at(&self, name: &str, pitch: f32) {
        self.play_with(name, Pitch::By(pitch));
    }

    /// Plays an effect some way up the scale of the music, from 0 to 7. It has to be recorded on C.
    pub fn play_step(&self, name: &str, step: usize) {
        self.play_with(name, Pitch::Step(step));
    }

    /// Plays an effect this many semitones above the music's home note. It has to be recorded on C.
    pub fn play_home(&self, name: &str, semitones: f32) {
        self.play_with(name, Pitch::Home(semitones));
    }

    fn play_with(&self, name: &str, pitch: Pitch) {
        if let Some(c) = self.effects.get(name) {
            self.send(Msg::Play(c.clone(), pitch));
        }
    }

    /// Slows everything down or speeds it back up, smoothly. 1 is as recorded.
    pub fn set_tempo(&mut self, tempo: f32) {
        if (self.tempo - tempo).abs() > 0.01 || tempo == 1.0 && self.tempo != 1.0 {
            self.tempo = tempo;
            self.send(Msg::Tempo(tempo));
        }
    }

    fn ask(&self, a: Ask) {
        if let Some(l) = &self.leader {
            l.ask(a);
        }
    }

    /// Has the band play from a set of songs, or stop. "set/Name" asks for one song. Asking for what
    /// is already being played changes nothing.
    pub fn set_music(&mut self, set: Option<&str>) {
        if self.wanted.as_deref() != set {
            self.wanted = set.map(String::from);
            self.ask(Ask::Play(self.wanted.clone()));
        }
    }

    /// Tells the band how much is going on, from 0 to 1. It answers within a beat or two.
    pub fn set_heat(&mut self, heat: f32) {
        if (self.heat - heat).abs() > 0.02 {
            self.heat = heat;
            self.ask(Ask::Heat(heat));
        }
    }

    /// Tells the band that this is somewhere new.
    pub fn fresh(&self) {
        self.ask(Ask::Fresh);
    }

    pub fn next_song(&self) {
        self.ask(Ask::Next);
    }

    /// The name of the song being played.
    pub fn song(&self) -> Option<&'static str> {
        self.leader.as_ref()?.title()
    }
}

fn open_stream(rx: Receiver<Msg>) -> Result<(cpal::Stream, Leader), String> {
    let device = cpal::default_host().default_output_device().ok_or("no output device")?;
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    // Songs come in a different order every time.
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    let (leader, stage) = band::set_up(config.sample_rate as f32, seed);
    let mixer = Mixer::new(rx, config.sample_rate as f32, Some(stage));
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, config, mixer),
        SampleFormat::I16 => build::<i16>(&device, config, mixer),
        SampleFormat::I32 => build::<i32>(&device, config, mixer),
        SampleFormat::U16 => build::<u16>(&device, config, mixer),
        other => Err(format!("unsupported sample format {other}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, leader))
}

fn build<T: SizedSample + FromSample<f32> + Send + 'static>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut mixer: Mixer,
) -> Result<cpal::Stream, String> {
    let channels = config.channels as usize;
    let fill = move |data: &mut [T], _: &cpal::OutputCallbackInfo| mixer.fill(data, channels);
    device.build_output_stream(config, fill, |e| log::warn!("audio stream: {e}"), None).map_err(|e| e.to_string())
}

/// Reads a 16-bit WAV file.
fn read_wav(bytes: &[u8]) -> Result<Clip, String> {
    let word = |at: usize| bytes.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or("cut short");
    let long = |at: usize| Ok::<usize, String>(word(at)? | word(at + 2)? << 16);
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err("not a WAV file".into());
    }
    let (mut at, mut channels, mut rate) = (12, 0, 0);
    while at + 8 <= bytes.len() {
        let size = long(at + 4)?;
        let body = at + 8;
        match &bytes[at..at + 4] {
            b"fmt " => {
                (channels, rate) = (word(body + 2)?, long(body + 4)?);
                if word(body)? != 1 && word(body)? != 0xFFFE || word(body + 14)? != 16 || channels == 0 {
                    return Err("only 16-bit sound is supported".into());
                }
            }
            b"data" if channels > 0 => {
                let data = &bytes[body..(body + size).min(bytes.len())];
                let frame = |f: &[u8]| {
                    let s = |c: usize| i16::from_le_bytes([f[c * 2], f[c * 2 + 1]]);
                    [s(0), s(1.min(channels - 1))]
                };
                return Ok(Clip { data: data.chunks_exact(channels * 2).map(frame).collect(), rate: rate as f32 });
            }
            _ => {}
        }
        at = body + size + size % 2;
    }
    Err("there is no sound in it".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::sync_channel;

    /// Lots go round and round between the band and the mixer. Nothing may be lost or added on the way,
    /// however often they have been round.
    #[test]
    fn music_has_no_gaps_where_lots_meet() {
        let (send, lots) = sync_channel(4);
        let (spent, back) = sync_channel(4);
        let mut m = Mixer::new(channel().1, 48_000.0, Some(Stage { lots, spent }));
        m.volumes = [1.0; 2];
        let mut n = 0;
        let mut fill = |mut lot: Lot| {
            for s in &mut lot.sound {
                n += 1;
                *s = [0.1 + n as f32 * 1e-6; 2];
            }
            send.send(lot).unwrap();
        };
        (0..3).for_each(|_| fill(Lot::default()));
        let mut heard = Vec::new();
        for _ in 0..40 {
            let mut out = vec![0.0f32; band::LOT * 2];
            m.fill(&mut out, 2);
            heard.extend(out.iter().step_by(2).map(|v| v / MUSIC_GAIN));
            back.try_iter().for_each(&mut fill);
        }
        let from = heard.iter().position(|v| *v > 0.05).unwrap();
        for (i, w) in heard[from + 1..].windows(2).enumerate() {
            assert!((w[1] - w[0]).abs() < 1e-4, "a jump from {} to {} after {i} samples", w[0], w[1]);
        }
    }

    #[test]
    fn every_sound_can_be_read() {
        let mut n = 0;
        for name in assets::names("audio/sfx/") {
            let bytes = assets::get(name).unwrap();
            let clip = read_wav(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(clip.data.iter().any(|s| s[0].abs() > 1000), "{name} is silent");
            n += 1;
        }
        assert!(n >= 17, "only {n} sounds");
    }

    #[test]
    fn the_mixer_never_clips_and_effects_end() {
        let (tx, rx) = channel();
        let mut m = Mixer::new(rx, 48_000.0, None);
        let loud = Arc::new(Clip { data: vec![[30_000, -30_000]; 1000], rate: 48_000.0 });
        (0..20).for_each(|_| tx.send(Msg::Play(loud.clone(), Pitch::By(1.0))).unwrap());
        let mut out = vec![0.0f32; 9600];
        m.fill(&mut out, 2);
        assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
        assert!(out[100].abs() > 0.1 && m.voices.is_empty(), "effects are heard, and end");
    }

    #[test]
    fn the_band_is_heard_and_effects_are_in_its_key() {
        let (send, lots) = channel();
        let (spent, back) = sync_channel(8);
        let (tx, rx) = channel();
        let mut m = Mixer::new(rx, 48_000.0, Some(Stage { lots, spent }));
        // The silence it begins with is over.
        m.at = m.lot.sound.len() as f64;
        // A slope, so that anything skipped or played twice would show.
        for k in 0..4 {
            let sound = (0..100).map(|i| [(k * 100 + i) as f32 * 1e-3, 0.0]).collect();
            send.send(Lot { sound, harmony: band::Harmony { home: -5, jingle: 7, ladder: [0, 2, 4, 7, 9, 12, 14, 16] } }).unwrap();
        }
        (m.volumes, m.tempo, m.tempo_wanted) = ([1.0; 2], 0.75, 0.75);
        let mut out = vec![0.0f32; 1000];
        m.fill(&mut out, 2);
        for (i, f) in out.chunks(2).enumerate().skip(2) {
            let want = (i as f32 * 0.75 - 1.0) * 1e-3 * MUSIC_GAIN;
            assert!((f[0] - want).abs() < 1e-5, "sample {i}: {} not {want}", f[0]);
        }
        assert_eq!(back.try_iter().count(), 4, "lots go back to be used again");
        let clip = Arc::new(Clip { data: vec![[1000; 2]; 1000], rate: 48_000.0 });
        tx.send(Msg::Play(clip.clone(), Pitch::Step(5))).unwrap();
        tx.send(Msg::Play(clip, Pitch::Home(-7.0))).unwrap();
        m.fill(&mut out[..2], 2);
        let steps: Vec<f64> = m.voices.iter().map(|v| v.step).collect();
        assert!((steps[0] - 2f64.powf(7.0 / 12.0)).abs() < 1e-5 && (steps[1] - 1.0).abs() < 1e-5, "{steps:?}");
        // Running out is silence, not a stop.
        let mut rest = vec![0.5f32; 2000];
        m.fill(&mut rest, 2);
        assert!(rest[1998..].iter().all(|v| v.abs() < 1.0));
    }
}
