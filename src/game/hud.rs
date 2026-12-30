//! What is drawn over a level: health, active effects, the clock and the level's name. Blink is over the unicorn's head,
//! where people are looking.

use super::play::{Passing, Play};
use super::save::{Medal, Medals, clock, long_clock};
use super::tail::RAINBOW;
use super::tent::{BAD, GOOD};
use super::view::{BAR_EMPTY, INK};
use crate::engine::art::Art;
use crate::engine::canvas::{Area, Canvas, Colour};
use crate::engine::text::{Align, Style, Type};
use crate::sim::Sim;
use crate::sim::mods::Stat;
use crate::sim::player::{MARK, on_the_mark};

const FLASH: f32 = 0.1;
const BREAK: f32 = 0.55;
const HEART: f32 = 11.0;
/// The plate the hearts are on. Whatever else there is on that side goes under it.
const PLATE: Area = Area::new(12.0, 12.0, 0.0, 84.0);

/// One heart per hit point. A heart that is lost flashes white, then falls apart.
pub struct Hearts {
    /// Screen pixels per art pixel.
    size: f32,
    gap: f32,
    hp: i32,
    max: i32,
    breaking_to: i32,
    break_age: f32,
}

impl Hearts {
    pub fn new(size: f32, gap: f32) -> Self {
        Self { size, gap, hp: 0, max: 0, breaking_to: 0, break_age: BREAK }
    }

    /// Shows this much health. Hearts lost since the last call break.
    pub fn set(&mut self, hp: i32, max: i32) {
        if hp < self.hp && max == self.max {
            (self.breaking_to, self.break_age) = (self.hp, 0.0);
        } else if hp > self.hp || max != self.max {
            self.break_age = BREAK;
        }
        (self.hp, self.max) = (hp, max);
    }

    pub fn age(&mut self, dt: f32) {
        self.break_age = (self.break_age + dt).min(BREAK);
    }

    fn width(&self, hearts: i32) -> f32 {
        hearts as f32 * (HEART * self.size + self.gap) - self.gap
    }

    /// Only the hearts that are left, and any that are breaking.
    pub fn draw_centred(&self, c: &mut Canvas, art: &Art, x: f32, y: f32, scale: f32) {
        let shown = if self.break_age < BREAK { self.breaking_to } else { self.hp };
        let side = HEART * self.size * scale;
        self.draw(c, art, shown, x - self.width(shown) * scale / 2.0, y - side / 2.0, scale, false);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(&self, c: &mut Canvas, art: &Art, shown: i32, x: f32, y: f32, scale: f32, outlines: bool) {
        let px = self.size * scale;
        let side = HEART * px;
        let mut put = |name: &str, a: Area, fade: f32| c.sprite(&art.get(name), a, Colour::WHITE.fade(fade));
        for i in 0..shown {
            let a = Area::new(x + i as f32 * (side + self.gap * scale), y, side, side);
            if i < self.hp {
                put("ui/hud/heart", a, 1.0);
                continue;
            }
            if outlines {
                put("ui/hud/heart_lost", a, 1.0);
            }
            if self.break_age >= BREAK || i >= self.breaking_to {
                continue;
            }
            if self.break_age < FLASH {
                put("ui/hud/heart_flash", a, 1.0);
                continue;
            }
            let t = (self.break_age - FLASH) / (BREAK - FLASH);
            let (apart, fall) = (1.5 * t * px, 5.0 * t * t * px);
            put("ui/hud/heart_left", Area::new(a.x - apart, a.y + fall, side, side), 1.0 - t * t);
            put("ui/hud/heart_right", Area::new(a.x + apart, a.y + fall, side, side), 1.0 - t * t);
        }
    }
}

pub struct Hud {
    hearts: Hearts,
    title: String,
    title_age: f32,
}

/// The stripe a gift adds to the mane: its place in the rainbow, light or deep.
pub fn gift_colour(i: usize, choice: usize) -> Colour {
    let c = RAINBOW[i % 7];
    if choice == 0 { c } else { c.times(Colour(0.72, 0.66, 0.82, 1.0)) }
}

impl Hud {
    pub fn new(hp: i32, title: String) -> Self {
        let many = hp > 7;
        let mut hearts = Hearts::new(if many { 3.0 } else { 4.0 }, 4.0);
        hearts.set(hp, hp);
        Self { hearts, title, title_age: 0.0 }
    }

