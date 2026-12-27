//! The page where a gift is chosen: the story so far on the left, and a card for each gift with a clip of
//! what it does. Whichever is taken stays, and goes into the mane.

use super::app::Do;
use super::biome::Biome;
use super::clip::{Clip, Stage};
use super::hud::gift_colour;
use super::menu::{BUTTON_HEIGHT, PALE, story_lines, tell};
use super::pages::{Sheet, backdrop_of};
use super::save::long_clock;
use super::story::{Choice, Scene, Upshot};
use super::view::{GOLD, INK, MIDDLE};
use crate::engine::art::Art;
use crate::engine::canvas::{Area, Colour};
use crate::engine::gfx::{Camera, SCREEN};
use crate::engine::text::{Align, Face, Style};
use crate::sim::level::Level;
use crate::sim::mods::Mods;
use std::f32::consts::TAU;
use std::time::Instant;

const DARK: Colour = Colour(0.05, 0.05, 0.09, 0.72);

/// The column with the story in it.
const TALE: Area = Area::new(60.0, 48.0, 500.0, 984.0);
/// Where the cards are: side by side with a gap between.
const CARDS: Area = Area::new(600.0, 140.0, 1260.0, 820.0);
const GAP: f32 = 28.0;
const WIDE: f32 = (CARDS.w - GAP) / 2.0;
const SQUARE: f32 = 560.0;
/// Seconds between a gift being taken and its card being in the middle.
const SLIDE: f32 = 0.35;
/// How much bigger than life the unicorn's portrait is.
const PORTRAIT: f32 = 2.0;

/// Everything that moves on the page.
pub struct Giving {
    clips: Vec<Clip>,
    portrait: Stage,
    /// Seconds since the page was turned to, and since a gift was taken.
    age: f32,
    taken: f32,
}

impl Giving {
    /// `now` are the gifts carried so far, all together.
    pub fn new(choices: &[Choice], carried: Mods, biome: &Biome, art: &Art, now: Instant) -> Result<Self, String> {
        let plinth = format!("biome {}\nsize 7 4\nspawn 3 3\nrock 0 3 7 1", biome.key);
        Ok(Self {
            clips: choices.iter().map(|c| Clip::new(&c.id, c.mods(), art, now)).collect::<Result<_, _>>()?,
            portrait: Stage::new(Level::parse("portrait", &plinth)?, carried, art, now),
            age: 0.0,
            taken: 0.0,
        })
    }

    pub fn animate(&mut self, dt: f32, taken: bool, now: Instant) {
        self.age += dt;
        self.taken = if taken { self.taken + dt } else { 0.0 };
        self.portrait.animate(dt, now);
        for c in &mut self.clips {
            c.animate(dt, now);
        }
    }
}

/// What the page says.
pub struct Told<'a> {
    pub biome: &'static Biome,
    pub scene: &'a Scene,
    /// What each gift would change.
    pub upshots: Vec<Vec<Upshot<'a>>>,
    /// Gifts so far: which of the two was taken, and its name. The one just taken is the last.
    pub gifts: Vec<(usize, &'a str)>,
    pub chosen: Option<usize>,
    /// The time the last level took, and the run so far.
    pub split: u32,
    pub total: u64,
}

/// Starts fast and comes gently to rest, from 0 to 1.
fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

pub fn page(p: Sheet, g: &mut Giving, told: &Told, now: Instant) {
    backdrop_of(p, told.biome.key, 0.5);
    let focus = p.menu.focus.min(1);
    let middle = CARDS.middle().0;
    let (title, said) = match told.chosen {
        None => ("Choose a gift", "You keep every gift to the end of the run"),
        Some(_) => ("It is yours", "To the end of the run"),
    };
    p.text.line(p.canvas, title, middle, 40.0, Align::Centre, Style::new(44.0, GOLD).outlined(3.0));
    p.text.line(p.canvas, said, middle, 98.0, Align::Centre, Style::new(20.0, PALE).face(Face::Strong).outlined(2.0));
    match told.chosen {
        None => {
            for i in 0..told.scene.choices.len() {
                let x = CARDS.x + i as f32 * (WIDE + GAP);
                card(p, g, told, i, Area::new(x, CARDS.y, WIDE, CARDS.h), now);
            }
        }
        Some(i) => {
            let from = CARDS.x + i as f32 * (WIDE + GAP);
            let x = from + (middle - WIDE / 2.0 - from) * ease(g.taken / SLIDE);
            card(p, g, told, i, Area::new(x.round(), CARDS.y, WIDE, CARDS.h), now);
            p.button(Area::new(middle - 210.0, CARDS.y + CARDS.h + 18.0, 420.0, BUTTON_HEIGHT), "Continue", Do::GoOn);
        }
    }
    tale(p, g, told, focus, now);
}

