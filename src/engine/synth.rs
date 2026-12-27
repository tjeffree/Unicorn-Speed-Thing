//! Instruments. Every note is made as it is played, so the band can play anything at any pitch, and
//! the whole of the music takes up less room than one picture.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

/// Notes sounding at once; the oldest gives way.
const VOICES: usize = 72;
/// Points in one turn of a wave.
const TURN: usize = 1024;

/// How a note is made.
enum Making {
    /// Struck and left to ring: overtones, each with its loudness and how fast it dies away (per second).
    Struck { parts: &'static [(f32, f32, f32)], attack: f32, damped: bool },
    /// Held: a wave that starts bright and settles, with copies slightly out of tune.
    Held {
        shape: Shape,
        /// Where the overtones begin to be lost, in Hz, at rest and at the start of the note.
        dark: f32,
        bright: f32,
        copies: &'static [f32],
        attack: f32,
        release: f32,
        /// What it settles to, and how fast.
        settle: (f32, f32),
        vibrato: f32,
        breath: f32,
    },
    /// A string: a burst of noise going round and round, losing its edge.
    String { soft: f32, ring: f32, place: f32 },
}

#[derive(Clone, Copy)]
enum Shape {
    Square,
    Pulse,
    Saw,
    Soft,
    Reed,
    Organ,
}

struct Instrument {
    name: &'static str,
    making: Making,
    /// Evens out how loud they sound.
    gain: f32,
    /// The notes it is happiest playing, as MIDI numbers.
    range: (f32, f32),
}

const ONE: &[f32] = &[1.0];
const WIDE: &[f32] = &[0.9962, 1.0, 1.0045];
const PAIR: &[f32] = &[0.998, 1.0022];

macro_rules! held {
    ($name:literal, $gain:literal, $lo:literal..$hi:literal, $shape:ident, $dark:literal, $bright:literal, $copies:ident, $attack:literal, $release:literal, $settle:expr, $vibrato:literal, $breath:literal) => {
        Instrument {
            name: $name,
            gain: $gain,
            range: ($lo, $hi),
            making: Making::Held {
                shape: Shape::$shape,
                dark: $dark,
                bright: $bright,
                copies: $copies,
                attack: $attack,
                release: $release,
                settle: $settle,
                vibrato: $vibrato,
                breath: $breath,
            },
        }
    };
}

macro_rules! struck {
    ($name:literal, $gain:literal, $lo:literal..$hi:literal, $attack:literal, $damped:literal, $parts:expr) => {
        Instrument { name: $name, gain: $gain, range: ($lo, $hi), making: Making::Struck { parts: $parts, attack: $attack, damped: $damped } }
    };
}

macro_rules! string {
    ($name:literal, $gain:literal, $lo:literal..$hi:literal, $soft:literal, $ring:literal, $place:literal) => {
        Instrument { name: $name, gain: $gain, range: ($lo, $hi), making: Making::String { soft: $soft, ring: $ring, place: $place } }
    };
}

static INSTRUMENTS: &[Instrument] = &[
    // For tunes.
    held!("lead", 0.68, 60.0..84.0, Square, 1500.0, 3000.0, ONE, 0.008, 0.09, (0.65, 4.0), 0.006, 0.0),
    held!("chip", 0.72, 60.0..84.0, Pulse, 1800.0, 3400.0, PAIR, 0.004, 0.06, (0.55, 5.0), 0.004, 0.0),
    held!("flute", 0.64, 62.0..88.0, Soft, 900.0, 1700.0, ONE, 0.045, 0.13, (0.92, 3.0), 0.008, 0.05),
    held!("reed", 0.56, 52.0..79.0, Reed, 1300.0, 2200.0, ONE, 0.03, 0.10, (0.88, 3.0), 0.005, 0.02),
    held!("horns", 0.54, 48.0..76.0, Saw, 900.0, 2600.0, PAIR, 0.02, 0.12, (0.80, 2.2), 0.004, 0.0),
    // A fairground organ, blown by steam, and an accordion.
    held!("calliope", 0.52, 60.0..86.0, Organ, 1700.0, 2300.0, PAIR, 0.025, 0.08, (0.95, 2.0), 0.011, 0.06),
    held!("squeeze", 0.50, 52.0..80.0, Reed, 1500.0, 2300.0, WIDE, 0.035, 0.09, (0.90, 2.0), 0.0, 0.0),
    held!("whistle", 0.80, 72.0..93.0, Soft, 500.0, 800.0, ONE, 0.03, 0.10, (0.95, 3.0), 0.010, 0.04),
    struck!("musicbox", 1.00, 72.0..96.0, 0.002, false, &[(1.0, 1.0, 3.4), (2.0, 0.22, 6.0), (6.27, 0.10, 22.0)]),
    struck!("celesta", 1.15, 67.0..93.0, 0.004, false, &[(1.0, 1.0, 4.5), (2.0, 0.10, 5.0), (4.0, 0.20, 11.0)]),
    struck!("bell", 0.80, 67.0..91.0, 0.003, false, &[(1.0, 1.0, 2.4), (2.0, 0.4, 3.5), (2.76, 0.28, 5.0), (5.4, 0.12, 9.0)]),
    struck!("vibes", 0.83, 60.0..86.0, 0.003, false, &[(1.0, 1.0, 2.2), (4.0, 0.22, 7.0), (10.0, 0.05, 25.0)]),
    struck!("marimba", 1.40, 55.0..84.0, 0.002, false, &[(1.0, 1.0, 8.0), (3.93, 0.35, 26.0), (9.2, 0.08, 60.0)]),
    struck!("kalimba", 1.20, 60.0..86.0, 0.002, false, &[(1.0, 1.0, 4.8), (2.0, 0.12, 8.0), (5.6, 0.22, 34.0), (0.5, 0.10, 9.0)]),
    struck!("glass", 0.72, 69.0..95.0, 0.012, false, &[(1.0, 1.0, 1.5), (2.0, 0.05, 2.0), (3.01, 0.10, 3.0)]),
    // For chords and for runs.
    struck!("piano", 0.76, 50.0..82.0, 0.003, true, &[(1.0, 1.0, 1.7), (2.0, 0.30, 2.6), (3.0, 0.10, 4.0), (7.0, 0.08, 13.0)]),
    held!("pluck", 1.20, 55.0..86.0, Soft, 1500.0, 3800.0, ONE, 0.002, 0.10, (0.03, 6.5), 0.0, 0.0),
    string!("harp", 1.60, 52.0..88.0, 0.42, 2.2, 0.5),
    string!("oud", 1.45, 45.0..76.0, 0.26, 1.0, 0.14),
    string!("guitar", 1.40, 48.0..79.0, 0.36, 1.7, 0.27),
    held!("pad", 0.62, 52.0..79.0, Saw, 700.0, 1000.0, WIDE, 0.35, 0.60, (1.0, 1.0), 0.0, 0.0),
    held!("snow", 0.90, 52.0..81.0, Soft, 420.0, 520.0, WIDE, 0.60, 0.95, (1.0, 1.0), 0.0, 0.0),
    held!("strings", 0.52, 50.0..81.0, Saw, 1300.0, 1900.0, WIDE, 0.16, 0.40, (0.85, 1.5), 0.004, 0.0),
    held!("organ", 0.44, 50.0..79.0, Organ, 1300.0, 1700.0, PAIR, 0.03, 0.12, (0.9, 2.0), 0.003, 0.0),
    held!("air", 0.74, 60.0..84.0, Soft, 700.0, 700.0, WIDE, 0.45, 0.80, (1.0, 1.0), 0.003, 0.10),
    // For the ground floor.
    held!("bass", 0.92, 31.0..52.0, Soft, 420.0, 900.0, ONE, 0.006, 0.06, (0.55, 5.0), 0.0, 0.0),
    held!("round", 0.95, 29.0..50.0, Soft, 160.0, 260.0, ONE, 0.012, 0.09, (0.75, 3.0), 0.0, 0.0),
    held!("buzz", 0.95, 31.0..52.0, Pulse, 300.0, 1100.0, PAIR, 0.004, 0.05, (0.5, 6.0), 0.0, 0.0),
    string!("upright", 1.35, 31.0..52.0, 0.46, 0.9, 0.3),
    struck!("toll", 0.50, 40.0..64.0, 0.012, false, &[(0.5, 0.45, 0.9), (1.0, 1.0, 1.3), (2.0, 0.5, 2.2), (3.0, 0.16, 3.5), (4.0, 0.10, 5.0)]),
];

/// One of the drums: the letter songs know it by, how loud it should be beside the others, and how far
/// to one side it stands.
pub struct Drum {
    letter: char,
    pub weight: f32,
    pub side: f32,
}

const fn beat(letter: char, weight: f32, side: f32) -> Drum {
    Drum { letter, weight, side }
}

static DRUMS: [Drum; 18] = [
    beat('k', 1.05, 0.0),
    beat('K', 0.9, 0.0),
    beat('s', 0.62, 0.0),
    beat('r', 0.42, 0.0),
    beat('q', 0.45, -0.3),
    beat('h', 0.34, 0.25),
    beat('H', 0.26, 0.25),
    beat('z', 0.42, -0.3),
    beat('d', 0.85, 0.0),
    beat('t', 0.85, 0.3),
    beat('b', 0.42, -0.32),
    beat('c', 0.55, 0.0),
    beat('i', 0.25, 0.0),
    beat('m', 0.85, -0.2),
    beat('M', 0.85, 0.2),
    beat('g', 0.3, 0.5),
    beat('u', 0.55, -0.32),
    beat('U', 0.55, 0.3),
];

pub fn drum(letter: char) -> Option<&'static Drum> {
    DRUMS.iter().find(|d| d.letter == letter)
}

