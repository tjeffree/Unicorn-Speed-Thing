//! The Midnight Carnival: a second set of courses, for those who have finished the story. This is its page:
//! the programme of the show, act by act.

use super::app::{Do, Page, TRIAL_HP};
use super::biome::{self, BIOMES, STORY};
use super::build::plan::is_own;
use super::menu::{BUTTON_HEIGHT, PALE, Pen};
use super::nightsky;
use super::pages::{Sheet, backdrop_of};
use super::save::{Medal, Medals, Records, Runs, Which, clock, long_clock};
use super::view::GOLD;
use crate::engine::canvas::{Area, Colour};
use crate::engine::gfx::SCREEN;
use crate::engine::text::{Align, Face, Style};
use crate::sim::level::Level;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

/// Courses to an act. The last act is the finale, by itself.
pub const ACT: usize = 3;
const FOR_AN_ACT: usize = 2;
const FOR_THE_FINALE: usize = 12;

/// Its number, its name, its trick in a few words, and its colour.
struct Act(&'static str, &'static str, &'static str, Colour);

static ACTS: [Act; 6] = [
    Act("I", "The Bouncy Castle", "Rubber gives back all the speed you bring it", Colour::hex(0xFF7AB8)),
    Act("II", "The Balloon Seller", "Horn out, and up you go", Colour::hex(0x8FD3FF)),
    Act("III", "The Human Cannonball", "Fire on the mark", Colour::hex(0xFF9E40)),
    Act("IV", "The Flying Trapeze", "Hold on to the end of the swing, and jump", Colour::hex(0xFFE28A)),
    Act("V", "The Paper Hoops", "At full tilt, or not at all", Colour::hex(0xF4EFE2)),
    Act("Finale", "The Greatest Show", "Everything", Colour::hex(0xC9A2FF)),
];
/// The place of the last of them, which is only one course.
const FINALE: usize = ACTS.len() - 1;
const LOCKED: Colour = Colour::hex(0x5C5470);

/// Which courses are in each act, of so many.
pub fn acts(courses: usize) -> impl Iterator<Item = Range<usize>> {
    (0..courses).step_by(ACT).map(move |a| a..(a + ACT).min(courses))
}

/// How many of the courses can be played. Two of the three in an act open the next, and the finale wants twelve
/// from anywhere.
pub fn open(courses: &[Arc<Level>], records: &Records) -> usize {
    let done = |some: Range<usize>| courses[some].iter().filter(|l| records.best(&l.id).is_some()).count();
    let mut open = 0;
    for act in acts(courses.len()) {
        let may = match act.start {
            0 => true,
            _ if act.end == courses.len() && act.len() < ACT => done(0..act.start) >= FOR_THE_FINALE,
            start => done(start - ACT..start) >= FOR_AN_ACT,
        };
        if !may {
            break;
        }
        open = act.end;
    }
    open
}

/// A course's place in the programme, from nought.
fn place(id: &str) -> Option<usize> {
    id.strip_prefix('c')?.parse::<usize>().ok()?.checked_sub(1)
}

/// The part of a run a level belongs to, and its colour: an act of the carnival, a constellation, or a biome of the story.
pub fn part(level: &Level) -> (&'static str, Colour) {
    if let Some(c) = nightsky::part(&level.id) {
        return c;
    }
    let Some(n) = place(&level.id) else {
        let b = &BIOMES[biome::of(level)];
        return (b.name, b.accent);
    };
    let act = &ACTS[(n / ACT).min(FINALE)];
    (act.1, act.3)
}

/// What a level is called on screen: the story's go by number, the carnival's by act and place in it, and those of the sky
/// by constellation.
pub fn label(id: &str) -> String {
    if let Some(l) = nightsky::label(id) {
        return l;
    }
    let Some(n) = place(id) else { return id.into() };
    match n / ACT {
        act if act >= FINALE => ACTS[FINALE].0.into(),
        act => format!("{}.{}", ACTS[act].0, n % ACT + 1),
    }
}

/// A level's name with its number before it, if it has one, and what goes between them. Those that players make have none.
pub fn title(level: &Level, gap: &str) -> String {
    if is_own(&level.id) { level.name.clone() } else { format!("{}{gap}{}", label(&level.id), level.name) }
}

/// Everything on the page.
pub struct Bill<'a> {
    pub courses: &'a [Arc<Level>],
    /// The first one's place in the list of all levels.
    pub first: usize,
    pub medals: &'a BTreeMap<String, Medals>,
    pub records: &'a Records,
    pub runs: &'a Runs,
}

