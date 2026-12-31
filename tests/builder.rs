//! Builds levels the way a player does, with a mouse and keys and made-up time: draws them, tries them, passes them on
//! and takes them in. Nothing is drawn to a screen, but every page is laid out as if it were.

use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use unicorn::chance;
use unicorn::engine::art::Art;
use unicorn::engine::audio::Audio;
use unicorn::engine::gfx::{SPRITE, STROKE};
use unicorn::engine::input::{Button, Happened, KeyCode as K, What};
use unicorn::game::app::{App, Page};
use unicorn::game::build::builder::{Builder, Edge, Sheet, Tap, Tool};
use unicorn::game::build::code;
use unicorn::game::build::parts::SCENERY;
use unicorn::game::build::plan::{Kind, LEAST, MOST, Plan, Tile};
use unicorn::game::save::Shelf;
use unicorn::sim::Outcome;
use unicorn::sim::level::{Material, Slope};

const SCREEN: (f32, f32, f32, f32) = (0.0, 0.0, 1920.0, 1080.0);
const ROCK: Tile = Tile::ROCK;

/// Unpacked once for all the tests.
static ART: LazyLock<Arc<Art>> = LazyLock::new(|| Arc::new(Art::load()));


struct Player {
    app: App,
    now: Instant,
}

impl Player {
    fn with(shelf: Shelf) -> Self {
        let now = Instant::now();
        let mut p = Self { app: App::new(ART.clone(), shelf, Audio::silent(), now).unwrap(), now };
        p.app.settings.slow_finish = false;
        p.frame(16, &[]);
        p
    }

    /// In front of a new level.
    fn drawing() -> Self {
        let mut p = Self::with(Shelf::nowhere());
        (0..2).for_each(|_| p.tap(K::ArrowDown));
        p.tap(K::Enter);
        assert_eq!(p.app.page, Page::Workshop);
        p.tap(K::Enter);
        assert_eq!(p.app.page, Page::Builder);
        p
    }

    /// With a level from the clipboard.
    fn changing(plan: &Plan) -> Self {
        let mut p = Self::with(Shelf::nowhere());
        p.app.clipboard.set(&plan.to_text());
        p.app.open(Page::Workshop);
        p.frame(16, &[]);
        for k in [K::ArrowRight, K::Enter, K::ArrowRight, K::Enter] {
            p.tap(k);
        }
        assert_eq!((p.app.library().levels.len(), p.app.page), (1, Page::Builder));
        assert_eq!(p.plan().size(), plan.size());
        p
    }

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

    fn with_key(&mut self, held: K, k: K) {
        self.frame(16, &[What::Key(held, true)]);
        self.tap(k);
        self.frame(16, &[What::Key(held, false)]);
    }

    fn wait(&mut self, ms: u64) {
        (0..ms / 16).for_each(|_| self.frame(16, &[]));
    }

    fn b(&self) -> &Builder {
        self.app.builder().expect("the builder is open")
    }

    fn plan(&self) -> &Plan {
        &self.b().plan
    }

    /// The middle of a tile on the screen, wherever the view is.
    fn spot(&self, x: i32, y: i32) -> (f32, f32) {
        self.b().on_screen(x as f64 + 0.5, y as f64 + 0.5)
    }

    fn point(&mut self, (x, y): (f32, f32)) {
        self.frame(8, &[What::Mouse(x, y)]);
    }

    /// All of the level on the screen, so that any tile can be pointed at.
    fn see_all(&mut self) {
        self.tap(K::KeyC);
        let (w, h) = self.plan().size();
        let ((l, t), (r, b)) = (self.b().on_screen(0.0, 0.0), self.b().on_screen(w as f64, h as f64));
        if l < 0.0 || t < 0.0 || r > SCREEN.2 || b > SCREEN.3 {
            // It was all there already, and the same key goes back to life size.
            self.tap(K::KeyC);
        }
    }

    fn click(&mut self, x: i32, y: i32) {
        self.point(self.spot(x, y));
        self.frame(8, &[What::Click(true)]);
        self.frame(8, &[What::Click(false)]);
    }

    /// Drags from tile to tile, stopping at each.
    fn drag(&mut self, way: &[(i32, i32)], right: bool) {
        let button = |down| if right { What::Right(down) } else { What::Click(down) };
        self.point(self.spot(way[0].0, way[0].1));
        self.frame(8, &[button(true)]);
        for (x, y) in &way[1..] {
            self.point(self.spot(*x, *y));
        }
        self.frame(8, &[button(false)]);
    }

    /// Points at a tile, and sees which way the jumps from there are drawn: 1 is right, -1 left, and 0 not at all.
    fn jumps_from(&mut self, x: i32, y: i32) -> i32 {
        let at = self.spot(x, y);
        self.point(at);
        // The launch. Nothing else is drawn in its colour.
        let arc = self.app.canvas.quads.iter().filter(|q| q.kind == STROKE && q.colour == [0xBE, 0x95, 0xFF, 255]);
        let ways: Vec<f32> = arc.map(|q| q.centre[0] - at.0).collect();
        let Some(near) = ways.iter().copied().min_by(|a, b| a.abs().total_cmp(&b.abs())) else { return 0 };
        assert!(near.abs() < 20.0, "they begin {near} from the pointer");
        assert!(ways.iter().all(|w| w * ways[0] > 0.0), "all of it goes the same way");
        ways[0].signum() as i32
    }