/// One of the instruments.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Player(u8);

impl Player {
    pub fn named(name: &str) -> Option<Self> {
        INSTRUMENTS.iter().position(|i| i.name == name).map(|i| Player(i as u8))
    }

    pub fn all() -> impl Iterator<Item = Self> {
        (0..INSTRUMENTS.len()).map(|i| Player(i as u8))
    }

    pub fn name(self) -> &'static str {
        INSTRUMENTS[self.0 as usize].name
    }

    /// Whether it can hold a chord for a whole bar.
    pub fn holds(self) -> bool {
        matches!(INSTRUMENTS[self.0 as usize].making, Making::Held { settle, .. } if settle.0 > 0.5)
    }

    pub fn range(self) -> (f32, f32) {
        INSTRUMENTS[self.0 as usize].range
    }

    /// How many octaves to move a phrase for it to sit where this instrument sounds best.
    pub fn octaves(self, low: f32, high: f32) -> f32 {
        let (lo, hi) = self.range();
        (((lo + hi) - (low + high)) / 24.0).round() * 12.0
    }
}

/// Where a sound goes: how loud, how far to one side (-1 to 1), and how much of it echoes.
#[derive(Clone, Copy)]
pub struct Place {
    pub gain: f32,
    pub pan: f32,
    pub echo: f32,
    pub room: f32,
}

