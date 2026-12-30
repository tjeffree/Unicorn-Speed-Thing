//! Puts levels together in groups the way a player does, with keys, a mouse or a controller, and passes them on. Nothing is
//! drawn to a screen, but every page is laid out as if it were.
//!
//! Nothing here may press a button that opens a folder: that would open one.

use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use unicorn::chance;
use unicorn::engine::art::Art;
use unicorn::engine::audio::Audio;
use unicorn::engine::input::{Button, Happened, KeyCode as K, What, drop_file};
use unicorn::game::app::{App, Page};
use unicorn::game::build::builder::Tap;
use unicorn::game::build::parcel;
use unicorn::game::build::plan::{Plan, Tile};
use unicorn::game::build::workshop::{Own, Step};
use unicorn::game::save::Shelf;
use unicorn::sim::Controls;
use unicorn::sim::tape::Tape;

const SCREEN: (f32, f32, f32, f32) = (0.0, 0.0, 1920.0, 1080.0);

/// Unpacked once for all the tests.
static ART: LazyLock<Arc<Art>> = LazyLock::new(|| Arc::new(Art::load()));

struct Player {
    app: App,
    now: Instant,
}

/// A folder for one test, which is gone after it even if the test fails.
struct Saves(PathBuf);

impl Saves {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("unicorn-groups-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn player(&self) -> Player {
        Player::with(Shelf::at(self.0.clone()))
    }
}

impl Drop for Saves {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Player {
    /// On the page with their levels.
    fn with(shelf: Shelf) -> Self {
        let now = Instant::now();
        let mut p = Self { app: App::new(ART.clone(), shelf, Audio::silent(), now).unwrap(), now };
        p.app.open(Page::Workshop);
        p.frame(&[]);
        p
    }

    fn frame(&mut self, what: &[What]) {
        self.now += Duration::from_millis(16);
        let at = self.now - Duration::from_micros(100);
        self.app.update(self.now, what.iter().map(|w| Happened { at, what: *w }), SCREEN);
        self.app.draw(self.now);
    }

    fn keys(&mut self, keys: &[K]) {
        for k in keys {
            self.frame(&[What::Key(*k, true)]);
            self.frame(&[What::Key(*k, false)]);
        }
    }

    fn buttons(&mut self, buttons: &[Button]) {
        for b in buttons {
            self.frame(&[What::Pad(*b, true)]);
            self.frame(&[What::Pad(*b, false)]);
        }
    }

    fn click(&mut self, x: f32, y: f32) {
        self.frame(&[What::Mouse(x, y)]);
        self.frame(&[What::Click(true)]);
        self.frame(&[What::Click(false)]);
    }

    /// Presses the button that does this, wherever that is on the page.
    fn choose(&mut self, what: Own) {
        let (x, y) = self.app.place_of(what).unwrap_or_else(|| panic!("there is no button for {what:?}"));
        self.click(x, y);
    }

    /// Back from the builder, by its menu.
    fn stop_editing(&mut self) {
        self.keys(&[BACK]);
        let (x, y) = self.app.builder().and_then(|b| b.place_of(Tap::Leave)).expect("it is in the menu");
        self.click(x, y);
        assert_eq!((self.app.page, self.app.workshop().picked.is_none()), (Page::Workshop, true));
        self.frame(&[]);
    }

    /// The keys come along with the letters, as they do.
    fn write(&mut self, words: &str) {
        for c in words.chars() {
            let k = match c {
                'w' => K::KeyW,
                's' => K::KeyS,
                ' ' => K::Space,
                _ => K::KeyA,
            };
            self.frame(&[What::Key(k, true), What::Char(c)]);
            self.frame(&[What::Key(k, false)]);
        }
    }

    /// Copies a text and chooses *Paste a code*, from the first button of the page.
    fn paste(&mut self, text: &str) {
        self.app.clipboard.set(text);
        // In a group with anything in it *Play all* comes before the others.
        let w = self.app.workshop();
        if w.group.is_some_and(|g| !self.app.library().members(g).is_empty()) {
            self.keys(&[K::ArrowRight]);
        }
        self.keys(&[K::ArrowRight, K::Enter]);
    }

    /// These levels, the first of them last to come in and so the first on the page.
    fn given(&mut self, levels: &[Plan]) {
        for l in levels.iter().rev() {
            self.paste(&l.to_text());
            assert!(self.app.workshop().picked.is_some(), "{:?}", self.said());
            self.keys(&[K::Escape]);
        }
        assert_eq!(self.app.library().levels.len(), levels.len());
    }