    pub fn update(&mut self, hp: i32, max: i32, dt: f32) {
        if hp != self.hearts.hp {
            self.hearts.set(hp, max);
        }
        self.hearts.age(dt);
        self.title_age += dt;
    }

    /// `trial` has the medals and best time when they matter, and `run` the gifts and the total time
    /// of a story run.
    pub fn draw(&self, c: &mut Canvas, text: &mut Type, art: &Art, sim: &Sim, trial: Option<(Option<&Medals>, Option<u32>)>, run: Option<(&[usize], u64)>) {
        let max = self.hearts.max;
        c.panel(&art.get("ui/hud/plate"), Area { w: self.hearts.width(max) + 44.0, ..PLATE }, 12.0, Colour::WHITE);
        let y = PLATE.middle().1 - HEART * self.hearts.size / 2.0;
        self.hearts.draw(c, art, max, PLATE.x + 22.0, y.round(), 1.0, true);
        self.chips(c, art, sim, run.is_some_and(|r| !r.0.is_empty()));
        let edge = 1920.0 - 28.0;
        let style = Style::new(22.0, Colour(0.88, 0.92, 0.97, 1.0)).outlined(2.0).even();
        if let Some((gifts, total)) = run {
            text.line(c, &long_clock(total), edge, 74.0, Align::Right, style);
            for (i, gift) in gifts.iter().enumerate() {
                let a = Area::new(20.0 + i as f32 * 30.0, PLATE.y + PLATE.h + 8.0, 26.0, 12.0);
                c.fill(a, INK);
                c.fill(a.grow(-2.0), gift_colour(i, *gift));
            }
        }

        text.line(c, &clock(sim.ticks), edge, 14.0, Align::Right, Style::new(44.0, Colour::WHITE).outlined(2.5).even());
        if let Some((medals, best)) = trial {
            let first = best.map_or("No time yet".into(), |b| format!("Best  {}", clock(b)));
            text.line(c, &first, edge, 74.0, Align::Right, style);
            if let Some((medals, m)) = medals.and_then(|k| Some((k, k.next(best)?))) {
                text.line(c, &format!("{}  {}", m.name(), clock(medals.time(m))), edge, 104.0, Align::Right, style);
            }
        }
        let fade = 1.0 - ((self.title_age - 1.6) / 0.6).clamp(0.0, 1.0);
        if fade > 0.0 {
            let style = Style::new(54.0, Colour::WHITE.fade(fade)).outlined(3.0);
            text.line(c, &self.title, 960.0, 190.0, Align::Centre, style);
        }
    }

