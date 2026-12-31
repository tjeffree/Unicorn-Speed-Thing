//! The Night Sky: a third set of levels, for those who have been fired out of the carnival's last gun. This is its page: a map
//! of the sky, where every level is a star, and finishing them draws the lines between them.

use super::app::{Do, Page, TRIAL_HP};
use super::menu::{BUTTON_HEIGHT, PALE, Pen};
use super::pages::Sheet;
use super::save::{Medal, Medals, Records, Runs, Which, clock, long_clock};
use super::view::{GOLD, dice, mix};
use crate::engine::canvas::{Area, Colour};
use crate::engine::gfx::SCREEN;
use crate::engine::text::{Align, Face, Style};
use crate::sim::level::Level;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

/// Levels to a constellation.
pub const GROUP: usize = 4;
const FOR_A_GROUP: usize = 2;
/// The last one opens once this many of the others are finished.
const FOR_THE_LAST: usize = 24;

type Spot = (f32, f32);

/// Its name, what is new in it in a few words, its colour, where its four stars are, and the lines of the figure they are
/// part of. Places are shares of the room it has on the map.
struct Constellation {
    name: &'static str,
    trick: &'static str,
    colour: Colour,
    stars: [Spot; GROUP],
    lines: &'static [&'static [Spot]],
}

static ALL: [Constellation; 9] = [
    Constellation {
        name: "The Horseshoe",
        trick: "Kickers throw you just as hard every time",
        colour: Colour::hex(0x86ECF0),
        stars: [(0.17, 0.72), (0.27, 0.20), (0.68, 0.20), (0.80, 0.72)],
        lines: &[&[(0.17, 0.72), (0.14, 0.44), (0.27, 0.20), (0.48, 0.10), (0.68, 0.20), (0.83, 0.44), (0.80, 0.72)]],
    },
    Constellation {
        name: "The Kite",
        trick: "Old friends, and a lot of air",
        colour: Colour::hex(0x8FD3FF),
        stars: [(0.16, 0.36), (0.45, 0.04), (0.74, 0.38), (0.42, 0.74)],
        lines: &[&[(0.16, 0.36), (0.45, 0.04), (0.74, 0.38), (0.42, 0.74), (0.16, 0.36)], &[(0.42, 0.74), (0.58, 0.86), (0.70, 0.76), (0.86, 0.86)]],
    },
    Constellation {
        name: "The Hare",
        trick: "The horn sticks in cloud. Launch along it, or straight up",
        colour: Colour::hex(0xD4CAF6),
        stars: [(0.16, 0.62), (0.30, 0.16), (0.60, 0.36), (0.86, 0.72)],
        lines: &[
            &[(0.24, 0.06), (0.30, 0.16), (0.16, 0.62), (0.34, 0.72), (0.52, 0.82), (0.86, 0.72), (0.78, 0.46), (0.60, 0.36), (0.30, 0.16), (0.40, 0.04)],
        ],
    },
    Constellation {
        name: "The Bell-Ringer",
        trick: "Bells, and new ways to reach them",
        colour: Colour::hex(0xFFD98A),
        stars: [(0.50, 0.08), (0.24, 0.44), (0.76, 0.44), (0.50, 0.80)],
        lines: &[&[(0.50, 0.08), (0.32, 0.22), (0.24, 0.44), (0.14, 0.68), (0.50, 0.80), (0.86, 0.68), (0.76, 0.44), (0.68, 0.22), (0.50, 0.08)]],
    },
    Constellation {
        name: "The Spindle",
        trick: "Slide along wires by the horn",
        colour: Colour::hex(0xC9D3F0),
        stars: [(0.16, 0.16), (0.36, 0.54), (0.64, 0.18), (0.84, 0.66)],
        lines: &[&[(0.16, 0.16), (0.64, 0.18), (0.36, 0.54), (0.84, 0.66)], &[(0.16, 0.16), (0.36, 0.54)], &[(0.64, 0.18), (0.84, 0.66)]],
    },
    Constellation {
        name: "The Compass",
        trick: "The goal is shut until every firefly is found",
        colour: Colour::hex(0xD6FF7A),
        stars: [(0.50, 0.04), (0.84, 0.40), (0.50, 0.74), (0.16, 0.40)],
        lines: &[&[(0.50, 0.04), (0.56, 0.34), (0.84, 0.40), (0.56, 0.46), (0.50, 0.74), (0.44, 0.46), (0.16, 0.40), (0.44, 0.34), (0.50, 0.04)]],
    },
    Constellation {
        name: "The Owl",
        trick: "Every blink turns day into night, and back",
        colour: Colour::hex(0x9A9CFF),
        stars: [(0.32, 0.26), (0.68, 0.26), (0.24, 0.66), (0.76, 0.66)],
        lines: &[&[(0.22, 0.06), (0.32, 0.26), (0.50, 0.40), (0.68, 0.26), (0.78, 0.06)], &[(0.22, 0.06), (0.24, 0.66), (0.50, 0.84), (0.76, 0.66), (0.78, 0.06)]],
    },
    Constellation {
        name: "The Wolf",
        trick: "Do not let the dark catch up",
        colour: Colour::hex(0xFF9A8A),
        stars: [(0.14, 0.34), (0.42, 0.18), (0.66, 0.56), (0.88, 0.16)],
        lines: &[&[(0.06, 0.52), (0.14, 0.34), (0.24, 0.10), (0.42, 0.18), (0.70, 0.22), (0.88, 0.16), (0.96, 0.06)], &[(0.42, 0.18), (0.40, 0.70)], &[(0.70, 0.22), (0.66, 0.56), (0.72, 0.80)]],
    },
    Constellation {
        name: "The Unicorn",
        trick: "Everything",
        colour: Colour::hex(0xFFD24A),
        stars: [(0.88, 0.02), (0.66, 0.38), (0.28, 0.44), (0.52, 0.80)],
        lines: &[
            &[(0.88, 0.02), (0.66, 0.38), (0.78, 0.50), (0.60, 0.50), (0.52, 0.80)],
            &[(0.66, 0.38), (0.50, 0.38), (0.28, 0.44), (0.16, 0.34), (0.10, 0.56)],
            &[(0.28, 0.44), (0.24, 0.80)],
        ],
    },
];

