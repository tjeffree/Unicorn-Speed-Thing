//! Drives the whole game the way a player does, with key presses and made-up time: menus, a full
//! story run of all thirty levels, pausing, dying, results and records. Nothing is drawn to a
//! screen, but every page is laid out as if it were.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use unicorn::engine::art::Art;
use unicorn::engine::audio::Audio;
use unicorn::engine::input::{Button, Happened, KeyCode as K, What};
use unicorn::game::adventures::{State, page_of};
use unicorn::game::app::{App, Page};
use unicorn::game::save::{Done, Kept, Leg, Open, Records, Runs, Shelf};
use unicorn::game::story::Story;
use unicorn::game::update::{News, Version};
use unicorn::sim::{Controls, Outcome, PLAY_RATE, RULES, Sim};
use unicorn::sim::bot::{self, Style};
use unicorn::sim::mods::Source;
use unicorn::sim::tape::Tape;
use unicorn::threads;

const SCREEN: (f32, f32, f32, f32) = (0.0, 0.0, 1920.0, 1080.0);

/// Unpacked once for all the tests.
static ART: LazyLock<Arc<Art>> = LazyLock::new(|| Arc::new(Art::load()));

struct Player {
    app: App,
    now: Instant,
}

impl Player {
    fn new() -> Self {
        Self::with(Shelf::nowhere())
    }

    fn with(shelf: Shelf) -> Self {
        let now = Instant::now();
        let app = App::new(ART.clone(), shelf, Audio::silent(), now).unwrap();
        let mut p = Self { app, now };
        p.frame(16, &[]);
        p
    }

    /// One frame, this many milliseconds after the last, with these things happening just before.
    fn frame(&mut self, ms: u64, what: &[What]) {
        self.now += Duration::from_millis(ms);
        let at = self.now - Duration::from_micros(100);
        self.app.update(self.now, what.iter().map(|w| Happened { at, what: *w }), SCREEN);
        self.app.draw(self.now);
    }

    fn tap(&mut self, k: K) {
        self.frame(16, &[What::Key(k, true)]);
        self.frame(16, &[What::Key(k, false)]);
    }

    fn wait(&mut self, ms: u64) {
        (0..ms / 16).for_each(|_| self.frame(16, &[]));
    }

    fn ticks(&self) -> u32 {
        self.app.play().map_or(0, |p| p.sim.ticks)
    }

    fn x(&self) -> f64 {
        self.app.play().map_or(0.0, |p| p.sim.player.body.pos.x)
    }

    fn level(&self) -> usize {
        self.app.play().map_or(0, |p| p.index + 1)
    }

    fn id(&self) -> String {
        self.app.play().map_or(String::new(), |p| p.level().id.clone())
    }
}

/// The levels a gift comes before.
const GIFTS_BEFORE: [&str; 7] = ["07", "09", "13", "19", "25", "31", "37"];

/// It takes two presses, so that a stray one does not lose it.
fn skip_outro(p: &mut Player) {
    p.tap(K::Space);
    p.wait(1000);
    p.tap(K::Space);
    assert_eq!(p.app.page, Page::Outro, "one press only asks");
    p.tap(K::Space);
    assert_eq!(p.app.page, Page::Complete);
}

/// Starts from the title screen and plays all thirty levels, story choices and all.
fn story_run(downs: usize, hp: i32, choices: &[usize], style: Style) -> Player {
    let mut p = Player::new();
    let watched = choices[0] == 0;
    p.app.autoplay = Some(style);
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Difficulty);
    // The hardest is chosen to begin with; go to the top and count down.
    p.tap(K::ArrowUp);
    p.tap(K::ArrowUp);
    (0..downs).for_each(|_| p.tap(K::ArrowDown));
    p.tap(K::Enter);
    assert_eq!((p.app.page, p.level()), (Page::Level, 1));
    assert_eq!(p.app.play().unwrap().start_hp, hp);

    let (mut told, mut seen, mut frames, mut outro) = (Vec::new(), vec![1], 0, 0);
    loop {
        match p.app.page {
            Page::Level => {
                // Long frames, as on a slow machine: the ticks played are the same.
                p.frame(60, &[]);
                frames += 1;
                // Two and a half minutes, deaths included, is far more than any level needs.
                assert!(frames < 2500, "the bot cannot get past level {}: {:?}", p.level(), p.app.play().map(|q| q.sim.player.body.pos / 64.0));
                if p.app.page == Page::Level && seen.last() != Some(&p.level()) {
                    frames = 0;
                    seen.push(p.level());
                    let play = p.app.play().unwrap();
                    assert_eq!(play.tries, 1);
                    assert_eq!(play.sim.hp, hp, "health is full at the start of level {}", p.level());
                }
            }
            Page::Story => {
                (0..choices[told.len()]).for_each(|_| p.tap(K::ArrowRight));
                p.tap(K::Space);
                assert_eq!(p.app.page, Page::Story, "the outcome is told before moving on");
                p.tap(K::Space);
                assert_eq!(p.app.page, Page::Level);
                let mods = &p.app.play().unwrap().sim.player.mods;
                let gifts = mods.stats.iter().filter_map(|m| if let Source::Story(g, _) = m.source { Some(g) } else { None });
                assert_eq!(gifts.collect::<std::collections::BTreeSet<_>>().len(), told.len() + 1, "every gift is kept");
                told.push(p.id());
                seen.push(p.level());
                frames = 0;
            }
            Page::Outro => {
                let nothing_to_play = p.app.play().is_none();
                assert!(nothing_to_play && !p.app.wants_pointer());
                if watched {
                    // Watched to the end.
                    p.frame(60, &[]);
                    outro += 1;
                    assert!(outro < 2000, "the outro never ends");
                } else {
                    skip_outro(&mut p);
                }
            }
            Page::Complete => break,
            other => panic!("a story run should never lead to {other:?}"),
        }
    }
    assert_eq!(p.app.page, Page::Complete);
    let all = p.app.levels().iter().filter(|l| !l.is_past_story()).count();
    assert_eq!(seen, (1..=all).collect::<Vec<_>>());
    assert_eq!(told, GIFTS_BEFORE);
    assert!(!watched || outro > 700, "the outro was over in {outro} frames");
    p.tap(K::ArrowRight);
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Outro, "it can be watched again");
    skip_outro(&mut p);
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Main);
    p
}