    fn said(&self) -> &str {
        self.app.workshop().said.as_ref().map_or("", |s| &s.0)
    }

    fn step(&self) -> Option<Step> {
        self.app.workshop().step
    }

    /// The names of what is in a group.
    fn names(&self, group: usize) -> Vec<&str> {
        let l = self.app.library();
        l.members(group).into_iter().map(|i| l.levels[i].plan.name.as_str()).collect()
    }
}

fn idle(name: &str) -> Plan {
    let mut p = Plan::fresh();
    p.name = name.into();
    p.fill((0, 19, 80, 5), Tile::ROCK);
    p
}

/// Flat ground, and somebody running along it.
fn finished(name: &str) -> Plan {
    let mut p = idle(name);
    let mut tape = Tape::blank(true);
    (0..3000).for_each(|_| tape.note(&Controls { x: 1.0, ..Default::default() }));
    p.finished_by(&tape).expect("nothing is in the way");
    p
}

const RIGHT: K = K::ArrowRight;
const DOWN: K = K::ArrowDown;
const ENTER: K = K::Enter;
const BACK: K = K::Escape;

#[test]
fn a_group_is_made_named_and_passed_on_with_keys_alone() {
    let mut p = Player::with(Shelf::nowhere());
    p.given(&[finished("One"), idle("Two"), finished("Three")]);
    // New group is the third button of the row. Then it asks what goes in.
    p.keys(&[RIGHT, RIGHT, ENTER]);
    assert_eq!((p.step(), p.app.workshop().group), (Some(Step::Fill), Some(0)));
    // The third, the second, the first, and the second out and in again.
    p.keys(&[RIGHT, RIGHT, ENTER, K::ArrowLeft, ENTER, K::ArrowLeft, ENTER, RIGHT, ENTER, ENTER]);
    assert_eq!(p.names(0), ["Three", "One", "Two"]);
    p.keys(&[BACK]);
    assert_eq!((p.step(), p.app.workshop().group, p.app.library().title(0).as_str()), (None, Some(0), "Three and 2 more"));

    // A name, though nobody has to. The keys that move about are letters now.
    p.keys(&[RIGHT, RIGHT, RIGHT, RIGHT]);
    p.frame(&[What::Key(K::Space, true), What::Char(' ')]);
    p.frame(&[What::Key(K::Space, false)]);
    p.write("saws  was#");
    p.keys(&[K::Backspace]);
    p.write("sX");
    p.keys(&[ENTER]);
    assert_eq!(p.app.library().groups[0].name, "saws wasX");
    // Changed one's mind.
    p.keys(&[ENTER]);
    p.write("no");
    p.keys(&[BACK]);
    assert_eq!((p.app.library().groups[0].name.as_str(), p.app.workshop().group), ("saws wasX", Some(0)));

    // Pass it on, copy.
    p.keys(&[RIGHT, ENTER]);
    assert_eq!(p.step(), Some(Step::PassOn));
    let packed = p.app.workshop().packed.clone().unwrap().unwrap();
    assert_eq!((packed.levels, packed.left.len()), (2, 1));
    p.keys(&[ENTER]);
    assert!(p.said().starts_with("Copied: 2 levels, ") && p.said().contains("Paste it anywhere. Left out: Two."), "{}", p.said());
    let code = p.app.clipboard.get().unwrap();
    assert!(code.starts_with("USTG"));

    // And somebody else has it, in the same order.
    let mut q = Player::with(Shelf::nowhere());
    q.paste(&format!("my levels!! {code} have fun"));
    assert_eq!((q.names(0), q.said(), q.app.workshop().group), (vec!["Three", "One"], "Here they are: 2 levels.", Some(0)));
    assert_eq!(q.app.library().groups[0].name, "saws wasX");
    assert!(q.app.library().levels.iter().all(|k| k.cleared.is_some()), "the runs came along");
    // Again is another group, as a level sent twice is another level.
    q.paste(&code);
    assert_eq!((q.app.library().groups.len(), q.app.library().levels.len()), (2, 4));
    // Each step back leads where it came from, and out in the end.
    q.keys(&[BACK]);
    assert_eq!((q.app.workshop().group, q.app.page), (None, Page::Workshop));
    q.keys(&[BACK]);
    assert_eq!(q.app.page, Page::Main);
}

#[test]
fn a_group_nobody_has_finished_anything_of_is_not_passed_on() {
    let mut p = Player::with(Shelf::nowhere());
    p.given(&[idle("One")]);
    p.keys(&[RIGHT, RIGHT, ENTER, ENTER, BACK]);
    assert_eq!(p.names(0), ["One"]);
    p.app.clipboard.set("nothing");
    p.keys(&[RIGHT, RIGHT, RIGHT, RIGHT, RIGHT, ENTER]);
    assert_eq!(p.app.workshop().packed, Some(Err(parcel::NONE_FINISHED.into())));
    // All that is left to press is Back.
    p.keys(&[ENTER]);
    assert_eq!((p.step(), p.app.workshop().group, p.app.clipboard.get().as_deref()), (None, Some(0), Some("nothing")));
}

#[test]
fn from_its_own_page_a_level_goes_in_a_group_along_it_and_out_again() {
    let mut p = Player::with(Shelf::nowhere());
    p.given(&[finished("One"), finished("Two"), finished("Three")]);
    // There is no group yet, so a new one.
    p.choose(Own::Pick(0));
    p.choose(Own::PutIn);
    assert_eq!(p.step(), Some(Step::PutIn));
    // It can be thought better of.
    p.keys(&[BACK]);
    assert!(p.step().is_none() && p.app.workshop().picked.is_some());
    p.choose(Own::PutIn);
    p.keys(&[ENTER]);
    assert_eq!((p.names(0), p.app.workshop().group), (vec!["One"], Some(0)));
    p.keys(&[BACK]);
    // The next two go in that. The group is the first tile now, and the levels are after it.
    for _ in 0..2 {
        p.choose(Own::Pick(1));
        p.choose(Own::PutIn);
        p.choose(Own::Pick(0));
        assert_eq!((p.step(), p.app.workshop().group), (None, None));
        assert!(p.said().starts_with("It is in One"), "{}", p.said());
    }
    assert_eq!(p.names(0), ["One", "Two", "Three"]);
    // Into the group, to the first level, and later with it. The keys stay on the button.
    p.choose(Own::Pick(0));
    p.choose(Own::Pick(0));
    p.choose(Own::Move(1));
    assert_eq!(p.names(0), ["Two", "One", "Three"]);
    p.keys(&[ENTER]);
    assert_eq!(p.names(0), ["Two", "Three", "One"]);
    p.keys(&[ENTER]);
    assert_eq!((p.names(0), p.said()), (vec!["Two", "Three", "One"], "It is the last already."));
    p.keys(&[K::ArrowLeft, K::ArrowLeft, ENTER]);
    assert_eq!(p.names(0), ["Two", "One", "Three"]);
    // Out again, and nothing is lost. That is between the two.
    p.keys(&[RIGHT, ENTER]);
    assert_eq!((p.names(0), p.app.library().levels.len()), (vec!["Two", "Three"], 3));
    p.choose(Own::Pick(0));
    p.choose(Own::Bin);
    assert_eq!(p.step(), Some(Step::Bin));
    p.keys(&[RIGHT, ENTER]);
    assert_eq!((p.names(0), p.app.library().levels.len()), (vec!["Three"], 2));
}

#[test]
fn a_group_is_taken_apart_and_its_levels_stay() {
    let saves = Saves::new("apart");
    let mut p = saves.player();
    p.given(&[finished("One"), finished("Two")]);
    p.keys(&[RIGHT, RIGHT, ENTER, ENTER, RIGHT, ENTER, BACK]);
    assert_eq!(saves.player().names(0), ["One", "Two"], "it is there another day");
    // Not yet, and then yes.
    p.keys(&[RIGHT, RIGHT, RIGHT, RIGHT, RIGHT, RIGHT, ENTER]);
    assert_eq!(p.step(), Some(Step::Apart));
    p.keys(&[ENTER]);
    assert_eq!((p.step(), p.app.library().groups.len()), (None, 1));
    p.keys(&[RIGHT, RIGHT, RIGHT, RIGHT, RIGHT, RIGHT, ENTER, RIGHT, ENTER]);
    assert_eq!((p.app.library().groups.len(), p.app.library().levels.len(), p.app.workshop().group), (0, 2, None));
    let q = saves.player();
    assert_eq!((q.app.library().groups.len(), q.app.library().levels.len()), (0, 2));
}

#[test]
fn what_is_begun_or_pasted_in_a_group_stays_in_it() {
    let saves = Saves::new("inside");
    let mut p = saves.player();
    p.given(&[finished("One")]);
    p.keys(&[RIGHT, RIGHT, ENTER, BACK]);
    assert_eq!((p.app.library().groups.len(), p.names(0).len()), (1, 0), "nothing was chosen");
    p.paste(&finished("Pasted").to_text());
    assert_eq!(p.names(0), ["Pasted"]);
    p.keys(&[BACK]);
    // A new one, drawn on, and left by its menu.
    p.keys(&[RIGHT, ENTER]);
    assert_eq!(p.app.page, Page::Builder);
    let (x, y) = p.app.builder().unwrap().on_screen(30.5, 12.5);
    p.click(x, y);
    p.frame(&[What::Close]);
    let name = p.app.builder().unwrap().plan.name.clone();
    assert_eq!(p.names(0), ["Pasted", name.as_str()]);
    assert_eq!(saves.player().names(0), ["Pasted", name.as_str()], "even if the game is closed in the middle");
    // Changed again, it is still the same level in the same place.
    p.click(x + 80.0, y);
    p.frame(&[What::Close]);
    assert_eq!((p.names(0).len(), p.app.library().levels.len()), (2, 3));
}

#[test]
fn a_group_with_nothing_in_it_is_forgotten() {
    let mut p = Player::with(Shelf::nowhere());
    p.keys(&[RIGHT, RIGHT, ENTER]);
    assert_eq!((p.step(), p.app.library().groups.len()), (Some(Step::Fill), 1));
    p.keys(&[BACK, BACK]);
    assert_eq!((p.app.library().groups.len(), p.app.workshop().group, p.app.page), (0, None, Page::Workshop));
}

#[test]
fn a_mouse_does_as_well() {
    let mut p = Player::with(Shelf::nowhere());
    p.given(&[finished("One"), finished("Two")]);
    p.choose(Own::NewGroup);
    assert_eq!(p.step(), Some(Step::Fill));
    p.click(600.0, 280.0);
    p.click(260.0, 280.0);
    assert_eq!(p.names(0), ["Two", "One"]);
    // Done. Then the name, which a click anywhere finishes and does what it does.
    p.click(210.0, 990.0);
    p.choose(Own::Name);
    assert!(p.app.workshop().naming.is_some());
    p.write("xy");
    p.choose(Own::PassOn);
    assert_eq!((p.app.library().groups[0].name.as_str(), p.step()), ("xy", Some(Step::PassOn)));
    assert!(p.app.workshop().naming.is_none());
}

#[test]
fn a_controller_does_as_well() {
    use Button::{Down, East, Right, South};
    let mut p = Player::with(Shelf::nowhere());
    p.given(&[finished("One"), finished("Two")]);
    p.buttons(&[Right, Right, South, South, Right, South, East]);
    assert_eq!((p.names(0), p.step(), p.app.workshop().group), (vec!["One", "Two"], None, Some(0)));
    // Whoever takes up a controller is done with writing.
    p.buttons(&[Right, Right, Right, Right, South]);
    assert!(p.app.workshop().naming.is_some());
    p.buttons(&[South]);
    assert!(p.app.workshop().naming.is_none() && p.app.library().groups[0].name.is_empty());
    p.buttons(&[East, Down, South]);
    assert_eq!(p.app.workshop().group, Some(0));
    p.buttons(&[East, East]);
    assert_eq!(p.app.page, Page::Main);
}

/// What people do most takes one press, wherever they are, and brings them back to where they were.
#[test]
fn a_level_is_played_and_edited_straight_from_its_tile() {
    let mut p = Player::with(Shelf::nowhere());
    p.given(&[finished("One"), finished("Two"), finished("Three")]);
    let on_the_list = |p: &Player| p.app.page == Page::Workshop && p.app.workshop().picked.is_none();
    // With nothing chosen that could be played, the keys do nothing.
    p.keys(&[K::KeyP, K::KeyE]);
    assert!(on_the_list(&p));
    p.keys(&[DOWN, RIGHT, K::KeyP]);
    assert_eq!(p.playing(), "Two");
    p.keys(&[BACK, DOWN, DOWN, DOWN, ENTER]);
    assert!(on_the_list(&p), "not to a page nobody asked for");
    p.keys(&[RIGHT, K::KeyP]);
    assert_eq!(p.playing(), "Three", "the keys are where they were");
    p.run_through_alone(0);
    p.keys(&[BACK]);
    assert!(on_the_list(&p));
    p.keys(&[K::KeyE]);
    assert_eq!((p.app.page, p.app.builder().unwrap().plan.name.as_str()), (Page::Builder, "Three"));
    p.stop_editing();

    // From its own page it is played as it always was, and that is where one comes back to.
    p.choose(Own::Pick(0));
    p.keys(&[K::KeyP]);
    assert_eq!(p.playing(), "One");
    p.keys(&[BACK, DOWN, DOWN, DOWN, ENTER]);
    assert!(p.app.workshop().picked.is_some());
    p.keys(&[K::KeyE]);
    assert_eq!(p.app.page, Page::Builder);
    p.stop_editing();

    // With the mouse: the two pictures in the corner of the one it is over, and the rest of the tile opens its page.
    let (x, y) = p.app.place_of(Own::Pick(1)).unwrap();
    p.frame(&[What::Mouse(x, y)]);
    p.click(x + 150.0 - 95.0, y - 5.0);
    assert_eq!(p.playing(), "Two");
    p.keys(&[BACK, DOWN, DOWN, DOWN, ENTER]);
    p.frame(&[What::Mouse(x, y)]);
    p.click(x + 150.0 - 30.0, y - 5.0);
    assert_eq!((p.app.page, p.app.builder().unwrap().plan.name.as_str()), (Page::Builder, "Two"));
    p.stop_editing();
    p.frame(&[What::Mouse(x, y)]);
    p.click(x - 100.0, y);
    assert!(p.app.workshop().picked.is_some());
    p.keys(&[BACK]);

    // A group is played as a whole, by its tile and on its own page. A letter in its name is only a letter.
    p.all_in_one();
    p.keys(&[RIGHT, K::KeyP]);
    assert_eq!(p.playing(), "One");
    p.keys(&[BACK, DOWN, DOWN, DOWN, ENTER, BACK, DOWN]);
    p.buttons(&[Button::North]);
    assert_eq!(p.playing(), "One");
    p.keys(&[BACK, DOWN, DOWN, DOWN, ENTER]);
    p.choose(Own::Name);
    p.frame(&[What::Key(K::KeyP, true), What::Char('p')]);
    p.frame(&[What::Key(K::KeyE, true), What::Char('e')]);
    p.keys(&[ENTER]);
    assert_eq!((p.app.library().groups[0].name.as_str(), p.app.page), ("pe", Page::Workshop));
    // Choosing what goes in it is about something else.
    p.choose(Own::Fill);
    p.keys(&[K::KeyP, K::KeyE]);
    assert_eq!((p.app.page, p.step()), (Page::Workshop, Some(Step::Fill)));
    p.keys(&[BACK, DOWN]);
    p.buttons(&[Button::West]);
    assert_eq!(p.app.page, Page::Builder);
}

/// Files dropped on the window are known to the whole process, so there is one test for all of that.
#[test]
fn a_group_goes_as_a_file_and_whatever_is_dropped_is_seen_for_what_it_is() {
    let saves = Saves::new("files");
    let mut p = saves.player();
    p.given(&[finished("One"), idle("Two"), finished("Three")]);
    p.keys(&[RIGHT, RIGHT, ENTER, ENTER, RIGHT, ENTER, RIGHT, ENTER, BACK]);
    p.keys(&[RIGHT, RIGHT, RIGHT, RIGHT, RIGHT, ENTER, RIGHT, ENTER]);
    assert!(p.said().starts_with("Saved as one-and-2-more.txt, with 2 levels in it. Left out: Two."), "{}", p.said());
    let file = saves.0.join("levels/shared/one-and-2-more.txt");
    assert!(file.exists());

    let elsewhere = Saves::new("elsewhere");
    let mut q = elsewhere.player();
    let drop = |q: &mut Player, file: PathBuf| {
        drop_file(file);
        q.frame(&[What::Dropped]);
    };
    drop(&mut q, file);
    assert_eq!((q.names(0), q.app.library().groups[0].name.as_str()), (vec!["One", "Three"], ""));
    // A level's file, a level's code in a file, and something else altogether.
    q.keys(&[BACK]);
    let level = elsewhere.0.join("a.lvl");
    std::fs::write(&level, finished("Alone").to_text()).unwrap();
    drop(&mut q, level.clone());
    assert_eq!((q.app.library().levels.len(), q.app.library().group_of("alone.lvl"), q.said()), (3, None, "Here it is: Alone"));
    std::fs::write(&level, "a poem").unwrap();
    drop(&mut q, level);
    assert_eq!((q.app.library().levels.len(), q.said()), (3, "There is no level code in that."));
    // It works without the file that says so, too: they are only levels then.
    std::fs::write(elsewhere.0.join("levels/groups.json"), "{ oh no").unwrap();
    let r = elsewhere.player();
    assert_eq!((r.app.library().levels.len(), r.app.library().groups.len()), (3, 0));
}

/// Whatever is pressed, no level is in two groups or in none that is said to have it.
#[test]
fn mashing_everything_loses_nothing() {
    let mut seed = 11;
    let mut roll = |n: usize| (chance::roll(&mut seed) * n as f32) as usize % n;
    // Without a folder, or it would be opened.
    let mut p = Player::with(Shelf::nowhere());
    p.given(&["One", "Two", "Three", "Four", "Five", "Six"].map(finished));
    let group = parcel::pack("", &[&finished("Sent"), &finished("Along")]).unwrap().code;
    let keys = [K::KeyP, K::KeyE, K::ArrowUp, K::ArrowDown, K::ArrowLeft, K::ArrowRight, K::Enter, K::Enter, K::Enter, K::Space, K::Escape, K::Backspace, K::KeyV];
    let mut most = 0;
    for i in 0..6000 {
        match roll(12) {
            0 => p.click(roll(1920) as f32, roll(1080) as f32),
            1 => p.buttons(&[[Button::South, Button::East, Button::Down, Button::Right][roll(4)]]),
            2 => p.write("sa w"),
            3 => p.buttons(&[[Button::North, Button::West][roll(2)]]),
            _ => p.keys(&[keys[roll(keys.len())]]),
        }
        if p.app.page != Page::Workshop {
            p.app.open(Page::Workshop);
        }
        if i % 500 == 0 {
            p.app.clipboard.set(&group);
        }
        let l = p.app.library();
        let all: Vec<&String> = l.groups.iter().flat_map(|g| &g.levels).collect();
        assert!(all.iter().all(|f| l.find(f).is_some()), "there is no such level");
        assert_eq!(all.len(), l.places().len(), "one is in two groups");
        assert!(p.app.workshop().group.is_none_or(|g| g < l.groups.len()));
        most = most.max(l.groups.len());
    }
    assert!(most > 2, "there were only ever {most} groups");
}

/// Flat ground from one end to the other that nobody has run along yet, and not much of it. The number makes it another
/// level than the rest.
fn short(name: &str, n: i32) -> Plan {
    let mut p = Plan::blank(36, 17);
    p.name = name.into();
    p.fill((0, 12, 36, 5), Tile::ROCK);
    p.set(n % 30, 16 - n / 30, Tile::AIR);
    (p.spawn, p.goal) = ((3, 12), (16, 12));
    p
}

impl Player {
    /// Runs to the right until the level is done, and on until the next one or whatever comes then is there.
    fn run_through(&mut self) {
        // By its place, for the same level may come twice.
        let was = self.app.play().expect("a level is being played").index;
        self.frame(&[What::Key(K::KeyD, true)]);
        let still = |p: &Self| p.app.page == Page::Level && p.app.play().is_some_and(|q| q.index == was);
        for _ in 0..1500 {
            if !still(self) {
                break;
            }
            self.frame(&[]);
        }
        self.frame(&[What::Key(K::KeyD, false)]);
        assert!(!still(self), "it never got to the end");
    }