struct Part {
    turn: [f32; 2],
    by: [f32; 2],
    amp: f32,
}

enum Body {
    Struck(Vec<Part>),
    Held {
        wave: Arc<Wave>,
        phase: [f32; 3],
        step: [f32; 3],
        copies: usize,
        settle: (f32, f32),
        vibrato: f32,
        breath: f32,
        wind: f32,
        scale: f32,
    },
    String { line: Vec<f32>, at: usize, between: f32, last: f32, keep: f32, soft: f32 },
    Hit { sound: Arc<[f32]>, at: f32, step: f32 },
}

/// One turn of a wave, settled and bright.
type Wave = Vec<[f32; 2]>;

struct Voice {
    body: Body,
    /// Samples until it starts, how many it has played, when it is let go, and when it is over.
    wait: usize,
    age: usize,
    hold: usize,
    end: usize,
    attack: f32,
    release: f32,
    sides: [f32; 2],
    echo: f32,
    room: f32,
}

pub struct Synth {
    rate: f32,
    voices: Vec<Voice>,
    waves: HashMap<(u8, i32), Arc<Wave>>,
    kit: Vec<(char, Arc<[f32]>)>,
    echo: Echo,
    room: Room,
    seed: u32,
    mono: Vec<f32>,
    to_echo: Vec<[f32; 2]>,
    to_room: Vec<[f32; 2]>,
}

fn hiss(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed as f32 / u32::MAX as f32 * 2.0 - 1.0
}

pub fn hertz(note: f32) -> f32 {
    440.0 * 2f32.powf((note - 69.0) / 12.0)
}

impl Synth {
    pub fn new(rate: f32) -> Self {
        Self {
            rate,
            voices: Vec::with_capacity(VOICES + 1),
            waves: HashMap::new(),
            kit: kit(rate),
            echo: Echo::new(rate),
            room: Room::new(rate),
            seed: 0x2545_F491,
            mono: Vec::new(),
            to_echo: Vec::new(),
            to_room: Vec::new(),
        }
    }

    /// How the place sounds: seconds between echoes, how much of each comes back, and how long the
    /// room rings.
    pub fn space(&mut self, echo: f32, back: f32, ring: f32) {
        self.echo.set(echo * self.rate, back);
        self.room.set(ring, self.rate);
    }

    /// Lets every note go.
    pub fn hush(&mut self) {
        self.voices.retain(|v| v.wait == 0);
        for v in &mut self.voices {
            v.hold = v.hold.min(v.age);
            v.release = v.release.max(0.25 * self.rate);
            v.end = v.end.min(v.hold + v.release as usize);
        }
    }

    fn add(&mut self, v: Voice) {
        if self.voices.len() >= VOICES {
            self.voices.remove(0);
        }
        self.voices.push(v);
    }