#[test]
fn a_whole_story_run_with_the_first_choices() {
    story_run(0, 10, &[0; 7], Style::Safe(32.0));
}

#[test]
fn a_whole_story_run_with_the_other_choices() {
    // A stampede is too quick for the cautious bot. The level tests show it can be done.
    story_run(1, 5, &[1, 1, 1, 1, 0, 1, 1], Style::Safe(32.0));
}

#[test]
fn time_trials_from_list_to_result_to_retry() {
    let mut p = Player::new();
    p.app.autoplay = Some(Style::Fast);
    p.tap(K::ArrowDown);
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Levels);
    p.tap(K::ArrowRight);
    p.tap(K::ArrowDown);
    p.tap(K::Enter);
    assert_eq!((p.app.page, p.level()), (Page::Level, 8), "right one, down one biome");
    p.wait(16_000);
    assert_eq!(p.app.play().unwrap().sim.outcome, Outcome::Finished);
    let finished = p.ticks();
    p.wait(1000);
    assert_eq!(p.ticks(), finished, "the clock stops at the goal");
    // Where did the time go? A look, and back again.
    (0..2).for_each(|_| p.tap(K::ArrowRight));
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Review);
    p.wait(2000);
    p.tap(K::Escape);
    assert_eq!(p.app.page, Page::Level);
    assert_eq!(p.ticks(), finished);
    // The restart key works on the result, and so does Next.
    p.tap(K::KeyR);
    p.wait(500);
    assert!(p.ticks() > 50 && p.ticks() < 200);
    p.wait(16_000);
    p.tap(K::ArrowRight);
    p.tap(K::Enter);
    assert_eq!(p.level(), 9);
    p.tap(K::Escape);
    p.tap(K::ArrowUp);
    (0..3).for_each(|_| p.tap(K::ArrowDown));
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Levels, "quitting a trial goes back to the list");
    p.tap(K::Escape);
    assert_eq!(p.app.page, Page::Main);
}

/// Drives the game with a bot's hands, through the same keys a player would use. The horn comes out a little sooner the first
/// time: bots do it at the last moment, and from a player that is a tap, which launches at once.
fn play_by_hand(p: &mut Player, level: usize, style: Style) {
    use unicorn::sim::{PLAY_RATE, bot, mods::Mods};
    let level = p.app.levels()[level].clone();
    let (_, tape) = bot::run(&level, style, 5, &Mods::default(), PLAY_RATE.hz() * 60, |_| ());
    let horn = (0..tape.ticks()).find(|t| tape.at(*t, &mut 0).kick).unwrap_or(u32::MAX);
    let (mut held, mut key) = ([false; 5], 0);
    for tick in 0..PLAY_RATE.hz() * 60 {
        if p.app.page != Page::Level || !p.app.is_playing() {
            return;
        }
        let c = tape.at(tick, &mut key);
        let want = [c.x > 0.0, c.x < 0.0, c.down, c.jump, c.kick || (horn.saturating_sub(24)..horn).contains(&tick)];
        let keys = [K::KeyD, K::KeyA, K::ArrowDown, K::Space, K::ShiftLeft];
        let turned: Vec<What> = (0..5).filter(|i| want[*i] != held[*i]).map(|i| What::Key(keys[i], want[i])).collect();
        held = want;
        // One tick a frame, near enough.
        p.now += Duration::from_nanos(1_000_000_000 / 240);
        let at = p.now - Duration::from_micros(2000);
        p.app.update(p.now, turned.into_iter().map(|what| Happened { at, what }), SCREEN);
    }
}

#[test]
fn a_story_run_can_be_put_aside_and_picked_up() {
    let saves = Saves::none("flow");
    let mut p = saves.player();
    p.app.settings.slow_finish = false;
    p.app.start_run(5, p.now);
    play_by_hand(&mut p, 0, Style::Safe(32.0));
    p.wait(1600);
    assert_eq!((p.app.page, p.level()), (Page::Level, 2));
    let split = p.app.runs().open.as_ref().unwrap().legs[0].clone();
    assert!(split.ticks > 3000 && split.tries == 1);
    // Off to the menu in the middle of the second level, and the game is closed.
    p.wait(400);
    p.tap(K::Escape);
    p.tap(K::ArrowUp);
    (0..3).for_each(|_| p.tap(K::ArrowDown));
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Main);

    let mut p = saves.player();
    p.tap(K::Enter); // Continue comes first
    assert_eq!((p.app.page, p.level()), (Page::Level, 2));
    assert_eq!(p.app.play().unwrap().start_hp, 5);
    assert_eq!(p.app.runs().open.as_ref().unwrap().legs, [split]);
}

/// Every run on the easiest difficulty has kinder levels, and nothing else does.
#[test]
fn only_a_story_on_the_easiest_difficulty_is_kinder() {
    let saves = Saves::after_the_story("kinder", &(1..=16).collect::<Vec<_>>());
    let mut p = saves.player();
    let easy = |p: &Player| p.app.play().unwrap().sim.player.mods.easy;
    for (hp, kinder) in [(10, true), (5, false), (1, false)] {
        p.app.start_run(hp, p.now);
        assert_eq!(easy(&p), kinder, "with {hp} hearts");
        p.frame(16, &[What::Key(K::KeyD, true)]);
        p.wait(200);
        p.tap(K::KeyR);
        assert_eq!(easy(&p), kinder, "with {hp} hearts, after a restart");
    }
    p.app.start_trial(30, p.now);
    assert!(!easy(&p));
    p.app.open(Page::Carnival);
    p.frame(16, &[]);
    (0..6).for_each(|_| p.tap(K::ArrowDown));
    p.tap(K::Enter);
    assert_eq!((p.id().as_str(), easy(&p)), ("c01", false));
}

