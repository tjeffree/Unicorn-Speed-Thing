//! A gift acted out: a few seconds of a very small level, over and over, played by the game's own rules by a
//! unicorn that has the gift and nothing else. A pale one makes the same moves without it, so whatever comes
//! between the two is what the gift does.
//!
//! The levels are in `assets/gifts`, each named after its gift's id in `story.json`. A clip is as tall as its
//! level and follows the unicorn along it, and is over when the script is.

use super::play::Play;
use super::trace::Trace;
use super::view::{BAR_CHARGING, BAR_EMPTY, Blink, Cues, INK, MIDDLE, Scenery, View};
use crate::engine::art::Art;
use crate::engine::assets;
use crate::engine::audio::Audio;
use crate::engine::canvas::{Area, Canvas, Colour};
use crate::engine::gfx::Camera;
use crate::engine::input::{Bindings, Hands};
use crate::engine::text::{Align, Face, Style, Type};
use crate::sim::bot::{self, Bot};
use crate::sim::level::Level;
use crate::sim::mods::Mods;
use crate::sim::{Event, Outcome, PLAY_RATE, Sim};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

const HP: i32 = 5;
/// No clip goes on for longer than this many seconds.
pub const LONGEST: u32 = 6;
/// Where across the picture the unicorn is kept, once there is somewhere to go. The pale one is mostly behind.
const PLACE: f32 = 0.6;
/// How quickly the picture catches up with it.
const FOLLOW: f32 = 11.0;
/// Ticks it takes to fade in at the start, and out at the end.
const FADE: (f32, f32) = (24.0, 36.0);
const PALE: Colour = Colour(0.85, 0.95, 1.0, 0.62);
const SORE: Colour = Colour(1.0, 0.35, 0.40, 0.8);
/// Ticks for which the pale one is red after being hurt, and in which it goes when it is done for.
const SORE_FOR: f64 = 70.0;
const GONE_IN: f64 = 60.0;

/// A small level with a unicorn in it, to be shown through a window on a page.
pub struct Stage {
    pub play: Play,
    scenery: Scenery,
    cues: Cues,
    world: Canvas,
    /// Nobody hears it, and nobody has hold of it.
    audio: Audio,
    hands: Hands,
    bindings: Bindings,
}

impl Stage {
    pub fn new(level: Level, mods: Mods, art: &Art, now: Instant) -> Self {
        let level = Arc::new(level);
        let mut play = Play::new(level.clone(), 0, HP, mods, now);
        play.slows = false;
        Self {
            cues: Cues::new(&play),
            scenery: Scenery::for_play(&level, art),
            play,
            world: Canvas::default(),
            audio: Audio::silent(),
            hands: Hands::default(),
            bindings: Bindings::default(),
        }
    }

    pub fn animate(&mut self, dt: f32, now: Instant) {
        self.play.advance(now, &mut VecDeque::new(), &mut self.hands, &self.bindings, &mut self.audio);
        let t = self.play.between(now);
        self.play.animate(dt, dt, t);
        if std::mem::take(&mut self.play.restarted) {
            self.cues = Cues::new(&self.play);
        }
        self.cues.update(&self.play, dt);
        self.play.was_hurt = false;
    }

    /// Draws it through a window. The unicorn has a stripe in its mane for each of these gifts, and `others`
    /// draws whoever else is there.
    pub fn show(&mut self, on: &mut Canvas, text: &mut Type, art: &Art, window: (Area, Camera), gifts: &[usize], now: Instant, others: impl FnOnce(&mut View, &Play, f64)) {
        let (area, camera) = window;
        self.world.clear();
        let t = self.play.between(now);
        let (corner, span) = ((camera.x, camera.y), (area.w / camera.zoom, area.h / camera.zoom));
        let mut view = View { canvas: &mut self.world, text, art, corner, span, far: corner };
        view.world(&self.play, &self.scenery, t, &str::to_string);
        others(&mut view, &self.play, t);
        view.lead(&self.play, &self.cues, t, gifts);
        self.world.finish();
        on.window(&self.world, &self.scenery.quads, camera, area);
    }
}

/// How somebody got through a clip.
#[derive(Debug, Clone, Default)]
pub struct Acted {
    pub trace: Trace,
    /// For each tick, how far blink had come back, if it was not ready.
    charge: Vec<Option<f32>>,
    /// The ticks at which it was hurt.
    pub hurt: Vec<u32>,
    /// Hurts it laughed off.
    pub laughs: u32,
    pub ticks: u32,
}

/// Plays a clip's level once with these gifts, until the script is over or for so many ticks.
pub fn act(level: &Arc<Level>, mods: &Mods, ticks: Option<u32>) -> Acted {
    let mut sim = Sim::new(level.clone(), PLAY_RATE, HP, mods.clone());
    let mut bot = Bot::new(level, bot::Style::Fast);
    let mut acted = Acted { trace: Trace::new(&sim), ..Acted::default() };
    let most = ticks.unwrap_or(LONGEST * PLAY_RATE.hz());
    while sim.outcome == Outcome::Playing && sim.ticks < most && (ticks.is_some() || !bot.is_over()) {
        sim.step(&bot.play());
        bot.watch(&sim);
        acted.trace.note(&sim);
        let away = Blink::of(&sim.player) == Blink::Recharging;
        acted.charge.push(away.then(|| Blink::charge(&sim.player)));
        acted.laughs += sim.events.iter().filter(|e| **e == Event::Laugh).count() as u32;
        if sim.events.contains(&Event::Hurt) {
            acted.hurt.push(sim.ticks);
        }
    }
    acted.ticks = sim.ticks;
    acted
}

