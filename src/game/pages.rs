//! What each page looks like. What its buttons lead to is up to `app`.

use super::app::{Do, Page, Results, Setting};
use super::biome::{self, BIOMES, STORY};
use super::carnival;
use super::hud::gift_colour;
use super::adventures;
use super::menu::{BUTTON_HEIGHT, PALE, Pen};
use super::tail::hue;
use super::review::Review;
use super::save::{Audience, Done, Medal, Medals, Records, Rival, Runs, Settings, clock, long_clock, Which};
use super::story::{DIFFICULTIES, EASY_HP};
use super::trace::Take;
use super::update::{News, Version};
use super::view::{GOLD, backdrop};
use crate::engine::art::decode;
use crate::engine::canvas::{Area, Canvas, Colour};
use crate::engine::gfx::{SCREEN, VSync};
use crate::engine::input::Act;
use crate::engine::text::{Align, Face, Style, Type};
use crate::sim::level::Level;
use std::collections::BTreeMap;
use std::sync::Arc;

const SHADE: Colour = Colour(0.05, 0.06, 0.1, 1.0);

pub type Sheet<'a, 'b> = &'a mut Pen<'b, Do>;

pub fn menu_backdrop(p: Sheet, shade: f32) {
    backdrop_of(p, BIOMES[0].key, shade);
}

/// A place, in shadow, for a page to stand in front of.
pub fn backdrop_of(p: Sheet, biome: &str, shade: f32) {
    backdrop(p.canvas, p.art, biome, (0.0, 0.0), 1.0);
    p.canvas.fill(Area::new(0.0, 0.0, SCREEN.0, SCREEN.1), SHADE.fade(shade));
}

/// Buttons of one width down the middle, from `y`. Returns where they end.
fn buttons(p: Sheet, y: f32, wide: f32, gap: f32, list: &[(&str, Do)]) -> f32 {
    let mut y = y;
    for (label, what) in list {
        p.button(Area::new((SCREEN.0 - wide) / 2.0, y, wide, BUTTON_HEIGHT), label, *what);
        y += BUTTON_HEIGHT + gap;
    }
    y - gap
}

/// Buttons side by side, in the middle.
pub fn row(p: Sheet, y: f32, wide: f32, gap: f32, list: &[(&str, Do)]) {
    let mut x = (SCREEN.0 - list.len() as f32 * (wide + gap) + gap) / 2.0;
    for (label, what) in list {
        p.button(Area::new(x, y, wide, BUTTON_HEIGHT), label, *what);
        x += wide + gap;
    }
}

/// The name of the game, underlined with everything the tail can be. Returns where the words end.
fn title(canvas: &mut Canvas, text: &mut Type, y: f32) -> f32 {
    let words = "UNICORN SPEED THING";
    let style = Style::new(72.0, Colour::WHITE).outlined(3.5);
    let y = y + text.lines(canvas, words, SCREEN.0 / 2.0, y, Align::Centre, style);
    let wide = text.width(style, words);
    for i in 0..48 {
        let x = (SCREEN.0 - wide) / 2.0 + wide * i as f32 / 48.0;
        canvas.fill(Area::new(x, y + 2.0, wide / 48.0 + 0.5, 8.0), hue(i as f32 / 47.0));
    }
    y
}

/// The top of the main menu's sky, in the shade it has there.
const MENU_SKY: Colour = Colour::hex(0x6E8377);

/// What the window shows while the game gets ready. The graphics card has no pictures yet, so this is all boxes and
/// letters, for a [`Still`](crate::engine::still::Still).
pub fn splash(canvas: &mut Canvas, text: &mut Type) {
    const PX: f32 = 12.0;
    canvas.fill(Area::new(0.0, 0.0, SCREEN.0, SCREEN.1), MENU_SKY);
    match decode("images/sprites/unicorn_sprites.png") {
        Ok(sheet) => {
            // The first picture on the sheet is the unicorn standing still. They are as wide as they are high.
            let side = sheet.h as usize;
            let left = (SCREEN.0 - side as f32 * PX) / 2.0;
            for (i, px) in sheet.rgba.as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = (i % sheet.w as usize, i / sheet.w as usize);
                if x < side && px[3] > 0 {
                    let c = Colour::hex(u32::from_be_bytes([0, px[0], px[1], px[2]]));
                    canvas.fill(Area::new(left + x as f32 * PX, 346.0 + y as f32 * PX, PX, PX), c);
                }
            }
        }
        Err(e) => log::error!("the unicorn on the splash screen: {e}"),
    }
    title(canvas, text, 556.0);
}