/// A run on the easiest difficulty that was put aside before its levels became kinder. It goes on from the same place
/// with everything it had. Only the picture of a level that would come out differently now may be missing.
#[test]
fn an_older_run_on_the_easiest_difficulty_goes_on() {
    let saves = Saves::none("older");
    let story = Story::parse(&unicorn::engine::assets::text("story.json")).unwrap();
    let levels = unicorn::game::levels().unwrap();
    let last = levels.iter().position(|l| l.id == "36").unwrap();
    let given = |i: usize| GIFTS_BEFORE.iter().filter(|g| **g <= levels[i].id.as_str()).count();
    let legs = threads::parallel(&levels[..=last], threads::spare(), |i, level| {
        // As it was then: the same rules for everybody.
        let (end, tape) = bot::run(level, Style::Safe(32.0), 10, &story.mods(&[0; 7][..given(i)]), PLAY_RATE.hz() * 100, |_| ());
        assert_eq!(end.outcome, Outcome::Finished);
        let run = Kept::new(level, &tape);
        Leg { level: level.id.clone(), split: end.ticks, ticks: end.ticks as u64 + 700 + i as u64, tries: 2, run: run.clone(), failed: vec![run] }
    });
    let open = Open { hp: 10, gifts: vec![0; 6], legs };
    let runs = serde_json::to_string(&Runs { open: Some(open.clone()), ..Runs::default() }).unwrap();
    let now = format!("\"rules\":{RULES}");
    assert!(runs.contains(&now));
    let runs = runs.replace(&now, "\"rules\":6");
    let open = serde_json::from_str::<Runs>(&runs).unwrap().open.unwrap();
    std::fs::write(saves.0.join("runs.json"), runs).unwrap();

    let mut p = saves.player();
    p.tap(K::Enter); // Continue
    assert_eq!(p.app.page, Page::Story, "the gift before level 37");
    p.tap(K::Space);
    let kept = saves.shelf().runs().open.unwrap();
    assert_eq!((kept.hp, &kept.gifts), (10, &vec![0; 7]));
    let facts = |o: &Open| o.legs.iter().map(|l| (l.level.clone(), l.split, l.ticks, l.tries)).collect::<Vec<_>>();
    assert_eq!(facts(&kept), facts(&open));
    let lost: Vec<&str> = kept.legs.iter().zip(&open.legs).filter(|(a, b)| a.run != b.run).map(|l| l.0.level.as_str()).collect();
    println!("no picture any more of {lost:?}");
    assert!(!lost.is_empty() && lost.iter().all(|l| ("31".."37").contains(l)), "bells ring longer now, and nothing else comes out differently: {lost:?}");
    p.tap(K::Space);
    assert_eq!((p.app.page, p.id().as_str()), (Page::Level, "37"));
    let sim = &p.app.play().unwrap().sim;
    assert!(sim.hp == 10 && sim.player.mods.easy);

    // And another day.
    let mut p = saves.player();
    p.tap(K::Enter);
    assert_eq!(p.id(), "37");
    assert_eq!(p.app.runs().open.as_ref(), Some(&kept));
}

/// A folder of saves, gone when the test is over.
struct Saves(std::path::PathBuf);

impl Saves {
    fn none(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("unicorn-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    /// Those of somebody who has finished the story, and some of the carnival's courses.
    fn after_the_story(name: &str, courses: &[usize]) -> Self {
        let saves = Self::none(name);
        let shelf = saves.shelf();
        let splits = (1..=45).map(|n| (format!("{n:02}"), 5000)).collect();
        shelf.keep_runs(&Runs { done: vec![Done { hp: 10, ticks: 45 * 5000, gifts: vec![0; 7], splits }], ..Runs::default() });
        let mut records = Records::default();
        for c in courses {
            records.submit(&format!("c{c:02}"), 9000);
        }
        shelf.keep_records(&records);
        saves
    }

    fn shelf(&self) -> Shelf {
        Shelf::at(self.0.clone())
    }

    fn player(&self) -> Player {
        Player::with(self.shelf())
    }
}

impl Drop for Saves {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What can be gone to besides the story.
fn open_besides(p: &Player) -> Vec<Page> {
    p.app.besides().into_iter().filter(|b| b.1 == State::Open).map(|b| page_of(b.0)).collect()
}

/// From the main menu to something besides the story, by way of the page they are all on.
fn go_to(p: &mut Player, page: Page) {
    (0..2).for_each(|_| p.tap(K::ArrowDown));
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::More);
    (0..open_besides(p).iter().position(|b| *b == page).expect("it is open")).for_each(|_| p.tap(K::ArrowRight));
    p.tap(K::Enter);
    assert_eq!(p.app.page, page);
}

/// Each that is open has a card to press, and going back from one is going back to its card.
#[test]
fn what_there_is_besides_the_story_is_on_one_page() {
    let saves = Saves::after_the_story("besides", &(1..=16).collect::<Vec<_>>());
    let mut p = saves.player();
    for page in open_besides(&p) {
        go_to(&mut p, page);
        p.tap(K::Escape);
        assert_eq!(p.app.page, Page::More);
        p.tap(K::Enter);
        assert_eq!(p.app.page, page, "it is still the one that is chosen");
        p.tap(K::Escape);
        p.tap(K::Escape);
        assert_eq!(p.app.page, Page::Main);
    }
}

/// What is not in this build is announced, and cannot be gone to. What is in it but shut says how to open it. And nobody hears of
/// any of it who has not finished the story.
#[test]
fn what_is_not_out_yet_is_coming_soon() {
    assert!(Player::new().app.besides().is_empty());
    let saves = Saves::after_the_story("soon", &[]);
    let mut p = saves.player();
    let all = p.app.besides();
    assert_eq!(all.iter().map(|b| page_of(b.0)).collect::<Vec<_>>(), [Page::Carnival, Page::Lake, Page::Sky]);
    assert_eq!(all[1].1, if cfg!(feature = "water") { State::Open } else { State::Soon });
    assert!(if cfg!(feature = "sky") { matches!(all[2].1, State::Shut(_)) } else { all[2].1 == State::Soon });
    p.app.open(Page::More);
    p.frame(16, &[]);
    // The last one that is open, and the one after it is no button at all.
    (1..open_besides(&p).len()).for_each(|_| p.tap(K::ArrowRight));
    p.tap(K::Enter);
    assert_eq!(p.app.page, if cfg!(feature = "water") { Page::Lake } else { Page::Carnival });
}

#[test]
fn the_carnival_opens_after_the_story_and_act_by_act() {
    let mut p = Player::new();
    assert!(!p.app.carnival_is_open());
    (0..2).for_each(|_| p.tap(K::ArrowDown));
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Workshop, "nothing about a carnival in the menu yet");

    // One of the first act is finished, so the second is not open.
    let saves = Saves::after_the_story("acts", &[3]);
    let mut p = saves.player();
    go_to(&mut p, Page::Carnival);
    (0..2).for_each(|_| p.tap(K::ArrowRight));
    p.tap(K::Enter);
    assert_eq!((p.app.page, p.id().as_str()), (Page::Level, "c03"));
    p.tap(K::Escape);
    p.tap(K::ArrowUp);
    (0..3).for_each(|_| p.tap(K::ArrowDown));
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Carnival, "quitting a course goes back to the programme");