    /// Plays a note `wait` samples from now for `long` seconds.
    pub fn play(&mut self, who: Player, note: f32, long: f32, wait: usize, at: Place) {
        let what = &INSTRUMENTS[who.0 as usize];
        let (f, rate) = (hertz(note), self.rate);
        let samples = |s: f32| (s * rate) as usize;
        let hold = samples(long);
        let (body, attack, release, hold, end) = match &what.making {
            Making::Struck { parts, attack, damped } => {
                let quick = (f / 440.0).powf(0.35);
                let part = |&(ratio, amp, dies): &(f32, f32, f32)| {
                    let (s, c) = (TAU * f * ratio / rate).sin_cos();
                    let fade = (-dies * quick / rate).exp();
                    Part { turn: [0.0, 1.0], by: [s * fade, c * fade], amp }
                };
                // Over when a thousandth is left.
                let slowest = parts.iter().map(|p| p.2).fold(f32::MAX, f32::min).max(0.5) * quick;
                let parts: Vec<Part> = parts.iter().filter(|p| f * p.0 < rate * 0.42).map(part).collect();
                let rings = samples(6.0 / slowest);
                let (hold, release) = if *damped { (hold, 0.14 * rate) } else { (rings - samples(0.05), 0.05 * rate) };
                (Body::Struck(parts), *attack, release, hold, (hold + release as usize).min(rings))
            }
            Making::Held { copies, attack, release, settle, vibrato, breath, .. } => {
                let wave = self.wave(who, note);
                let mut step = [0.0; 3];
                let mut phase = [0.0; 3];
                for (i, c) in copies.iter().enumerate() {
                    step[i] = f * c / rate;
                    phase[i] = if copies.len() > 1 { (hiss(&mut self.seed) + 1.0) * 0.5 } else { 0.0 };
                }
                let body = Body::Held {
                    wave,
                    phase,
                    step,
                    copies: copies.len(),
                    settle: *settle,
                    vibrato: *vibrato,
                    breath: *breath,
                    wind: 0.0,
                    scale: 1.0 / (copies.len() as f32).sqrt(),
                };
                (body, *attack, release * rate, hold, hold + samples(*release))
            }
            Making::String { soft, ring, place } => {
                let ring = ring * (220.0 / f).powf(0.35);
                let turn = (rate / f - soft).max(4.0);
                let long = turn.ceil() as usize;
                let mut line: Vec<f32> = (0..long).map(|_| hiss(&mut self.seed)).collect();
                // Where the string is plucked takes some overtones out of it.
                let away = ((long as f32 * place) as usize).max(1);
                let before = line.clone();
                (0..long).for_each(|i| line[i] -= before[(i + long - away) % long] * 0.9);
                for _ in 0..2 {
                    let mut last = line[long - 1];
                    for v in &mut line {
                        last = *v * 0.35 + last * 0.65;
                        *v = last;
                    }
                }
                let middle = line.iter().sum::<f32>() / long as f32;
                let size = (line.iter().map(|v| v * v).sum::<f32>() / long as f32).sqrt().max(1e-6);
                line.iter_mut().for_each(|v| *v = (*v - middle) / size * 0.6);
                let keep = 10f32.powf(-3.0 / (f * ring));
                let body = Body::String { line, at: 0, between: long as f32 - turn, last: 0.0, keep, soft: *soft };
                (body, 0.001, 0.12 * rate, samples(ring) - samples(0.12), samples(ring))
            }
        };
        let place = sides(at.pan, at.gain * what.gain);
        self.add(Voice {
            body,
            wait,
            age: 0,
            hold,
            end: end.max(1),
            attack: attack * rate,
            release: release.max(1.0),
            sides: place,
            echo: at.echo,
            room: at.room,
        });
    }

    /// Plays one of the drums, by its letter.
    pub fn hit(&mut self, drum: char, wait: usize, pitch: f32, at: Place) {
        let Some((_, sound)) = self.kit.iter().find(|k| k.0 == drum) else { return };
        let (sound, end) = (sound.clone(), (sound.len() as f32 / pitch) as usize);
        self.add(Voice {
            body: Body::Hit { sound, at: 0.0, step: pitch },
            wait,
            age: 0,
            hold: end,
            end,
            attack: 0.0,
            release: 1.0,
            sides: sides(at.pan, at.gain),
            echo: at.echo,
            room: at.room,
        });
    }