/// `open` says where an unfinished run has got to, if there is one, and `more` whether anything besides the story is
/// open.
pub fn main_menu(p: Sheet, open: Option<&str>, more: bool) {
    menu_backdrop(p, 0.35);
    p.in_the_middle(|p| {
        let y = title(p.canvas, p.text, 0.0);
        let mut list = vec![
            ("Start", Do::Open(Page::Difficulty)),
            ("Time Trial", Do::Open(Page::Levels)),
            ("Level Builder", Do::Open(Page::Workshop)),
            ("Settings", Do::Open(Page::Settings)),
            ("Quit", Do::Quit),
        ];
        if more {
            list.insert(2, (adventures::NAME, Do::Open(Page::More)));
        }
        if open.is_some() {
            list.insert(0, ("Continue", Do::Continue));
        }
        let y = buttons(p, y + 44.0, if more { 520.0 } else { 420.0 }, 18.0, &list);
        match open {
            Some(words) => y + 18.0 + p.words(words, y + 18.0, Style::new(20.0, PALE).outlined(2.0).even()),
            None => y,
        }
    });
}

/// Along the bottom of the main menu: which version this is, and what there is to say about a newer one. It comes after the
/// other buttons, so that none of them changes places when there is news.
pub fn version(p: Sheet, this: Version, news: News) {
    let small = Style::new(18.0, PALE).face(Face::Strong).outlined(2.0);
    p.text.line(p.canvas, &this.to_string(), SCREEN.0 - 24.0, SCREEN.1 - 44.0, Align::Right, small);
    let (label, words) = match news {
        News::Nothing => return,
        News::Out(v) => (format!("Update to {v}"), "There is a new version."),
        News::Coming(_, percent) => (format!("Updating  {percent}%"), "You can play on while it comes."),
        News::Here(v) => (format!("Restart as {v}"), "The new version is ready, and starts by itself next time."),
        News::Failed(v) => (format!("Get {v}"), "The update did not work, but you can download it yourself."),
    };
    p.button(Area::new((SCREEN.0 - 520.0) / 2.0, 996.0, 520.0, BUTTON_HEIGHT), &label, Do::Update);
    p.words(words, 960.0, Style::new(20.0, GOLD).face(Face::Strong).outlined(2.0));
}

pub fn difficulty(p: Sheet, runs: &Runs, levels: &[Arc<Level>]) {
    menu_backdrop(p, 0.35);
    p.in_the_middle(|p| {
        let mut y = p.words("Pick your suffering:", 0.0, Style::new(24.0, Colour::WHITE)) + 14.0;
        for (name, hp) in DIFFICULTIES {
            let a = Area::new((SCREEN.0 - 480.0) / 2.0, y, 480.0, BUTTON_HEIGHT);
            p.button(a, &format!("{name} ({hp} HP)"), Do::Start(hp));
            if let Some(best) = runs.best(hp, levels) {
                let style = Style::new(24.0, GOLD).outlined(2.0).even();
                p.text.line(p.canvas, &format!("Best  {}", long_clock(best.ticks)), a.x + a.w + 28.0, y + 12.0, Align::Left, style);
            }
            y += BUTTON_HEIGHT + 14.0;
            if hp == EASY_HP {
                y += p.words("Kinder platforms, bells and spikes", y - 8.0, Style::new(18.0, PALE).outlined(2.0)) + 6.0;
            }
        }
        y = buttons(p, y, 480.0, 14.0, &[("Back", Do::Open(Page::Main))]);
        if runs.open.is_some() {
            y += 20.0 + p.words("Finishing the first level of a new run replaces the one you left.", y + 20.0, Style::new(18.0, PALE).outlined(2.0));
        }
        y
    });
}