    // By hand, for a bot's times do not count.
    p.tap(K::Enter);
    assert_eq!(p.id(), "c01");
    p.app.settings.slow_finish = false;
    let first = p.app.levels().iter().position(|l| l.id == "c01").unwrap();
    play_by_hand(&mut p, first, Style::Fast);
    p.wait(1000);
    assert_eq!(p.app.play().unwrap().sim.outcome, Outcome::Finished);
    // Now two are, and what comes after the third is there to go on to.
    p.tap(K::Escape);
    assert_eq!(p.app.page, Page::Carnival);
    p.tap(K::ArrowDown);
    p.tap(K::Enter);
    assert_eq!(p.id(), "c04");
}

#[test]
fn the_full_show_can_be_put_aside_and_is_shown_again_at_the_end() {
    let saves = Saves::after_the_story("show", &(1..=16).collect::<Vec<_>>());
    let mut p = saves.player();
    p.app.settings.slow_finish = false;
    let to_the_buttons = |p: &mut Player| {
        go_to(p, Page::Carnival);
        // Past six acts.
        (0..6).for_each(|_| p.tap(K::ArrowDown));
        p.tap(K::Enter);
    };
    to_the_buttons(&mut p);
    assert_eq!((p.app.page, p.id().as_str()), (Page::Level, "c01"));
    let first = p.level() - 1;
    play_by_hand(&mut p, first, Style::Fast);
    p.wait(1600);
    assert_eq!(p.id(), "c02");
    let runs = p.app.runs();
    assert!(runs.open.is_none() && runs.show.as_ref().is_some_and(|s| s.legs.len() == 1), "it does not touch the story");

    // The game is closed, and another day it carries on.
    let mut p = saves.player();
    p.app.autoplay = Some(Style::Fast);
    to_the_buttons(&mut p);
    let mut seen = vec![p.id()];
    let mut frames = 0;
    while p.app.page == Page::Level {
        p.frame(60, &[]);
        frames += 1;
        assert!(frames < 1500, "the bot cannot get past {}", p.id());
        if p.app.page == Page::Level && seen.last() != Some(&p.id()) {
            seen.push(p.id());
            frames = 0;
        }
    }
    let all: Vec<String> = (2..=16).map(|n| format!("c{n:02}")).collect();
    assert_eq!(seen, all);
    assert_eq!(p.app.page, Page::Outro);
    skip_outro(&mut p);
    p.tap(K::Enter);
    assert_ne!(p.app.page, Page::Complete, "there is a way on");
}

/// Those of somebody who has finished the carnival as well, and some of the sky.
fn after_the_carnival(name: &str, stars: &[usize]) -> Saves {
    let saves = Saves::after_the_story(name, &(1..=16).collect::<Vec<_>>());
    let mut records = saves.shelf().records();
    for s in stars {
        records.submit(&format!("s{s:02}"), 9000);
    }
    saves.shelf().keep_records(&records);
    saves
}

#[cfg(feature = "sky")]
#[test]
fn the_sky_opens_after_the_finale_and_constellation_by_constellation() {
    let saves = Saves::after_the_story("no-sky", &(1..=15).collect::<Vec<_>>());
    let mut p = saves.player();
    assert!(p.app.carnival_is_open() && !p.app.sky_is_open(), "the finale is still to come");
    (0..3).for_each(|_| p.tap(K::ArrowDown));
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Workshop, "nothing about a sky in the menu yet");

    let saves = after_the_carnival("sky", &[2]);
    let mut p = saves.player();
    assert!(p.app.sky_is_open());
    go_to(&mut p, Page::Sky);
    p.tap(K::Enter);
    assert_eq!((p.app.page, p.id().as_str()), (Page::Level, "s01"));
    p.app.settings.slow_finish = false;
    let first = p.app.levels().iter().position(|l| l.id == "s01").unwrap();
    assert!(p.app.levels()[first - 1].is_course());
    play_by_hand(&mut p, first, Style::Fast);
    p.wait(1000);
    assert_eq!(p.app.play().unwrap().sim.outcome, Outcome::Finished);
    p.tap(K::Escape);
    assert_eq!(p.app.page, Page::Sky, "back to the map");
    // Two of the Horseshoe are finished, so the Kite is out, and the Hare is not.
    let is_there = |p: &mut Player, id: &str| {
        p.app.open(Page::Sky);
        p.frame(16, &[]);
        let i = p.app.levels().iter().position(|l| l.id == id).unwrap();
        p.app.may_play(i)
    };
    assert!(is_there(&mut p, "s05") && is_there(&mut p, "s08") && !is_there(&mut p, "s09"));
}