impl Acted {
    /// Draws it as the pale one. Returns where to write what it is, and how clearly.
    fn draw(&self, view: &mut View, play: &Play, t: f64) -> Option<(f32, f32, f32)> {
        let tick = play.sim.ticks as f64 - 1.0 + t;
        let p = self.trace.at(tick)?;
        // While they do the same there is only one to see.
        let at = play.player_at(t);
        let apart = (p.x - at.x as f32).hypot(p.y - at.y as f32) / 70.0;
        let gone = if self.trace.died { (tick - self.trace.ticks() as f64) / GONE_IN } else { 0.0 };
        let fade = apart.min(1.0) * (1.0 - gone.clamp(0.0, 1.0) as f32);
        if fade <= 0.0 {
            return None;
        }
        let sore = self.hurt.iter().any(|h| (0.0..SORE_FOR).contains(&(tick - *h as f64)));
        view.ghost(&p, if sore { SORE } else { PALE }.fade(fade));
        let (x, y) = (p.x + MIDDLE.0, p.y - 76.0);
        if let Some(Some(charge)) = self.charge.get(tick.max(0.0) as usize) {
            let bar = Area::centred(x, y, 68.0, 16.0);
            view.canvas.fill(bar, INK.fade(0.6 * fade));
            let bar = bar.grow(-4.0);
            view.canvas.fill(bar, BAR_EMPTY.fade(0.6 * fade));
            view.canvas.fill(Area { w: bar.w * charge, ..bar }, BAR_CHARGING.fade(0.7 * fade));
        }
        // Over its head, unless that is where the other one is.
        let under = (p.x - at.x as f32).abs() < 70.0 && (0.0..150.0).contains(&(p.y - at.y as f32));
        Some((x, if under { p.y + 40.0 } else { y - 26.0 }, fade))
    }
}

/// The level a gift is acted out in.
pub fn level(gift: &str) -> Result<Level, String> {
    Level::parse(gift, &assets::text(&format!("gifts/{gift}.lvl")))
}

pub struct Clip {
    stage: Stage,
    /// The same moves without the gift.
    without: Acted,
    ticks: u32,
    /// Where the left edge of the picture is in the level.
    left: Option<f32>,
}

impl Clip {
    /// `gift` is its id, and `mods` what it does.
    pub fn new(gift: &str, mods: Mods, art: &Art, now: Instant) -> Result<Self, String> {
        let level = level(gift)?;
        let shared = Arc::new(level.clone());
        let ticks = act(&shared, &mods, None).ticks;
        let without = act(&shared, &Mods::default(), Some(ticks));
        let mut stage = Stage::new(level, mods, art, now);
        stage.play.autoplay(bot::Style::Fast);
        Ok(Self { stage, without, ticks, left: None })
    }

    pub fn animate(&mut self, dt: f32, now: Instant) {
        self.stage.animate(dt, now);
        let play = &mut self.stage.play;
        if play.sim.ticks >= self.ticks {
            play.restart();
            // Nobody will ask how it went.
            play.failed.clear();
            self.left = None;
        }
        let size = play.level().size_px();
        let at = play.player_at(play.between(now)).x as f32 + MIDDLE.0;
        let to = (at - size.y as f32 * PLACE).clamp(0.0, (size.x - size.y).max(0.0) as f32);
        let left = self.left.get_or_insert(to);
        *left += (to - *left) * (1.0 - (-FOLLOW * dt).exp());
    }

    pub fn draw(&mut self, on: &mut Canvas, text: &mut Type, art: &Art, square: Area, gifts: &[usize], now: Instant) {
        let zoom = square.h / self.stage.play.level().size_px().y as f32;
        let camera = Camera { x: self.left.unwrap_or(0.0), y: 0.0, zoom, sepia: 0.0 };
        let mut tag = None;
        self.stage.show(on, text, art, (square, camera), gifts, now, |view, play, t| tag = self.without.draw(view, play, t));
        on.within(Some(square));
        if let Some((x, y, fade)) = tag {
            let style = Style::new(17.0, Colour::WHITE.fade(0.9 * fade)).face(Face::Strong).outlined(2.0);
            text.line(on, "without", square.x + (x - camera.x) * zoom, square.y + y * zoom - 14.0, Align::Centre, style);
        }
        let ticks = self.stage.play.sim.ticks as f32;
        let shut = (1.0 - ticks / FADE.0).max(1.0 - (self.ticks as f32 - ticks) / FADE.1);
        if shut > 0.0 {
            on.fill(square, INK.fade(shut));
        }
        on.within(None);
    }
}