    fn press(&mut self, tap: Tap) {
        let at = self.b().place_of(tap).unwrap_or_else(|| panic!("there is no button for {tap:?}"));
        self.point(at);
        self.frame(8, &[What::Click(true)]);
        self.frame(8, &[What::Click(false)]);
    }
}

#[test]
fn a_bridge_can_be_drawn_undone_and_drawn_again() {
    let mut p = Player::drawing();
    let fresh = p.plan().clone();
    assert!(!fresh.name.is_empty(), "it has a name of its own already");
    p.see_all();
    p.tap(K::Digit2);
    p.drag(&[(14, 19), (30, 19), (65, 19)], false);
    let whole = |p: &Player| (0..80).all(|x| p.plan().tile(x, 19) == ROCK);
    assert!(whole(&p), "no gaps, however fast the mouse goes");
    let drawn = p.plan().clone();
    p.with_key(K::ControlLeft, K::KeyZ);
    assert_eq!(*p.plan(), fresh, "one stroke is one step");
    p.with_key(K::ControlLeft, K::KeyY);
    assert_eq!(*p.plan(), drawn);
    // The right button takes away whatever tool is in hand.
    p.drag(&[(40, 19), (44, 19)], true);
    assert!((40..=44).all(|x| p.plan().tile(x, 19).is_air()) && !p.plan().tile(39, 19).is_air());
    // Esc in the middle of a stroke takes it back.
    p.point(p.spot(42, 10));
    p.frame(8, &[What::Click(true)]);
    p.point(p.spot(50, 10));
    p.tap(K::Escape);
    p.frame(8, &[What::Click(false)]);
    assert!(p.plan().tile(45, 10).is_air() && p.app.page == Page::Builder);
}

#[test]
fn hills_make_their_own_slopes_and_grow_their_own_plants() {
    let mut p = Player::drawing();
    p.see_all();
    p.tap(K::Digit1);
    p.drag(&[(14, 18), (20, 15), (30, 15), (34, 19), (50, 12), (65, 18)], false);
    let slopes = p.plan().tiles().iter().filter(|t| t.slope().is_some()).count();
    assert!(slopes > 12, "only {slopes} slopes");
    assert!((14..66).all(|x| p.plan().tile(x, 23) == ROCK), "solid to the bottom");
    let scenery = |p: &Player| unicorn::game::biome::decorate(p.b().level(), &ART);
    let before = scenery(&p);
    assert!(before.iter().any(|d| (15.0..65.0).contains(&d.x)), "nothing grows on the hills");
    p.tap(K::KeyK);
    assert_ne!(scenery(&p), before, "shuffled");
}

/// Thorns to run through, which cost more than one heart.
fn thorns(p: &mut Player) {
    floor(p);
    p.tap(K::PageDown);
    p.tap(K::Digit1);
    p.drag(&[(30, 18), (32, 18)], false);
    assert!(p.plan().things.iter().any(|t| t.kind == Kind::Bramble && t.w == 3), "{:?}", p.plan().things);
}

#[test]
fn whoever_makes_a_level_says_how_hard_it_is() {
    let mut p = Player::drawing();
    thorns(&mut p);
    let hearts = |p: &Player| p.app.play().unwrap().sim.hp;
    p.tap(K::Enter);
    assert_eq!(hearts(&p), 5, "as it always was");
    run_to_the_goal(&mut p);
    p.tap(K::Escape);
    assert!(p.b().cleared.is_some() && code::share(p.plan()).unwrap().starts_with("UST1"));

    // Harder, and it has to be finished again. Undo brings that back.
    p.press(Tap::Open(Sheet::About));
    p.press(Tap::Hearts(1));
    p.press(Tap::Close);
    p.wait(1200);
    assert_eq!((p.plan().hearts, p.b().cleared, code::share(p.plan()).is_err()), (1, None, true));
    p.tap(K::Enter);
    assert_eq!(hearts(&p), 1);
    p.tap(K::Escape);
    p.with_key(K::ControlLeft, K::KeyZ);
    p.wait(100);
    assert_eq!(p.plan().hearts, 5);
    // One more than two, and the two ends of it.
    p.press(Tap::Open(Sheet::About));
    for n in [6, 5, 10, 9, 1, 2, 3] {
        p.press(Tap::Hearts(n));
        assert_eq!(p.plan().hearts, n);
        let beyond = [0, 11].map(|n| p.b().place_of(Tap::Hearts(n)).is_some());
        assert_eq!(beyond, [false, false], "there is no more than ten and no less than one");
    }
    p.press(Tap::Close);
    p.tap(K::Enter);
    assert_eq!(hearts(&p), 3);
    run_to_the_goal(&mut p);
    let left = hearts(&p);
    assert!(left < 3, "the thorns hurt");
    p.tap(K::Escape);

    // Whoever it is sent to has as many, and it is as hard for them.
    let code = code::share(p.plan()).expect("finished with three");
    assert!(code.starts_with("UST3"), "older games have to say that it is too new for them: {code}");
    let mut q = Player::with(Shelf::nowhere());
    q.app.clipboard.set(&code);
    q.app.open(Page::Workshop);
    q.frame(16, &[]);
    q.tap(K::ArrowRight);
    q.tap(K::Enter);
    assert!(q.app.library().levels[0].cleared.is_some(), "{:?}", q.app.workshop().said);
    q.tap(K::Enter);
    assert_eq!(hearts(&q), 3);
    run_to_the_goal(&mut q);
    assert_eq!(hearts(&q), left);
}

