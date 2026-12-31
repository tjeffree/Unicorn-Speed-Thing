//! The page with the player's own levels, and those others have sent them. From here they are played, drawn on,
//! put together in groups, passed on and thrown away, and new ones begun.

use super::super::app::{Do, Page};
use super::super::biome::BIOMES;
use super::super::menu::{BUTTON_HEIGHT, PALE, Pen};
use super::super::pages::{Sheet, backdrop_of, row};
use super::super::save::{Medal, Medals, Records, Runs, clock, long_clock};
use super::super::view::GOLD;
use super::builder::{Map, map_of};
use super::icons::{self, Icon};
use super::library::{Kept, Library};
use super::paint::{DARK, GO, LIT, hearts, small_map, strong, window_on};
use super::parcel::{self, ONE_MESSAGE, Packed};
use super::plan::NAME_LONG;
use super::tour::{self, Tour};
use crate::engine::art::Art;
use crate::engine::canvas::{Area, Colour};
use crate::engine::gfx::SCREEN;
use crate::engine::input::{KeyCode as K, What};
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
    /// Goes on with one of the tiles, by its place among them: see [`Workshop::items`].
    Pick(usize),
    /// Plays one of the tiles there and then, a level or a whole group, or opens it in the builder.
    PlayTile(usize),
    EditTile(usize),
    Play,
    Edit,
    Copy,
    /// Copies its code.
    Code,
    /// Asks first.
    Bin,
    ReallyBin,
    /// The page before or after.
    Turn(i32),
    /// Begins a group, and asks what goes in it.
    NewGroup,
    /// Asks which group the level goes in.
    PutIn,
    PutInNew,
    TakeOut,
    /// Further on in its group, or back.
    Move(i32),
    /// Asks which levels are to be in the group.
    Fill,
    /// Begins to write its name.
    Name,
    /// Is done with that. Whatever is pressed while a name is being written ends it, so there is nothing more to do.
    Named,
    PassOn,
    GroupCode,
    GroupFile,
    /// Shows the folder with what is to be sent.
    Sent,
    /// Asks first.
    Apart,
    ReallyApart,
    /// Plays the group from one end to the other. Asks first if there is a run to go back to.
    PlayAll,
    GoOn,
    Afresh,
}

/// What the page is asking about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Whether to throw away the level that is picked.
    Bin,
    /// Which group that goes in.
    PutIn,
    /// Which levels are to be in the group that is open.
    Fill,
    /// How to pass that on.
    PassOn,
    /// Whether to take it apart.
    Apart,
    /// Whether to go on with a run through it, or begin again.
    Play,
}

/// A tile on the page, by its place in the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Group(usize),
    Level(usize),
}

/// The name of a group while somebody is writing it.
#[derive(Debug)]
pub struct Naming {
    pub text: String,
    ctrl: bool,
}

/// What became of something that happened while a name was being written.
#[derive(Debug, PartialEq)]
pub enum Heard {
    /// It was for the name.
    Written,
    /// The name is done, and that is all.
    Done,
    /// The name is done, and this is still to be seen to.
    DoneAnd,
    /// It had nothing to do with the name.
    Ignored,
}

impl Naming {
    /// Begins with the name as it is.
    pub fn of(text: String) -> Self {
        Self { text, ctrl: false }
    }

    fn hear(&mut self, what: What, clipboard: impl FnOnce() -> Option<String>) -> Heard {
        match what {
            What::Char(c) => self.write(c),
            What::Key(K::ControlLeft | K::ControlRight, down) => self.ctrl = down,
            What::Key(K::Backspace, true) | What::Again(K::Backspace) => drop(self.text.pop()),
            What::Key(K::Enter | K::NumpadEnter | K::Tab, true) => return Heard::Done,
            What::Key(K::KeyV, true) if self.ctrl => clipboard().unwrap_or_default().chars().for_each(|c| self.write(if c.is_control() { ' ' } else { c })),
            What::Key(..) | What::Again(_) => {}
            What::Click(true) => return Heard::DoneAnd,
            What::Focus(_) => {
                // Whatever was held is let go of somewhere else.
                self.ctrl = false;
                return Heard::Ignored;
            }
            // Nobody writes with a controller, so whoever takes one up is done.
            What::Pad(_, true) => return Heard::Done,
            _ => return Heard::Ignored,
        }
        Heard::Written
    }

    fn write(&mut self, c: char) {
        // The space bar that chose the button is no part of the name.
        let double = c == ' ' && (self.text.is_empty() || self.text.ends_with(' '));
        if !double && !c.is_control() && c != '#' && self.text.chars().count() < NAME_LONG {
            self.text.push(c);
        }
    }
}