    /// The same for a level by itself, which ends with its results. Stops on the way for so many frames.
    fn run_through_alone(&mut self, rest: usize) {
        self.frame(&[What::Key(K::KeyD, true)]);
        (0..20).for_each(|_| self.frame(&[]));
        self.frame(&[What::Key(K::KeyD, false)]);
        (0..rest).for_each(|_| self.frame(&[]));
        self.frame(&[What::Key(K::KeyD, true)]);
        for _ in 0..1500 {
            if self.app.play().is_some_and(|q| q.sim.outcome == unicorn::sim::Outcome::Finished) {
                break;
            }
            self.frame(&[]);
        }
        self.frame(&[What::Key(K::KeyD, false)]);
        (0..20).for_each(|_| self.frame(&[]));
        assert_eq!(self.app.play().unwrap().sim.outcome, unicorn::sim::Outcome::Finished);
    }

    fn playing(&self) -> &str {
        assert_eq!(self.app.page, Page::Level);
        &self.app.play().unwrap().level().name
    }

    /// Makes a group of all there are, in the order they are on the page, and opens it.
    fn all_in_one(&mut self) {
        let n = self.app.library().levels.len();
        self.keys(&[RIGHT, RIGHT, ENTER]);
        for i in 0..n {
            self.keys(&[ENTER]);
            if i + 1 < n {
                self.keys(&[RIGHT]);
            }
        }
        self.keys(&[BACK]);
        assert_eq!((self.names(0).len(), self.app.workshop().group), (n, Some(0)));
    }

