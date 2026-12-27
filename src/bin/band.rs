//! Has the band play into a file, so that songs can be heard and measured without playing the game.
//!
//! cargo run --release --bin band -- [--minutes N] [--seed N] [--heat H] [--song NAME] SET OUT.wav
//! cargo run --release --bin band -- --instruments OUT.wav
//!
//! --only tune|chords|runner|bass|drums leaves the others out.
//!
//! Prints what was decided for every section. Without --heat, how much is going on rises and falls
//! as it does when somebody is playing.

use std::io::Write;
use unicorn::engine::band::{Ask, Band, LOT, Lot};
use unicorn::engine::song::songbook;
use unicorn::engine::synth::{Place, Player, Synth};

const RATE: f32 = 44_100.0;

fn save(path: &str, sound: &[[f32; 2]]) -> std::io::Result<()> {
    let size = sound.len() as u32 * 4;
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + size).to_le_bytes())?;
    out.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x02\0")?;
    out.write_all(&(RATE as u32).to_le_bytes())?;
    out.write_all(&(RATE as u32 * 4).to_le_bytes())?;
    out.write_all(b"\x04\0\x10\0data")?;
    out.write_all(&size.to_le_bytes())?;
    for s in sound.iter().flatten() {
        out.write_all(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())?;
    }
    Ok(())
}

/// Every instrument in turn plays the same few notes where it is happiest, for four seconds each.
fn instruments() -> Vec<[f32; 2]> {
    let mut all = Vec::new();
    for who in Player::all() {
        let mut s = Synth::new(RATE);
        s.space(0.4, 0.0, 0.2);
        let (lo, hi) = who.range();
        for i in 0..8 {
            let note = lo + (hi - lo) * [0.3, 0.45, 0.6, 0.7, 0.55, 0.4, 0.5, 0.65][i];
            s.play(who, note.round(), 0.45, (i as f32 * 0.5 * RATE) as usize, Place { gain: 0.2, pan: 0.0, echo: 0.0, room: 0.0 });
        }
        let mut out = vec![[0.0; 2]; (4.0 * RATE) as usize];
        s.render(&mut out);
        println!("{:5.0}  {}", all.len() as f32 / RATE, who.name());
        all.extend(out);
    }
    all
}

fn main() -> Result<(), String> {
    let (mut minutes, mut seed, mut heat, mut song, mut rest) = (3.0f32, 1u64, None::<f32>, None::<String>, vec![]);
    let mut args = std::env::args().skip(1);
    let mut only_instruments = false;
    let mut only = None;
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{a} needs a value"));
        let bad = |_| "that is not a number".to_string();
        match a.as_str() {
            "--minutes" => minutes = value()?.parse().map_err(bad)?,
            "--heat" => heat = Some(value()?.parse().map_err(bad)?),
            "--seed" => seed = value()?.parse().map_err(|_| "that is not a number")?,
            "--song" => song = Some(value()?),
            "--only" => {
                let name = value()?;
                let all = ["tune", "chords", "runner", "bass", "drums"];
                only = Some(all.iter().position(|n| *n == name).ok_or(format!("there is no {name}"))?);
            }
            "--instruments" => only_instruments = true,
            _ => rest.push(a),
        }
    }
    if only_instruments {
        let [out] = &rest[..] else { return Err("say where to put it".into()) };
        return save(out, &instruments()).map_err(|e| e.to_string());
    }
    let [set, out] = &rest[..] else {
        return Err(format!("say which set and where to put it; the sets are {}", songbook().iter().map(|s| s.name).collect::<Vec<_>>().join(", ")));
    };
    let mut band = Band::new(RATE, seed);
    band.notes = Some(vec![]);
    if let Some(k) = only {
        band.level_off();
        (0..5).filter(|i| *i != k).for_each(|i| band.desk[i] = 0.0);
    }
    band.ask(Ask::Play(Some(song.map_or(set.clone(), |n| format!("{set}/{n}")))));
    let (mut lot, mut sound, mut told) = (Lot::default(), Vec::new(), 0);
    let start = std::time::Instant::now();
    let (mut slowest, mut most) = (0.0f64, 0);
    while (sound.len() as f32) < minutes * 60.0 * RATE {
        let t = sound.len() as f32 / RATE;
        band.ask(Ask::Heat(heat.unwrap_or(0.5 + 0.35 * (t * 0.13).sin() + 0.15 * (t * 0.71).sin())));
        let from = std::time::Instant::now();
        band.play(&mut lot);
        slowest = slowest.max(from.elapsed().as_secs_f64());
        most = most.max(band.busy());
        sound.extend_from_slice(&lot.sound);
        for n in &band.notes.as_ref().unwrap()[told..] {
            println!("{:3}:{:04.1} {n}", t as u32 / 60, t % 60.0);
        }
        told = band.notes.as_ref().unwrap().len();
    }
    let took = start.elapsed().as_secs_f64();
    let share = took / (sound.len() as f64 / RATE as f64) * 100.0;
    println!("{share:.2}% of one processor; the slowest lot took {:.1} ms of its {:.1}; {most} notes at once", slowest * 1e3, LOT as f32 / RATE * 1e3);
    save(out, &sound).map_err(|e| e.to_string())
}