/// Between buttons side by side.
pub const GAP: f32 = 16.0;
const ACROSS: usize = 5;
const DOWN: usize = 3;
const A_PAGE: usize = ACROSS * DOWN;

/// What the page remembers while it is open.
#[derive(Default)]
pub struct Workshop {
    /// The file of the level that was picked.
    pub picked: Option<String>,
    /// The group that is open.
    pub group: Option<usize>,
    pub step: Option<Step>,
    pub page: usize,
    /// The group as it is to be passed on, or why it is not.
    pub packed: Option<Result<Packed, String>>,
    pub naming: Option<Naming>,
    /// Where the keys were when a level was played straight from its tile, which is where they go back to.
    pub back_to: Option<usize>,
    /// Whether whoever is here has a controller in hand, for saying what to press.
    pub on_pad: bool,
    /// Something to say, and for how much longer.
    pub said: Option<(String, f32)>,
    maps: BTreeMap<String, (std::time::SystemTime, Map)>,
    age: f32,
}

impl Workshop {
    pub fn say(&mut self, words: impl Into<String>) {
        let words = words.into();
        // As long as it takes to read.
        let long = 6.0 + words.len() as f32 / 25.0;
        self.said = Some((words, long));
    }

    pub fn animate(&mut self, dt: f32) {
        self.age += dt;
        if let Some((_, left)) = &mut self.said {
            *left -= dt;
        }
        self.said.take_if(|s| s.1 <= 0.0);
    }

    /// Passes on what happened to whoever is writing a name. If they are done, the name is there to be taken.
    pub fn hear(&mut self, what: What, clipboard: impl FnOnce() -> Option<String>) -> Heard {
        if what == What::Key(K::Escape, true) && self.naming.take().is_some() {
            return Heard::Written;
        }
        self.naming.as_mut().map_or(Heard::Ignored, |n| n.hear(what, clipboard))
    }

    /// Goes to a group, or to the page with everything on it, and is done with whatever was going on.
    pub fn show(&mut self, group: Option<usize>) {
        (self.group, self.picked, self.step, self.page) = (group, None, None, 0);
    }

    /// The group that is open, as something to play.
    pub fn tour(&self, library: &Library) -> Option<Tour> {
        Tour::of(library, self.group?)
    }

    /// All the tiles there are to turn through just now.
    pub fn items(&self, library: &Library) -> Vec<Item> {
        self.items_of(library, &library.members_of_all())
    }

    /// The same for whoever has the levels of every group at hand.
    fn items_of(&self, library: &Library, members: &[Vec<usize>]) -> Vec<Item> {
        // Whether a level is in none of these groups.
        let loose = |groups: &mut dyn Iterator<Item = &Vec<usize>>| {
            let mut free = vec![true; library.levels.len()];
            groups.flatten().for_each(|i| free[*i] = false);
            (0..free.len()).filter(move |i| free[*i]).map(Item::Level)
        };
        match (self.step, self.group) {
            (Some(Step::PutIn), _) => (0..library.groups.len()).map(Item::Group).collect(),
            // Always in the same order, or they would run about as they are chosen.
            (Some(Step::Fill), Some(g)) => loose(&mut members.iter().enumerate().filter(|m| m.0 != g).map(|m| m.1)).collect(),
            (_, Some(g)) => members.get(g).into_iter().flatten().copied().map(Item::Level).collect(),
            (_, None) => (0..library.groups.len()).map(Item::Group).chain(loose(&mut members.iter())).collect(),
        }
    }

    /// Turns to the page a tile is on, or else to the first.
    pub fn turn_to(&mut self, library: &Library, there: impl Fn(Item) -> bool) {
        self.page = self.items(library).into_iter().position(there).map_or(0, |i| i / A_PAGE);
    }

    /// The same for a level.
    pub fn turn_to_level(&mut self, library: &Library, file: &str) {
        self.turn_to(library, |i| matches!(i, Item::Level(i) if library.levels[i].file == file));
    }