/// The water is there as soon as the story is done, two levels of it, and every one that is finished opens another.
#[cfg(feature = "water")]
#[test]
fn the_water_opens_after_the_story_and_level_by_level() {
    let saves = Saves::after_the_story("water", &[]);
    let mut p = saves.player();
    assert_eq!(open_besides(&p), [Page::Carnival, Page::Lake]);
    go_to(&mut p, Page::Lake);
    let first = p.app.levels().iter().position(|l| l.id == "w01").unwrap();
    let open = |p: &Player| (first..p.app.levels().len()).filter(|i| p.app.may_play(*i)).count();
    assert_eq!((open(&p), p.app.levels().len() - first), (2, 6));
    p.tap(K::Enter);
    assert_eq!((p.app.page, p.id().as_str()), (Page::Level, "w01"));
    p.app.settings.slow_finish = false;
    play_by_hand(&mut p, first, Style::Fast);
    p.wait(1000);
    assert_eq!(p.app.play().unwrap().sim.outcome, Outcome::Finished);
    p.tap(K::Escape);
    assert_eq!((p.app.page, open(&p)), (Page::Lake, 3), "back to the water, where one more is open");
}

/// All of it in one go can be put aside and gone back to, and touches no other run.
#[cfg(feature = "water")]
#[test]
fn the_whole_way_across_can_be_put_aside() {
    let saves = Saves::after_the_story("across", &[]);
    let mut p = saves.player();
    p.app.settings.slow_finish = false;
    p.app.begin_whole(unicorn::game::save::Which::Lake, p.now);
    assert_eq!(p.id(), "w01");
    let first = p.app.levels().iter().position(|l| l.id == "w01").unwrap();
    play_by_hand(&mut p, first, Style::Fast);
    p.wait(1000);
    let runs = saves.shelf().runs();
    assert!(runs.open.is_none() && runs.show.is_none() && runs.sky.is_none() && runs.lake.as_ref().is_some_and(|s| s.legs.len() == 1));
    let mut p = saves.player();
    p.app.carry_on_with(unicorn::game::save::Which::Lake, p.now);
    p.frame(16, &[]);
    assert_eq!((p.app.page, p.id().as_str()), (Page::Level, "w02"));
}

/// Without it all that is said of it is that it is coming.
#[cfg(not(feature = "water"))]
#[test]
fn without_the_water_there_is_no_way_to_it() {
    let saves = Saves::after_the_story("no-water", &[]);
    let mut p = saves.player();
    assert!(p.app.carnival_is_open() && !open_besides(&p).contains(&Page::Lake) && p.app.levels().iter().all(|l| !l.is_lake()));
    for page in ["water", "water-outro", "water-complete", "water-full"] {
        assert!(p.app.show(page, p.now).is_err(), "{page}");
    }
}

/// All that is said of it is that it is coming, even to somebody who has been up there with another build, and whose times are
/// all still in the records.
#[cfg(not(feature = "sky"))]
#[test]
fn without_the_sky_there_is_no_way_to_it() {
    let saves = after_the_carnival("sky-to-come", &(1..=36).collect::<Vec<_>>());
    let mut p = saves.player();
    assert!(p.app.carnival_is_open() && !p.app.sky_is_open());
    assert!(p.app.levels().iter().all(|l| !l.is_star()) && p.app.levels().iter().filter(|l| !l.is_lake()).last().is_some_and(|l| l.id == "c16"));
    (0..3).for_each(|_| p.tap(K::ArrowDown));
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Workshop, "the menu goes from there to the level builder");
    for page in ["sky", "sky-outro", "sky-complete", "sky-full"] {
        assert!(p.app.show(page, p.now).is_err(), "{page}");
    }
    // Another day the times are still there.
    let records = saves.shelf().records();
    assert!((1..=36).all(|s| records.best(&format!("s{s:02}")).is_some()));
}

#[cfg(feature = "sky")]
#[test]
fn the_whole_sky_can_be_put_aside_and_is_shown_again_at_the_end() {
    let saves = after_the_carnival("whole-sky", &(1..=36).collect::<Vec<_>>());
    let mut p = saves.player();
    p.app.settings.slow_finish = false;
    p.app.begin_whole(unicorn::game::save::Which::Sky, p.now);
    p.frame(16, &[]);
    assert_eq!((p.app.page, p.id().as_str()), (Page::Level, "s01"));
    let first = p.level() - 1;
    play_by_hand(&mut p, first, Style::Fast);
    p.wait(1600);
    assert_eq!(p.id(), "s02");
    let runs = p.app.runs();
    assert!(runs.open.is_none() && runs.show.is_none() && runs.sky.as_ref().is_some_and(|s| s.legs.len() == 1), "it touches no other run");

    // The game is closed, and another day it carries on.
    let mut p = saves.player();
    p.app.autoplay = Some(Style::Fast);
    p.app.carry_on_with(unicorn::game::save::Which::Sky, p.now);
    p.frame(16, &[]);
    let mut seen = vec![p.id()];
    let mut frames = 0;
    while p.app.page == Page::Level {
        p.frame(60, &[]);
        frames += 1;
        assert!(frames < 1500, "the bot cannot get past {}", p.id());
        if p.app.page == Page::Level && seen.last() != Some(&p.id()) {
            seen.push(p.id());
            frames = 0;
        }
    }
    let all: Vec<String> = (2..=36).map(|n| format!("s{n:02}")).collect();
    assert_eq!(seen, all);
    assert_eq!(p.app.page, Page::Outro);
    skip_outro(&mut p);
    p.tap(K::Enter);
    assert_ne!(p.app.page, Page::Complete, "there is a way on");
}