/// Where each is on the map, three by three. The last is in the middle, with the others round it.
const CELLS: [(usize, usize); 9] = [(0, 0), (1, 0), (2, 0), (0, 1), (2, 1), (0, 2), (1, 2), (2, 2), (1, 1)];
const CELL: (f32, f32) = (624.0, 292.0);
const CORNER: (f32, f32) = (24.0, 98.0);
/// The room above the figure for its name, and what the figure itself has.
const ROOM: (f32, f32, f32, f32) = (24.0, 58.0, 576.0, 186.0);
const NUMERALS: [&str; 9] = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX"];
const LOCKED: Colour = Colour::hex(0x6A6C94);

/// Which levels are in each constellation, of so many.
fn groups(stars: usize) -> impl Iterator<Item = Range<usize>> {
    (0..stars).step_by(GROUP).map(move |a| a..(a + GROUP).min(stars))
}

/// Which constellations can be played. Two of the four in one open the next, and the last wants twenty-four from anywhere.
pub fn open(stars: &[Arc<Level>], records: &Records) -> usize {
    let done = |some: Range<usize>| stars[some].iter().filter(|l| records.best(&l.id).is_some()).count();
    let mut open = 0;
    for g in groups(stars.len()) {
        let may = match g.start {
            0 => true,
            start if start / GROUP == ALL.len() - 1 => done(0..start) >= FOR_THE_LAST,
            start => done(start - GROUP..start) >= FOR_A_GROUP,
        };
        if !may {
            break;
        }
        open = g.end;
    }
    open
}

/// A level's place in the sky, from nought.
fn place(id: &str) -> Option<usize> {
    id.strip_prefix('s')?.parse::<usize>().ok()?.checked_sub(1).filter(|n| *n < ALL.len() * GROUP)
}

/// The constellation a level is in, and its colour.
pub fn part(id: &str) -> Option<(&'static str, Colour)> {
    place(id).map(|n| (ALL[n / GROUP].name, ALL[n / GROUP].colour))
}

/// What a level goes by on screen: its constellation, and its place in it.
pub fn label(id: &str) -> Option<String> {
    place(id).map(|n| format!("{}.{}", NUMERALS[n / GROUP], n % GROUP + 1))
}

/// Everything on the page.
pub struct Chart<'a> {
    pub stars: &'a [Arc<Level>],
    /// The first one's place in the list of all levels.
    pub first: usize,
    pub medals: &'a BTreeMap<String, Medals>,
    pub records: &'a Records,
    pub runs: &'a Runs,
}

/// Nothing but sky: the lights of the nebula, a long way off, and small stars that are in no figure.
fn behind(p: Sheet) {
    let whole = Area::new(0.0, 0.0, SCREEN.0, SCREEN.1);
    p.canvas.sprite(&p.art.get("biomes/aurora/sky"), whole, Colour(0.72, 0.62, 0.92, 1.0));
    for (name, x, seen) in [("nebula/bg_glow_a", -260.0, 0.40), ("nebula/bg_glow_b", -200.0, 0.26), ("aurora/bg_glow_b", 0.0, 0.22)] {
        let s = p.art.get(&format!("biomes/{name}"));
        for at in [x, x + s.w()] {
            p.canvas.sprite(&s, Area::new(at, -60.0, s.w(), s.h()), Colour::WHITE.fade(seen));
        }
    }
    for i in 0..220 {
        let (x, y) = (dice(i, 1) * SCREEN.0, dice(i, 2) * SCREEN.1);
        p.canvas.disc(x, y, mix((0.8, 2.0), dice(i, 3)), Colour(1.0, 0.96, 0.86, mix((0.15, 0.6), dice(i, 4))));
    }
}

