//! A group of the player's own levels played from one end to the other, as the story is: straight on to the next level,
//! with one clock for all of it, and something to look at in the end.
//!
//! A run that is put aside is known by the files it has been through, for a level is in one group at the most. So the
//! levels that are still to come may be changed, moved or taken out meanwhile.

use super::super::app::{Do, Page};
use super::super::biome::{self, BIOMES};
use super::super::menu::PALE;
use super::super::outro;
use super::super::pages::{Sheet, backdrop_of, row};
use super::super::save::{Aside, Done, Open, Runs, long_clock};
use super::super::trace::Take;
use super::super::view::GOLD;
use super::library::Library;
use super::paint::strong;
use super::workshop::{GAP, Own, levels, line};
use crate::engine::canvas::{Area, Colour};
use crate::engine::gfx::SCREEN;
use crate::engine::text::{Align, Style};
use crate::sim::level::Level;
use std::sync::Arc;

/// The most runs that are kept to go back to, and the most best times. The oldest go first.
const MOST_KEPT: usize = 50;

/// The levels of a group, as they were when somebody set off.
pub struct Tour {
    pub title: String,
    files: Vec<String>,
    pub levels: Vec<Arc<Level>>,
}

impl Tour {
    /// Nothing, if there is nothing in the group.
    pub fn of(library: &Library, group: usize) -> Option<Self> {
        let members = library.members(group);
        let title = library.title_with(group, &members);
        let (files, levels): (Vec<_>, Vec<_>) = members.into_iter().map(|i| (library.levels[i].file.clone(), library.levels[i].level.clone())).unzip();
        (!files.is_empty()).then_some(Self { title, files, levels })
    }

    /// The run to go back to: one that has been through the first few of these levels, just as they are now.
    pub fn aside<'a>(&self, runs: &'a Runs) -> Option<&'a Open> {
        let fits = |a: &&Aside| {
            let legs = &a.run.legs;
            let same = |(i, l): (usize, &super::super::save::Leg)| a.files[i] == self.files[i] && l.level == self.levels[i].id;
            !legs.is_empty() && legs.len() == a.files.len() && legs.len() < self.files.len() && legs.iter().enumerate().all(same)
        };
        runs.groups.iter().find(fits).map(|a| &a.run)
    }

    /// Keeps a run to go back to, in place of any other that began with the same level.
    pub fn put_aside(&self, runs: &mut Runs, run: Option<Open>) {
        runs.groups.retain(|a| a.files.first() != self.files.first());
        if let Some(run) = run {
            runs.groups.insert(0, Aside { files: self.files[..run.legs.len()].to_vec(), run });
        }
        runs.groups.truncate(MOST_KEPT);
    }

    pub fn best<'a>(&self, runs: &'a Runs) -> Option<&'a Done> {
        runs.groups_done.get(place_of_best(runs, self.levels.iter().map(|l| l.id.as_str()))?)
    }

    /// Keeps a finished run if it is the quickest.
    pub fn finished(&self, runs: &mut Runs, done: Done) {
        if let Some(i) = place_of_best(runs, self.levels.iter().map(|l| l.id.as_str())) {
            if done.ticks >= runs.groups_done[i].ticks {
                return;
            }
            runs.groups_done.remove(i);
        }
        runs.groups_done.insert(0, done);
        runs.groups_done.truncate(MOST_KEPT);
    }
}

/// The place of the best run through the levels with these ids, and no others, in whatever order.
fn place_of_best<'a>(runs: &Runs, ids: impl Iterator<Item = &'a str>) -> Option<usize> {
    let mut ids: Vec<&str> = ids.collect();
    ids.sort_unstable();
    runs.groups_done.iter().position(|d| {
        d.splits.len() == ids.len() && {
            let mut theirs: Vec<&str> = d.splits.iter().map(|s| s.0.as_str()).collect();
            theirs.sort_unstable();
            ids == theirs
        }
    })
}