/// In the story the easiest difficulty is kinder in more than hearts. Here they are hearts and nothing else.
#[test]
fn ten_hearts_are_only_hearts() {
    let mut p = Player::drawing();
    floor(&mut p);
    for hearts in [10, 9, 5] {
        p.press(Tap::Open(Sheet::About));
        p.press(Tap::Hearts(hearts));
        p.press(Tap::Close);
        p.tap(K::Enter);
        let sim = &p.app.play().unwrap().sim;
        assert_eq!((sim.hp, sim.player.mods.easy), (hearts, false));
        p.tap(K::Escape);
    }
}

/// The slopes in a row, by column.
fn slopes(p: &Player, y: i32) -> Vec<(i32, Slope)> {
    (0..p.plan().size().0).filter_map(|x| Some((x, p.plan().tile(x, y).slope()?))).collect()
}

#[test]
fn blocks_get_small_ramps_once_they_are_asked_for() {
    use Slope::{Down26A, Down26B, Down45, Up26A, Up26B};
    let mut p = Player::drawing();
    floor(&mut p);
    p.click(30, 18);
    assert!(slopes(&p, 18).is_empty(), "blocks are blocks at first");
    p.tap(K::KeyR);
    let before = p.plan().clone();
    p.click(40, 18);
    assert_eq!(slopes(&p, 18), [(38, Up26A), (39, Up26B), (41, Down26A), (42, Down26B)]);
    p.click(41, 18);
    p.click(42, 18);
    assert_eq!(slopes(&p, 18), [(38, Up26A), (39, Up26B), (43, Down26A), (44, Down26B)], "they move along");
    (0..3).for_each(|_| p.with_key(K::ControlLeft, K::KeyZ));
    assert_eq!(*p.plan(), before, "a block and its ramps are one step");
    // Back and forth in one stroke, and only where it ends up counts.
    p.drag(&[(40, 18), (46, 18), (41, 17), (44, 17)], false);
    assert_eq!(slopes(&p, 18), [(38, Up26A), (39, Up26B), (47, Down26A), (48, Down26B)]);
    assert!(!slopes(&p, 17).is_empty() && (40..=46).all(|x| p.plan().tile(x, 18) == ROCK));
    p.with_key(K::ControlLeft, K::KeyZ);
    // A box as well, of whatever is in hand.
    p.tap(K::Digit3);
    p.press(Tap::Tool(Tool::Box));
    p.drag(&[(50, 18), (53, 18)], false);
    assert_eq!(slopes(&p, 18), [(48, Up26A), (49, Up26B), (54, Down26A), (55, Down26B)]);
    assert_eq!(p.plan().tile(49, 18).material(), Some(Material::Wood));
    // Shift leaves them out, and so does the button.
    p.tap(K::KeyB);
    p.frame(16, &[What::Key(K::ShiftLeft, true)]);
    p.click(20, 18);
    p.frame(16, &[What::Key(K::ShiftLeft, false)]);
    p.press(Tap::Ramps);
    p.click(25, 18);
    assert_eq!(slopes(&p, 18).len(), 4);
    // A controller turns them on with the same button that turns things. It is a tight fit here, so the ramp is steep, and
    // the plain blocks beside it stay plain.
    p.frame(16, &[What::Pad(Button::L3, true)]);
    p.click(22, 18);
    assert_eq!(slopes(&p, 18)[..2], [(23, Down45), (48, Up26A)]);
    // Rainbow is drawn as it always was.
    p.tap(K::Digit6);
    p.click(60, 18);
    assert_eq!(slopes(&p, 18).len(), 5);
}

/// They are the slopes there have always been, so any version of the game can read the code.
#[test]
fn small_ramps_are_run_over_and_passed_on() {
    let mut p = Player::drawing();
    floor(&mut p);
    p.tap(K::KeyR);
    p.drag(&[(30, 18), (45, 18)], false);
    p.drag(&[(36, 17), (40, 17)], false);
    p.tap(K::Enter);
    run_to_the_goal(&mut p);
    p.tap(K::Escape);
    let plan = p.plan().clone();
    let code = code::share(&plan).expect("nothing on the way is a wall");
    assert!(code.starts_with("UST1"), "{code}");
    let back = code::read(&code).unwrap();
    assert_eq!((back.tiles(), back.id()), (plan.tiles(), plan.id()));
}

/// Bedrock is land like any other: once it is in hand hills and ramps are made of it, and it can be picked up again.
#[test]
fn bedrock_is_drawn_like_any_land() {
    let mut p = Player::drawing();
    p.see_all();
    let bedrock = |s| Tile::new(Material::Bedrock, s);
    p.tap(K::Digit4);
    p.drag(&[(20, 8), (26, 8)], false);
    assert!((20..=26).all(|x| p.plan().tile(x, 8) == bedrock(None)));
    p.tap(K::Digit5);
    p.drag(&[(30, 12), (33, 9)], false);
    assert!((0..4).all(|i| p.plan().tile(30 + i, 12 - i) == bedrock(Some(Slope::Up45))) && p.plan().tile(33, 12) == bedrock(None));
    p.tap(K::Digit1);
    p.drag(&[(40, 14), (46, 11), (52, 14)], false);
    let slopes: Vec<_> = p.plan().tiles().iter().filter(|t| t.slope().is_some()).collect();
    assert!(slopes.len() > 8 && slopes.iter().all(|t| t.material() == Some(Material::Bedrock)));
    assert!((40..=52).all(|x| p.plan().tile(x, 23) == bedrock(None)), "to the bottom");
    p.tap(K::Digit2);
    p.point(p.spot(22, 8));
    p.tap(K::KeyQ);
    p.drag(&[(20, 4), (24, 4)], false);
    assert!((20..=24).all(|x| p.plan().tile(x, 4) == bedrock(None)), "Q takes whatever is under the pointer");
}