    /// The wave a held instrument makes at a pitch, drawn the first time it is needed.
    fn wave(&mut self, who: Player, note: f32) -> Arc<Wave> {
        let key = (who.0, note.round() as i32);
        if let Some(w) = self.waves.get(&key) {
            return w.clone();
        }
        let Making::Held { shape, dark, bright, .. } = &INSTRUMENTS[who.0 as usize].making else { unreachable!() };
        let f = hertz(note);
        let mut wave = vec![[0.0f32; 2]; TURN + 1];
        for n in 1..=24usize {
            let h = n as f32;
            // None so high that it would fold back down.
            if f * h > self.rate * 0.42 {
                break;
            }
            let amp = match shape {
                Shape::Square => (n % 2) as f32 / h,
                Shape::Pulse => (h * PI * 0.25).sin() / h * 1.2,
                Shape::Saw => 1.0 / h.powf(1.35),
                Shape::Soft => [1.0, 0.35, 0.18, 0.06, 0.03].get(n - 1).copied().unwrap_or(0.0),
                Shape::Reed => [1.0, 0.12, 0.55, 0.10, 0.28, 0.08, 0.14, 0.04, 0.07].get(n - 1).copied().unwrap_or(0.0),
                Shape::Organ => [1.0, 0.7, 0.35, 0.3, 0.0, 0.15, 0.0, 0.12].get(n - 1).copied().unwrap_or(0.0),
            };
            if amp == 0.0 {
                continue;
            }
            let through = |corner: f32| amp / (1.0 + (f * h / corner).powi(2));
            // The lowest is never lost, or high notes would vanish.
            let first = |v: f32| if n == 1 { amp * 0.5 + v * 0.5 } else { v };
            let amps = [first(through(*dark)), first(through(*bright))];
            for (i, w) in wave.iter_mut().enumerate() {
                let s = (TAU * h * i as f32 / TURN as f32).sin();
                w[0] += s * amps[0];
                w[1] += s * amps[1];
            }
        }
        let wave = Arc::new(wave);
        self.waves.insert(key, wave.clone());
        wave
    }

    /// Adds what is sounding to `out`.
    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        let n = out.len();
        self.to_echo.clear();
        self.to_echo.resize(n, [0.0; 2]);
        self.to_room.clear();
        self.to_room.resize(n, [0.0; 2]);
        self.mono.resize(n, 0.0);
        for v in &mut self.voices {
            if v.wait >= n {
                v.wait -= n;
                continue;
            }
            let from = std::mem::take(&mut v.wait);
            let mono = &mut self.mono[..n - from];
            v.body.sound(mono, v.age, self.rate, &mut self.seed);
            for (i, s) in mono.iter().enumerate() {
                let age = v.age + i;
                if age >= v.end {
                    break;
                }
                let rise = if (age as f32) < v.attack { age as f32 / v.attack } else { 1.0 };
                let fall = if age > v.hold { (1.0 - (age - v.hold) as f32 / v.release).max(0.0) } else { 1.0 };
                let s = s * rise * fall * fall;
                let (l, r) = (s * v.sides[0], s * v.sides[1]);
                let to = from + i;
                out[to][0] += l;
                out[to][1] += r;
                self.to_echo[to][0] += l * v.echo;
                self.to_echo[to][1] += r * v.echo;
                self.to_room[to][0] += l * v.room;
                self.to_room[to][1] += r * v.room;
            }
            v.age += n - from;
        }
        self.voices.retain(|v| v.age < v.end);
        for i in 0..n {
            let e = self.echo.turn(self.to_echo[i]);
            // The room hears the echoes too.
            let r = self.room.turn([self.to_room[i][0] + e[0] * 0.3, self.to_room[i][1] + e[1] * 0.3]);
            out[i][0] += e[0] + r[0];
            out[i][1] += e[1] + r[1];
        }
    }

    /// How many notes are sounding.
    pub fn busy(&self) -> usize {
        self.voices.len()
    }
}

fn sides(pan: f32, gain: f32) -> [f32; 2] {
    let (r, l) = ((pan.clamp(-1.0, 1.0) + 1.0) * PI / 4.0).sin_cos();
    [l * gain, r * gain]
}