#[test]
fn a_new_best_is_there_to_race_next_time() {
    let saves = Saves::none("ghost");
    let mut p = saves.player();
    p.app.start_trial(0, p.now);
    play_by_hand(&mut p, 0, Style::Safe(32.0));
    p.wait(600);
    assert_eq!(p.app.play().unwrap().sim.outcome, Outcome::Finished);
    let level = p.app.play().unwrap().level();
    let ghosts = saves.shelf().ghosts();
    let kept = ghosts.kept(level).and_then(|k| k.finish(level, 5, &Default::default(), p.ticks())).expect("the run was kept");
    assert_eq!(kept.ticks(), p.ticks());
    assert_eq!(saves.shelf().records().best("01"), Some(p.ticks()));
}

#[test]
fn pausing_stops_time_and_resuming_does_not_jump() {
    let mut p = Player::new();
    p.app.start_trial(0, p.now);
    p.frame(16, &[What::Key(K::KeyD, true)]);
    p.wait(500);
    p.tap(K::Escape);
    let (ticks, x) = (p.ticks(), p.x());
    assert!(ticks > 100 && x > 400.0);
    // Letting go while paused is noticed.
    p.frame(16, &[What::Key(K::KeyD, false)]);
    p.wait(3000);
    assert_eq!((p.ticks(), p.x()), (ticks, x));
    // Resumed with the jump key, which must not also jump.
    p.tap(K::Space);
    p.wait(200);
    assert!((20..=60).contains(&(p.ticks() - ticks)), "{}", p.ticks() - ticks);
    assert!(p.x() - x < 40.0, "no longer running: {}", p.x() - x);
    assert!(p.app.play().unwrap().sim.player.body.on_floor);
    // Settings from the pause menu come back to the pause menu.
    p.tap(K::Escape);
    p.tap(K::ArrowDown);
    p.tap(K::ArrowDown);
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Settings);
    p.tap(K::Escape);
    assert_eq!(p.app.page, Page::Level);
    let ticks = p.ticks();
    p.wait(200);
    assert_eq!(p.ticks(), ticks, "still paused");
    p.tap(K::Escape);
    p.wait(200);
    assert!(p.ticks() > ticks);
}

#[test]
fn losing_the_window_pauses_and_lets_go_of_everything() {
    let mut p = Player::new();
    p.app.start_trial(0, p.now);
    p.frame(16, &[What::Key(K::KeyD, true)]);
    p.wait(300);
    p.frame(16, &[What::Focus(false)]);
    let ticks = p.ticks();
    p.wait(500);
    assert_eq!(p.ticks(), ticks);
    p.frame(16, &[What::Focus(true)]);
    p.tap(K::Enter);
    p.wait(500);
    assert!(p.ticks() > ticks);
    assert_eq!(p.app.play().unwrap().sim.player.body.vel.x, 0.0, "the key was let go of unseen");
}

#[test]
fn restarting_and_dying_both_start_over_at_once() {
    let mut p = Player::new();
    // Level 20 begins with a floor that ends over nothing at all.
    let twenty = p.app.levels().iter().position(|l| l.id == "20").unwrap();
    p.app.start_trial(twenty, p.now);
    let start = p.x();
    p.frame(16, &[What::Key(K::KeyD, true)]);
    p.wait(700);
    assert!(p.x() > start + 200.0);
    p.tap(K::KeyR);
    assert!(p.x() < start + 20.0 && p.ticks() < 12, "back at the start: {} after {}", p.x(), p.ticks());
    // Still holding right: run off the end and fall.
    let mut last = 0;
    let mut deaths = 0;
    for _ in 0..1000 {
        p.frame(16, &[]);
        deaths += (p.ticks() < last) as i32;
        last = p.ticks();
    }
    assert!(deaths >= 1, "never died");
    assert_eq!(p.app.page, Page::Level, "dying never leaves the level");
    assert_eq!(p.app.play().unwrap().sim.hp, 5);
}

#[test]
fn a_controller_does_everything() {
    let mut p = Player::new();
    let tap = |p: &mut Player, b: Button| {
        p.frame(16, &[What::Pad(b, true)]);
        p.frame(16, &[What::Pad(b, false)]);
    };
    tap(&mut p, Button::Down);
    tap(&mut p, Button::South);
    assert_eq!(p.app.page, Page::Levels);
    tap(&mut p, Button::South);
    assert_eq!(p.app.page, Page::Level);
    let x = p.x();
    p.frame(16, &[What::Stick(1.0, 0.0)]);
    p.wait(500);
    assert!(p.x() > x + 100.0);
    tap(&mut p, Button::South);
    assert!(!p.app.play().unwrap().sim.player.body.on_floor, "jumped");
    tap(&mut p, Button::Select);
    assert!(p.ticks() < 12, "restarted");
    tap(&mut p, Button::Start);
    let ticks = p.ticks();
    p.wait(200);
    assert_eq!(p.ticks(), ticks, "paused");
    tap(&mut p, Button::Start);
    p.wait(200);
    assert!(p.ticks() > ticks, "and Start resumes");
}

#[test]
fn controls_can_be_changed() {
    let mut p = Player::new();
    p.app.open(Page::Controls);
    p.frame(16, &[]);
    (0..3).for_each(|_| p.tap(K::ArrowDown));
    p.tap(K::Enter); // jump
    p.tap(K::KeyJ);
    p.tap(K::Escape);
    p.tap(K::Escape);
    assert_eq!(p.app.page, Page::Main);
    p.app.start_trial(0, p.now);
    p.wait(200);
    p.tap(K::Space);
    assert!(p.app.play().unwrap().sim.player.body.on_floor, "space no longer jumps");
    p.tap(K::KeyJ);
    assert!(!p.app.play().unwrap().sim.player.body.on_floor);
}