/// Where two kinds of ground meet, the tiles are made while the level is drawn, and seen at once.
#[test]
fn kinds_of_ground_join_up_while_they_are_drawn() {
    let mut p = Player::drawing();
    p.see_all();
    // The pictures in the last scenery to be uploaded that are on the sheet for those.
    let sheet = ART.layers() - 1;
    let joined = |p: &mut Player| {
        let quads = p.app.orders.scenery.take().expect("it is drawn anew");
        quads.iter().filter(|q| q.kind & 0xff == SPRITE && q.kind >> 8 & 0xff == sheet).map(|q| (q.centre[0] as i32 / 64, q.centre[1] as i32 / 64)).collect::<Vec<_>>()
    };
    p.tap(K::Digit2);
    p.drag(&[(20, 12), (30, 12)], false);
    assert_eq!(joined(&mut p), [], "there is only rock so far");
    p.tap(K::Digit3);
    p.drag(&[(24, 12), (26, 12)], false);
    let there = joined(&mut p);
    assert!(there.contains(&(23, 12)) && there.contains(&(24, 12)) && there.contains(&(27, 12)), "{there:?}");
    assert!(!there.contains(&(21, 12)) && !there.contains(&(25, 12)), "{there:?}");
    p.with_key(K::ControlLeft, K::KeyZ);
    assert_eq!(joined(&mut p), [], "undone");
    p.with_key(K::ControlLeft, K::KeyY);
    assert_eq!(joined(&mut p), there, "and done again");
    assert!(!p.app.art.take_new().is_empty(), "the graphics card has not got them yet");
}

#[test]
fn a_level_with_bedrock_is_passed_on_like_the_rest() {
    let mut p = Player::drawing();
    p.see_all();
    p.tap(K::Digit4);
    p.drag(&[(13, 19), (66, 19)], false);
    p.tap(K::Enter);
    run_to_the_goal(&mut p);
    p.tap(K::Escape);
    let plan = p.plan().clone();
    let code = code::share(&plan).expect("it is finished");
    assert!(code.starts_with("UST2"), "older games have to say that it is too new for them: {code}");
    let back = code::read(&code).unwrap();
    assert_eq!((back.tiles(), back.id()), (plan.tiles(), plan.id()));
}

#[test]
fn things_are_put_down_moved_changed_and_thrown_away() {
    let mut p = Player::drawing();
    p.see_all();
    // The first of the helpers is a spring.
    p.press(Tap::Tab(2));
    p.press(Tap::Part(0));
    p.click(10, 14);
    assert_eq!(p.plan().things.len(), 1);
    let spring = |p: &Player| p.plan().things.iter().find(|t| t.kind == Kind::Spring).cloned().unwrap();
    assert_eq!((spring(&p).x, spring(&p).y, spring(&p).n), (10.0, 19.0, 5.0), "it falls to the floor");
    // It is chosen, so its card is there.
    p.press(Tap::Knob(false, 1));
    p.press(Tap::Knob(false, 1));
    assert_eq!(spring(&p).n, 6.0);
    p.drag(&[(10, 18), (7, 18)], false);
    assert_eq!(spring(&p).x, 7.0);
    // Pulling the dot at the top of its throw.
    let (from, to) = (p.b().on_screen(7.5, 13.0), p.b().on_screen(7.5, 9.0));
    p.point(from);
    p.frame(8, &[What::Click(true)]);
    p.point(to);
    p.frame(8, &[What::Click(false)]);
    assert_eq!((spring(&p).x, spring(&p).n), (7.0, 10.0));
    p.tap(K::Delete);
    assert!(p.plan().things.is_empty());
    // Dragging makes long things longer.
    p.press(Tap::Tab(1));
    p.press(Tap::Part(0));
    p.drag(&[(8, 18), (12, 18)], false);
    let thorns = &p.plan().things[0];
    assert_eq!((thorns.kind, thorns.x, thorns.w), (Kind::Bramble, 8.0, 5));
}

#[test]
fn signs_can_be_written_on() {
    let mut p = Player::drawing();
    p.see_all();
    p.press(Tap::Tab(SCENERY));
    p.press(Tap::Part(0));
    p.click(9, 18);
    p.click(9, 18);
    (0..6).for_each(|_| p.frame(8, &[What::Key(K::Backspace, true), What::Key(K::Backspace, false)]));
    for c in "Mind the gap #1".chars() {
        // Letters that are also tools must not do what the tools do.
        p.frame(8, &[What::Key(K::KeyE, true), What::Char(c), What::Key(K::KeyE, false)]);
    }
    p.tap(K::Enter);
    assert_eq!(p.plan().things[0].words, "Mind the gap 1");
    assert_eq!(p.app.page, Page::Builder, "Enter was for the sign");
    assert_eq!(p.b().level().hints[0].2, "Mind the gap 1");
}

#[test]
fn the_start_goes_up_and_down_and_the_goal_anywhere() {
    let mut p = Player::drawing();
    p.see_all();
    p.drag(&[(5, 18), (9, 9)], false);
    assert_eq!(p.plan().spawn, (5, 10));
    p.frame(8, &[What::Key(K::ShiftLeft, true)]);
    p.drag(&[(5, 9), (12, 11)], false);
    p.frame(8, &[What::Key(K::ShiftLeft, false)]);
    assert_eq!(p.plan().spawn, (12, 12), "with Shift it goes sideways too");
    p.drag(&[(72, 18), (40, 6)], false);
    assert_eq!(p.plan().goal, (40, 7));
}

