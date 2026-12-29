//! The page with the player's own levels, and those others have sent them. From here they are played, drawn on,
//! passed on and thrown away, and new ones begun.

use super::super::app::{Do, Page};
use super::super::biome::BIOMES;
use super::super::menu::{BUTTON_HEIGHT, PALE, Pen};
use super::super::pages::{Sheet, backdrop_of};
use super::super::save::{Medal, Medals, Records, clock};
use super::super::view::GOLD;
use super::builder::{Map, map_of};
use super::library::{Kept, Library};
use super::paint::{LIT, small_map, window_on};
use crate::engine::art::Art;
use crate::engine::canvas::{Area, Colour};
use crate::engine::gfx::SCREEN;
use crate::engine::text::{Align, Face, Style};
use crate::sim::level::Level;
use std::collections::BTreeMap;
use std::sync::Arc;

/// What can be done with one's own levels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Own {
    New,
    /// From whatever is on the clipboard.
    Paste,
    /// A copy of one of the game's levels, to change.
    Remix(usize),
    Folder,
    /// Shows what can be done with one of them, by its place on the page.
    Pick(usize),
    Play,
    Draw,
    Copy,
    /// Copies its code.
    Code,
    /// Asks first.
    Bin,
    ReallyBin,
    Unpick,
    /// The page before or after.
    Turn(i32),
}

const ACROSS: usize = 5;
const DOWN: usize = 3;
pub const A_PAGE: usize = ACROSS * DOWN;

/// What the page remembers while it is open.
#[derive(Default)]
pub struct Workshop {
    /// The file of the level that was picked.
    pub picked: Option<String>,
    pub sure: bool,
    pub page: usize,
    /// Something to say, and for how much longer.
    pub said: Option<(String, f32)>,
    maps: BTreeMap<String, (std::time::SystemTime, Map)>,
}

impl Workshop {
    pub fn say(&mut self, words: impl Into<String>) {
        self.said = Some((words.into(), 6.0));
    }

    pub fn animate(&mut self, dt: f32) {
        if let Some((_, left)) = &mut self.said {
            *left -= dt;
        }
        self.said.take_if(|s| s.1 <= 0.0);
    }

    /// Draws the small maps that are new.
    fn look_over(&mut self, library: &Library, art: &Art) {
        for k in &library.levels {
            if self.maps.get(&k.file).is_none_or(|m| m.0 != k.changed) {
                self.maps.insert(k.file.clone(), (k.changed, map_of(&k.plan, art)));
            }
        }
        self.page = self.page.min(library.levels.len().saturating_sub(1) / A_PAGE);
    }
}

fn title(k: &Kept) -> &str {
    if k.plan.name.is_empty() { "Untitled" } else { &k.plan.name }
}

/// The time to beat on a level somebody has finished, and the best of whoever is playing.
fn times(k: &Kept, records: &Records) -> (String, Colour) {
    let best = records.best(&k.level.id);
    match (best, k.cleared) {
        (Some(b), Some(c)) if b > c => (format!("{}   to beat {}", clock(b), clock(c)), Medal::colour(Medals::against(c).won(b))),
        (Some(b), _) => (format!("Best {}", clock(b)), GOLD),
        (None, Some(c)) => (format!("To beat {}", clock(c)), PALE),
        (None, None) => ("Not finished yet".into(), PALE.fade(0.6)),
    }
}

pub fn page(p: Sheet, w: &mut Workshop, library: &Library, records: &Records) {
    w.look_over(library, p.art);
    backdrop_of(p, BIOMES[3].key, 0.55);
    p.words("Level Builder", 18.0, Style::new(44.0, Colour::WHITE).outlined(3.0));
    if let Some(k) = w.picked.as_ref().and_then(|f| library.find(f)) {
        return card(p, w, k, records);
    }
    let y = 88.0;
    let mut x = 100.0;
    for (words, what, wide) in [("New level", Own::New, 300.0), ("Paste a code", Own::Paste, 340.0)] {
        p.button(Area::new(x, y, wide, BUTTON_HEIGHT), words, Do::Own(what));
        x += wide + 16.0;
    }
    p.button(Area::new(x, y, 420.0, BUTTON_HEIGHT), "Change a story level", Do::Open(Page::Remix));
    if library.folder().is_some() {
        p.button(Area::new(x + 436.0, y, 310.0, BUTTON_HEIGHT), "Open the folder", Do::Own(Own::Folder));
    }

    let (wide, tall) = ((SCREEN.0 - 200.0 + 16.0) / ACROSS as f32, 262.0);
    for (i, k) in library.levels.iter().enumerate().skip(w.page * A_PAGE).take(A_PAGE) {
        let n = i - w.page * A_PAGE;
        let a = Area::new(100.0 + (n % ACROSS) as f32 * wide, 164.0 + (n / ACROSS) as f32 * tall, wide - 16.0, tall - 16.0);
        p.frame(a, Do::Own(Own::Pick(i)), false);
        let view = Area::new(a.x + 10.0, a.y + 10.0, a.w - 20.0, 142.0);
        window_on(p.canvas, p.art, k.plan.biome, view);
        if let Some((_, map)) = w.maps.get(&k.file) {
            small_map(p.canvas, map, k.plan.size(), view);
        }
        let line = |p: &mut Pen<Do>, y: f32, words: &str, style: Style| {
            // Names are as long as people like.
            let wide = p.text.width(style, words);
            let size = style.size * ((a.w - 24.0) / wide.max(1.0)).min(1.0);
            p.label(Area::new(a.x, a.y + y, a.w, 26.0), words, Style { size, ..style });
        };
        line(p, 158.0, title(k), Style::new(20.0, Colour::WHITE));
        let by = if k.plan.by.is_empty() { BIOMES[k.plan.biome].name.to_string() } else { format!("by {}", k.plan.by) };
        line(p, 184.0, &by, Style::new(16.0, BIOMES[k.plan.biome].accent).face(Face::Strong));
        let (words, colour) = times(k, records);
        line(p, 209.0, &words, Style::new(17.0, colour).face(Face::Strong).even());
    }
    if library.levels.is_empty() {
        let style = Style::new(26.0, PALE).face(Face::Strong).outlined(2.0);
        p.words("Nothing here yet.\nBegin a new level, or copy a friend's code and paste it.\nA level file can be dropped on the window, too.", 420.0, style);
    }
    let y = 164.0 + DOWN as f32 * tall + 14.0;
    p.button(Area::new(100.0, y, 224.0, BUTTON_HEIGHT), "Back", Do::Open(Page::Main));
    let pages = library.levels.len().div_ceil(A_PAGE);
    if pages > 1 {
        p.button(Area::new(SCREEN.0 - 560.0, y, 130.0, BUTTON_HEIGHT), "‹", Do::Own(Own::Turn(-1)));
        p.label(Area::new(SCREEN.0 - 420.0, y, 180.0, BUTTON_HEIGHT), &format!("{} of {pages}", w.page + 1), Style::new(22.0, Colour::WHITE).outlined(2.0));
        p.button(Area::new(SCREEN.0 - 230.0, y, 130.0, BUTTON_HEIGHT), "›", Do::Own(Own::Turn(1)));
    }
    say(p, w, y);
}