pub fn level_list(p: Sheet, levels: &[Arc<Level>], medals: &BTreeMap<String, Medals>, records: &Records) {
    menu_backdrop(p, 0.45);
    p.words("Time Trial", 18.0, Style::new(44.0, Colour::WHITE).outlined(3.0));
    const TOP: f32 = 84.0;
    const ROW: f32 = 127.0;
    const WIDE: f32 = 224.0;
    let mut placed = [0; STORY];
    for (i, level) in levels.iter().enumerate() {
        let b = biome::of(level);
        let column = placed[b];
        placed[b] += 1;
        let a = Area::new(296.0 + column as f32 * (WIDE + 8.0), TOP + b as f32 * ROW, WIDE, 117.0);
        p.frame(a, Do::Trial(i), false);
        let best = records.best(&level.id);
        let medal = best.and_then(|t| medals[&level.id].won(t));
        let colour = Medal::colour(medal);
        let line = |p: &mut Pen<Do>, y: f32, h: f32, words: &str, style: Style| p.label(Area::new(a.x, a.y + y, a.w, h), words, style);
        line(p, 7.0, 28.0, &level.id, Style::new(23.0, Colour::WHITE));
        line(p, 35.0, 24.0, &level.name, Style::new(14.5, PALE));
        line(p, 59.0, 26.0, &best.map_or("-".into(), clock), Style::new(20.0, colour).outlined(2.0).even());
        let won = best.map_or("Not finished", |_| medal.map_or("No medal", Medal::name));
        line(p, 86.0, 22.0, won, Style::new(13.5, colour).outlined(1.5));
    }
    for (b, biome) in BIOMES[..STORY].iter().enumerate() {
        // Long names take two lines.
        let y = TOP + b as f32 * ROW + 58.0;
        let words: Vec<&str> = biome.name.split(' ').collect();
        let (first, second) = words.split_at(words.len().div_ceil(2));
        let lines = if words.len() > 1 { vec![first.join(" "), second.join(" ")] } else { vec![biome.name.to_string()] };
        let style = Style::new(23.0, biome.accent).outlined(2.0);
        let step = p.text.line_height(Face::Title, 23.0) + 4.0;
        for (i, l) in lines.iter().enumerate() {
            let top = y - step * lines.len() as f32 / 2.0 + i as f32 * step;
            p.text.line(p.canvas, l, 276.0, top, Align::Right, style);
        }
    }
    p.button(Area::new(296.0, 1000.0, WIDE, BUTTON_HEIGHT), "Back", Do::Open(Page::Main));
    let won = |m: Medal| levels.iter().filter(|l| records.best(&l.id).and_then(|t| medals[&l.id].won(t)) == Some(m)).count();
    let mut x = 1882.0;
    for m in Medal::ALL {
        let style = Style::new(22.0, Medal::colour(Some(m))).outlined(2.0);
        x -= p.text.line(p.canvas, &format!("{} {}", won(m), m.name()), x, 1012.0, Align::Right, style) + 36.0;
    }
}