#[test]
fn jumps_are_shown_to_the_right_then_to_the_left_then_not_at_all() {
    let mut p = Player::drawing();
    p.see_all();
    // Before the start, between the two, and past the goal.
    let all = |p: &mut Player| [2, 40, 77].map(|x| p.jumps_from(x, 10));
    assert_eq!(all(&mut p), [0; 3]);
    for way in [1, -1, 0, 1] {
        p.tap(K::KeyJ);
        assert_eq!(all(&mut p), [way; 3]);
    }
    for way in [-1, 0, 1] {
        p.press(Tap::Jumps);
        assert_eq!(all(&mut p), [way; 3], "by the button");
    }
}

/// Such a level goes off to the right as well, before it comes back over the top.
#[test]
fn a_goal_back_above_the_start_does_not_turn_the_jumps_round() {
    let mut p = Player::drawing();
    p.see_all();
    p.tap(K::KeyJ);
    p.drag(&[(72, 18), (1, 5)], false);
    assert!(p.plan().goal.0 < p.plan().spawn.0);
    assert_eq!([0, 3, 40].map(|x| p.jumps_from(x, 12)), [1; 3]);
    p.tap(K::KeyJ);
    assert_eq!([0, 3, 40].map(|x| p.jumps_from(x, 12)), [-1; 3]);
}

#[test]
fn the_level_can_be_made_bigger_by_pulling_its_edges() {
    let mut p = Player::drawing();
    p.see_all();
    let pull = |p: &mut Player, e: Edge, by: (i32, i32)| {
        let (x, y) = p.b().edge_at(e).unwrap();
        let ((ax, ay), (bx, by)) = (p.b().on_screen(0.0, 0.0), p.b().on_screen(by.0 as f64, by.1 as f64));
        p.point((x, y));
        p.frame(8, &[What::Click(true)]);
        p.point((x + bx - ax, y + by - ay));
        p.frame(8, &[What::Click(false)]);
    };
    pull(&mut p, Edge::Right, (3, 0));
    assert_eq!(p.plan().size(), (83, 24));
    pull(&mut p, Edge::Top, (0, -2));
    assert_eq!((p.plan().size(), p.plan().spawn), ((83, 26), (5, 21)));
    pull(&mut p, Edge::Bottom, (0, -1));
    assert_eq!(p.plan().size(), (83, 25));
    p.press(Tap::Open(Sheet::About));
    (0..12).for_each(|_| p.press(Tap::Grow(Edge::Right, -5)));
    assert_eq!(p.plan().size().0, LEAST.0);
    (0..120).for_each(|_| p.press(Tap::Grow(Edge::Right, 5)));
    assert_eq!(p.plan().size().0, MOST.0);
    p.press(Tap::Biome(5));
    assert_eq!(p.b().level().biome, "hushbell");
}

#[test]
fn a_piece_can_be_moved_doubled_and_mirrored() {
    let mut p = Player::drawing();
    p.see_all();
    p.tap(K::Digit5);
    p.drag(&[(30, 12), (33, 9)], false);
    p.tap(K::KeyV);
    p.drag(&[(29, 8), (34, 13)], false);
    p.drag(&[(31, 11), (41, 11)], false);
    let up = |p: &Player, x: i32| (0..4).all(|i| p.plan().tile(x + i, 12 - i).slope() == Some(Slope::Up45));
    assert!(up(&p, 40) && p.plan().tile(30, 12).is_air(), "moved");
    // Another one hangs on the pointer until it is put down.
    p.with_key(K::ControlLeft, K::KeyD);
    p.click(52, 11);
    assert!(up(&p, 40), "the first is still there");
    let copies = p.plan().tiles().iter().filter(|t| t.slope() == Some(Slope::Up45)).count();
    assert_eq!(copies, 8);
    p.tap(K::KeyR);
    let falls = p.plan().tiles().iter().filter(|t| t.slope() == Some(Slope::Down45)).count();
    assert_eq!(falls, 4, "the one that is chosen is mirrored");
}

/// Draws a floor across the gap, so that running right is enough.
fn floor(p: &mut Player) {
    p.see_all();
    p.tap(K::Digit2);
    p.drag(&[(13, 19), (66, 19)], false);
}

fn run_to_the_goal(p: &mut Player) {
    p.frame(16, &[What::Key(K::KeyD, true)]);
    for _ in 0..1200 {
        p.frame(16, &[]);
        if p.app.play().is_none_or(|q| q.sim.outcome == Outcome::Finished) {
            break;
        }
    }
    p.frame(16, &[What::Key(K::KeyD, false)]);
    assert_eq!(p.app.play().unwrap().sim.outcome, Outcome::Finished);
    p.wait(300);
}