/// A gift: its name, a clip of it, and what it changes.
fn card(p: Sheet, g: &mut Giving, told: &Told, i: usize, a: Area, now: Instant) {
    let choice = &told.scene.choices[i];
    let taken = told.chosen.is_some();
    // The place of this gift in the mane.
    let place = told.gifts.len() - taken as usize;
    let colour = gift_colour(place, i);
    let lit = if taken {
        p.panel(a);
        p.canvas.outline(a.grow(3.0), 8.0, 4.0, colour);
        true
    } else {
        p.frame(a, Do::Choose(i), false)
    };
    let left = a.x + (a.w - SQUARE) / 2.0;
    p.canvas.fill(Area::new(left, a.y + 27.0, 22.0, 22.0), INK);
    p.canvas.fill(Area::new(left + 3.0, a.y + 30.0, 16.0, 16.0), colour);
    p.text.line(p.canvas, &choice.name, left + 34.0, a.y + 18.0, Align::Left, Style::new(31.0, Colour::WHITE).outlined(2.5));

    let square = Area::new(left, a.y + 68.0, SQUARE, SQUARE);
    p.canvas.fill(square.grow(4.0), INK);
    let mut mane: Vec<usize> = told.gifts.iter().take(place).map(|g| g.0).collect();
    mane.push(i);
    g.clips[i].draw(p.canvas, p.text, p.art, square, &mane, now);
    if !lit {
        p.canvas.fill(square, INK.fade(0.35));
    }

    let mut y = square.y + SQUARE + 12.0;
    p.text.line(p.canvas, &choice.label, left, y, Align::Left, Style::new(20.0, GOLD).face(Face::Strong).outlined(1.5));
    y += 38.0;
    for u in &told.upshots[i] {
        let arrow = p.art.get(if u.helps { "ui/hud/arrow_up" } else { "ui/hud/arrow_down" });
        p.canvas.sprite(&arrow, Area::new(left, y + 3.0, 27.0, 27.0), Colour::WHITE);
        let words = Style::new(22.0, if u.helps { Colour::WHITE } else { Colour::hex(0xFFD9C2) });
        p.text.line(p.canvas, u.words, left + 38.0, y, Align::Left, words.face(Face::Strong).outlined(1.5));
        y += 38.0;
    }
}

/// The story, the unicorn as it is now, and what it carries.
fn tale(p: Sheet, g: &mut Giving, told: &Told, focus: usize, now: Instant) {
    p.canvas.fill(TALE, DARK);
    p.canvas.outline(TALE, 4.0, 3.0, told.biome.accent.fade(0.55));
    let inside = TALE.grow(-24.0);
    let middle = inside.middle().0;

    let mut y = inside.y;
    p.text.line(p.canvas, told.biome.name, middle, y, Align::Centre, Style::new(19.0, told.biome.accent));
    y += 38.0;
    let big = Style::new(32.0, Colour::WHITE);
    for line in story_lines(p.text, &told.scene.title, big, inside.w) {
        let words: Vec<String> = line.into_iter().map(|w| w.0).collect();
        p.text.line(p.canvas, &words.join(" "), middle, y, Align::Centre, big);
        y += 42.0;
    }
    y += 12.0;
    let style = Style::new(22.0, Colour::WHITE).face(Face::Body);
    let (words, fade) = match told.chosen {
        Some(i) => (&told.scene.choices[i].after, ease(g.taken / SLIDE)),
        None => (&told.scene.body, 1.0),
    };
    let lines = story_lines(p.text, words, style, inside.w);
    tell(p.canvas, p.text, &lines, (middle, y), fade, style);

    // The gift that is being looked at is in the mane already, coming and going.
    let place = told.gifts.len();
    let mut mane: Vec<usize> = told.gifts.iter().map(|g| g.0).collect();
    let trying = told.chosen.is_none() && (g.age * TAU * 0.8).sin() > -0.3;
    if trying {
        mane.push(focus);
    }
    let frame = Area::new(inside.x, 532.0, inside.w, 214.0);
    p.canvas.fill(frame.grow(4.0), INK);
    let (w, h) = (frame.w / PORTRAIT, frame.h / PORTRAIT);
    let at = g.portrait.play.player_at(1.0);
    let camera = Camera { x: at.x as f32 + MIDDLE.0 - w / 2.0, y: at.y as f32 + 14.0 - h, zoom: PORTRAIT, sepia: 0.0 };
    g.portrait.show(p.canvas, p.text, p.art, (frame, camera), &mane, now, |_, _, _| ());

    let mut y = frame.y + frame.h + 18.0;
    let mut row = |colour: Colour, words: &str, style: Style| {
        p.canvas.fill(Area::new(inside.x + 4.0, y + 4.0, 16.0, 16.0), colour);
        p.text.line(p.canvas, words, inside.x + 34.0, y, Align::Left, style);
        y += 29.0;
    };
    for (i, (choice, name)) in told.gifts.iter().enumerate() {
        let new = told.chosen.is_some() && i + 1 == place;
        row(gift_colour(i, *choice), name, Style::new(18.0, if new { GOLD } else { PALE }));
    }
    if told.chosen.is_none() {
        let name = &told.scene.choices[focus].name;
        row(gift_colour(place, focus).fade(if trying { 1.0 } else { 0.35 }), &format!("{name}?"), Style::new(18.0, Colour::WHITE.fade(0.6)));
    }

    let small = Style::new(17.0, PALE).even();
    let foot = SCREEN.1 - 48.0 - 34.0;
    p.text.line(p.canvas, &format!("Split  {}", long_clock(told.split as u64)), inside.x, foot, Align::Left, small);
    p.text.line(p.canvas, &format!("Total  {}", long_clock(told.total)), inside.x + inside.w, foot, Align::Right, small);
}