/// `updates` is whether this copy looks for new versions of itself.
pub fn settings(p: Sheet, s: &Settings, song: Option<&str>, updates: bool) {
    menu_backdrop(p, 0.45);
    let on = |v: bool| if v { "On" } else { "Off" };
    let percent = |v: f32| format!("{:.0}%", v * 100.0);
    let vsync = match s.vsync {
        VSync::On => "On: smoothest, slowest to react",
        VSync::Fast => "Fast: no tearing, quick to react",
        VSync::Off => "Off: quickest to react, may tear",
    };
    let cap = if s.frame_cap == 0 { "None".to_string() } else { format!("{} a second", s.frame_cap) };
    let slow = if s.slow_finish { "On: never changes your time" } else { "Off" };
    let ghost = match s.ghost {
        Rival::Best => "Your best run",
        Rival::Author => "The author",
        Rival::Nobody => "Nobody",
    };
    let eyes = match s.audience {
        Audience::Full => "Everybody",
        Audience::Few => "A few",
        Audience::Off => "Nobody",
    };
    let mut rows = vec![
        ("Fullscreen", on(s.fullscreen).to_string(), Setting::Fullscreen),
        ("V-Sync", vsync.to_string(), Setting::VSync),
        ("Frame limit", cap, Setting::FrameCap),
        ("Frame counter (F3)", on(s.show_fps).to_string(), Setting::ShowFps),
        ("Slow motion at the goal", slow.to_string(), Setting::SlowFinish),
        ("Race in time trials", ghost.to_string(), Setting::Ghost),
        ("Watching from the ground", eyes.to_string(), Setting::Audience),
        ("Sound effects", percent(s.sfx), Setting::Sfx),
        ("Music", percent(s.music), Setting::Music),
        ("Song", song.unwrap_or("None just now").to_string(), Setting::Song),
    ];
    if updates {
        rows.push(("Look for new versions", on(s.updates).to_string(), Setting::Updates));
    }
    p.in_the_middle(|p| {
        let mut y = p.words("Settings", 0.0, Style::new(54.0, Colour::WHITE).outlined(3.0)) + 20.0;
        let line = |y: f32| Area::new(430.0, y, 1060.0, BUTTON_HEIGHT);
        for (label, value, what) in rows {
            p.setting(line(y), label, &value, Do::Set(what), true);
            y += BUTTON_HEIGHT + 10.0;
        }
        p.setting(line(y), "Controls", "", Do::Open(Page::Controls), false);
        y += BUTTON_HEIGHT + 24.0;
        buttons(p, y, 300.0, 14.0, &[("Back", Do::Back)])
    });
}

pub fn controls(p: Sheet, s: &Settings, waiting: Option<Act>) {
    menu_backdrop(p, 0.45);
    p.in_the_middle(|p| {
        let mut y = p.words("Controls", 0.0, Style::new(54.0, Colour::WHITE).outlined(3.0)) + 8.0;
        let help = match waiting {
            Some(act) => format!("Press the key or button for {}, or Esc to keep it", act.name()),
            None => "Choose one, then press the key or controller button you want".into(),
        };
        y += p.words(&help, y, Style::new(20.0, PALE).outlined(2.0)) + 20.0;
        for act in Act::ALL {
            let a = Area::new(330.0, y, 1260.0, BUTTON_HEIGHT);
            let value = if waiting == Some(act) {
                "...".to_string()
            } else {
                format!("{}   |   {}", s.bindings.label(act, false), s.bindings.label(act, true))
            };
            p.setting(a, act.name(), &value, Do::Bind(act), false);
            y += BUTTON_HEIGHT + 12.0;
        }
        y += 14.0;
        buttons(p, y, 420.0, 12.0, &[("Use the defaults", Do::DefaultControls), ("Back", Do::Open(Page::Settings))])
    });
}

pub fn pause_menu(p: Sheet, level: &Level, leave: &str, song: Option<&str>) {
    p.canvas.fill(Area::new(0.0, 0.0, SCREEN.0, SCREEN.1), SHADE.fade(0.6));
    p.in_the_middle(|p| {
        let y = p.words("Paused", 0.0, Style::new(48.0, Colour::WHITE)) + 6.0;
        let title = carnival::title(level, "   ");
        let y = y + p.words(&title, y, Style::new(34.0, carnival::part(level).1).outlined(2.0)) + 24.0;
        let list = [
            ("Resume", Do::Resume),
            ("Restart level", Do::Restart),
            ("Settings", Do::Open(Page::Settings)),
            (leave, Do::Leave),
        ];
        buttons(p, y, 380.0, 16.0, &list)
    });
    if let Some(song) = song {
        p.words(&format!("Song: {song}"), SCREEN.1 - 60.0, Style::new(20.0, PALE).outlined(2.0));
    }
}