#[test]
fn a_level_is_tried_finished_shared_and_raced_by_somebody_else() {
    let mut p = Player::drawing();
    floor(&mut p);
    p.tap(K::Enter);
    assert!(p.app.is_playing(), "one key, and it is being played");
    p.frame(16, &[What::Key(K::KeyD, true)]);
    p.wait(1200);
    p.frame(16, &[What::Key(K::KeyD, false)]);
    p.tap(K::Escape);
    assert_eq!(p.app.page, Page::Builder, "and one key back");
    assert_eq!(p.b().cleared, None);

    p.tap(K::Tab);
    run_to_the_goal(&mut p);
    let ticks = p.app.play().unwrap().sim.ticks;
    p.tap(K::Escape);
    assert_eq!((p.app.page, p.b().cleared), (Page::Builder, Some(ticks)));
    p.wait(1200);
    assert_eq!(p.app.library().levels.len(), 1, "it is kept by itself");
    assert_eq!(p.app.library().levels[0].cleared, Some(ticks), "with the run");

    p.press(Tap::Open(Sheet::Share));
    p.press(Tap::CopyCode);
    let code = p.app.clipboard.get().unwrap();
    let id = p.b().level().id.clone();

    // Somebody else, far away.
    let mut q = Player::with(Shelf::nowhere());
    q.app.clipboard.set(&format!("try this!! {code} it is hard"));
    q.app.open(Page::Workshop);
    q.frame(16, &[]);
    q.tap(K::ArrowRight);
    q.tap(K::Enter);
    let got = &q.app.library().levels[0];
    assert_eq!((&got.level.id, got.cleared), (&id, Some(ticks)));
    assert_eq!(got.plan.name, p.plan().name);
    // It is on show, and the first button is Play.
    q.tap(K::Enter);
    assert!(q.app.is_playing());
    run_to_the_goal(&mut q);
    q.tap(K::Escape);
    assert_eq!(q.app.page, Page::Workshop);
    assert_eq!(q.app.library().levels[0].cleared, Some(ticks), "the time to beat is still theirs");
}

/// Nobody can pass on a level they have not finished themselves, just as it is.
#[test]
fn only_a_finished_level_can_be_shared() {
    let saves = Saves::new("sharing");
    let mut p = saves.player();
    p.app.open(Page::Workshop);
    p.frame(16, &[]);
    p.tap(K::Enter);
    floor(&mut p);
    let shows = |p: &mut Player| {
        p.app.clipboard.set("nothing");
        p.press(Tap::Open(Sheet::Share));
        let there = [Tap::CopyCode, Tap::Export].map(|t| p.b().place_of(t).is_some());
        assert_eq!(there[0], there[1], "a code and a file, or neither");
        if there[0] {
            p.press(Tap::CopyCode);
            assert!(p.app.clipboard.get().unwrap().starts_with("UST"));
        }
        p.press(Tap::Close);
        there[0]
    };
    let files = || std::fs::read_dir(saves.0.join("levels/shared")).map_or(0, |d| d.count());
    assert!(!shows(&mut p));

    // The test unicorns get there, but they are not the author.
    p.tap(K::KeyN);
    p.wait(16_000);
    assert_eq!(p.b().runners(), 0);
    assert!(!shows(&mut p));
    // Nor is it enough to have done the end of it.
    p.point(p.spot(60, 17));
    p.with_key(K::ShiftLeft, K::Enter);
    run_to_the_goal(&mut p);
    p.tap(K::Escape);
    assert!(!shows(&mut p));

    // From the page itself it always begins at the start, whatever flag there is.
    p.point(p.spot(50, 17));
    p.tap(K::KeyH);
    assert!(p.b().flag.is_some());
    p.press(Tap::Open(Sheet::Share));
    p.press(Tap::Play);
    run_to_the_goal(&mut p);
    let ticks = p.app.play().unwrap().sim.ticks;
    p.tap(K::Escape);
    assert!(shows(&mut p), "now it can");
    p.press(Tap::Open(Sheet::Share));
    p.press(Tap::Export);
    p.press(Tap::Close);
    assert_eq!(files(), 1);

    // How it looks is nobody's business, but any change to what is played means finishing it again.
    p.tap(K::KeyK);
    p.wait(1000);
    assert!(shows(&mut p));
    p.see_all();
    p.tap(K::Digit2);
    p.click(40, 3);
    assert_eq!(p.b().cleared, None, "at once");
    assert!(!shows(&mut p));
    p.with_key(K::ControlLeft, K::KeyZ);
    assert!(shows(&mut p), "it is the finished one again");
    assert_eq!(p.b().cleared, Some(ticks));

    // The same on the page with all of them, where the time is kept.
    p.tap(K::Escape);
    p.press(Tap::Leave);
    assert_eq!(p.app.library().levels[0].cleared, Some(ticks));
    let text = std::fs::read_to_string(saves.0.join("levels").join(&p.app.library().levels[0].file)).unwrap();
    assert!(text.contains(&format!("\nfinished {ticks} ")), "the time is written in the file");
    let copy = |p: &mut Player| {
        p.app.clipboard.set("nothing");
        p.app.open(Page::Workshop);
        p.frame(16, &[]);
        p.tap(K::ArrowDown);
        p.tap(K::Enter);
        // Right under Play.
        p.tap(K::ArrowDown);
        p.tap(K::Enter);
        p.tap(K::Escape);
        p.app.clipboard.get().unwrap()
    };
    assert!(copy(&mut p).starts_with("UST"));
    p.app.open(Page::Workshop);
    p.frame(16, &[]);
    p.tap(K::Enter);
    p.see_all();
    p.click(40, 3);
    p.tap(K::Escape);
    p.press(Tap::Leave);
    assert_eq!(copy(&mut p), "nothing", "this one is new, and not finished");
}

#[test]
fn from_the_middle_it_is_only_practice() {
    let mut p = Player::drawing();
    floor(&mut p);
    p.point(p.spot(60, 17));
    p.with_key(K::ShiftLeft, K::Enter);
    assert!(p.app.is_playing());
    let x = p.app.play().unwrap().sim.player.body.pos.x / 64.0;
    assert!((60.0..61.0).contains(&x), "it begins at the pointer, not at {x}");
    run_to_the_goal(&mut p);
    p.tap(K::Escape);
    assert_eq!((p.app.page, p.b().cleared), (Page::Builder, None));
}

