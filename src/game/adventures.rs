//! What there is besides the story: the carnival, and whatever has been added since. They have a page of their own, or the main
//! menu would grow with every one of them. It is there once the carnival is open. What is not in this build yet is on it as
//! well, as something to look forward to.

use super::app::{Do, Page};
use super::biome::{BIOMES, SKY, STORY};
use super::{carnival, lakeside};
use super::menu::{BUTTON_HEIGHT, PALE};
use super::nightsky;
use super::pages::{Sheet, menu_backdrop};
use super::save::{Records, Which};
use super::view::{GOLD, backdrop};
use crate::engine::canvas::{Area, Canvas, Colour};
use crate::engine::gfx::{Camera, SCREEN};
use crate::engine::text::{Align, Face, Style};
use crate::sim::level::Level;
use std::sync::Arc;

pub const NAME: &str = "More Adventures";
const GAP: f32 = 36.0;
const WIDEST: f32 = 620.0;
const TOP: f32 = 210.0;
const HIGH: f32 = 640.0;
/// How much of a card its picture takes.
const PICTURE: f32 = 420.0;
const SHUT: Colour = Colour::hex(0xB4B0BC);

/// How things stand with one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Open,
    /// It is here, but something has to be done first.
    Shut(&'static str),
    /// It is not in this build.
    Soon,
}

/// One of them, and the levels in it.
pub struct Card<'a> {
    pub which: Which,
    pub state: State,
    pub levels: &'a [Arc<Level>],
}

/// What it is called, what it is about, its colour, and the number of the biome in its picture. The story has no card.
fn about(which: Which) -> (&'static str, &'static str, Colour, usize) {
    match which {
        Which::Story | Which::Show => (carnival::NAME, "Swing, bounce, and be fired\nout of cannons", GOLD, STORY),
        Which::Sky => (nightsky::NAME, "Kickers, clouds and wires,\nhigh over everything", nightsky::COLOUR, SKY),
        Which::Lake => (lakeside::NAME, "Run on water, and launch\noff your own wave", lakeside::COLOUR, lakeside::PLACE),
    }
}

pub fn name(which: Which) -> &'static str {
    about(which).0
}

/// The page that its levels are on.
pub fn page_of(which: Which) -> Page {
    match which {
        Which::Story => Page::Levels,
        Which::Show => Page::Carnival,
        Which::Sky => Page::Sky,
        Which::Lake => Page::Lake,
    }
}

pub fn page(p: Sheet, cards: &[Card], records: &Records, time: f32) {
    menu_backdrop(p, 0.45);
    p.words(NAME, 70.0, Style::new(56.0, Colour::WHITE).outlined(3.0));
    let n = cards.len() as f32;
    let wide = ((SCREEN.0 - 120.0 - (n - 1.0) * GAP) / n).min(WIDEST);
    let left = (SCREEN.0 - n * wide - (n - 1.0) * GAP) / 2.0;
    for (i, c) in cards.iter().enumerate() {
        card(p, c, records, time, Area::new(left + i as f32 * (wide + GAP), TOP, wide, HIGH));
    }
    p.button(Area::new((SCREEN.0 - 300.0) / 2.0, 930.0, 300.0, BUTTON_HEIGHT), "Back", Do::Open(Page::Main));
}

fn card(p: Sheet, c: &Card, records: &Records, time: f32, a: Area) {
    let (name, words, colour, biome) = about(c.which);
    let open = c.state == State::Open;
    if open {
        p.frame(a, Do::Open(page_of(c.which)), false);
    } else {
        // Not a button, so nobody can get stuck on it.
        p.canvas.panel(&p.art.get("ui/kenney/panel"), a, 18.0, Colour(0.52, 0.50, 0.56, 1.0));
    }
    // A look at the place itself.
    let mut place = Canvas::default();
    backdrop(&mut place, p.art, BIOMES[biome].key, (0.0, 0.0), 1.0);
    if c.which == Which::Lake {
        lakeside::view(&mut place, time);
    }
    place.finish();
    let window = Area::new(a.x + 14.0, a.y + 14.0, a.w - 28.0, PICTURE);
    p.canvas.window(&place, &[], Camera::default(), window);
    if !open {
        p.canvas.fill(window, Colour(0.05, 0.05, 0.10, 0.62));
    }
    if c.state == State::Soon {
        p.label(window, "Coming soon", Style::new(40.0, Colour::WHITE).outlined(3.0));
    }
    let middle = a.middle().0;
    let y = a.y + PICTURE + 30.0;
    p.text.line(p.canvas, name, middle, y, Align::Centre, Style::new(31.0, if open { colour } else { SHUT }).outlined(2.0));
    p.text.lines(p.canvas, words, middle, y + 48.0, Align::Centre, Style::new(20.0, if open { PALE } else { SHUT }).face(Face::Strong));
    if let State::Shut(how) = c.state {
        p.text.line(p.canvas, how, middle, y + 124.0, Align::Centre, Style::new(20.0, Colour::WHITE).face(Face::Strong).outlined(2.0));
    }
    if !open {
        return;
    }
    let done = records.finished(c.levels);
    let said = if done == c.levels.len() { format!("All {done} finished") } else { format!("{done} of {} finished", c.levels.len()) };
    p.text.line(p.canvas, &said, middle, y + 124.0, Align::Centre, Style::new(20.0, if done == c.levels.len() { GOLD } else { Colour::WHITE }).outlined(2.0).even());
}