pub fn page(p: Sheet, c: &Chart) {
    behind(p);
    p.text.line(p.canvas, "The Night Sky", 60.0, 22.0, Align::Left, Style::new(46.0, GOLD).outlined(3.0));
    let open = open(c.stars, c.records);
    let done = c.stars.iter().filter(|l| c.records.best(&l.id).is_some()).count();
    let said = if done == c.stars.len() {
        "Every star is lit".to_string()
    } else if open >= c.stars.len() {
        format!("{done} of {} stars are lit", c.stars.len())
    } else {
        "Finish two levels of a constellation, and the next one comes out".into()
    };
    p.text.line(p.canvas, &said, SCREEN.0 - 60.0, 40.0, Align::Right, Style::new(22.0, PALE).face(Face::Strong).outlined(2.0));
    // What the keys are on was decided when the last frame was drawn.
    let chosen = match p.menu.focused() {
        Some(Do::Trial(i)) if i >= c.first => Some(i - c.first),
        _ => None,
    };
    for (n, g) in groups(c.stars.len()).enumerate().take(ALL.len()) {
        constellation(p, c, n, g, open);
    }

    const FOOT: f32 = 992.0;
    let mut x = 60.0;
    let mut button = |p: &mut Pen<Do>, words: &str, wide: f32, what: Do| {
        p.button(Area::new(x, FOOT, wide, BUTTON_HEIGHT), words, what);
        x += wide + 14.0;
    };
    button(p, "Back", 180.0, Do::Open(Page::Main));
    if open >= c.stars.len() {
        button(p, "The Whole Sky", 340.0, Do::Whole(Which::Sky));
        if c.runs.sky.is_some() {
            button(p, "Carry on", 260.0, Do::Again(Which::Sky));
        }
    }
    let right = SCREEN.0 - 60.0;
    if let Some(level) = chosen.and_then(|i| c.stars.get(i)) {
        about(p, c, level, right, FOOT);
    } else if let Some(d) = c.runs.best(TRIAL_HP, c.stars.len()) {
        let style = Style::new(24.0, GOLD).outlined(2.0).even();
        p.text.line(p.canvas, &format!("Best run through the whole sky  {}", long_clock(d.ticks)), right, FOOT + 14.0, Align::Right, style);
    }
}

/// The level that is being pointed at: its name, the best time, and the next one to beat.
fn about(p: Sheet, c: &Chart, level: &Level, right: f32, y: f32) {
    let colour = part(&level.id).map_or(GOLD, |n| n.1);
    let best = c.records.best(&level.id);
    let medals = &c.medals[&level.id];
    p.text.line(p.canvas, &format!("{}   {}", label(&level.id).unwrap_or_default(), level.name), right, y - 8.0, Align::Right, Style::new(28.0, colour).outlined(2.0));
    let won = best.and_then(|t| medals.won(t));
    let mut words = match best {
        Some(t) => format!("{}   {}", clock(t), won.map_or("No medal", Medal::name)),
        None => "Not finished".into(),
    };
    if let Some(m) = medals.next(best) {
        words += &format!("      {}  {}", m.name(), clock(medals.time(m)));
    }
    p.text.line(p.canvas, &words, right, y + 32.0, Align::Right, Style::new(20.0, Medal::colour(won)).outlined(2.0).even());
}