#[test]
fn unicorns_run_while_the_level_is_drawn() {
    let mut p = Player::drawing();
    p.see_all();
    p.tap(K::KeyT);
    p.wait(700);
    assert_eq!(p.b().runners(), 1);
    // The bridge is finished just ahead of it.
    p.tap(K::Digit2);
    p.drag(&[(13, 19), (30, 19), (50, 19), (66, 19)], false);
    p.wait(5000);
    assert!(p.b().runners() >= 1);
    // Whatever is done to the ground under them, they cope.
    for i in 0..40 {
        p.drag(&[(10 + i, 18), (12 + i, 14)], i % 3 == 0);
        p.wait(64);
    }
    p.tap(K::KeyT);
    assert_eq!(p.b().runners(), 0);
}

#[test]
fn a_story_level_can_be_changed() {
    let mut p = Player::with(Shelf::nowhere());
    p.app.open(Page::Remix);
    p.frame(16, &[]);
    p.tap(K::ArrowRight);
    p.tap(K::Enter);
    assert_eq!(p.app.page, Page::Builder);
    let second = p.app.levels()[1].clone();
    assert_eq!((p.b().level().w, p.b().level().spawn), (second.w, second.spawn));
    assert_eq!(p.plan().name, format!("{} again", second.name));
    // Leaving keeps it.
    p.tap(K::Escape);
    p.press(Tap::Leave);
    assert_eq!((p.app.page, p.app.library().levels.len()), (Page::Workshop, 1));
}

#[test]
fn rubbish_on_the_clipboard_is_turned_down_politely() {
    let mut p = Player::with(Shelf::nowhere());
    for text in ["", "   ", "hello", "UST", "USTzzzzzzzzzzzzzzzzzz", "size 99999999 1", "\0\0\0"] {
        p.app.clipboard.set(text);
        p.app.open(Page::Workshop);
        p.frame(16, &[]);
        p.tap(K::ArrowRight);
        p.tap(K::Enter);
        assert!(p.app.library().levels.is_empty(), "{text:?}");
    }
}

#[test]
fn a_controller_can_draw_too() {
    let mut p = Player::drawing();
    p.tap(K::Digit2);
    p.point((900.0, 400.0));
    p.frame(16, &[What::Pad(Button::South, true)]);
    p.frame(16, &[What::Stick(1.0, 0.0)]);
    p.wait(400);
    p.frame(16, &[What::Stick(0.0, 0.0), What::Pad(Button::South, false)]);
    let fresh = Plan::fresh();
    let drawn = p.plan().tiles().iter().filter(|t| !t.is_air()).count() - fresh.tiles().iter().filter(|t| !t.is_air()).count();
    assert!(drawn >= 5, "{drawn} tiles");
}

/// Everything at once, in no order at all. The level must always be one that can be made and played.
#[test]
fn mashing_everything_breaks_nothing() {
    for seed in 0..6u32 {
        let mut p = Player::drawing();
        let mut dice = seed.wrapping_mul(7919) + 11;
        let mut roll = |n: usize| (chance::roll(&mut dice) * n as f32) as usize % n;
        const KEYS: [K; 34] = [
            K::KeyB, K::KeyX, K::KeyF, K::KeyE, K::KeyV, K::KeyR, K::KeyQ, K::KeyG, K::KeyJ, K::KeyT, K::KeyN, K::KeyK, K::KeyC, K::KeyH, K::Digit1, K::Digit2, K::Digit3, K::Digit4,
            K::Digit5, K::Digit9, K::PageDown, K::Delete, K::Escape, K::ControlLeft, K::ShiftLeft, K::KeyZ, K::KeyY, K::KeyD, K::KeyA, K::BracketRight, K::ArrowLeft, K::KeyS, K::Tab, K::F1,
        ];
        let mut held: Vec<K> = Vec::new();
        for n in 0..900 {
            let what = match roll(12) {
                0..=4 => What::Mouse(roll(1920) as f32, roll(1080) as f32),
                5 => What::Click(true),
                6 => What::Click(false),
                7 => What::Right(roll(2) == 0),
                8 => What::Wheel(0.0, roll(5) as f32 - 2.0),
                9 => What::Char(['a', '#', '\u{1F984}', ' '][roll(4)]),
                _ if held.len() > 3 => What::Key(held.remove(0), false),
                _ => {
                    let k = KEYS[roll(KEYS.len())];
                    held.push(k);
                    What::Key(k, true)
                }
            };
            p.frame(8, &[what]);
            // Wherever that led, back to drawing.
            match p.app.page {
                Page::Builder => {}
                Page::Level => p.tap(K::Escape),
                _ => p = Player::drawing(),
            }
            if n % 50 == 0 && p.app.page == Page::Builder {
                let level = p.plan().to_level().unwrap_or_else(|e| panic!("seed {seed}, after {n}: {e}"));
                assert_eq!(Plan::from_level(&level).to_level().unwrap().id, level.id);
                assert!(p.plan().size().0 >= LEAST.0 && p.plan().size().0 <= MOST.0);
            }
        }
    }
}

/// So that a tool can be pressed by its button as well as by its key.
#[test]
fn every_tool_has_a_button() {
    let mut p = Player::drawing();
    for t in [Tool::Box, Tool::Fill, Tool::Rub, Tool::Select, Tool::Draw] {
        p.press(Tap::Tool(t));
    }
    p.press(Tap::Tool(Tool::Box));
    p.see_all();
    p.drag(&[(20, 5), (25, 8)], false);
    assert_eq!(p.plan().tiles().iter().filter(|t| !t.is_air()).count() - Plan::fresh().tiles().iter().filter(|t| !t.is_air()).count(), 24);
}