impl Body {
    /// Makes the next samples, before they are shaped.
    fn sound(&mut self, out: &mut [f32], age: usize, rate: f32, seed: &mut u32) {
        match self {
            Body::Struck(parts) => {
                out.fill(0.0);
                for p in parts {
                    let [mut s, mut c] = p.turn;
                    for o in out.iter_mut() {
                        *o += s * p.amp;
                        (s, c) = (s * p.by[1] + c * p.by[0], c * p.by[1] - s * p.by[0]);
                    }
                    p.turn = [s, c];
                }
            }
            Body::Held { wave, phase, step, copies, settle, vibrato, breath, wind, scale } => {
                const GROUP: usize = 32;
                for (g, part) in out.chunks_mut(GROUP).enumerate() {
                    let x = (age + g * GROUP) as f32 / rate;
                    let fresh = (-settle.1 * x).exp();
                    let level = (settle.0 + (1.0 - settle.0) * fresh) * *scale;
                    // The voice waits a moment before it starts to waver.
                    let waver = 1.0 + *vibrato * (TAU * 5.2 * x).sin() * (x / 0.35 - 0.5).clamp(0.0, 1.0);
                    part.fill(0.0);
                    for k in 0..*copies {
                        let by = step[k] * waver;
                        let mut at = phase[k];
                        for o in part.iter_mut() {
                            let p = at * TURN as f32;
                            let (i, f) = (p as usize, p.fract());
                            let (a, b) = (wave[i], wave[i + 1]);
                            let settled = a[0] + (b[0] - a[0]) * f;
                            let bright = a[1] + (b[1] - a[1]) * f;
                            *o += (settled + (bright - settled) * fresh) * level;
                            at += by;
                            at -= at.floor();
                        }
                        phase[k] = at;
                    }
                    if *breath > 0.0 {
                        for o in part.iter_mut() {
                            *wind += (hiss(seed) - *wind) * 0.22;
                            *o += *wind * *breath;
                        }
                    }
                }
            }
            Body::String { line, at, between, last, keep, soft } => {
                let n = line.len();
                for o in out {
                    let (a, b) = (line[*at], line[(*at + 1) % n]);
                    let v = a + (b - a) * *between;
                    let next = (v * (1.0 - *soft) + *last * *soft) * *keep;
                    *last = v;
                    line[*at] = next;
                    *at = (*at + 1) % n;
                    *o = v;
                }
            }
            Body::Hit { sound, at, step } => {
                for o in out {
                    let i = *at as usize;
                    let s = |k: usize| sound.get(k).copied().unwrap_or(0.0);
                    *o = s(i) + (s(i + 1) - s(i)) * at.fract();
                    *at += *step;
                }
            }
        }
    }
}

// ---------------------------------------------------------------- echoes

/// Goes from side to side, duller each time.
struct Echo {
    line: Vec<[f32; 2]>,
    at: usize,
    long: usize,
    back: f32,
    dull: [f32; 2],
}

impl Echo {
    fn new(rate: f32) -> Self {
        Self { line: vec![[0.0; 2]; (rate * 1.6) as usize], at: 0, long: (rate * 0.4) as usize, back: 0.35, dull: [0.0; 2] }
    }

    fn set(&mut self, long: f32, back: f32) {
        self.long = (long as usize).clamp(1, self.line.len() - 1);
        self.back = back.min(0.7);
    }

    fn turn(&mut self, v: [f32; 2]) -> [f32; 2] {
        let n = self.line.len();
        let old = self.line[(self.at + n - self.long) % n];
        for c in 0..2 {
            self.dull[c] += (old[c] - self.dull[c]) * 0.45;
        }
        self.line[self.at] = [v[0] + self.dull[1] * self.back, v[1] * 0.4 + v[0] * 0.3 + self.dull[0] * self.back];
        self.at = (self.at + 1) % n;
        [self.dull[1] * 0.8, self.dull[0] * 0.8]
    }
}

/// Eight paths of different lengths, each feeding all the others.
struct Room {
    lines: [Vec<f32>; 8],
    at: [usize; 8],
    keep: [f32; 8],
    dull: [f32; 8],
}

impl Room {
    fn new(rate: f32) -> Self {
        let lengths = [1031, 1327, 1523, 1871, 2053, 2311, 2539, 2803];
        let mut r = Self {
            lines: lengths.map(|n| vec![0.0; (n as f32 * rate / 44_100.0) as usize]),
            at: [0; 8],
            keep: [0.0; 8],
            dull: [0.0; 8],
        };
        r.set(1.6, rate);
        r
    }

    fn set(&mut self, ring: f32, rate: f32) {
        for (k, l) in self.keep.iter_mut().zip(&self.lines) {
            *k = 10f32.powf(-3.0 * l.len() as f32 / (ring.max(0.2) * rate));
        }
    }

    fn turn(&mut self, v: [f32; 2]) -> [f32; 2] {
        let mut heard = [0.0f32; 8];
        for i in 0..8 {
            self.dull[i] += (self.lines[i][self.at[i]] - self.dull[i]) * 0.55;
            heard[i] = self.dull[i] * self.keep[i];
        }
        let shared = heard.iter().sum::<f32>() * 0.25;
        for i in 0..8 {
            // Far too quiet to hear, and it keeps the numbers from becoming slow to work with.
            self.lines[i][self.at[i]] = v[i % 2] + heard[i] - shared + 1e-18;
            self.at[i] = (self.at[i] + 1) % self.lines[i].len();
        }
        let l = heard[0] - heard[2] + heard[4] - heard[6];
        let r = heard[1] - heard[3] + heard[5] - heard[7];
        [l * 0.35, r * 0.35]
    }
}