#[test]
fn the_mouse_works_in_menus() {
    let mut p = Player::new();
    // Time Trial is the second button down the middle of the screen.
    let y = (0..1080).step_by(4).map(|y| y as f32);
    for y in y {
        p.frame(16, &[What::Mouse(960.0, y), What::Click(true), What::Click(false)]);
        if p.app.page != Page::Main {
            break;
        }
    }
    assert_eq!(p.app.page, Page::Difficulty, "the first button met going down is Start");
}

/// Sees that nothing in the level moves for a while, clock included.
fn still_waiting(p: &mut Player, route: &str) {
    let at = p.app.play().unwrap().sim.player.body.pos;
    p.wait(400);
    let play = p.app.play().unwrap();
    assert!(play.waiting, "{route}: begun by something from before it, {} ticks ago", play.sim.ticks);
    assert_eq!((play.sim.ticks, play.sim.player.body.pos), (0, at), "{route}");
}

/// Both of these choose in a menu and jump in a level.
const CHOOSE: [[What; 2]; 2] =
    [[What::Key(K::Space, true), What::Key(K::Space, false)], [What::Pad(Button::South, true), What::Pad(Button::South, false)]];

/// Goes into a level by choosing something, and holds on for a moment. The clock has to wait for a
/// press made in the level itself.
fn waits_for_its_own_press(p: &mut Player, route: &str, [press, release]: [What; 2]) {
    p.frame(16, &[press]);
    assert!(p.app.is_playing(), "{route}: {press:?} leads to a level, not {:?}", p.app.page);
    still_waiting(p, route);
    p.frame(16, &[release]);
    still_waiting(p, route);
    p.frame(16, &[What::Key(K::KeyD, true)]);
    p.wait(200);
    assert!((40..=60).contains(&p.ticks()), "{route}: under way from the first press, yet {} ticks in", p.ticks());
    p.frame(16, &[What::Key(K::KeyD, false)]);
}

/// Plays the first level to its end and lets go of everything.
fn finish_the_first(p: &mut Player) {
    p.app.settings.slow_finish = false;
    play_by_hand(p, 0, Style::Safe(32.0));
    p.frame(16, &[K::KeyD, K::KeyA, K::ArrowDown, K::Space, K::ShiftLeft].map(|k| What::Key(k, false)));
    assert_eq!(p.app.play().unwrap().sim.outcome, Outcome::Finished);
    p.wait(400);
}

#[test]
fn the_press_that_opens_a_level_does_not_start_its_clock() {
    for choose in CHOOSE {
        let mut p = Player::new();
        p.tap(K::Enter);
        assert_eq!(p.app.page, Page::Difficulty);
        waits_for_its_own_press(&mut p, "a new story", choose);

        let mut p = Player::new();
        p.tap(K::ArrowDown);
        p.tap(K::Enter);
        assert_eq!(p.app.page, Page::Levels);
        waits_for_its_own_press(&mut p, "a time trial", choose);

        let mut p = Player::new();
        p.app.show("story1", p.now).unwrap();
        p.frame(16, &[]);
        p.tap(K::Space);
        assert_eq!(p.app.page, Page::Story);
        waits_for_its_own_press(&mut p, "on from a gift", choose);

        let saves = Saves::after_the_story("first-press", &(1..=16).collect::<Vec<_>>());
        let mut p = saves.player();
        p.app.open(Page::Carnival);
        p.frame(16, &[]);
        waits_for_its_own_press(&mut p, "a course", choose);
        p.app.open(Page::Carnival);
        p.frame(16, &[]);
        (0..6).for_each(|_| p.tap(K::ArrowDown));
        waits_for_its_own_press(&mut p, "the full show", choose);
        assert_eq!(p.id(), "c01");
    }
}

#[test]
fn the_press_that_leaves_a_menu_does_not_start_the_clock() {
    for choose in CHOOSE {
        let mut p = Player::new();
        p.app.start_trial(0, p.now);
        p.frame(16, &[]);
        p.tap(K::Escape);
        waits_for_its_own_press(&mut p, "resumed before it began", choose);
        p.tap(K::Escape);
        p.tap(K::ArrowDown);
        waits_for_its_own_press(&mut p, "restarted from the pause menu", choose);
        p.tap(K::KeyR);
        finish_the_first(&mut p);
        waits_for_its_own_press(&mut p, "another go from the result", choose);
        p.tap(K::KeyR);
        finish_the_first(&mut p);
        p.tap(K::ArrowRight);
        waits_for_its_own_press(&mut p, "the next level", choose);
        assert_eq!(p.level(), 2);
    }
}

/// Whether a run goes on by itself or is hurried along, the next level is not under way until
/// something new is pressed.
#[test]
fn what_is_held_from_the_level_before_does_not_start_the_next() {
    let saves = Saves::none("held-over");
    let mut p = saves.player();
    p.app.start_run(5, p.now);
    finish_the_first(&mut p);
    waits_for_its_own_press(&mut p, "hurried past the photograph", CHOOSE[0]);
    assert_eq!(p.level(), 2);

    let mut p = saves.player();
    waits_for_its_own_press(&mut p, "a run picked up again", CHOOSE[0]);
    assert_eq!(p.level(), 2);

    let mut p = Player::new();
    p.app.start_run(5, p.now);
    p.app.settings.slow_finish = false;
    play_by_hand(&mut p, 0, Style::Safe(32.0));
    // Running on all through the photograph.
    p.frame(16, &[What::Key(K::KeyD, true)]);
    p.wait(1600);
    assert_eq!(p.level(), 2);
    still_waiting(&mut p, "still running from the level before");
    // Any other press gets it going, and running is still running.
    let x = p.x();
    p.tap(K::Space);
    p.wait(200);
    assert!(p.ticks() > 40 && p.x() > x + 20.0, "{} ticks, from {x} to {}", p.ticks(), p.x());
}