fn constellation(p: Sheet, c: &Chart, n: usize, g: Range<usize>, open: usize) {
    let sign = &ALL[n];
    let (column, row) = CELLS[n];
    let (x, y) = (CORNER.0 + column as f32 * CELL.0, CORNER.1 + row as f32 * CELL.1);
    let there = g.start < open;
    let at = |s: &Spot| (x + ROOM.0 + s.0 * ROOM.2, y + ROOM.1 + s.1 * ROOM.3);
    let done = c.stars[g.clone()].iter().filter(|l| c.records.best(&l.id).is_some()).count();

    let (colour, trick) = if there {
        (sign.colour, sign.trick)
    } else if n == ALL.len() - 1 {
        (LOCKED, "Comes out once twenty-four stars are lit")
    } else {
        (LOCKED, "Not out yet")
    };
    let title = format!("{}   {}", NUMERALS[n], sign.name);
    p.text.line(p.canvas, &title, x + CELL.0 / 2.0, y, Align::Centre, Style::new(22.0, colour).outlined(2.0));
    p.text.line(p.canvas, trick, x + CELL.0 / 2.0, y + 27.0, Align::Centre, Style::new(15.0, if there { PALE } else { LOCKED }).face(Face::Strong).outlined(1.5));

    // The lines are drawn as far as the levels in it are done, and the rest of them can only just be made out.
    let pieces: Vec<(Spot, Spot)> = sign.lines.iter().flat_map(|l| l.windows(2).map(|w| (at(&w[0]), at(&w[1])))).collect();
    let lit = (pieces.len() * done).div_ceil(GROUP);
    for (i, (a, b)) in pieces.iter().enumerate() {
        if i < lit {
            p.canvas.stroke(*a, *b, 9.0, colour.fade(0.16));
            p.canvas.stroke(*a, *b, 3.0, colour.fade(0.95));
            continue;
        }
        let steps = ((b.0 - a.0).hypot(b.1 - a.1) / 13.0).max(1.0) as i32;
        for k in 1..steps {
            let t = k as f32 / steps as f32;
            p.canvas.disc(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, 1.8, colour.fade(if there { 0.55 } else { 0.30 }));
        }
    }
    for s in sign.lines.iter().flat_map(|l| l.iter()).filter(|s| !sign.stars.contains(s)) {
        let (sx, sy) = at(s);
        p.canvas.disc(sx, sy, 4.0, colour.fade(0.8));
    }

    let picture = p.art.get("ui/star");
    for (k, i) in g.enumerate() {
        let (sx, sy) = at(&sign.stars[k]);
        if !there {
            p.canvas.sprite(&picture, Area::centred(sx, sy, 28.0, 28.0), LOCKED.fade(0.6));
            continue;
        }
        let level = &c.stars[i];
        let best = c.records.best(&level.id);
        let medal = best.and_then(|t| c.medals[&level.id].won(t));
        let wide = 158.0;
        let chosen = p.place(Area::new(sx - wide / 2.0, sy - 28.0, wide, 74.0), Do::Trial(c.first + i));
        let colour = if best.is_some() { Medal::colour(medal) } else { Colour::hex(0x8E95C4) };
        if best.is_some() {
            p.canvas.disc(sx, sy, 30.0, colour.fade(0.22));
        }
        if chosen {
            p.canvas.outline(Area::centred(sx, sy, 62.0, 62.0), 31.0, 4.0, Colour::WHITE);
        }
        let size = if chosen { 48.0 } else { 40.0 };
        p.canvas.sprite(&picture, Area::centred(sx, sy, size, size), colour);
        let style = Style::new(16.0, if chosen { Colour::WHITE } else { PALE }).face(Face::Strong).outlined(2.0);
        p.text.line(p.canvas, &level.name, sx, sy + 24.0, Align::Centre, style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stars_are_known_by_their_constellation() {
        assert_eq!(["s01", "s04", "s05", "s36"].map(|i| label(i).unwrap()), ["I.1", "I.4", "II.1", "IX.4"]);
        assert_eq!(["01", "c01", "s00", "s37", "sky", "s"].map(label), [const { None }; 6]);
        assert_eq!(part("s09").unwrap().0, "The Hare");
    }

    /// Every star is on its figure, and has room for its name.
    #[test]
    fn the_map_can_be_read() {
        for c in &ALL {
            for (i, a) in c.stars.iter().enumerate() {
                assert!(c.lines.iter().any(|l| l.contains(a)), "{}: star {i} is on no line", c.name);
                for b in &c.stars[..i] {
                    let (dx, dy) = ((a.0 - b.0).abs() * ROOM.2, (a.1 - b.1).abs() * ROOM.3);
                    assert!(dx > 150.0 || dy > 60.0, "{}: {a:?} and {b:?} are too close", c.name);
                }
                assert!((0.12..=0.88).contains(&a.0) && (0.0..=0.80).contains(&a.1), "{}: {a:?}", c.name);
            }
        }
    }

    #[test]
    fn two_open_the_next_and_twenty_four_the_last() {
        let star = |n: usize| {
            let mut l = Level::default();
            l.id = format!("s{n:02}");
            Arc::new(l)
        };
        let stars: Vec<Arc<Level>> = (1..=36).map(star).collect();
        let mut r = Records::default();
        let mut finish = |n: usize| {
            r.submit(&format!("s{n:02}"), 1000);
            open(&stars, &r)
        };
        assert_eq!([1, 1, 3].map(&mut finish), [4, 4, 8], "two different ones");
        for g in 1..8 {
            finish(g * 4 + 1);
            assert_eq!(finish(g * 4 + 2), (g * 4 + 8).min(32));
        }
        // That is sixteen, and seven more are not enough.
        for n in [2, 4, 7, 8, 11, 12, 15] {
            assert_eq!(finish(n), 32);
        }
        assert_eq!(finish(16), 36);
    }
}