/// How long the best run through these levels took, in ticks. They go by their places in the library.
pub fn best_through(library: &Library, members: &[usize], runs: &Runs) -> Option<u64> {
    let ids = members.iter().map(|i| library.levels[*i].level.id.as_str());
    place_of_best(runs, ids).map(|i| runs.groups_done[i].ticks)
}

/// Asks whether to go on or to begin again.
pub fn go_on(p: Sheet, tour: &Tour, open: &Open) {
    let done = open.legs.len();
    let next = &tour.levels[done];
    backdrop_of(p, BIOMES[biome::of(next)].key, 0.55);
    let a = Area::new(460.0, 330.0, SCREEN.0 - 920.0, 400.0);
    p.panel(a);
    let across = |y: f32, tall: f32| Area::new(a.x + 40.0, a.y + y, a.w - 80.0, tall);
    line(p, across(34.0, 50.0), &tour.title, Style::new(38.0, Colour::WHITE));
    let spent = long_clock(open.legs.iter().map(|l| l.ticks).sum());
    line(p, across(106.0, 34.0), &format!("You have done {done} of {}, in {spent}.", levels(tour.levels.len())), strong(24.0, GOLD).even());
    line(p, across(146.0, 34.0), &format!("Next is {}.", next.name), strong(24.0, PALE));
    row(p, a.y + 218.0, 380.0, GAP, &[("Go on", Do::Own(Own::GoOn)), ("From the start", Do::Own(Own::Afresh))]);
    row(p, a.y + 300.0, 380.0, GAP, &[("Back", Do::Back)]);
}

/// The end of it: every level, and what it took.
pub fn over(p: Sheet, tour: &Tour, takes: &[Take], best: Option<&Done>) {
    let ticks: u64 = takes.iter().map(|t| t.ticks).sum();
    backdrop_of(p, BIOMES[tour.levels.first().map_or(0, |l| biome::of(l))].key, 0.72);
    line(p, Area::new(100.0, 14.0, SCREEN.0 - 200.0, 62.0), &tour.title, Style::new(46.0, Colour::WHITE));
    p.words(&format!("Final time  {}", long_clock(ticks)), 80.0, Style::new(38.0, Colour::WHITE).even());
    let (words, colour) = match best {
        Some(b) if b.ticks <= ticks => (format!("Best  {}", long_clock(b.ticks)), PALE),
        Some(b) => (format!("New best, by {}", long_clock(b.ticks - ticks)), GOLD),
        None => ("First time from one end to the other!".into(), GOLD),
    };
    p.words(&words, 134.0, Style::new(22.0, colour).even());

    // As few columns as will do, and as many as it takes.
    let (top, tall) = (186.0, 768.0);
    let down = if takes.len() <= 24 { 8 } else { 15 };
    let columns = takes.len().div_ceil(down).max(1);
    let wide = (1840.0 / columns as f32).min(440.0);
    let high = tall / down as f32;
    let size = (high / 64.0).min(1.25);
    let left = (SCREEN.0 - columns as f32 * wide) / 2.0;
    // A few levels are in the middle of the page and not at the top of it.
    let top = top + if columns == 1 { (down - takes.len()) as f32 * high * 0.5 } else { 0.0 };
    for (i, t) in takes.iter().enumerate() {
        let (x, y) = (left + (i / down) as f32 * wide + 14.0, top + (i % down) as f32 * high);
        let level = &tour.levels[t.level];
        let name = format!("{}  {}", i + 1, level.name);
        let style = p.text.fit(Style::new(17.0 * size, BIOMES[biome::of(level)].accent), &name, wide - 28.0);
        p.text.line(p.canvas, &name, x, y, Align::Left, style);
        let y = y + 23.0 * size;
        let long = p.text.line(p.canvas, &long_clock(t.split as u64), x, y, Align::Left, Style::new(21.0 * size, Colour::WHITE).even());
        if t.tries > 1 {
            p.text.line(p.canvas, &format!("{} tries", t.tries), x + long + 12.0, y + 5.0 * size, Align::Left, Style::new(13.0 * size.max(0.9), PALE));
        }
    }
    let mut list = vec![("Back to the group", Do::Open(Page::Workshop)), ("Play it again", Do::Own(Own::Afresh))];
    if outro::fits(tour.levels.iter()) && takes.iter().any(|t| !t.run.tape.is_empty()) {
        list.push(("Watch again", Do::Watch));
    }
    row(p, 976.0, 360.0, GAP, &list);
}