    /// Only what comes and goes: gifts last for the whole run, and are worn in the mane.
    fn chips(&self, c: &mut Canvas, art: &Art, sim: &Sim, lower: bool) {
        const CHIP: f32 = 58.0;
        for (i, m) in sim.player.mods.stats.iter().filter(|m| m.lasts.is_finite()).enumerate() {
            let top = PLATE.y + PLATE.h + if lower { 32.0 } else { 12.0 };
            let (x, y) = (17.0 + (i % 6) as f32 * (CHIP + 8.0), top + (i / 6) as f32 * (CHIP + 12.0));
            c.panel(&art.get("ui/hud/chip"), Area::new(x, y, CHIP, CHIP), 8.0, Colour::WHITE);
            // Wind only holds for an instant at a time, so there is no telling how long is left.
            if m.lasts >= 1.0 {
                c.ring(Area::new(x + 7.0, y + 7.0, CHIP - 14.0, CHIP - 14.0), (m.left / m.lasts) as f32, Colour::WHITE);
            }
            // Updrafts and tailwinds are all there is.
            let s = art.get(if m.stat == Stat::Gravity { "ui/hud/gravity" } else { "ui/hud/speed" });
            let fit = 32.0 / s.w().max(s.h());
            c.shape(&s, Area::centred(x + CHIP / 2.0, y + CHIP / 2.0, s.w() * fit, s.h() * fit), Colour::WHITE);
            // Up helps you, down costs you.
            let arrow = art.get(if m.helps() { "ui/hud/arrow_up" } else { "ui/hud/arrow_down" });
            c.sprite(&arrow, Area::new(x + CHIP - 21.0, y + CHIP - 21.0, 27.0, 27.0), Colour::WHITE);
        }
    }
}

/// Seconds a cannon's bar stays once it has been fired.
const BAR_STAYS: f32 = 0.45;

/// The bar for firing a cannon, in the very middle of the screen. The cannon is all over the place, as the camera is on
/// its way to where it points, and whoever has a moment to catch must know where to look. A marker runs to and fro, and
/// the middle is the time to fire. Once it has been fired the marker stays where it was, to show how near it came.
pub fn timing(c: &mut Canvas, play: &Play) {
    let now = play.sim.player.loaded().and_then(|b| b.marker()).map(|m| (m, 1.0, false));
    let fired = || {
        play.effects.iter().rev().find_map(|e| match e.what {
            Passing::Smoke(_, _, Some(m)) if e.age < BAR_STAYS => Some((m, 1.0 - (e.age / BAR_STAYS).powi(2), true)),
            _ => None,
        })
    };
    let Some((marker, fade, fired)) = now.or_else(fired) else { return };
    let (x, y) = (960.0, 540.0);
    let a = Area::centred(x, y, 420.0, 50.0);
    c.fill(a, INK.fade(fade));
    let a = a.grow(-5.0);
    c.fill(a, BAR_EMPTY.fade(fade));
    let on = on_the_mark(marker);
    c.fill(Area::centred(x, y, a.w * MARK as f32, a.h), GOOD.fade(if on { fade } else { 0.55 * fade }));
    let m = a.x + a.w * marker as f32;
    c.fill(Area::centred(m, y, 20.0, a.h + 26.0), INK.fade(fade));
    let colour = if fired && !on { BAD } else { Colour::WHITE };
    c.fill(Area::centred(m, y, 12.0, a.h + 18.0), colour.fade(fade));
}

/// The words of a finished time trial: how it compares, and what to go for next.
pub fn verdict(ticks: u32, old: Option<u32>, medals: Option<&Medals>) -> (Option<Medal>, String) {
    let mut said = match old {
        None => "First finish!".to_string(),
        Some(o) if ticks < o => format!("New best, by {}", clock(o - ticks)),
        Some(o) => format!("Best  {}   (+{})", clock(o), clock(ticks - o)),
    };
    if let Some((medals, m)) = medals.and_then(|k| Some((k, k.next(Some(ticks))?))) {
        said += &format!("\n{} is {}", m.name(), clock(medals.time(m)));
    }
    (medals.and_then(|k| k.won(ticks)), said)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::audio::Audio;
    use crate::engine::input::{Bindings, Hands};
    use crate::sim::bot::Style as BotStyle;
    use crate::sim::level::Level;
    use crate::sim::mods::Mods;
    use std::collections::VecDeque;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// Wherever the camera is on its way to, a cannon's bar is in the middle of the screen, and soon gone once fired.
    #[test]
    fn a_cannons_bar_stays_where_it_is() {
        let text = "name T\nbiome dunes\nsize 120 60\nspawn 20 40\ngoal 110 39\nrock 0 40 120 20\ncannon 30 39 50 0.8\n[fast]\nright\nuntil loaded\nwait 40\njump 2";
        let start = Instant::now();
        let mut play = Play::new(Arc::new(Level::parse("99", text).unwrap()), 0, 5, Mods::default(), start);
        play.autoplay(BotStyle::Fast);
        let (mut places, mut cannons, mut after) = (Vec::new(), Vec::new(), 0);
        for t in 1..1500 {
            let now = start + Duration::from_micros(t * 4167);
            play.advance(now, &mut VecDeque::new(), &mut Hands::default(), &Bindings::default(), &mut Audio::silent());
            play.animate(1.0 / 240.0, 0.0, 1.0);
            let mut c = Canvas::default();
            timing(&mut c, &play);
            let loaded = play.sim.player.loaded().is_some();
            assert!(!loaded || !c.quads.is_empty(), "it is there for as long as there is something to time");
            if let Some(back) = c.quads.first() {
                places.push((back.centre, back.right, back.down));
                after += !loaded as i32;
            }
            if loaded {
                cannons.push(play.sim.player.body.pos.x - play.camera_at(1.0).x);
            }
        }
        let moved = cannons.iter().fold(0.0f64, |most, x| most.max((x - cannons[0]).abs()));
        assert!(places.len() > 150 && moved > 100.0, "the cannon moves across the screen: {moved}");
        assert!(places.iter().all(|p| *p == places[0]), "and the bar does not");
        assert!((1..=120).contains(&after), "it goes soon after: {after} ticks");
    }

    /// However many hearts there are, they are all on the plate, and it is no bigger than they need.
    #[test]
    fn the_plate_fits_the_hearts() {
        let (art, mut text) = (Art::load(), Type::default());
        let level = Arc::new(Level::parse("99", "size 40 17\nspawn 3 12\ngoal 30 12\nrock 0 12 40 5").unwrap());
        for hp in 1..=10 {
            let play = Play::new(level.clone(), 0, hp, Mods::default(), Instant::now());
            let mut c = Canvas::default();
            Hud::new(hp, String::new()).draw(&mut c, &mut text, &art, &play.sim, None, Some((&[0, 1], 0)));
            let box_of = |quads: &[crate::engine::gfx::Quad]| {
                let edge = |side: f32, i: usize| quads.iter().map(move |q| q.centre[i] + side * (q.right[i].abs() + q.down[i].abs()));
                let (low, high) = (|i| edge(-1.0, i).fold(f32::MAX, f32::min), |i| edge(1.0, i).fold(f32::MIN, f32::max));
                (low(0), low(1), high(0), high(1))
            };
            // The plate is nine pieces, and then the hearts come. The stripes for gifts are the only plain boxes.
            let plain: Vec<_> = c.quads.iter().filter(|q| q.kind == crate::engine::gfx::SOLID).copied().collect();
            assert_eq!(plain.len(), 4);
            let (plate, hearts, stripes) = (box_of(&c.quads[..9]), box_of(&c.quads[9..9 + hp as usize]), box_of(&plain));
            let room = [hearts.0 - plate.0, hearts.1 - plate.1, plate.2 - hearts.2, plate.3 - hearts.3];
            assert!(room.iter().all(|r| (15.0..=27.0).contains(r)), "{hp} hearts have {room:?} round them");
            assert!((room[1] - room[3]).abs() <= 1.0 && stripes.1 > plate.3, "{hp} hearts: {room:?}, stripes at {}", stripes.1);
        }
    }

    #[test]
    fn hearts_break_only_when_lost() {
        let mut h = Hearts::new(4.0, 4.0);
        h.set(5, 5);
        assert_eq!(h.break_age, BREAK);
        h.set(3, 5);
        assert_eq!((h.breaking_to, h.break_age), (5, 0.0));
        h.age(9.0);
        h.set(5, 5);
        assert_eq!(h.break_age, BREAK, "healing on a restart breaks nothing");
    }
}