fn say(p: Sheet, w: &Workshop, y: f32) {
    if let Some((words, left)) = &w.said {
        let style = Style::new(23.0, LIT.fade(left.min(1.0))).face(Face::Strong).outlined(2.0);
        p.text.line(p.canvas, words, 350.0, y + 12.0, Align::Left, style);
    }
}

/// One level, and what can be done with it.
fn card(p: Sheet, w: &Workshop, k: &Kept, records: &Records) {
    let a = Area::new(260.0, 110.0, SCREEN.0 - 520.0, 850.0);
    p.panel(a);
    let view = Area::new(a.x + 30.0, a.y + 30.0, a.w - 60.0, 430.0);
    window_on(p.canvas, p.art, k.plan.biome, view);
    if let Some((_, map)) = w.maps.get(&k.file) {
        small_map(p.canvas, map, k.plan.size(), view);
    }
    p.words(title(k), a.y + 478.0, Style::new(40.0, Colour::WHITE));
    let (wide, high) = k.plan.size();
    let by = if k.plan.by.is_empty() { String::new() } else { format!("by {},  ", k.plan.by) };
    p.words(&format!("{by}{},  {wide} x {high}", BIOMES[k.plan.biome].name), a.y + 532.0, Style::new(21.0, BIOMES[k.plan.biome].accent).face(Face::Strong));
    let (words, colour) = times(k, records);
    p.words(&words, a.y + 566.0, Style::new(22.0, colour).face(Face::Strong).even());
    if k.cleared.is_some() && !w.sure {
        // It was, when the library was read or this level kept.
        p.words("It can be done: your game has played the run that came with it, and it gets there.", a.y + 600.0, Style::new(17.0, PALE.fade(0.8)).face(Face::Strong));
    }
    let row = |p: &mut Pen<Do>, y: f32, wide: f32, list: &[(&str, Own)]| {
        let mut x = (SCREEN.0 - list.len() as f32 * (wide + 16.0) + 16.0) / 2.0;
        for (words, what) in list {
            p.button(Area::new(x, y, wide, BUTTON_HEIGHT), words, Do::Own(*what));
            x += wide + 16.0;
        }
    };
    if w.sure {
        p.words("Throw it away? It goes to the folder called removed.", a.y + 630.0, Style::new(22.0, GOLD).face(Face::Strong));
        return row(p, a.y + 680.0, 300.0, &[("Keep it", Own::Unpick), ("Throw it away", Own::ReallyBin)]);
    }
    // In even columns, or the keys would go from one row to another.
    row(p, a.y + 640.0, 330.0, &[("Play", Own::Play), ("Draw on it", Own::Draw), ("Copy its code", Own::Code)]);
    row(p, a.y + 722.0, 330.0, &[("Back", Own::Unpick), ("Make a copy", Own::Copy), ("Throw away", Own::Bin)]);
    say(p, w, 976.0);
}

/// The game's own levels, to begin from.
pub fn remix(p: Sheet, levels: &[Arc<Level>]) {
    backdrop_of(p, BIOMES[3].key, 0.55);
    p.words("Which level do you want to change?", 18.0, Style::new(38.0, Colour::WHITE).outlined(3.0));
    p.words("You get a copy. The level itself stays as it is.", 72.0, Style::new(20.0, PALE).face(Face::Strong).outlined(2.0));
    let (wide, tall) = (218.0, 96.0);
    for (i, l) in levels.iter().enumerate() {
        let a = Area::new(94.0 + (i % 8) as f32 * wide, 116.0 + (i / 8) as f32 * tall, wide - 10.0, tall - 10.0);
        p.frame(a, Do::Own(Own::Remix(i)), false);
        let accent = BIOMES[super::super::biome::of(l)].accent;
        p.label(Area::new(a.x, a.y + 12.0, a.w, 28.0), &super::super::carnival::label(&l.id), Style::new(21.0, accent));
        let style = Style::new(14.0, PALE);
        let size = style.size * ((a.w - 24.0) / p.text.width(style, &l.name)).min(1.0);
        p.label(Area::new(a.x, a.y + 46.0, a.w, 24.0), &l.name, Style { size, ..style });
    }
    p.button(Area::new(94.0, 1006.0, 224.0, BUTTON_HEIGHT), "Back", Do::Open(Page::Workshop));
}