    /// Past the show of the whole run, for whoever has seen enough.
    fn skip_the_show(&mut self) {
        assert_eq!(self.app.page, Page::Outro);
        (0..80).for_each(|_| self.frame(&[]));
        self.keys(&[ENTER, ENTER]);
        assert_eq!(self.app.page, Page::Complete);
    }
}

#[test]
fn a_group_is_played_from_one_end_to_the_other() {
    let mut p = Player::with(Shelf::nowhere());
    p.given(&[short("One", 1), short("Two", 2), short("Three", 3)]);
    p.all_in_one();
    assert!(p.app.library().levels.iter().all(|k| k.cleared.is_none()));
    // It is the first button there is.
    p.keys(&[ENTER]);
    for name in ["One", "Two", "Three"] {
        assert_eq!(p.playing(), name);
        p.run_through();
    }
    p.skip_the_show();
    // Whatever was finished on the way counts, so now all of it may be passed on.
    assert!(p.app.library().levels.iter().all(|k| k.cleared.is_some()));
    assert_eq!(p.names(0), ["One", "Two", "Three"], "in the same order");
    let runs = p.app.runs();
    assert_eq!((runs.groups.len(), runs.groups_done.len(), runs.done.len()), (0, 1, 0));
    assert_eq!(runs.groups_done[0].splits.len(), 3);
    assert_eq!(runs.groups_done[0].ticks, runs.groups_done[0].splits.iter().map(|s| s.1).sum::<u64>());
    // Again from there, and back to the group both ways.
    p.keys(&[RIGHT, ENTER]);
    assert_eq!(p.playing(), "One");
    // Save and quit is the last there is on the page that Esc brings.
    p.keys(&[BACK, DOWN, DOWN, DOWN, ENTER]);
    assert_eq!((p.app.page, p.app.workshop().group), (Page::Workshop, Some(0)));
    p.keys(&[ENTER]);
    (0..3).for_each(|_| p.run_through());
    p.skip_the_show();
    p.keys(&[BACK]);
    assert_eq!((p.app.page, p.app.workshop().group, p.step()), (Page::Workshop, Some(0), None));
}

#[test]
fn a_group_is_left_and_gone_on_with_another_day() {
    let saves = Saves::new("another-day");
    let mut p = saves.player();
    p.given(&[short("One", 1), short("Two", 2), short("Three", 3), short("Four", 4)]);
    p.all_in_one();
    p.keys(&[ENTER]);
    p.run_through();
    p.run_through();
    assert_eq!(p.playing(), "Three");
    // The game is simply closed. The other day somebody turns the last two round.
    let mut p = saves.player();
    p.keys(&[DOWN, ENTER]);
    assert_eq!(p.app.workshop().group, Some(0));
    p.choose(Own::Pick(3));
    p.choose(Own::Move(-1));
    p.keys(&[BACK]);
    assert_eq!(p.names(0), ["One", "Two", "Four", "Three"]);
    // It asks, and going on is the first there is to choose. Nobody has to.
    p.keys(&[ENTER]);
    assert_eq!(p.step(), Some(Step::Play));
    p.keys(&[BACK]);
    assert_eq!((p.step(), p.app.workshop().group), (None, Some(0)));
    p.keys(&[ENTER, ENTER]);
    assert_eq!(p.playing(), "Four");
    p.run_through();
    p.run_through();
    p.skip_the_show();
    assert_eq!(p.app.runs().groups_done[0].splits.len(), 4, "with the ones from the other day");
    // There is nothing left to go back to, so it begins at once.
    p.keys(&[BACK, ENTER]);
    assert_eq!(p.playing(), "One");
    p.run_through();
    p.keys(&[BACK, DOWN, DOWN, DOWN, ENTER, ENTER]);
    assert_eq!(p.step(), Some(Step::Play));
    p.keys(&[RIGHT, ENTER]);
    assert_eq!(p.playing(), "One", "from the start again");
}

/// Whether a level is finished has nothing to do with records from another day, or with the same level being there twice.
#[test]
fn whatever_is_finished_is_finished() {
    let mut p = Player::with(Shelf::nowhere());
    let level = short("Twice", 1);
    p.given(std::slice::from_ref(&level));
    p.keys(&[DOWN, ENTER, ENTER]);
    p.run_through_alone(0);
    p.keys(&[BACK, BACK]);
    // The same again, twice, and this time with a rest on the way.
    for _ in 0..2 {
        p.paste(&level.to_text());
        p.keys(&[BACK]);
    }
    let done = |p: &Player| p.app.library().levels.iter().map(|k| k.cleared).collect::<Vec<_>>();
    let best = done(&p)[2].expect("the first is finished");
    assert_eq!(done(&p)[..2], [None, None]);
    p.keys(&[DOWN, ENTER, ENTER]);
    p.run_through_alone(60);
    p.keys(&[BACK, BACK]);
    assert!(done(&p).iter().flatten().count() == 2 && done(&p).iter().flatten().any(|t| *t > best), "{:?}", done(&p));
    // In a group as well.
    p.all_in_one();
    p.keys(&[ENTER]);
    (0..3).for_each(|_| p.run_through());
    p.skip_the_show();
    assert_eq!(done(&p).iter().flatten().count(), 3);
}

/// As long as somebody stays at a level they are the first to finish, their best is what goes with it.
#[test]
fn the_best_run_of_the_first_sitting_is_passed_on() {
    let mut p = Player::with(Shelf::nowhere());
    p.given(&[short("New", 1)]);
    p.keys(&[DOWN, ENTER, ENTER]);
    let beat = |p: &Player| p.app.library().levels[0].cleared.unwrap();
    p.run_through_alone(90);
    let slow = beat(&p);
    p.keys(&[K::KeyR]);
    p.run_through_alone(0);
    let quick = beat(&p);
    assert!(quick < slow, "{quick} is no better than {slow}");
    p.keys(&[K::KeyR]);
    p.run_through_alone(40);
    assert_eq!(beat(&p), quick, "a worse one changes nothing");
    // Another day it is there to be beaten, and stays that.
    p.keys(&[BACK, BACK, DOWN, ENTER, ENTER]);
    p.run_through_alone(0);
    assert_eq!(beat(&p), quick);
}

#[test]
fn every_level_of_a_group_has_its_own_hearts() {
    let mut p = Player::with(Shelf::nowhere());
    let hard = |name: &str, n: i32, hearts: i32| {
        let mut p = short(name, n);
        p.hearts = hearts;
        p
    };
    p.given(&[hard("One", 1, 1), hard("Two", 2, 10), hard("Three", 3, 5), hard("Four", 4, 3)]);
    p.all_in_one();
    p.keys(&[ENTER]);
    for hearts in [1, 10] {
        let sim = &p.app.play().unwrap().sim;
        assert_eq!((sim.hp, sim.player.mods.easy), (hearts, false), "{}", p.playing());
        p.run_through();
    }
    // And after going back to it.
    p.keys(&[BACK, DOWN, DOWN, DOWN, ENTER, ENTER, ENTER]);
    for hearts in [5, 3] {
        assert_eq!(p.app.play().unwrap().sim.hp, hearts, "{}", p.playing());
        p.run_through();
    }
    p.skip_the_show();
    assert!(p.app.library().levels.iter().all(|k| k.cleared.is_some()));
}

/// Whoever finishes thirty levels of the story has seen it. Thirty of anything else are thirty of anything else.
#[test]
fn a_long_group_does_not_open_the_carnival() {
    let mut p = Player::with(Shelf::nowhere());
    // An empty group, and then they all come into that.
    p.keys(&[RIGHT, RIGHT, ENTER, BACK]);
    for i in 0..31 {
        p.paste(&short(&format!("Number {i}"), i).to_text());
        p.keys(&[BACK]);
    }
    assert_eq!(p.names(0).len(), 31);
    p.keys(&[ENTER]);
    for _ in 0..31 {
        p.run_through();
    }
    p.skip_the_show();
    assert_eq!(p.app.runs().groups_done[0].splits.len(), 31);
    assert!(!p.app.carnival_is_open());
}