/// Along the bottom, so that it covers the ground and not the finish.
pub fn results(p: Sheet, r: &Results, more: bool, leave: &str) {
    let a = Area::new(300.0, 806.0, SCREEN.0 - 600.0, 246.0);
    p.panel(a);
    p.label(Area::new(a.x + 20.0, a.y + 18.0, 420.0, 80.0), &clock(r.ticks), Style::new(60.0, Colour::WHITE).even());
    p.label(Area::new(a.x + 20.0, a.y + 98.0, 420.0, 46.0), r.medal.map_or("No medal", Medal::name), Style::new(36.0, Medal::colour(r.medal)));
    let lines: Vec<&str> = r.words.split('\n').collect();
    let top = a.y + 82.0 - lines.len() as f32 * 18.0;
    for (i, l) in lines.iter().enumerate() {
        p.text.line(p.canvas, l, a.x + 490.0, top + i as f32 * 36.0, Align::Left, Style::new(24.0, Colour::WHITE).even());
    }
    let mut list = vec![("Retry", Do::Restart)];
    if more {
        list.push(("Next", Do::Next));
    }
    list.extend([("Where did the time go?", Do::Review), (leave, Do::Leave)]);
    let widths: Vec<f32> = list.iter().map(|l| if l.1 == Do::Review { 460.0 } else if l.0.len() > 8 { 300.0 } else { 200.0 }).collect();
    let gap = 16.0;
    let mut x = (SCREEN.0 - widths.iter().sum::<f32>() - gap * (list.len() - 1) as f32) / 2.0;
    for ((label, what), wide) in list.iter().zip(widths) {
        p.button(Area::new(x, a.y + 168.0, wide, BUTTON_HEIGHT), label, *what);
        x += wide + gap;
    }
}

/// The end of a level in a story run, which only stops for a moment.
pub fn passed(p: Sheet, take: &Take, total: u64) {
    let big = Style::new(54.0, Colour::WHITE).outlined(3.5).even();
    let wide = p.text.line(p.canvas, &clock(take.split), 60.0, 948.0, Align::Left, big);
    let (tries, colour) = if take.tries <= 1 { ("First try!".to_string(), GOLD) } else { (format!("{} tries", take.tries), PALE) };
    p.text.line(p.canvas, &tries, 60.0 + wide + 30.0, 968.0, Align::Left, Style::new(30.0, colour).outlined(2.5));
    p.text.line(p.canvas, &format!("Total  {}", long_clock(total)), SCREEN.0 - 60.0, 962.0, Align::Right, Style::new(36.0, Colour::WHITE).outlined(3.0).even());
}

pub fn review(p: Sheet, r: &Review) {
    let title = Style::new(46.0, Colour::WHITE).outlined(3.0);
    p.words("Where the time went", 30.0, title);
    let small = Style::new(22.0, PALE).outlined(2.0);
    if let Some(done) = r.progress() {
        p.words("Playing your run again, one press at a time...", 96.0, small);
        let bar = Area::new(660.0, 500.0, 600.0, 22.0);
        p.canvas.fill(bar.grow(4.0), SHADE);
        p.canvas.fill(Area { w: bar.w * done.min(1.0), ..bar }, GOLD);
    } else if r.fixes.is_empty() {
        p.words("Nothing one press could fix. That was clean!\nFaster from here means another way through.", 96.0, small);
    } else {
        p.words("White is your run. In colour, the same run with one press moved.", 96.0, small);
    }
    let y = 1080.0 - BUTTON_HEIGHT - 28.0;
    for i in 0..r.fixes.len() {
        let (what, saves) = r.advice(i);
        let a = Area::new(660.0, y - (r.fixes.len() - i) as f32 * (BUTTON_HEIGHT + 10.0) - 6.0, 600.0, BUTTON_HEIGHT);
        p.frame(a, Do::Fix(i), false);
        let at = a.y + 12.0;
        p.text.line(p.canvas, &what, a.x + 22.0, at, Align::Left, Style::new(22.0, Colour::WHITE));
        p.text.line(p.canvas, &saves, a.x + a.w - 22.0, at, Align::Right, Style::new(24.0, GOLD).even());
    }
    row(p, y, 292.0, 16.0, &[("Try again", Do::Restart), ("Back", Do::Back)]);
}