// ---------------------------------------------------------------- drums

/// Noise with the lows and highs taken off, as loud as it can be.
fn wash(rate: f32, long: f32, mut seed: u32, low: f32, high: f32) -> Vec<f32> {
    let coefficient = |f: f32| 1.0 - (-TAU * f / rate).exp();
    let (lo, hi) = (coefficient(low), coefficient(high.min(rate * 0.45)));
    let (mut a, mut b) = ([0.0f32; 2], [0.0f32; 2]);
    let mut out: Vec<f32> = (0..(rate * long) as usize)
        .map(|_| {
            let mut v = hiss(&mut seed);
            for k in 0..2 {
                b[k] += (v - b[k]) * hi;
                v = b[k];
                a[k] += (v - a[k]) * lo;
                v -= a[k];
            }
            v
        })
        .collect();
    let top = out.iter().fold(1e-6f32, |m, v| m.max(v.abs()));
    out.iter_mut().for_each(|v| *v /= top);
    out
}

fn kit(rate: f32) -> Vec<(char, Arc<[f32]>)> {
    let shape = |long: f32, f: &mut dyn FnMut(f32) -> f32| -> Vec<f32> {
        let n = (long * rate) as usize;
        (0..n).map(|i| f(i as f32 / rate) * ((n - i) as f32 / (0.01 * rate)).min(1.0)).collect()
    };
    // A note that falls as it dies: from, how much higher it starts, how fast it falls, how fast it dies.
    let drop = |long: f32, f: f32, over: f32, falls: f32, dies: f32| {
        let mut turn = 0.0f32;
        shape(long, &mut |x| {
            turn += TAU * f * (1.0 + over * (-falls * x).exp()) / rate;
            turn.sin() * (-dies * x).exp() * (x / 0.0015).min(1.0)
        })
    };
    let rattle = |long: f32, seed: u32, low: f32, high: f32, dies: f32| {
        let w = wash(rate, long, seed, low, high);
        let mut i = 0;
        shape(long, &mut |x| {
            i += 1;
            w[i - 1] * (-dies * x).exp()
        })
    };
    let mix = |a: Vec<f32>, by: f32, b: Vec<f32>, and: f32| -> Vec<f32> {
        (0..a.len().max(b.len())).map(|i| a.get(i).unwrap_or(&0.0) * by + b.get(i).unwrap_or(&0.0) * and).collect()
    };
    let swell = |v: Vec<f32>| -> Vec<f32> {
        let n = v.len() as f32;
        v.into_iter().enumerate().map(|(i, s)| s * (PI * i as f32 / n).sin().powi(2)).collect()
    };
    let claps = {
        let w = wash(rate, 0.2, 77, 900.0, 5200.0);
        let mut i = 0;
        shape(0.2, &mut |x| {
            i += 1;
            let late = |d: f32, k: f32| if x >= d { (-k * (x - d)).exp() } else { 0.0 };
            w[i - 1] * (0.45 * (late(0.0, 90.0) + late(0.011, 90.0) + late(0.023, 90.0)) + 0.7 * late(0.03, 26.0))
        })
    };
    let ping = |long: f32, parts: &[(f32, f32, f32)]| shape(long, &mut |x| parts.iter().map(|p| p.1 * (TAU * p.0 * x).sin() * (-p.2 * x).exp()).sum::<f32>() * (x / 0.001).min(1.0));
    let list: Vec<(char, Vec<f32>)> = vec![
        ('k', mix(drop(0.30, 46.0, 2.6, 30.0, 11.0), 1.0, rattle(0.02, 3, 1000.0, 4000.0, 300.0), 0.12)),
        ('K', drop(0.34, 48.0, 1.0, 26.0, 10.0)),
        ('s', mix(rattle(0.2, 11, 900.0, 7000.0, 19.0), 0.8, drop(0.15, 185.0, 0.3, 40.0, 26.0), 0.5)),
        ('r', mix(ping(0.06, &[(1700.0, 0.6, 90.0), (510.0, 0.5, 70.0)]), 0.8, rattle(0.03, 5, 2000.0, 8000.0, 160.0), 0.3)),
        ('q', swell(wash(rate, 0.22, 21, 1500.0, 6500.0)).into_iter().map(|v| v * 0.7).collect()),
        ('h', rattle(0.07, 2, 6500.0, 14000.0, 70.0)),
        ('H', rattle(0.32, 8, 6000.0, 13000.0, 12.0)),
        ('z', swell(wash(rate, 0.10, 31, 4000.0, 10000.0))),
        ('d', mix(drop(0.32, 98.0, 0.5, 60.0, 12.0), 1.0, rattle(0.05, 4, 600.0, 3000.0, 80.0), 0.2)),
        ('t', mix(drop(0.24, 210.0, 0.4, 60.0, 20.0), 1.0, rattle(0.05, 6, 800.0, 4000.0, 80.0), 0.25)),
        ('b', ping(0.09, &[(880.0, 0.8, 55.0), (1330.0, 0.3, 80.0)])),
        ('c', claps),
        ('i', ping(0.03, &[(2100.0, 0.8, 220.0)])),
        ('m', drop(0.40, 82.0, 0.7, 24.0, 8.0)),
        ('M', drop(0.32, 128.0, 0.6, 26.0, 10.0)),
        ('g', ping(1.2, &[(3520.0, 0.35, 3.2), (5480.0, 0.22, 4.5), (7890.0, 0.12, 7.0)])),
        // Hooves, near and off.
        ('u', mix(ping(0.09, &[(620.0, 0.9, 60.0), (1240.0, 0.35, 95.0)]), 1.0, rattle(0.02, 9, 900.0, 3000.0, 220.0), 0.25)),
        ('U', mix(ping(0.08, &[(790.0, 0.9, 66.0), (1610.0, 0.35, 105.0)]), 1.0, rattle(0.02, 10, 900.0, 3000.0, 220.0), 0.25)),
    ];
    list.into_iter().map(|(c, v)| (c, v.into())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loudness(out: &[[f32; 2]]) -> f32 {
        (out.iter().map(|s| s[0] * s[0] + s[1] * s[1]).sum::<f32>() / out.len() as f32).sqrt()
    }

    const HERE: Place = Place { gain: 0.3, pan: 0.0, echo: 0.0, room: 0.0 };

    #[test]
    fn every_instrument_plays_in_tune_and_then_stops() {
        let rate = 48_000.0;
        let test = |who: Player| {
            let (lo, hi) = who.range();
            for note in [lo.ceil(), ((lo + hi) / 2.0).round(), hi.floor()] {
                let mut s = Synth::new(rate);
                s.play(who, note, 0.5, 0, HERE);
                let mut out = vec![[0.0; 2]; 24_000];
                s.render(&mut out);
                assert!(out.iter().all(|v| v[0].is_finite() && v[0].abs() < 1.0), "{} {note}", who.name());
                assert!(loudness(&out) > 0.004, "{} is silent at {note}", who.name());
                // Where, near the note it should be, it is loudest.
                let strength = |cents: i32| {
                    let by = std::f64::consts::TAU * hertz(note + cents as f32 / 100.0) as f64 / rate as f64;
                    let (mut re, mut im) = (0.0f64, 0.0f64);
                    for (i, v) in out[1_000..21_000].iter().enumerate() {
                        let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / 20_000.0).cos();
                        let (s, c) = (by * i as f64).sin_cos();
                        (re, im) = (re + v[0] as f64 * w * c, im + v[0] as f64 * w * s);
                    }
                    re.hypot(im)
                };
                let best = (-80..=80).step_by(4).max_by(|&a, &b| strength(a).total_cmp(&strength(b))).unwrap();
                assert!(best.abs() <= 8, "{} is {best} cents out at {note}", who.name());
                let mut rest = vec![[0.0; 2]; 48_000 * 12];
                s.render(&mut rest);
                assert_eq!(s.busy(), 0, "{} never ends", who.name());
            }
        };
        std::thread::scope(|t| {
            for some in Player::all().collect::<Vec<_>>().chunks(9) {
                let some = some.to_vec();
                t.spawn(move || some.into_iter().for_each(test));
            }
        });
    }

    #[test]
    fn every_drum_is_heard() {
        for d in DRUMS.iter().map(|d| d.letter) {
            let mut s = Synth::new(44_100.0);
            s.hit(d, 100, 1.0, HERE);
            let mut out = vec![[0.0; 2]; 8_000];
            s.render(&mut out);
            assert!(out[..100].iter().all(|v| v[0].abs() < 1e-9), "{d} starts when told");
            assert!(out.iter().fold(0.0f32, |m, v| m.max(v[0].abs())) > 0.02, "{d}");
        }
    }

    #[test]
    fn echoes_die_away() {
        let mut s = Synth::new(44_100.0);
        s.space(0.4, 0.5, 3.0);
        s.hit('s', 0, 1.0, Place { gain: 0.8, pan: 0.0, echo: 1.0, room: 1.0 });
        let mut out = vec![[0.0; 2]; 44_100 * 14];
        s.render(&mut out);
        assert!(loudness(&out[44_100..88_200]) > 1e-4, "there is an echo");
        assert!(loudness(&out[44_100 * 13..]) < 1e-5, "and it ends");
    }
}