    /// Draws the small maps that are new.
    fn look_over(&mut self, library: &Library, art: &Art) {
        for k in &library.levels {
            if self.maps.get(&k.file).is_none_or(|m| m.0 != k.changed) {
                self.maps.insert(k.file.clone(), (k.changed, map_of(&k.plan, art)));
            }
        }
    }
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

/// How many levels, in words.
pub fn levels(n: usize) -> String {
    if n == 1 { "1 level".into() } else { format!("{n} levels") }
}

/// How many of the levels of a group are finished, in words.
fn finished(library: &Library, members: &[usize]) -> (usize, String) {
    let n = members.iter().filter(|i| library.levels[**i].cleared.is_some()).count();
    let words = match (n, members.len()) {
        (0, _) => "None finished yet".into(),
        (n, all) if n == all => "All finished".into(),
        (n, all) => format!("{n} of {all} finished"),
    };
    (n, words)
}

/// What to say of a group that has been put on the clipboard.
pub fn copied(p: &Packed) -> String {
    let n = p.code.len();
    let then = if n <= ONE_MESSAGE { "Paste it anywhere." } else { "That is too long for one message in most chats, so send the file there." };
    format!("Copied: {}, {n} letters. {then}{}", levels(p.levels), parcel::excuse(&p.left))
}

/// A line in the middle of a tile or a page. Names are as long as people like, so it is made to fit.
pub fn line(p: Sheet, a: Area, words: &str, style: Style) {
    let style = p.text.fit(style, words, a.w);
    p.label(a, words, style);
}

pub fn page(p: Sheet, w: &mut Workshop, library: &Library, records: &Records, runs: &Runs) {
    w.look_over(library, p.art);
    if w.step == Some(Step::Play)
        && let Some(tour) = w.tour(library)
        && let Some(open) = tour.aside(runs)
    {
        return tour::go_on(p, &tour, open);
    }
    backdrop_of(p, BIOMES[3].key, 0.55);
    let members = library.members_of_all();
    let own: &[usize] = w.group.and_then(|g| members.get(g)).map_or(&[], Vec::as_slice);
    match (w.step, w.group) {
        (Some(Step::PutIn), _) => {}
        _ if let Some(k) = w.picked.as_ref().and_then(|f| library.find(f)) => return card(p, w, library, k, records),
        (Some(Step::PassOn), Some(g)) if let Some(packed) = &w.packed => return pass_on(p, w, library, g, own, packed),
        (Some(Step::Apart), Some(g)) => return apart(p, w, library, g, own),
        _ => {}
    }
    header(p, w, library, own);

    let items = w.items_of(library, &members);
    let pages = items.len().div_ceil(A_PAGE).max(1);
    w.page = w.page.min(pages - 1);
    let (wide, tall) = ((SCREEN.0 - 200.0 + 16.0) / ACROSS as f32, 262.0);
    for (i, item) in items.iter().enumerate().skip(w.page * A_PAGE).take(A_PAGE) {
        let n = i - w.page * A_PAGE;
        let a = Area::new(100.0 + (n % ACROSS) as f32 * wide, 164.0 + (n / ACROSS) as f32 * tall, wide - 16.0, tall - 16.0);
        match *item {
            Item::Group(g) => group_tile(p, w, library, a, i, g, &members[g]),
            Item::Level(k) => {
                level_tile(p, w, a, i, &library.levels[k], records);
                if w.step == Some(Step::Fill) {
                    mark(p, a, own.iter().position(|m| *m == k));
                }
            }
        }
    }
    if items.is_empty() {
        let words = match (w.step, w.group) {
            (Some(Step::PutIn), _) => "There are no groups yet.",
            (Some(Step::Fill), _) if library.levels.is_empty() => "There are no levels yet to put in it.",
            (Some(Step::Fill), _) => "All your levels are in groups already.\nOpen a group to take one out of it.",
            (_, Some(_)) => "There is nothing in it yet.\nAdd some of your levels, begin a new one, or paste a friend's code.",
            _ => "Nothing here yet.\nBegin a new level, or copy a friend's code and paste it.\nA level file can be dropped on the window, too.",
        };
        p.words(words, 420.0, Style::new(26.0, PALE).face(Face::Strong).outlined(2.0));
    }

    back(p, if w.step == Some(Step::Fill) { "Done" } else { "Back" });
    let y = FOOT;
    if pages > 1 {
        p.button(Area::new(SCREEN.0 - 560.0, y, 130.0, BUTTON_HEIGHT), "‹", Do::Own(Own::Turn(-1)));
        p.label(Area::new(SCREEN.0 - 420.0, y, 180.0, BUTTON_HEIGHT), &format!("{} of {pages}", w.page + 1), Style::new(22.0, Colour::WHITE).outlined(2.0));
        p.button(Area::new(SCREEN.0 - 230.0, y, 130.0, BUTTON_HEIGHT), "›", Do::Own(Own::Turn(1)));
    }
    let room = if pages > 1 { SCREEN.0 - 580.0 } else { SCREEN.0 - 100.0 };
    if w.said.is_some() {
        say(p, w, y, room);
    } else if w.group.is_some() && !own.is_empty() {
        let (_, words) = finished(library, own);
        let style = Style::new(21.0, PALE).face(Face::Strong).outlined(2.0);
        let best = tour::best_through(library, own, runs).map_or(String::new(), |b| format!("  Best from one end to the other {}.", long_clock(b)));
        p.text.line(p.canvas, &format!("{}.  {words}.{best}", levels(own.len())), 350.0, y + 13.0, Align::Left, style.even());
    }
    if w.step.is_none() && !items.is_empty() {
        let [open, play, edit] = if w.on_pad { ["A", "Y", "X"] } else { ["Enter", "P", "E"] };
        p.words(&format!("{open} opens a level,  {play} plays it,  {edit} edits it"), 1034.0, strong(18.0, PALE.fade(0.75)).outlined(2.0));
    }
}

/// Where the buttons at the foot of every page are.
const FOOT: f32 = 964.0;

/// The way back is in the same corner of every page.
fn back(p: Sheet, words: &str) {
    p.button(Area::new(100.0, FOOT, 224.0, BUTTON_HEIGHT), words, Do::Back);
}

/// An empty button that stands out from a panel of the same wood. The one that matters is green.
fn raised(p: Sheet, a: Area, what: Do, matters: bool) -> bool {
    let chosen = p.frame(a, what, false);
    let light = if matters { GO.fade(if chosen { 1.0 } else { 0.72 }) } else { Colour::WHITE.fade(0.09) };
    p.canvas.fill(a.grow(-6.0), light);
    chosen
}

/// A button with a little picture before its words.
fn worded(p: Sheet, a: Area, icon: Icon, words: &str, what: Do, matters: bool) {
    let chosen = raised(p, a, what, matters);
    let colour = if matters { DARK } else if chosen { Colour::WHITE } else { PALE };
    let style = Style::new((a.h * 0.44).min(34.0), colour);
    let side = (a.h * 0.5).round();
    let wide = side + side * 0.5 + p.text.width(style, words);
    let x = a.middle().0 - wide / 2.0;
    icons::draw(p.canvas, icon, (x + side / 2.0, a.middle().1), side, colour);
    let y = a.middle().1 - p.text.line_height(style.face, style.size) / 2.0;
    p.text.line(p.canvas, words, x + side * 1.5, y, Align::Left, style);
}

/// A button that is only a picture. Its name shows over it when it is chosen.
fn named(p: Sheet, a: Area, icon: Icon, name: &str, what: Do) {
    let chosen = raised(p, a, what, false);
    icons::draw(p.canvas, icon, a.middle(), 30.0, if chosen { Colour::WHITE } else { PALE });
    if chosen {
        let style = strong(19.0, Colour::WHITE);
        let wide = p.text.width(style, name) + 24.0;
        let tag = Area::new((a.middle().0 - wide / 2.0).min(SCREEN.0 - 16.0 - wide), a.y - 42.0, wide, 32.0);
        p.canvas.fill(tag, DARK.fade(0.92));
        p.label(tag, name, style);
    }
}

/// A button that is only a picture, with a few words under it.
fn captioned(p: Sheet, a: Area, icon: Icon, caption: &str, what: Do) {
    let chosen = raised(p, a, what, false);
    icons::draw(p.canvas, icon, a.middle(), 36.0, if chosen { Colour::WHITE } else { PALE });
    let style = strong(17.0, if chosen { Colour::WHITE } else { PALE.fade(0.8) });
    p.label(Area::new(a.x - 20.0, a.y + a.h + 6.0, a.w + 40.0, 24.0), caption, style);
}

/// What the page is about, and what can be done besides choosing a tile.
fn header(p: Sheet, w: &Workshop, library: &Library, own: &[usize]) {
    let title = Style::new(44.0, Colour::WHITE).outlined(3.0);
    let top = Area::new(100.0, 14.0, SCREEN.0 - 200.0, 62.0);
    let y = 88.0;
    // Words from the left, and pictures from the right.
    let mut x = 100.0;
    let mut button = |p: &mut Pen<Do>, wide: f32, icon: Icon, words: &str, what: Do, matters: bool| {
        worded(p, Area::new(x, y, wide, BUTTON_HEIGHT), icon, words, what, matters);
        x += wide + GAP;
    };
    let right = |p: &mut Pen<Do>, list: &[(Icon, &str, Do)]| {
        for (i, (icon, name, what)) in list.iter().enumerate() {
            let x = SCREEN.0 - 100.0 - (list.len() - i) as f32 * (64.0 + 12.0) + 12.0;
            named(p, Area::new(x, y, 64.0, BUTTON_HEIGHT), *icon, name, *what);
        }
    };
    let hint = |p: &mut Pen<Do>, words: &str| {
        p.words(words, y + 12.0, Style::new(22.0, PALE).face(Face::Strong).outlined(2.0));
    };
    match (w.step, w.group) {
        (Some(Step::PutIn), _) => {
            let name = w.picked.as_ref().and_then(|f| library.find(f)).map_or("it", |k| k.plan.title());
            line(p, top, &format!("Which group does {name} go in?"), title);
            button(p, 330.0, Icon::Plus, "A new group", Do::Own(Own::PutInNew), false);
        }
        (Some(Step::Fill), Some(g)) => {
            let name = if own.is_empty() { "the new group".into() } else { library.title_with(g, own) };
            line(p, top, &format!("What goes in {name}?"), title);
            hint(p, "Choose a level to put it in, and again to take it out. They are numbered in their order.");
        }
        (_, Some(g)) => {
            match &w.naming {
                Some(n) => name_field(p, &n.text, w.age),
                None => line(p, top, &library.title_with(g, own), title),
            }
            if !own.is_empty() {
                button(p, 250.0, Icon::Play, "Play all", Do::Own(Own::PlayAll), true);
            }
            button(p, 280.0, Icon::Plus, "New level", Do::Own(Own::New), own.is_empty());
            button(p, 320.0, Icon::Paste, "Paste a code", Do::Own(Own::Paste), false);
            let has_name = library.groups.get(g).is_some_and(|g| !g.name.is_empty());
            let name = match w.naming {
                Some(_) => ("Done", Do::Own(Own::Named)),
                None => (if has_name { "Rename it" } else { "Give it a name" }, Do::Own(Own::Name)),
            };
            right(p, &[
                (Icon::List, "Choose its levels", Do::Own(Own::Fill)),
                (Icon::Pen, name.0, name.1),
                (Icon::Share, "Share it", Do::Own(Own::PassOn)),
                (Icon::Apart, "Take it apart", Do::Own(Own::Apart)),
            ]);
        }
        (_, None) => {
            line(p, top, "Level Builder", title);
            button(p, 280.0, Icon::Plus, "New level", Do::Own(Own::New), true);
            button(p, 320.0, Icon::Paste, "Paste a code", Do::Own(Own::Paste), false);
            button(p, 280.0, Icon::Stack, "New group", Do::Own(Own::NewGroup), false);
            button(p, 440.0, Icon::Book, "Change a story level", Do::Open(Page::Remix), false);
            if library.folder().is_some() {
                right(p, &[(Icon::Folder, "Open the folder", Do::Own(Own::Folder))]);
            }
        }
    }
}

/// Where the name of a group is written.
fn name_field(p: Sheet, text: &str, age: f32) {
    let a = Area::centred(SCREEN.0 / 2.0, 45.0, 900.0, 56.0);
    p.canvas.fill(a, Colour(0.0, 0.0, 0.0, 0.55));
    p.canvas.outline(a, 1.0, 2.0, LIT);
    if text.is_empty() {
        p.label(a, "Write a name, or leave it without one", Style::new(21.0, PALE.fade(0.6)).face(Face::Strong));
    }
    let style = Style::new(30.0, Colour::WHITE).face(Face::Strong);
    let wide = p.text.width(style, text);
    let y = a.middle().1 - p.text.line_height(style.face, style.size) / 2.0;
    p.text.line(p.canvas, text, SCREEN.0 / 2.0, y, Align::Centre, style);
    if age % 1.0 < 0.55 {
        p.canvas.fill(Area::new((SCREEN.0 + wide) / 2.0 + 3.0, a.y + 12.0, 3.0, a.h - 24.0), LIT);
    }
}

/// A look at a level, with its biome behind it.
fn picture(p: Sheet, w: &Workshop, k: &Kept, view: Area) {
    window_on(p.canvas, p.art, k.plan.biome, view);
    if let Some((_, map)) = w.maps.get(&k.file) {
        small_map(p.canvas, map, k.plan.size(), view);
    }
}

fn level_tile(p: Sheet, w: &Workshop, a: Area, place: usize, k: &Kept, records: &Records) {
    let chosen = p.frame(a, Do::Own(Own::Pick(place)), false);
    let view = Area::new(a.x + 10.0, a.y + 10.0, a.w - 20.0, 142.0);
    picture(p, w, k, view);
    if chosen && w.step.is_none() {
        quick(p, view, &[(Icon::Play, Own::PlayTile(place)), (Icon::Pencil, Own::EditTile(place))]);
    }
    let row = |y: f32| Area::new(a.x + 12.0, a.y + y, a.w - 24.0, 26.0);
    line(p, row(158.0), k.plan.title(), Style::new(20.0, Colour::WHITE));
    let by = if k.plan.by.is_empty() { BIOMES[k.plan.biome].name.to_string() } else { format!("by {}", k.plan.by) };
    line(p, row(184.0), &by, Style::new(16.0, BIOMES[k.plan.biome].accent).face(Face::Strong));
    let (words, colour) = times(k, records);
    line(p, row(209.0), &words, Style::new(17.0, colour).face(Face::Strong).even());
}

/// What people do most, in the corner of a picture.
fn quick(p: Sheet, view: Area, list: &[(Icon, Own)]) {
    for (i, (icon, what)) in list.iter().enumerate() {
        let a = Area::new(view.x + view.w - (list.len() - i) as f32 * 66.0, view.y + view.h - 60.0, 58.0, 52.0);
        let over = p.spot(a, Do::Own(*what));
        p.canvas.fill(a, if over { LIT } else if i == 0 { GO } else { PALE });
        p.canvas.outline(a, 2.0, 3.0, DARK);
        icons::draw(p.canvas, *icon, a.middle(), 28.0, DARK);
    }
}

/// Shows whether a level is chosen, and which one it is of those.
fn mark(p: Sheet, a: Area, place: Option<usize>) {
    let badge = Area::new(a.x + 18.0, a.y + 18.0, 46.0, 40.0);
    if let Some(n) = place {
        p.canvas.fill(badge, LIT);
        p.canvas.outline(badge, 1.0, 2.0, DARK);
        p.label(badge, &(n + 1).to_string(), strong(24.0, DARK));
    } else {
        // In the shade, with an empty box to be ticked.
        p.canvas.fill(Area::new(a.x + 10.0, a.y + 10.0, a.w - 20.0, 142.0), DARK.fade(0.35));
        p.canvas.fill(badge, DARK.fade(0.5));
        p.canvas.outline(badge, 1.0, 2.0, PALE);
    }
}

/// The first few levels of a group side by side.
fn pictures(p: Sheet, w: &Workshop, library: &Library, members: &[usize], view: Area) {
    const GAP: f32 = 6.0;
    let shown = &members[..members.len().min(4)];
    p.canvas.fill(view, Colour(0.05, 0.05, 0.1, 0.6));
    let (across, down) = if shown.len() > 2 { (2, 2) } else { (shown.len().max(1), 1) };
    let (wide, tall) = ((view.w + GAP) / across as f32, (view.h + GAP) / down as f32);
    for (i, k) in shown.iter().enumerate() {
        let a = Area::new(view.x + (i % across) as f32 * wide, view.y + (i / across) as f32 * tall, wide - GAP, tall - GAP);
        picture(p, w, &library.levels[*k], a);
    }
}

fn group_tile(p: Sheet, w: &Workshop, library: &Library, a: Area, place: usize, group: usize, members: &[usize]) {
    // There are more behind it.
    for (up, shade) in [(10.0, 0.30), (5.0, 0.5)] {
        p.canvas.fill(Area::new(a.x + up * 1.6, a.y - up, a.w - up * 3.2, 5.0), Colour(0.62, 0.48, 0.34, 1.0).fade(shade + 0.3));
    }
    let chosen = p.frame(a, Do::Own(Own::Pick(place)), false);
    let view = Area::new(a.x + 10.0, a.y + 10.0, a.w - 20.0, 142.0);
    pictures(p, w, library, members, view);
    if chosen && w.step.is_none() && !members.is_empty() {
        quick(p, view, &[(Icon::Play, Own::PlayTile(place))]);
    }
    let row = |y: f32| Area::new(a.x + 12.0, a.y + y, a.w - 24.0, 26.0);
    line(p, row(158.0), &library.title_with(group, members), Style::new(20.0, Colour::WHITE));
    line(p, row(184.0), &format!("Group of {}", members.len()), Style::new(16.0, LIT).face(Face::Strong));
    let (n, words) = finished(library, members);
    line(p, row(209.0), &words, Style::new(17.0, if n > 0 { PALE } else { PALE.fade(0.6) }).face(Face::Strong));
}

/// Says what there is to say, on as many lines as that takes, up to `right`.
fn say(p: Sheet, w: &Workshop, y: f32, right: f32) {
    let Some((words, left)) = &w.said else { return };
    let x = 350.0;
    let style = Style::new(22.0, LIT.fade(left.min(1.0))).face(Face::Strong).outlined(2.0);
    let mut lines = vec![String::new()];
    for word in words.split_whitespace() {
        let now = lines.last().map_or("", String::as_str);
        let longer = if now.is_empty() { word.to_string() } else { format!("{now} {word}") };
        if now.is_empty() || p.text.width(style, &longer) <= right - x {
            lines.pop();
            lines.push(longer);
        } else {
            lines.push(word.into());
        }
    }
    let y = y + BUTTON_HEIGHT / 2.0 - lines.len() as f32 * 14.0;
    for (i, l) in lines.iter().enumerate() {
        p.text.line(p.canvas, l, x, y + i as f32 * 28.0, Align::Left, style);
    }
}

const CARD: Area = Area::new(260.0, 110.0, SCREEN.0 - 520.0, 850.0);

/// A line across the card.
fn across(y: f32, tall: f32) -> Area {
    Area::new(CARD.x + 40.0, CARD.y + y, CARD.w - 80.0, tall)
}

/// One level, and what can be done with it.
fn card(p: Sheet, w: &Workshop, library: &Library, k: &Kept, records: &Records) {
    p.words("Level Builder", 18.0, Style::new(44.0, Colour::WHITE).outlined(3.0));
    p.panel(CARD);
    picture(p, w, k, Area::new(CARD.x + 30.0, CARD.y + 30.0, CARD.w - 60.0, 370.0));
    line(p, across(412.0, 50.0), k.plan.title(), Style::new(40.0, Colour::WHITE));
    let (wide, high) = k.plan.size();
    let by = if k.plan.by.is_empty() { String::new() } else { format!("by {},  ", k.plan.by) };
    line(p, across(466.0, 30.0), &format!("{by}{},  {wide} x {high},  {}", BIOMES[k.plan.biome].name, hearts(k.plan.hearts)), strong(21.0, BIOMES[k.plan.biome].accent));
    let (words, colour) = times(k, records);
    line(p, across(498.0, 32.0), &words, strong(22.0, colour).even());
    if w.step == Some(Step::Bin) {
        line(p, across(580.0, 40.0), "Throw it away? It goes to the folder called removed.", strong(22.0, GOLD));
        return row(p, CARD.y + 640.0, 300.0, GAP, &[("Keep it", Do::Back), ("Throw it away", Do::Own(Own::ReallyBin))]);
    }
    if k.cleared.is_some() {
        // It was, when the library was read or this level kept.
        line(p, across(532.0, 26.0), "It can be done: your game has played the run that came with it, and it gets there.", strong(17.0, PALE.fade(0.8)));
    }
    let group = library.group_of(&k.file);
    let members = group.map_or(Vec::new(), |g| library.members(g));
    if let Some(g) = group {
        let place = members.iter().position(|i| library.levels[*i].file == k.file).map_or(0, |i| i + 1);
        let name = &library.groups[g].name;
        let words = format!("Number {place} of {} in {}.", members.len(), if name.is_empty() { "its group" } else { name });
        line(p, across(560.0, 26.0), &words, strong(17.0, PALE.fade(0.8)));
    }
    // What people come for is big, and the rest is small and by what it is for.
    let big = |i: f32| Area::new(SCREEN.0 / 2.0 - 410.0 + i * 420.0, CARD.y + 600.0, 400.0, 84.0);
    worded(p, big(0.0), Icon::Play, "Play", Do::Own(Own::Play), true);
    worded(p, big(1.0), Icon::Pencil, "Edit", Do::Own(Own::Edit), false);
    let copies = [(Icon::Copy, "Copy code", Own::Code), (Icon::Twin, "Make a copy", Own::Copy)];
    let place: &[(Icon, &str, Own)] = match group {
        None => &[(Icon::Stack, "Put in a group", Own::PutIn)],
        Some(_) if members.len() > 1 => &[(Icon::Earlier, "Earlier", Own::Move(-1)), (Icon::Out, "Take out", Own::TakeOut), (Icon::Later, "Later", Own::Move(1))],
        Some(_) => &[(Icon::Out, "Take out", Own::TakeOut)],
    };
    let sorts = [&copies[..], place, &[(Icon::Bin, "Throw away", Own::Bin)]];
    let (each, apart) = (112.0, 56.0);
    let wide = sorts.iter().map(|s| s.len() as f32 * each).sum::<f32>() + (sorts.len() - 1) as f32 * apart;
    let mut x = (SCREEN.0 - wide) / 2.0;
    for (i, sort) in sorts.iter().enumerate() {
        if i > 0 {
            p.canvas.fill(Area::new(x + apart / 2.0 - 1.0, CARD.y + 716.0, 2.0, 96.0), PALE.fade(0.22));
            x += apart;
        }
        for (icon, caption, what) in *sort {
            captioned(p, Area::new(x + (each - 76.0) / 2.0, CARD.y + 712.0, 76.0, 68.0), *icon, caption, Do::Own(*what));
            x += each;
        }
    }
    back(p, "Back");
    say(p, w, FOOT, SCREEN.0 - 100.0);
}

/// A group, and how to send it to somebody.
fn pass_on(p: Sheet, w: &Workshop, library: &Library, group: usize, own: &[usize], packed: &Result<Packed, String>) {
    p.words("Pass it on", 18.0, Style::new(44.0, Colour::WHITE).outlined(3.0));
    p.panel(CARD);
    pictures(p, w, library, own, Area::new(CARD.x + 30.0, CARD.y + 30.0, CARD.w - 60.0, 330.0));
    line(p, across(376.0, 50.0), &library.title_with(group, own), Style::new(36.0, Colour::WHITE));
    let packed = match packed {
        Ok(packed) => packed,
        Err(e) => {
            line(p, across(480.0, 40.0), e, strong(24.0, GOLD));
            line(p, across(530.0, 30.0), "Then everybody knows that it can be done, and your time is there to beat.", strong(20.0, PALE));
            return back(p, "Back");
        }
    };
    let all = packed.levels + packed.left.len();
    let words = match (packed.levels, all) {
        (1, 1) => "It is finished.".into(),
        (n, all) if n == all => format!("All {all} levels are finished."),
        (1, all) => format!("1 of the {all} levels is finished, and only that one goes along."),
        (n, all) => format!("{n} of the {all} levels are finished, and only those go along."),
    };
    line(p, across(434.0, 36.0), &words, strong(25.0, if packed.left.is_empty() { LIT } else { GOLD }));
    if !packed.left.is_empty() {
        let names = parcel::listed(packed.left.iter().map(|l| l.name.as_str()));
        line(p, across(472.0, 30.0), &format!("Staying here: {names}."), strong(20.0, PALE));
    }
    let n = packed.code.len();
    let fits = if n <= ONE_MESSAGE { "and fits in one chat message." } else { "too long for one message in most chats, so send the file there." };
    for (i, words) in [
        format!("The code has {n} letters, {fits}"),
        "The file is dropped on the window of the game to play what is in it.".into(),
        "Your times and your runs go with them, for others to race.".into(),
    ]
    .into_iter()
    .enumerate()
    {
        line(p, across(518.0 + i as f32 * 30.0, 28.0), &words, strong(19.0, PALE.fade(0.9)));
    }
    let folder = library.folder().is_some();
    let each = 460.0;
    let wide = if folder { 2.0 * (each + GAP) + 64.0 } else { each };
    let (x, y) = ((SCREEN.0 - wide) / 2.0, CARD.y + 680.0);
    worded(p, Area::new(x, y, each, 72.0), Icon::Copy, "Copy the code", Do::Own(Own::GroupCode), true);
    if folder {
        worded(p, Area::new(x + each + GAP, y, each, 72.0), Icon::Disk, "Save the file", Do::Own(Own::GroupFile), false);
        named(p, Area::new(x + 2.0 * (each + GAP), y, 64.0, 72.0), Icon::Folder, "Open the folder", Do::Own(Own::Sent));
    }
    back(p, "Back");
    say(p, w, FOOT, SCREEN.0 - 100.0);
}

fn apart(p: Sheet, w: &Workshop, library: &Library, group: usize, own: &[usize]) {
    p.words("Level Builder", 18.0, Style::new(44.0, Colour::WHITE).outlined(3.0));
    p.panel(CARD);
    pictures(p, w, library, own, Area::new(CARD.x + 30.0, CARD.y + 30.0, CARD.w - 60.0, 370.0));
    line(p, across(420.0, 50.0), &library.title_with(group, own), Style::new(36.0, Colour::WHITE));
    line(p, across(500.0, 40.0), "Take the group apart?", strong(26.0, GOLD));
    line(p, across(544.0, 34.0), "Its levels stay, each by itself again. Only its name and the order go.", strong(21.0, PALE));
    row(p, CARD.y + 640.0, 340.0, GAP, &[("Keep it", Do::Back), ("Take it apart", Do::Own(Own::ReallyApart))]);
}

/// The game's own levels, to begin from.
pub fn remix(p: Sheet, levels: &[Arc<Level>]) {
    backdrop_of(p, BIOMES[3].key, 0.55);
    p.words("Which level do you want to change?", 18.0, Style::new(38.0, Colour::WHITE).outlined(3.0));
    p.words("You get a copy. The level itself stays as it is.", 72.0, Style::new(20.0, PALE).face(Face::Strong).outlined(2.0));
    // With the night sky there are nearly a hundred.
    let (across, tall) = if levels.len() > 72 { (10, 88.0) } else { (8, 96.0) };
    let wide = 1744.0 / across as f32;
    for (i, l) in levels.iter().enumerate() {
        let a = Area::new(94.0 + (i % across) as f32 * wide, 116.0 + (i / across) as f32 * tall, wide - 10.0, tall - 10.0);
        p.frame(a, Do::Own(Own::Remix(i)), false);
        let accent = BIOMES[super::super::biome::of(l)].accent;
        p.label(Area::new(a.x, a.y + tall * 0.125, a.w, 28.0), &super::super::carnival::label(&l.id), Style::new(21.0, accent));
        line(p, Area::new(a.x + 8.0, a.y + tall * 0.48, a.w - 16.0, 24.0), &l.name, Style::new(14.0, PALE));
    }
    p.button(Area::new(94.0, 1006.0, 224.0, BUTTON_HEIGHT), "Back", Do::Open(Page::Workshop));
}