pub fn page(p: Sheet, b: &Bill) {
    backdrop_of(p, BIOMES[STORY].key, 0.55);
    // The picture leaves a band at the top and at the bottom for the words.
    p.canvas.sprite(&p.art.get("ui/carnival_poster"), Area::new(60.0, 90.0, 675.0, 900.0), Colour::WHITE);
    let paper = Colour::hex(0xF5DFB8);
    for (words, y, size, colour) in [
        ("The Midnight", 126.0, 34.0, paper),
        ("Carnival", 172.0, 58.0, GOLD),
        ("Sixteen courses, six acts", 858.0, 26.0, paper),
        ("One unicorn", 898.0, 36.0, GOLD),
    ] {
        p.text.line(p.canvas, words, 397.0, y, Align::Centre, Style::new(size, colour).outlined(2.0));
    }
    let left = 780.0;
    let middle = (left + SCREEN.0 - 60.0) / 2.0;
    p.text.line(p.canvas, "Tonight's programme", middle, 30.0, Align::Centre, Style::new(42.0, GOLD).outlined(3.0));
    let open = open(b.courses, b.records);
    let all = open >= b.courses.len();
    let said = if all { "The whole bill is yours" } else { "Finish two courses of an act, and the next one opens" };
    p.text.line(p.canvas, said, middle, 92.0, Align::Centre, Style::new(20.0, PALE).face(Face::Strong));

    const TOP: f32 = 132.0;
    const ROW: f32 = 136.0;
    let wide = (SCREEN.0 - 60.0 - left - 2.0 * 12.0) / ACT as f32;
    for (n, act) in acts(b.courses.len()).enumerate() {
        let finale = n >= FINALE;
        let Act(numeral, name, trick, colour) = &ACTS[n.min(FINALE)];
        let y = TOP + n as f32 * ROW;
        let title = if finale { name.to_string() } else { format!("Act {numeral}   {name}") };
        let (colour, trick, pale) = if act.start < open {
            (*colour, *trick, PALE)
        } else {
            (LOCKED, if finale { "Opens when twelve courses are finished" } else { "Not open yet" }, LOCKED)
        };
        let end = p.text.line(p.canvas, &title, left, y, Align::Left, Style::new(23.0, colour).outlined(2.0));
        p.text.line(p.canvas, trick, left + end + 22.0, y + 2.0, Align::Left, Style::new(18.0, pale).face(Face::Strong));
        for (k, i) in act.clone().enumerate() {
            let a = Area::new(left + k as f32 * (wide + 12.0), y + 34.0, wide, 88.0);
            if i >= open {
                p.canvas.fill(a, Colour(0.09, 0.07, 0.13, 0.75));
                p.label(a, "?", Style::new(34.0, LOCKED));
                continue;
            }
            course(p, b, i, a);
        }
    }

    let y = TOP + ACTS.len() as f32 * ROW + 6.0;
    let mut x = left;
    let mut button = |p: &mut Pen<Do>, words: &str, wide: f32, what: Do| {
        p.button(Area::new(x, y, wide, BUTTON_HEIGHT), words, what);
        x += wide + 14.0;
    };
    if all {
        if b.runs.show.is_some() {
            button(p, "Carry on with the show", 380.0, Do::Again(Which::Show));
        }
        button(p, "The Full Show", 280.0, Do::Whole(Which::Show));
    }
    button(p, "Back", 180.0, Do::Open(Page::Main));
    if let Some(d) = b.runs.best(TRIAL_HP, b.courses.len()) {
        let style = Style::new(22.0, GOLD).outlined(2.0).even();
        p.text.line(p.canvas, &format!("Best show  {}", long_clock(d.ticks)), SCREEN.0 - 60.0, y + 14.0, Align::Right, style);
    }
}

fn course(p: Sheet, b: &Bill, i: usize, a: Area) {
    let level = &b.courses[i];
    p.frame(a, Do::Trial(b.first + i), false);
    let best = b.records.best(&level.id);
    let medal = best.and_then(|t| b.medals[&level.id].won(t));
    let colour = Medal::colour(medal);
    p.label(Area::new(a.x, a.y + 8.0, a.w, 34.0), &level.name, Style::new(20.0, Colour::WHITE));
    let words = match best {
        Some(t) => format!("{}   {}", clock(t), medal.map_or("No medal", Medal::name)),
        None => "Not finished".into(),
    };
    p.label(Area::new(a.x, a.y + 46.0, a.w, 30.0), &words, Style::new(18.0, colour).outlined(2.0).even());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn courses_are_known_by_their_acts() {
        assert_eq!(["01", "08b", "c01", "c03", "c04", "c15", "c16"].map(label), ["01", "08b", "I.1", "I.3", "II.1", "V.3", "Finale"]);
        assert_eq!(acts(16).collect::<Vec<_>>(), [0..3, 3..6, 6..9, 9..12, 12..15, 15..16]);
    }

    #[test]
    fn two_of_an_act_open_the_next_and_twelve_the_finale() {
        let course = |n: usize| {
            let mut l = Level::default();
            l.id = format!("c{n:02}");
            Arc::new(l)
        };
        let courses: Vec<Arc<Level>> = (1..=16).map(course).collect();
        let mut r = Records::default();
        let mut finish = |n: usize| {
            r.submit(&format!("c{n:02}"), 1000);
            open(&courses, &r)
        };
        assert_eq!([1, 1, 3].map(&mut finish), [3, 3, 6], "two different ones");
        assert_eq!([6, 5].map(&mut finish), [6, 9]);
        assert_eq!([7, 8, 10, 11].map(&mut finish), [9, 12, 12, 15]);
        assert_eq!([13, 14, 15].map(&mut finish), [15; 3], "eleven are not enough");
        assert_eq!(finish(2), 16);
    }
}