/// There is only room for so many of those tiles. When a huge level goes somewhere else it needs new ones for all of it.
#[test]
fn a_big_level_can_move_to_another_place_with_all_its_joins() {
    let mut plan = Plan::blank(MOST.0, MOST.1);
    plan.fill((0, 9, MOST.0, MOST.1 - 9), ROCK);
    for n in 0..4000 {
        let at = |k: u32, most: i32| (chance::at(n, 1, k) * most as f32) as i32;
        plan.fill((at(1, MOST.0 - 4), 12 + at(2, MOST.1 - 16), 1 + at(3, 4), 1 + at(4, 4)), Tile::flat(Material::Wood));
    }
    (plan.spawn, plan.goal) = ((5, 9), (480, 9));
    let mut p = Player::changing(&plan);
    let sheet = ART.layers() - 1;
    let joined = |p: &mut Player| {
        let quads = p.app.orders.scenery.take().expect("it is drawn anew");
        quads.iter().filter(|q| q.kind & 0xff == SPRITE && q.kind >> 8 & 0xff == sheet).count()
    };
    let before = joined(&mut p);
    p.press(Tap::Open(Sheet::About));
    p.press(Tap::Biome(2));
    let after = joined(&mut p);
    p.tap(K::Escape);
    // A shuffle makes all of it once more, and by now there is room for certain.
    p.tap(K::KeyK);
    assert_eq!(after, joined(&mut p), "some were left out at first");
    assert!(before > 10_000 && after * 10 > before * 9, "{before}, then {after}");
}

/// Every stroke makes the level anew, so on the biggest there is that has to be quick, with unicorns running as well.
#[test]
fn drawing_on_the_biggest_level_keeps_up() {
    let mut plan = Plan::blank(MOST.0, MOST.1);
    for y in (9..MOST.1).step_by(8) {
        plan.fill((0, y, MOST.0, 3), ROCK);
        plan.fill((y % 60 + 20, y, 6, 3), Tile::AIR);
    }
    (plan.spawn, plan.goal) = ((5, 9), (480, 193));
    let mut p = Player::changing(&plan);
    p.tap(K::KeyT);
    p.wait(1500);
    p.tap(K::Digit2);
    for ramps in [false, true] {
        if ramps {
            p.tap(K::KeyR);
        }
        // Not over the same ground again.
        let top = if ramps { 540.0 } else { 300.0 };
        p.point((400.0, top));
        p.frame(8, &[What::Click(true)]);
        let mut worst = Duration::ZERO;
        let began = Instant::now();
        for i in 0..60 {
            let one = Instant::now();
            p.frame(8, &[What::Mouse(400.0 + i as f32 * 14.0, top + (i % 9) as f32 * 20.0)]);
            worst = worst.max(one.elapsed());
        }
        let each = began.elapsed() / 60;
        p.frame(8, &[What::Click(false)]);
        println!("a stroke on {} x {} takes {each:?} a frame, {worst:?} at worst. Ramps: {ramps}", MOST.0, MOST.1);
        // Generous, for this is not a release build and the machine may be busy.
        assert!(each < Duration::from_millis(250), "{each:?} a frame. Ramps: {ramps}");
    }
}

/// A folder of saves, gone when the test is over.
struct Saves(std::path::PathBuf);

impl Saves {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("unicorn-builder-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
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

#[test]
fn levels_are_there_another_day_even_if_the_game_is_closed_in_the_middle() {
    let saves = Saves::new("kept");
    let mut p = saves.player();
    p.app.open(Page::Workshop);
    p.frame(16, &[]);
    p.tap(K::Enter);
    p.press(Tap::Open(Sheet::About));
    p.press(Tap::Type(unicorn::game::build::builder::Field::By));
    "Tony".chars().for_each(|c| p.frame(8, &[What::Char(c)]));
    p.tap(K::Enter);
    p.press(Tap::Close);
    floor(&mut p);
    let drawn = p.plan().clone();
    p.frame(16, &[What::Close]);

    let mut p = saves.player();
    assert!(p.app.library().levels.is_empty(), "nothing is read before it is wanted");
    p.app.open(Page::Workshop);
    let kept = &p.app.library().levels[0];
    assert_eq!((kept.plan.id(), &kept.plan.name, kept.plan.by.as_str()), (drawn.id(), &drawn.name, "Tony"));
    // And the next one is signed already.
    p.frame(16, &[]);
    p.tap(K::Enter);
    assert_eq!(p.plan().by, "Tony");
}

#[test]
fn a_level_file_can_be_dropped_on_the_window() {
    let saves = Saves::new("dropped");
    let mut plan = Plan::fresh();
    plan.name = "From a Friend".into();
    let (good, bad) = (saves.0.join("friend.lvl"), saves.0.join("holiday.txt"));
    std::fs::write(&good, plan.to_text()).unwrap();
    std::fs::write(&bad, "Dear diary").unwrap();
    let mut p = Player::with(Shelf::nowhere());
    for f in [&good, &bad] {
        unicorn::engine::input::drop_file(f.clone());
        p.frame(16, &[What::Dropped]);
        assert_eq!(p.app.page, Page::Workshop);
        assert_eq!(p.app.library().levels.len(), 1);
    }
    assert_eq!(p.app.library().levels[0].plan.name, "From a Friend");
}