#[test]
fn a_stick_still_leaning_from_a_menu_does_not_start_the_clock() {
    let mut p = Player::new();
    p.frame(16, &[What::Stick(0.0, 1.0)]);
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Levels);
    p.tap(K::Enter);
    still_waiting(&mut p, "held down");
    p.frame(16, &[What::Stick(0.05, 0.9)]);
    still_waiting(&mut p, "not held as far");
    p.frame(16, &[What::Stick(0.0, 0.0)]);
    still_waiting(&mut p, "let go");
    p.frame(16, &[What::Stick(0.0, 1.0)]);
    p.wait(200);
    assert!(p.ticks() > 40, "a new push is a push");

    p.tap(K::Escape);
    p.tap(K::ArrowDown);
    p.tap(K::Enter);
    still_waiting(&mut p, "restarted from the menu, and held down");
    // Rolled round the edge, never passing the middle.
    p.frame(16, &[What::Stick(0.7, 0.7)]);
    p.wait(200);
    assert!(p.ticks() > 40, "to the right is new");
}

/// Coming back to the window, Windows says again what is held, such as the Shift of Shift+Alt+Tab.
#[test]
fn coming_back_to_the_window_does_not_start_the_clock() {
    let mut p = Player::new();
    p.app.start_trial(0, p.now);
    p.frame(16, &[]);
    p.frame(16, &[What::Key(K::ShiftLeft, true), What::Focus(true)]);
    still_waiting(&mut p, "back at the window");
    p.frame(16, &[What::Key(K::ShiftLeft, false)]);
    still_waiting(&mut p, "back at the window");
    p.tap(K::ShiftLeft);
    assert!(p.ticks() > 0);
}

/// The restart key is for going again at once, in the middle of a level or on its result: what is
/// held through it counts.
#[test]
fn running_on_through_the_restart_key_is_off_at_once() {
    let mut p = Player::new();
    let off_at_once = |p: &mut Player| {
        p.frame(16, &[What::Key(K::KeyD, true)]);
        p.wait(300);
        p.tap(K::KeyR);
        p.wait(200);
        assert!((40..=60).contains(&p.ticks()), "{} ticks", p.ticks());
        p.frame(16, &[What::Key(K::KeyD, false)]);
        p.tap(K::KeyR);
        still_waiting(p, "nothing held");
    };
    p.app.start_trial(0, p.now);
    off_at_once(&mut p);
    finish_the_first(&mut p);
    off_at_once(&mut p);
}

/// What opens and shuts to a beat starts it afresh with every attempt, however far through it the last one ended.
/// So the same presses always make the same run.
#[test]
fn the_beat_starts_afresh_with_every_attempt() {
    for id in ["16", "18", "42"] {
        let mut p = Player::new();
        let index = p.app.levels().iter().position(|l| l.id == id).unwrap();
        let level = p.app.levels()[index].clone();
        let look = |sim: &Sim| (sim.gadgets.anemones.iter().map(|a| a.frame).collect::<Vec<_>>(), sim.player.body.pos, sim.hp);
        // Running right from the very first tick, and nothing else.
        let mut sim = Tape::blank(true).start(&level, 5, &Default::default());
        let mut run = vec![look(&sim)];
        while sim.outcome == Outcome::Playing && sim.ticks < 240 * 12 {
            sim.step(&Controls { x: 1.0, ..Controls::default() });
            run.push(look(&sim));
        }
        p.app.start_trial(index, p.now);
        p.frame(7, &[What::Key(K::KeyD, true)]);
        let (mut deaths, mut beats) = (0, HashSet::new());
        // Seconds of each attempt before the restart key, unless it dies first.
        for ms in [310, 1000, 1730, 2900, 4100, 11_500, 640, 9000] {
            let mut last = 0;
            for _ in 0..ms / 7 {
                p.frame(7, &[]);
                let sim = &p.app.play().unwrap().sim;
                deaths += (sim.ticks < last) as i32;
                last = sim.ticks;
                assert_eq!(look(sim), run[sim.ticks as usize], "level {id}, tick {}", sim.ticks);
            }
            beats.insert(last / 4 % 170 / 10);
            p.tap(K::KeyR);
        }
        assert!(beats.len() >= 5, "level {id} was left at different moments of the beat: {beats:?}");
        println!("level {id}: {deaths} deaths, left at {beats:?}, {} spikes", level.anemones.len());
    }
}

/// It comes last, so nobody who is about to press Start finds that they have pressed something else.
#[test]
fn news_of_a_new_version_is_a_button_below_the_others() {
    let mut p = Player::new();
    let v = Version(9, 0, 0);
    p.tap(K::ArrowDown);
    p.app.updates.news = News::Out(v);
    p.wait(50);
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Levels, "what was chosen before the news came still is");
    p.tap(K::Escape);
    let press = |p: &mut Player, news| {
        p.app.updates.news = news;
        p.wait(50);
        (0..9).for_each(|_| p.tap(K::ArrowDown));
        p.app.orders = Default::default();
        p.tap(K::Enter);
        let o = std::mem::take(&mut p.app.orders);
        (o.quit, o.restart, o.open_page)
    };
    assert_eq!(press(&mut p, News::Nothing), (true, false, false), "the last button is Quit, as ever");
    assert_eq!(press(&mut p, News::Out(v)), (false, false, true), "there is nothing to fetch in a test, so it is the page");
    assert_eq!(press(&mut p, News::Coming(v, 7)), (false, false, false));
    assert_eq!(press(&mut p, News::Failed(v)), (false, false, true));
    assert_eq!(press(&mut p, News::Here(v)), (true, true, false));
    // Those who do not want to know are not told, unless it is about one they asked for.
    p.app.settings.updates = false;
    assert_eq!(press(&mut p, News::Out(v)), (true, false, false));
    assert_eq!(press(&mut p, News::Here(v)), (true, true, false));
}