#[cfg(test)]
mod tests {
    use super::super::plan::Plan;
    use super::*;
    use crate::game::save::{Kept, Leg};

    fn tour(files: &str) -> Tour {
        let level = |c: char| {
            let mut p = Plan::fresh();
            p.goal.0 -= c as i32 % 16;
            Arc::new(p.to_level().unwrap())
        };
        Tour { title: "Some".into(), files: files.chars().map(String::from).collect(), levels: files.chars().map(level).collect() }
    }

    fn run(t: &Tour, n: usize) -> Open {
        let leg = |l: &Arc<Level>| Leg { level: l.id.clone(), split: 9, ticks: 9, tries: 1, run: Kept::default(), failed: vec![] };
        Open { hp: 5, gifts: vec![], legs: t.levels[..n].iter().map(leg).collect() }
    }

    #[test]
    fn a_run_goes_on_if_what_it_has_been_through_is_as_it_was() {
        let (t, mut runs) = (tour("abcd"), Runs::default());
        assert!(t.aside(&runs).is_none());
        t.put_aside(&mut runs, Some(run(&t, 2)));
        assert_eq!(t.aside(&runs).map(|o| o.legs.len()), Some(2));
        // What is still to come may be anything at all, but it has to be something.
        assert!(["abdc", "abc", "abx", "abcdef"].iter().all(|f| tour(f).aside(&runs).is_some()));
        assert!(["ab", "a", "bacd", "acbd", "xabcd", "cdab"].iter().all(|f| tour(f).aside(&runs).is_none()));
        // The same file, with something else in it now.
        let mut changed = tour("abcd");
        changed.levels[1] = tour("x").levels[0].clone();
        assert!(changed.aside(&runs).is_none());
        // Another group has a run of its own, and a new one takes the place of the old.
        let other = tour("efg");
        other.put_aside(&mut runs, Some(run(&other, 1)));
        t.put_aside(&mut runs, Some(run(&t, 3)));
        assert_eq!((runs.groups.len(), t.aside(&runs).unwrap().legs.len(), other.aside(&runs).unwrap().legs.len()), (2, 3, 1));
        t.put_aside(&mut runs, None);
        assert!(t.aside(&runs).is_none() && other.aside(&runs).is_some());
        // Rubbish in the file.
        runs.groups[0].files.clear();
        assert!(other.aside(&runs).is_none());
        for i in 0..80u8 {
            let t = tour(&format!("{}z", (b'0' + i) as char));
            t.put_aside(&mut runs, Some(run(&t, 1)));
        }
        assert_eq!(runs.groups.len(), MOST_KEPT);
    }

    #[test]
    fn the_quickest_run_is_kept_whatever_the_order() {
        let (t, mut runs) = (tour("abc"), Runs::default());
        let done = |t: &Tour, ticks: u64| Done { hp: 5, ticks, gifts: vec![], splits: t.levels.iter().map(|l| (l.id.clone(), 1)).collect() };
        for (ticks, best) in [(500, 500), (700, 500), (400, 400)] {
            t.finished(&mut runs, done(&t, ticks));
            assert_eq!((runs.groups_done.len(), t.best(&runs).unwrap().ticks), (1, best));
        }
        assert_eq!(tour("cab").best(&runs).unwrap().ticks, 400);
        assert!(tour("ab").best(&runs).is_none() && tour("abcd").best(&runs).is_none() && tour("aab").best(&runs).is_none());
        assert!(runs.done.is_empty(), "they have nothing to do with the story");
    }
}