/// Every gift, with its stripe of the mane, in one line around the middle.
fn gifts(p: Sheet, list: &[(usize, &str)], y: f32) {
    let style = Style::new(19.0, PALE);
    let gap = 34.0;
    let wide: f32 = list.iter().map(|g| 24.0 + p.text.width(style, g.1) + gap).sum::<f32>() - gap;
    let mut x = (SCREEN.0 - wide) / 2.0;
    for (i, (choice, name)) in list.iter().enumerate() {
        p.canvas.fill(Area::new(x, y + 5.0, 14.0, 14.0), gift_colour(i, *choice));
        x += 24.0 + p.text.line(p.canvas, name, x + 24.0, y, Align::Left, style) + gap;
    }
}

/// Everything on the page of a chapter.
pub struct Chapter<'a> {
    pub levels: &'a [Arc<Level>],
    /// The first one's place in the list of all levels.
    pub first: usize,
    pub medals: &'a BTreeMap<String, Medals>,
    pub records: &'a Records,
    pub runs: &'a Runs,
    /// Seconds, for what moves.
    pub time: f32,
}

/// Buttons side by side from a place on, each with its own width.
pub fn foot(p: Sheet, x: f32, y: f32, list: &[(&str, f32, Do)]) {
    let mut x = x;
    for (words, wide, what) in list {
        p.button(Area::new(x, y, *wide, BUTTON_HEIGHT), words, *what);
        x += wide + 14.0;
    }
}

/// A best time and what it is worth.
pub fn result(best: Option<u32>, medal: Option<Medal>) -> String {
    best.map_or_else(|| "Not finished".into(), |t| format!("{}   {}", clock(t), medal.map_or("No medal", Medal::name)))
}

pub struct Finished<'a> {
    pub takes: &'a [Take],
    pub ticks: u64,
    pub hp: i32,
    pub which: Which,
    pub gifts: Vec<(usize, &'a str)>,
    /// The best run before this one.
    pub best: Option<&'a Done>,
    /// Whether the carnival is open, and the night sky.
    pub carnival: bool,
    pub sky: bool,
}

pub fn complete(p: Sheet, run: &Finished, levels: &[Arc<Level>]) {
    backdrop_of(p, BIOMES[run.takes.first().map_or(0, |t| biome::of(&levels[t.level]))].key, 0.72);
    // Its heading, what a best time is called, what is said of a first one, and how wide, how far down and how big the columns
    // are, and their names. There are fewer to an act than to a biome, so they can be bigger.
    let (over, kind, first, (wide, top, size), name_size) = match run.which {
        Which::Story => {
            let kind = if run.hp == 1 { "with 1 heart".into() } else { format!("with {} hearts", run.hp) };
            ("Run complete", kind.clone(), format!("First finish {kind}!"), (266.0, 190.0, 1.0), 18.0)
        }
        Which::Show => ("The show is over", "show".into(), "Your first full show!".into(), (308.0, 280.0, 1.25), 18.0),
        Which::Sky => ("Every star is lit", "sky".into(), "Your first time through the whole sky!".into(), (211.0, 300.0, 0.94), 16.0),
        Which::Lake => ("All the way across", "crossing".into(), "Your first time all the way across!".into(), (420.0, 200.0, 1.25), 18.0),
    };
    p.words(over, 18.0, Style::new(46.0, Colour::WHITE));
    p.words(&format!("Final time  {}", long_clock(run.ticks)), 80.0, Style::new(38.0, Colour::WHITE).even());
    let (words, colour) = match run.best {
        Some(b) if b.ticks <= run.ticks => (format!("Best {kind}  {}", long_clock(b.ticks)), PALE),
        Some(b) => (format!("New best {kind}, by {}", long_clock(b.ticks - run.ticks)), GOLD),
        None => (first, GOLD),
    };
    p.words(&words, 134.0, Style::new(22.0, colour).even());
    // Failed attempts count towards the final time, so a biome's time has them too, or an act's, and each level
    // says how many it took.
    let part = |t: &Take| carnival::part(&levels[t.level]);
    let columns: Vec<&[Take]> = run.takes.chunk_by(|a, b| part(a).0 == part(b).0).collect();
    let left = (SCREEN.0 - columns.len() as f32 * wide) / 2.0 + 14.0;
    for (i, takes) in columns.into_iter().enumerate() {
        let (name, colour) = part(&takes[0]);
        let x = left + i as f32 * wide;
        let mut y = top;
        let mut line = |words: &str, after: &str, size: f32, c: Colour, gap: f32| {
            let wide = p.text.line(p.canvas, words, x, y, Align::Left, Style::new(size, c).even());
            p.text.line(p.canvas, after, x + wide + 12.0, y + size * 0.25, Align::Left, Style::new(13.0, PALE));
            y += p.text.line_height(Face::Title, size) + gap;
        };
        line(name, "", name_size, colour, 5.0);
        line(&long_clock(takes.iter().map(|t| t.ticks).sum()), "", 24.0, colour, 16.0);
        for t in takes {
            line(&carnival::title(&levels[t.level], "  "), "", 14.0 * size, PALE, 1.0);
            let tries = if t.tries > 1 { format!("{} tries", t.tries) } else { String::new() };
            line(&long_clock(t.split as u64), &tries, 21.0 * size, Colour::WHITE, 14.0 * size);
        }
    }
    if !run.gifts.is_empty() {
        gifts(p, &run.gifts, 918.0);
    }
    let mut list = vec![("Back to Menu", Do::Open(Page::Main))];
    if run.takes.iter().any(|t| !t.run.tape.is_empty()) {
        list.push(("Watch again", Do::Watch));
    }
    // Where to go from here.
    let next = match run.which {
        Which::Lake => Some(Which::Lake),
        _ if run.sky => Some(Which::Sky),
        _ => run.carnival.then_some(Which::Show),
    };
    list.extend(next.map(|n| (adventures::name(n), Do::Open(adventures::page_of(n)))));
    row(p, 976.0, if run.carnival { 380.0 } else { 300.0 }, 24.0, &list);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::gfx::{GLYPH, SOLID};

    #[test]
    fn the_splash_screen_is_only_boxes_and_letters() {
        let (mut canvas, mut text) = (Canvas::default(), Type::default());
        splash(&mut canvas, &mut text);
        let count = |kind| canvas.quads.iter().filter(|q| q.kind == kind).count();
        // The sky, the line of 48, and the unicorn. Then 17 letters and their outlines.
        assert!(count(SOLID) > 49 + 50, "the unicorn is there");
        assert_eq!(count(GLYPH), 34);
        assert_eq!(count(SOLID) + count(GLYPH), canvas.quads.len());
    }

    #[test]
    fn the_main_menu_opens_on_the_sky_of_the_splash_screen() {
        assert_eq!(BIOMES[0].key, "pinelight");
        let sky = decode("images/biomes/pinelight/sky.png").unwrap();
        let shaded = |sky: u8, shade: f32| sky as f32 / 255.0 * 0.65 + shade * 0.35;
        let top = [shaded(sky.rgba[0], SHADE.0), shaded(sky.rgba[1], SHADE.1), shaded(sky.rgba[2], SHADE.2)];
        for (a, b) in top.into_iter().zip([MENU_SKY.0, MENU_SKY.1, MENU_SKY.2]) {
            assert!((a - b).abs() < 1.5 / 255.0, "{top:?} is not {MENU_SKY:?}");
        }
    }
}
