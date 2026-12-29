//! The whole game apart from the window: which screen is showing and what leads to what.

use super::biome::{self, BIOMES};
use super::build::builder::{Builder, Desk, Wish};
use super::build::code;
use super::build::library::Library;
use super::build::names::a_name;
use super::build::plan::{Plan, SEEDS};
use super::build::workshop::{self, A_PAGE, Own, Workshop};
use super::carnival;
use super::crowd::Crowd;
use super::gifts::{self, Giving, Told};
use super::hud::{Hud, timing, verdict};
use super::menu::{Ask, Menu, Pen};
use super::outro::{Outro, rehearse};
use super::pages::{self, Finished};
use super::photo::Photo;
use super::play::{HALF_SCREEN, Play, Signal};
use super::review::{self, Review};
use super::save::{
    Audience, CAPS, Done, Ghosts, Kept, Leg, Medal, Medals, Open, Records, Rival, Runs, Settings, Shelf, long_clock,
};
use super::story::Story;
use super::trace::{Attempt, Take, Trace};
use super::view::{Cues, Scenery, View};
use crate::engine::art::Art;
use crate::engine::assets;
use crate::engine::audio::Audio;
use crate::engine::canvas::{Canvas, Colour};
use crate::engine::clipboard::Clipboard;
use crate::engine::gfx::{Camera, Quad, SCREEN, VSync};
use crate::engine::input::{self, Act, Bindings, Hands, Happened, KeyCode, What};
use crate::engine::text::{Align, Style, Type};
use crate::sim::bot;
use crate::sim::level::Level;
use crate::sim::mods::Mods;
use crate::sim::tape::Tape;
use crate::sim::{HEARTS, PLAY_RATE, V2, finish};
use std::collections::{BTreeMap, VecDeque};
use std::ops::Range;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

pub const TRIAL_HP: i32 = 5;
/// A finished run of at least this many levels is one of the whole story, however long the story has grown since.
const FULL_STORY: usize = 30;
/// The outro has the song that every biome's first tune comes back in.
pub const FINALE: &str = "rainbow/Every Colour";
/// How much closer the picture comes as the goal is touched.
const CLOSER: f32 = 0.32;
/// Failed attempts kept for each level of a run that is put aside.
const FAILURES_KEPT: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Main,
    Difficulty,
    Levels,
    Carnival,
    Settings,
    Controls,
    Level,
    Review,
    Story,
    Outro,
    Complete,
    /// The levels the player has made or been sent.
    Workshop,
    /// The game's own levels, to make a copy of one.
    Remix,
    Builder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Fullscreen,
    VSync,
    FrameCap,
    ShowFps,
    SlowFinish,
    Ghost,
    Audience,
    Sfx,
    Music,
    /// Which song is playing. Changing it asks for another.
    Song,
}

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Do {
    Open(Page),
    /// Start a story run with this much health.
    Start(i32),
    /// Go back to the story run that was put aside.
    Continue,
    /// Start the carnival's whole show.
    Show,
    /// Go back to the show that was put aside.
    ShowAgain,
    Trial(usize),
    Choose(usize),
    /// On from a story screen.
    GoOn,
    Resume,
    Restart,
    Leave,
    Back,
    Next,
    /// Look at where the time went.
    Review,
    /// Act out a piece of advice.
    Fix(usize),
    /// Show the run just finished again.
    Watch,
    Quit,
    Set(Setting),
    Bind(Act),
    DefaultControls,
    /// Something with the player's own levels.
    Own(Own),
}

/// A level being played that is not one of the game's.
struct Trying {
    /// Straight from the builder, which is where it goes back to.
    drawing: bool,
    /// From the middle of the level, so that it counts for nothing.
    practice: bool,
    /// The run that came with it, and how many ticks that took.
    run: Option<Arc<Tape>>,
    beat: Option<u32>,
}

/// A run through every level of the story, or every course of the carnival.
#[derive(Default)]
struct Run {
    hp: i32,
    /// Of the carnival, not the story.
    show: bool,
    /// Where in the list of levels it starts, and where it is over.
    levels: Range<usize>,
    /// The gift taken at each story screen so far.
    gifts: Vec<usize>,
    /// Every level so far, as it was played.
    tape: Vec<Take>,
    /// The choice made on the story screen being shown.
    chosen: Option<usize>,
    /// The best run there was before this one was finished.
    best: Option<Done>,
}

impl Run {
    fn ticks(&self) -> u64 {
        self.tape.iter().map(|t| t.ticks).sum()
    }

    /// The level that comes next.
    fn next(&self) -> usize {
        self.tape.last().map_or(self.levels.start, |t| t.level + 1)
    }
}

pub struct Results {
    pub ticks: u32,
    pub medal: Option<Medal>,
    pub words: String,
}

/// Who there is to race in a trial. Worked out away from the game's own thread.
#[derive(Default)]
struct Rivals {
    best: Option<Trace>,
    author: Option<Trace>,
}

/// What the window has to do after an update.
#[derive(Debug, Default)]
pub struct Orders {
    pub quit: bool,
    pub display_changed: bool,
    pub scenery: Option<Vec<Quad>>,
}

pub struct App {
    pub canvas: Canvas,
    pub text: Type,
    pub camera: Camera,
    pub settings: Settings,
    pub orders: Orders,
    /// Drawn in the corner when asked for.
    pub fps: String,
    art: Arc<Art>,
    /// The story's levels and then the carnival's courses, and where those begin.
    levels: Vec<Arc<Level>>,
    carnival: usize,
    /// The level played last, to know a new one from another go.
    last_level: Option<usize>,
    medals: BTreeMap<String, Medals>,
    story: Story,
    records: Records,
    ghosts: Ghosts,
    runs: Runs,
    shelf: Shelf,
    audio: Audio,
    hands: Hands,
    queue: VecDeque<Happened>,
    menu: Menu<Do>,
    pub page: Page,
    /// Where Settings goes back to.
    paused: bool,
    waiting_for: Option<Act>,
    play: Option<Play>,
    scenery: Scenery,
    cues: Option<Cues>,
    hud: Option<Hud>,
    run: Option<Run>,
    results: Option<Results>,
    photo: Option<Photo>,
    rivals: Rivals,
    coming: Option<Receiver<Rivals>>,
    review: Option<Review>,
    /// What moves on a story screen.
    giving: Option<Giving>,
    outro: Option<Outro>,
    /// Read when it is first wanted. Every run in it is played through to see that it is true, and nobody should wait for
    /// that who only came to play.
    library: Library,
    library_read: bool,
    workshop: Workshop,
    builder: Option<Builder>,
    trying: Option<Trying>,
    pub clipboard: Clipboard,
    /// How close the picture is, 1 being as usual.
    zoom: f32,
    last: Instant,
    pub autoplay: Option<bot::Style>,
}

impl App {
    pub fn new(art: Arc<Art>, shelf: Shelf, audio: Audio, now: Instant) -> Result<Self, String> {
        let mut levels = super::levels()?;
        if levels.is_empty() {
            return Err("there are no levels".into());
        }
        let carnival = levels.len();
        levels.extend(super::courses()?);
        let mut medals = Medals::all(&assets::text("levels/times.json"))?;
        medals.append(&mut Medals::all(&assets::text("courses/times.json"))?);
        if let Some(l) = levels.iter().find(|l| !medals.contains_key(&l.id)) {
            return Err(format!("times.json has no times for level {}", l.id));
        }
        let settings = shelf.settings();
        audio.set_volumes(settings.sfx, settings.music);
        Ok(Self {
            canvas: Canvas::default(),
            text: Type::default(),
            camera: Camera::default(),
            settings,
            orders: Orders::default(),
            fps: String::new(),
            art,
            levels,
            carnival,
            medals,
            story: Story::parse(&assets::text("story.json"))?,
            records: shelf.records(),
            ghosts: shelf.ghosts(),
            library: Library::open(&Shelf::nowhere()),
            library_read: false,
            workshop: Workshop::default(),
            builder: None,
            trying: None,
            clipboard: Clipboard::default(),
            runs: shelf.runs(),
            shelf,
            audio,
            hands: Hands::default(),
            queue: VecDeque::new(),
            menu: Menu::default(),
            page: Page::Main,
            paused: false,
            waiting_for: None,
            play: None,
            scenery: Scenery::default(),
            cues: None,
            hud: None,
            run: None,
            results: None,
            photo: None,
            rivals: Rivals::default(),
            coming: None,
            review: None,
            giving: None,
            outro: None,
            zoom: 1.0,
            last_level: None,
            last: now,
            autoplay: None,
        })
    }

    pub fn levels(&self) -> &[Arc<Level>] {
        &self.levels
    }

    pub fn play(&self) -> Option<&Play> {
        self.play.as_ref()
    }

    pub fn builder(&self) -> Option<&Builder> {
        self.builder.as_ref()
    }

    /// The player's own levels, once they have been to the page with them.
    pub fn library(&self) -> &Library {
        &self.library
    }

    fn read_library(&mut self) {
        if !std::mem::replace(&mut self.library_read, true) {
            let began = Instant::now();
            self.library = Library::open(&self.shelf);
            log::info!("{} levels read after {:?}", self.library.levels.len(), began.elapsed());
        }
    }

    /// Story runs finished so far, and whether one is waiting to be continued.
    pub fn runs(&self) -> &Runs {
        &self.runs
    }

    /// Whether the mouse pointer is any use right now.
    pub fn wants_pointer(&self) -> bool {
        !self.is_playing() && self.page != Page::Outro && !(self.photo.is_some() && self.run.is_some())
    }

    pub fn is_playing(&self) -> bool {
        self.page == Page::Level && !self.paused && self.photo.is_none()
    }

    pub fn open(&mut self, page: Page) {
        if matches!(page, Page::Workshop | Page::Remix | Page::Builder) {
            self.read_library();
        }
        // The original has the hardest difficulty chosen to begin with.
        self.menu.turn_to(if page == Page::Difficulty { 2 } else { 0 });
        self.page = page;
        if !matches!(page, Page::Level | Page::Settings | Page::Controls | Page::Review) {
            (self.play, self.paused, self.results, self.photo) = (None, false, None, None);
            self.trying = None;
        }
        if page != Page::Review {
            self.review = None;
        }
        if page != Page::Outro {
            self.outro = None;
        }
        self.giving = if page == Page::Story { self.gifts_to_give() } else { None };
        let music = match &self.play {
            Some(p) => Some(BIOMES[biome::of(p.level())].key),
            None => (page == Page::Outro).then_some(FINALE),
        };
        self.audio.set_music(music);
        self.audio.set_tempo(1.0);
    }

    fn enter_level(&mut self, index: usize, hp: i32, mods: Mods, now: Instant) {
        self.trying = None;
        self.enter(self.levels[index].clone(), index, hp, mods, now);
    }

    fn enter(&mut self, level: Arc<Level>, index: usize, hp: i32, mods: Mods, now: Instant) {
        self.scenery = Scenery::new(&level, &self.art);
        self.orders.scenery = Some(std::mem::take(&mut self.scenery.quads));
        let title = carnival::title(&level);
        let mut play = Play::new(level.clone(), index, hp, mods, now);
        play.crowd = Crowd::new(&level, BIOMES[biome::of(&level)].eyes, self.settings.audience);
        play.slows = self.settings.slow_finish;
        if let Some(style) = self.autoplay {
            play.autoplay(style);
        }
        self.cues = Some(Cues::new(&play));
        self.hud = Some(Hud::new(hp, title));
        if self.last_level.replace(index) != Some(index) {
            self.audio.fresh();
        }
        self.play = Some(play);
        (self.paused, self.results, self.photo, self.zoom) = (false, None, None, 1.0);
        self.hands.forget_presses();
        self.call_rivals(&level);
        self.open(Page::Level);
    }

    /// Whether there is a level at this place in the list for somebody at the one before to go on to.
    fn may_go_to(&self, i: usize) -> bool {
        if i <= self.carnival { i < self.carnival } else { i - self.carnival < self.courses_open() }
    }

    /// Finds out where your best run and the author's went. It takes a few hundredths of a second, so
    /// it is done to one side.
    fn call_rivals(&mut self, level: &Arc<Level>) {
        self.rivals = Rivals::default();
        self.coming = None;
        if self.run.is_some() {
            return;
        }
        let (tell, coming) = channel();
        let best = self.records.best(&level.id).zip(self.ghosts.kept(level).cloned());
        let level = level.clone();
        let own = self.trying.as_ref().map(|t| t.run.clone().filter(|_| !t.practice));
        std::thread::spawn(move || {
            let mods = Mods::default();
            let tape = best.and_then(|(ticks, kept)| kept.finish(&level, TRIAL_HP, &mods, ticks));
            let best = tape.map(|t| Attempt::replay(t, &level, TRIAL_HP, &mods).trace);
            let author = match own {
                None => Some(author(&level)),
                Some(run) => run.map(|t| Attempt::replay((*t).clone(), &level, HEARTS, &mods).trace),
            };
            let _ = tell.send(Rivals { best: best.filter(|t| !t.died), author });
        });
        self.coming = Some(coming);
    }

    // ------------------------------------------------------------ the player's own levels

    /// Medals for the level being played, if there is anything to go by.
    fn medals_of(&self, level: &Level) -> Option<Medals> {
        match &self.trying {
            Some(t) => t.beat.filter(|_| !t.practice).map(Medals::against),
            None => self.medals.get(&level.id).copied(),
        }
    }

    /// Opens the builder with a plan in it.
    fn draw_on(&mut self, plan: Plan, file: Option<String>, now: Instant) {
        self.run = None;
        self.builder = Some(Builder::new(plan, file, &self.art, now));
        self.hands.forget_presses();
        self.open(Page::Builder);
        self.audio.fresh();
    }

    /// Plays what is in the builder, from the start or from somewhere else.
    fn try_out(&mut self, from: Option<(i32, i32)>, now: Instant) {
        let Some(b) = &mut self.builder else { return };
        let start = b.plan.spawn;
        let level = match b.plan.to_level() {
            Ok(l) => Arc::new(if let Some(at) = from { l.begun_at(at) } else { l }),
            Err(e) => return log::error!("{e}"),
        };
        let trying = Trying { drawing: true, practice: from.is_some_and(|f| f != start), run: b.plan.finish.as_ref().filter(|_| b.cleared.is_some()).map(|f| f.tape.clone()), beat: b.cleared };
        (self.run, self.trying) = (None, Some(trying));
        self.enter(level, self.levels.len(), HEARTS, Mods::default(), now);
    }

    /// Back to the builder, which shows the way the last attempt went.
    fn back_to_drawing(&mut self, now: Instant) {
        if let (Some(b), Some(play)) = (&mut self.builder, &mut self.play) {
            // Whoever has only just started over is asking about the attempt before.
            let brief = play.attempt.trace.ticks() < PLAY_RATE.hz() / 2;
            let trace = play.failed.pop().filter(|_| brief).map_or_else(|| std::mem::take(&mut play.attempt.trace), |a| a.trace);
            let at = trace.points.last().map_or(play.sim.player.body.pos, |p| V2::new(p.x as f64, p.y as f64));
            b.tried(trace, at);
        }
        self.hands.forget_presses();
        self.zoom = 1.0;
        self.open(Page::Builder);
        if let Some(b) = &mut self.builder {
            b.come_back(&self.art, now);
        }
    }

    /// Whether it was the builder that sent the player into this level.
    fn is_drawing(&self) -> bool {
        self.trying.as_ref().is_some_and(|t| t.drawing)
    }

    /// Puts what is in the builder somewhere safe.
    fn keep_drawing(&mut self) {
        let Some(b) = self.builder.as_mut().filter(|b| b.unsaved) else { return };
        match self.library.keep(b.file.as_deref(), &b.plan) {
            Ok(file) => (b.file, b.unsaved) = (Some(file), false),
            Err(e) => {
                log::warn!("the level could not be kept: {e}");
                // Not again every frame.
                b.unsaved = false;
            }
        }
        if !b.plan.by.is_empty() && b.plan.by != self.settings.maker {
            self.settings.maker.clone_from(&b.plan.by);
            self.shelf.keep_settings(&self.settings);
        }
    }

    /// Lets go of the builder, and shows the player's levels.
    fn leave_drawing(&mut self) {
        if let Some(b) = &mut self.builder {
            b.close();
        }
        self.keep_drawing();
        let file = self.builder.take().and_then(|b| b.file);
        self.workshop.picked = None;
        self.workshop.page = file.and_then(|f| self.library.levels.iter().position(|k| k.file == f)).map_or(0, |i| i / A_PAGE);
        self.open(Page::Workshop);
    }

    /// Takes in a level from somebody else, whether it is a code or a whole file.
    fn take_in(&mut self, text: &str) {
        let kept = code::read(text).and_then(|plan| self.library.keep(None, &plan));
        match kept {
            Ok(file) => {
                let name = self.library.find(&file).map_or(String::new(), |k| k.plan.name.clone());
                self.workshop.say(format!("Here it is: {name}"));
                (self.workshop.picked, self.workshop.page, self.workshop.sure) = (Some(file), 0, false);
                self.audio.play_home("sfx_sparkle", 0.0);
            }
            Err(e) => {
                self.workshop.say(e);
                self.audio.play("sfx_hurt", 0.0);
            }
        }
        self.menu.turn_to(0);
    }

    /// Files have been dropped on the window.
    fn take_dropped(&mut self) {
        let files = input::dropped();
        if files.is_empty() {
            return;
        }
        if self.page == Page::Builder {
            self.leave_drawing();
        }
        self.open(Page::Workshop);
        for f in files {
            // Nothing that is a level is anywhere near this big.
            let small = std::fs::metadata(&f).is_ok_and(|m| m.len() < 4_000_000);
            match std::fs::read_to_string(&f) {
                Ok(text) if small => self.take_in(&text),
                _ => self.workshop.say("That file is not a level."),
            }
        }
    }

    fn own(&mut self, what: Own, now: Instant) {
        let picked = self.workshop.picked.as_ref().and_then(|f| self.library.find(f));
        self.workshop.sure = false;
        match what {
            Own::New => {
                let mut plan = Plan::fresh();
                let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis() as u32);
                (plan.name, plan.by, plan.scatter.seed) = (a_name(seed), self.settings.maker.clone(), seed % SEEDS);
                self.draw_on(plan, None, now);
            }
            Own::Paste => match self.clipboard.get().filter(|t| !t.trim().is_empty()) {
                Some(text) => self.take_in(&text),
                None => self.workshop.say("There is no text on the clipboard. Copy a code first."),
            },
            Own::Remix(i) => {
                if let Some(l) = self.levels.get(i) {
                    let mut plan = Plan::from_level(l);
                    plan.by.clone_from(&self.settings.maker);
                    plan.name = format!("{} again", plan.name);
                    self.draw_on(plan, None, now);
                    // It is worth keeping as it is.
                    if let Some(b) = &mut self.builder {
                        b.unsaved = true;
                    }
                }
            }
            Own::Folder => self.show_folder(self.library.folder().map(std::path::Path::to_path_buf)),
            Own::Pick(i) => {
                self.workshop.picked = self.library.levels.get(i).map(|k| k.file.clone());
                self.menu.turn_to(0);
            }
            Own::Play => {
                if let Some(k) = picked {
                    let trying = Trying { drawing: false, practice: false, run: k.plan.finish.as_ref().map(|f| f.tape.clone()), beat: k.cleared };
                    let level = k.level.clone();
                    (self.run, self.trying) = (None, Some(trying));
                    self.enter(level, self.levels.len(), HEARTS, Mods::default(), now);
                }
            }
            Own::Draw => {
                if let Some(k) = picked {
                    let (plan, file) = (k.plan.clone(), k.file.clone());
                    self.draw_on(plan, Some(file), now);
                }
            }
            Own::Copy => {
                if let Some(k) = picked {
                    let mut plan = k.plan.clone();
                    plan.name = format!("{} copy", plan.name);
                    match self.library.keep(None, &plan) {
                        Ok(file) => {
                            (self.workshop.picked, self.workshop.page) = (Some(file), 0);
                            self.workshop.say("This is the copy.");
                        }
                        Err(e) => self.workshop.say(e),
                    }
                }
            }
            Own::Code => {
                if let Some(k) = picked {
                    let words = match code::share(&k.plan) {
                        Ok(code) if self.clipboard.set(&code) => format!("Copied, {} letters. Paste it anywhere.", code.len()),
                        Ok(_) => "The clipboard is busy. Try again.".into(),
                        Err(e) => e,
                    };
                    self.workshop.say(words);
                }
            }
            Own::Bin => {
                self.workshop.sure = true;
                self.menu.turn_to(0);
            }
            Own::ReallyBin => {
                if let Some(f) = self.workshop.picked.take()
                    && self.library.remove(&f)
                {
                    self.workshop.say("Gone. It is in the folder called removed, if you want it back.");
                }
                self.menu.turn_to(0);
            }
            Own::Unpick => {
                self.workshop.picked = None;
                self.menu.turn_to(0);
            }
            Own::Turn(by) => {
                let last = self.library.levels.len().saturating_sub(1) / A_PAGE;
                self.workshop.page = (self.workshop.page as i32 + by).clamp(0, last as i32) as usize;
            }
        }
    }

    /// Opens the folder with the player's levels in the system's own window.
    fn show_folder(&self, folder: Option<std::path::PathBuf>) {
        let Some(folder) = folder else { return };
        let with = if cfg!(windows) { "explorer" } else { "xdg-open" };
        if let Err(e) = std::process::Command::new(with).arg(folder).spawn() {
            log::warn!("the folder could not be opened: {e}");
        }
    }

    pub fn start_trial(&mut self, index: usize, now: Instant) {
        self.run = None;
        self.enter_level(index, TRIAL_HP, Mods::default(), now);
    }

    pub fn start_run(&mut self, hp: i32, now: Instant) {
        self.begin(false, hp, now);
    }

    fn begin(&mut self, show: bool, hp: i32, now: Instant) {
        let run = self.new_run(show, hp);
        let first = run.next();
        self.run = Some(run);
        self.enter_level(first, hp, self.story.rules(hp, &[]), now);
    }

    /// A run of the story or of the whole show, before its first level.
    fn new_run(&self, show: bool, hp: i32) -> Run {
        Run { hp, show, levels: if show { self.carnival..self.levels.len() } else { 0..self.carnival }, ..Run::default() }
    }

    /// The carnival opens once the story has been finished, one way or the other.
    pub fn carnival_is_open(&self) -> bool {
        let story = &self.levels[..self.carnival];
        self.runs.done.iter().any(|d| d.splits.len() >= FULL_STORY) || story.iter().all(|l| self.records.best(&l.id).is_some())
    }

    fn courses_open(&self) -> usize {
        carnival::open(&self.levels[self.carnival..], &self.records)
    }

    /// Goes back to a run that was put aside.
    fn carry_on(&mut self, show: bool, now: Instant) {
        let Some(open) = self.runs.aside(show).clone() else { return };
        // Only presses were kept. Playing them through again shows where they led.
        let (levels, story) = (&self.levels, &self.story);
        let place = |id: &str| levels.iter().position(|l| l.id == id);
        let jobs: Vec<(usize, &Leg)> = open.legs.iter().filter_map(|l| Some((place(&l.level)?, l))).collect();
        let revive = |(i, leg): (usize, &Leg)| {
            let level = &levels[i];
            let mods = story.rules(open.hp, &open.gifts[..given(levels, story, i).min(open.gifts.len())]);
            let play = |t| Attempt::replay(t, level, open.hp, &mods);
            Take {
                level: i,
                split: leg.split,
                ticks: leg.ticks,
                tries: leg.tries,
                run: leg.run.finish(level, open.hp, &mods, leg.split).map(play).unwrap_or_default(),
                failed: leg.failed.iter().filter_map(|k| k.failure(level)).map(play).collect(),
            }
        };
        let tape: Vec<Take> = std::thread::scope(|s| {
            let revive = &revive;
            let all: Vec<_> = jobs.into_iter().map(|j| s.spawn(move || revive(j))).collect();
            all.into_iter().filter_map(|t| t.join().ok()).collect()
        });
        // The gift for the next level may have been taken already.
        let chosen = (open.gifts.len() > tape.last().map_or(0, |t| given(levels, story, t.level))).then(|| *open.gifts.last().unwrap_or(&0));
        self.run = Some(Run { gifts: open.gifts, tape, chosen, ..self.new_run(show, open.hp) });
        self.move_on(now);
    }

    /// Puts the run somewhere safe, after every level and every gift.
    fn keep_run(&mut self) {
        let Some(run) = self.run.as_ref().filter(|_| self.autoplay.is_none()) else { return };
        let leg = |t: &Take| {
            let level = &self.levels[t.level];
            let last = t.failed.len().saturating_sub(FAILURES_KEPT);
            Leg {
                level: level.id.clone(),
                split: t.split,
                ticks: t.ticks,
                tries: t.tries,
                run: Kept::new(level, &t.run.tape),
                failed: t.failed[last..].iter().map(|f| Kept::new(level, &f.tape)).collect(),
            }
        };
        let open = Some(Open { hp: run.hp, gifts: run.gifts.clone(), legs: run.tape.iter().map(leg).collect() });
        *self.runs.aside(run.show) = open;
        self.shelf.keep_runs(&self.runs);
    }

    /// After a level in a run: a story screen, the next level, or the end.
    fn move_on(&mut self, now: Instant) {
        let Some(run) = &mut self.run else { return self.open(Page::Main) };
        let next = run.next();
        if !run.levels.contains(&next) {
            return self.watch();
        }
        if run.chosen.is_none() && self.story.before(&self.levels[next].id).is_some() {
            return self.open(Page::Story);
        }
        run.chosen = None;
        let (hp, mods) = (run.hp, self.story.rules(run.hp, &run.gifts));
        self.enter_level(next, hp, mods, now);
    }

    /// The clips for the story screen that comes next.
    fn gifts_to_give(&self) -> Option<Giving> {
        let began = Instant::now();
        let run = self.run.as_ref()?;
        let level = self.levels.get(run.next())?;
        let scene = self.story.before(&level.id)?;
        let giving = Giving::new(&scene.choices, self.story.rules(run.hp, &run.gifts), &BIOMES[biome::of(level)], &self.art, self.last);
        log::info!("gifts ready after {:?}", began.elapsed());
        giving.inspect_err(|e| log::error!("{e}")).ok()
    }

    /// Shows the whole run again.
    fn watch(&mut self) {
        let began = Instant::now();
        let outro = self.run.as_ref().and_then(|r| Outro::new(&r.tape, &self.levels, &self.art, &mut self.text));
        log::info!("outro ready after {:?}", began.elapsed());
        let Some(mut outro) = outro else { return self.open(Page::Complete) };
        self.orders.scenery = Some(std::mem::take(&mut outro.quads));
        self.outro = Some(outro);
        self.open(Page::Outro);
    }

    /// The run is over: remember it.
    fn run_finished(&mut self) {
        let Some(run) = self.run.as_mut() else { return };
        run.best = self.runs.best(run.hp, run.levels.len()).cloned();
        if self.autoplay.is_some() {
            return;
        }
        let splits = run.tape.iter().map(|t| (self.levels[t.level].id.clone(), t.ticks)).collect();
        self.runs.done.push(Done { hp: run.hp, ticks: run.ticks(), gifts: run.gifts.clone(), splits });
        *self.runs.aside(run.show) = None;
        self.shelf.keep_runs(&self.runs);
    }

    fn finished(&mut self) {
        let Some(play) = &mut self.play else { return };
        self.audio.play_at("sfx_shutter", 1.0);
        self.audio.play_home("sfx_goal", 0.0);
        let mut photo = Photo::new(&play.sim);
        let ticks = play.sim.ticks;
        if let Some(run) = &mut self.run {
            let spent = (play.lost + ticks) as u64;
            run.tape.push(Take {
                level: play.index,
                run: std::mem::take(&mut play.attempt),
                failed: std::mem::take(&mut play.failed),
                split: ticks,
                tries: play.tries,
                ticks: spent,
            });
            self.photo = Some(photo);
            if run.levels.end > play.index + 1 { self.keep_run() } else { self.run_finished() }
            return;
        }
        let level = play.level().clone();
        let own = self.trying.as_ref();
        let medals = match own {
            Some(t) => t.beat.filter(|_| !t.practice).map(Medals::against),
            None => Some(self.medals[&level.id]),
        };
        let old = if own.is_some_and(|t| t.drawing) { own.and_then(|t| t.beat) } else { self.records.best(&level.id) };
        let (medal, mut words) = verdict(ticks, old, medals.as_ref());
        // The game keeps no times of a level that is still being drawn: the best run goes with the level itself.
        let (practice, drawing) = own.map_or((false, false), |t| (t.practice, t.drawing));
        if practice {
            words = "From the middle of the level,\nso it does not count.".into();
        }
        if let Some(best) = &self.rivals.best {
            photo.race("Your best", best, 0);
        }
        if let (Some(author), Some(medals)) = (&self.rivals.author, &medals) {
            // Nobody has driven the medal times, so the author sets off that much later.
            let late = |m: Medal| medals.time(m) as i64 - author.ticks() as i64;
            for m in Medal::ALL.into_iter().filter(|m| medal.is_none_or(|won| *m >= won) && *m != Medal::Bronze) {
                photo.race(m.name(), author, if m == Medal::Author { 0 } else { late(m) });
            }
        }
        // A bot's time is not the player's.
        let by_hand = play.bot.is_none() && !practice;
        if by_hand && drawing {
            if let (Some(b), Some(t)) = (&mut self.builder, &mut self.trying) {
                b.finished(&play.attempt.tape, ticks);
                if t.beat.is_none_or(|b| ticks < b) {
                    (t.beat, t.run) = (Some(ticks), Some(Arc::new(play.attempt.tape.clone())));
                }
            }
        } else if by_hand && self.records.submit(&level.id, ticks) {
            // Nobody had been to the end of it before, so this is what others have to beat.
            if self.trying.as_ref().is_some_and(|t| t.beat.is_none())
                && let Some(k) = self.library.levels.iter().find(|k| k.level.id == level.id)
            {
                let (file, mut plan) = (k.file.clone(), k.plan.clone());
                if plan.finished_by(&play.attempt.tape).is_some()
                    && let Err(e) = self.library.keep(Some(&file), &plan)
                {
                    log::warn!("the run could not be kept: {e}");
                }
            }
            self.shelf.keep_records(&self.records);
            self.ghosts.keep(&level, &play.attempt.tape);
            self.shelf.keep_ghosts(&self.ghosts);
            self.rivals.best = Some(play.attempt.trace.clone());
            if medal.is_some() {
                self.audio.play_home("sfx_medal", 0.0);
            }
        }
        self.photo = Some(photo);
        self.results = Some(Results { ticks, medal, words });
        self.menu.turn_to(0);
    }

    fn pause(&mut self, yes: bool, now: Instant) {
        self.paused = yes;
        self.menu.turn_to(0);
        if let (false, Some(p)) = (yes, &mut self.play) {
            p.resume(now);
            self.hands.forget_presses();
        }
    }

    fn act(&mut self, what: Do, now: Instant) {
        match what {
            Do::Open(p) => self.open(p),
            Do::Start(hp) => self.start_run(hp, now),
            Do::Continue => self.carry_on(false, now),
            Do::Show => self.begin(true, TRIAL_HP, now),
            Do::ShowAgain => self.carry_on(true, now),
            Do::Trial(i) => self.start_trial(i, now),
            Do::Choose(i) => {
                if let Some(run) = &mut self.run
                    && let Some(scene) = self.levels.get(run.next()).and_then(|l| self.story.before(&l.id))
                    && i < scene.choices.len()
                    && run.chosen.is_none()
                {
                    run.gifts.push(i);
                    run.chosen = Some(i);
                    self.audio.play_home("sfx_sparkle", 0.0);
                    self.menu.turn_to(0);
                    self.keep_run();
                }
            }
            Do::GoOn => {
                if let Some(run) = &mut self.run {
                    run.chosen.get_or_insert(0);
                }
                self.move_on(now);
            }
            Do::Resume => self.pause(false, now),
            Do::Restart => {
                (self.results, self.photo, self.zoom) = (None, None, 1.0);
                if let Some(p) = &mut self.play {
                    self.audio.play("sfx_restart", 0.0);
                    p.restart();
                }
                if self.page != Page::Level {
                    self.open(Page::Level);
                }
                self.pause(false, now);
            }
            Do::Leave if self.is_drawing() => self.back_to_drawing(now),
            Do::Leave if self.trying.is_some() => self.open(Page::Workshop),
            Do::Leave => {
                let course = self.play.as_ref().is_some_and(|p| p.level().is_course());
                self.open(match self.run {
                    _ if course => Page::Carnival,
                    Some(_) => Page::Main,
                    None => Page::Levels,
                });
            }
            Do::Next => {
                let next = self.play.as_ref().map_or(0, |p| p.index + 1);
                if self.may_go_to(next) {
                    self.start_trial(next, now);
                }
            }
            Do::Review => {
                if let Some(p) = &self.play {
                    self.review = Some(Review::new(p.level(), TRIAL_HP, &p.attempt));
                    self.open(Page::Review);
                }
            }
            Do::Fix(_) => {}
            Do::Watch => self.watch(),
            Do::Back => self.back(now),
            Do::Quit => self.orders.quit = true,
            Do::Set(s) => self.adjust(s, 1),
            Do::Bind(act) => self.waiting_for = Some(act),
            Do::DefaultControls => {
                self.settings.bindings = Default::default();
                self.shelf.keep_settings(&self.settings);
            }
            Do::Own(what) => self.own(what, now),
        }
    }

    /// Goes to a page by name, with something plausible on it. For taking pictures.
    pub fn show(&mut self, page: &str, now: Instant) -> Result<(), String> {
        match page {
            "" => {}
            "main" => self.open(Page::Main),
            "difficulty" => self.open(Page::Difficulty),
            "levels" => {
                for (i, l) in self.levels.clone().iter().enumerate().take(29) {
                    let m = &self.medals[&l.id];
                    self.records.submit(&l.id, [m.time(Medal::Bronze), m.time(Medal::Gold), m.time(Medal::Author), 99_999][i % 4]);
                }
                self.open(Page::Levels);
            }
            "carnival" => {
                for (i, l) in self.levels[self.carnival..].iter().enumerate().take(7) {
                    let m = &self.medals[&l.id];
                    self.records.submit(&l.id, [m.time(Medal::Silver), m.time(Medal::Gold), m.time(Medal::Author)][i % 3]);
                }
                self.open(Page::Carnival);
            }
            "workshop" | "workshop-card" => {
                self.read_library();
                for i in [0, 9, 16, 23, 33, 40, 48] {
                    let mut plan = Plan::from_level(&self.levels[i]);
                    plan.by = if i % 2 == 0 { "Tony".into() } else { String::new() };
                    let _ = self.library.keep(None, &plan);
                }
                self.open(Page::Workshop);
                if page.ends_with("card") {
                    self.own(Own::Pick(2), now);
                }
            }
            "remix" => self.open(Page::Remix),
            // The builder with a level in it, or one of its pages: builder, builder-about, builder09-race.
            _ if page.starts_with("builder") => {
                let (id, what) = page[7..].split_once('-').unwrap_or((&page[7..], ""));
                let plan = self.levels.iter().find(|l| l.id == id).map_or_else(Plan::fresh, |l| Plan::from_level(l));
                self.draw_on(plan, None, now);
                if let Some(b) = &mut self.builder {
                    b.show(what);
                }
            }
            "settings" => self.open(Page::Settings),
            "controls" => self.open(Page::Controls),
            "pause" => self.pause(true, now),
            "review" => self.act(Do::Review, now),
            // Which of them, and perhaps which of the two gifts has just been taken: story, story6 or story6b.
            _ if page.starts_with("story") => {
                let rest = &page[5..];
                let digits = rest.trim_end_matches(['a', 'b']);
                let n = if digits.is_empty() { 4 } else { digits.parse().ok().filter(|n| (1..=7).contains(n)).ok_or("the story screens are story1 to story7")? };
                let gifts = [0, 1, 1, 0, 1, 0][..n - 1].to_vec();
                let next = self.levels.iter().enumerate().filter(|l| self.story.before(&l.1.id).is_some()).nth(gifts.len()).map_or(0, |l| l.0);
                let take = |i: usize| {
                    let t = self.medals[&self.levels[i].id].time(Medal::Gold);
                    Take { level: i, split: t, ticks: t as u64, tries: 1, ..Take::default() }
                };
                self.run = Some(Run { gifts, tape: (0..next).map(take).collect(), ..self.new_run(false, TRIAL_HP) });
                self.open(Page::Story);
                match &rest[digits.len()..] {
                    "a" => self.act(Do::Choose(0), now),
                    "b" => self.act(Do::Choose(1), now),
                    _ => {}
                }
            }
            "outro" | "complete" | "show-outro" | "show-complete" => {
                let show = page.starts_with("show");
                let run = self.new_run(show, TRIAL_HP);
                let gifts = if show { vec![] } else { vec![0, 1, 1, 0, 1, 0, 1] };
                self.run = Some(Run { gifts, tape: rehearse(&self.levels, run.levels.clone()), ..run });
                if page.ends_with("outro") { self.watch() } else { self.open(Page::Complete) }
            }
            other => return Err(format!("there is no page called {other}")),
        }
        Ok(())
    }

    fn adjust(&mut self, what: Setting, by: i32) {
        let s = &mut self.settings;
        let step = |v: f32| ((v * 10.0).round() + by as f32).rem_euclid(11.0) / 10.0;
        fn turn<T: PartialEq + Copy>(all: &[T], now: &mut T, by: i32) {
            let i = all.iter().position(|v| v == now).unwrap_or(0) as i32;
            *now = all[(i + by).rem_euclid(all.len() as i32) as usize];
        }
        match what {
            Setting::Fullscreen => s.fullscreen = !s.fullscreen,
            Setting::ShowFps => s.show_fps = !s.show_fps,
            Setting::SlowFinish => s.slow_finish = !s.slow_finish,
            Setting::VSync => turn(&[VSync::Off, VSync::Fast, VSync::On], &mut s.vsync, by),
            Setting::FrameCap => turn(&CAPS, &mut s.frame_cap, by),
            Setting::Ghost => turn(&[Rival::Best, Rival::Author, Rival::Nobody], &mut s.ghost, by),
            Setting::Audience => turn(&[Audience::Full, Audience::Few, Audience::Off], &mut s.audience, by),
            Setting::Sfx => s.sfx = step(s.sfx),
            Setting::Music => s.music = step(s.music),
            Setting::Song => self.audio.next_song(),
        }
        if let Some(p) = &mut self.play {
            p.slows = s.slow_finish;
            p.crowd.invite(s.audience);
        }
        self.audio.set_volumes(s.sfx, s.music);
        if what == Setting::Sfx {
            self.audio.play("sfx_jump", 0.0);
        }
        self.orders.display_changed |= matches!(what, Setting::Fullscreen | Setting::VSync);
        self.shelf.keep_settings(&self.settings);
    }

    fn back(&mut self, now: Instant) {
        match self.page {
            Page::Level if self.results.is_some() => self.act(Do::Leave, now),
            Page::Level => self.pause(false, now),
            Page::Review => self.open(Page::Level),
            Page::Controls => self.open(Page::Settings),
            Page::Settings if self.play.is_some() => {
                self.open(Page::Level);
                self.pause(true, now);
            }
            Page::Settings if self.builder.is_some() => {
                self.open(Page::Builder);
                if let Some(b) = &mut self.builder {
                    b.come_back(&self.art, now);
                }
            }
            Page::Workshop if self.workshop.picked.is_some() => self.own(Own::Unpick, now),
            Page::Remix => self.open(Page::Workshop),
            Page::Difficulty | Page::Levels | Page::Carnival | Page::Settings | Page::Complete | Page::Workshop => self.open(Page::Main),
            Page::Main | Page::Story | Page::Outro | Page::Builder => {}
        }
    }

    /// Takes everything that happened since the last frame. `area` is where the virtual screen sits
    /// in the window.
    pub fn update(&mut self, now: Instant, events: impl Iterator<Item = Happened>, area: (f32, f32, f32, f32)) {
        let dt = now.saturating_duration_since(self.last).as_secs_f32().min(0.1);
        self.last = now;
        for h in events {
            if h.what == What::Key(KeyCode::F3, true) {
                self.settings.show_fps = !self.settings.show_fps;
                self.shelf.keep_settings(&self.settings);
            }
            if h.what == What::Close {
                self.keep_drawing();
            }
            if h.what == What::Key(KeyCode::Tab, true) && self.page == Page::Level && self.is_drawing() {
                self.back_to_drawing(now);
                continue;
            }
            if h.what == What::Dropped && !self.is_playing() {
                self.take_dropped();
                continue;
            }
            self.queue.push_back(h);
        }
        if let Some(r) = self.coming.as_ref().and_then(|c| c.try_recv().ok()) {
            (self.rivals, self.coming) = (r, None);
        }
        // Playing and menus take turns until neither has anything left to do.
        loop {
            if self.is_playing() {
                let Some(p) = &mut self.play else { break };
                match p.advance(now, &mut self.queue, &mut self.hands, &self.settings.bindings, &mut self.audio) {
                    // Between drawing and trying there is nothing to press but one key.
                    Some(Signal::Pause) if self.is_drawing() => self.back_to_drawing(now),
                    Some(Signal::Pause) => self.pause(true, now),
                    Some(Signal::Finished) => self.finished(),
                    None => break,
                }
                continue;
            }
            let Some(h) = self.queue.pop_front() else { break };
            self.hear(h, now, area);
        }
        self.audio.set_heat(self.heat());
        self.workshop.animate(dt);
        if self.page == Page::Builder
            && let Some(b) = &mut self.builder
        {
            b.animate(dt, &mut Desk { audio: &mut self.audio, clipboard: &mut self.clipboard, art: &self.art, now });
            if let Some(quads) = b.take_upload() {
                self.orders.scenery = Some(quads);
            }
            self.audio.set_music(Some(BIOMES[b.plan.biome].key));
            if b.wants_keeping() {
                self.keep_drawing();
            }
        }
        if matches!(self.page, Page::Level | Page::Review) && !self.paused {
            self.animate(dt, now);
        }
        if self.run.is_some() && self.photo.as_ref().is_some_and(Photo::seen) {
            self.move_on(now);
        }
        if let Some(r) = &mut self.review {
            if let Some(Do::Fix(i)) = self.menu.focused() {
                r.show(i);
            }
            r.animate(dt);
        }
        if let Some(g) = &mut self.giving {
            g.animate(dt, self.run.as_ref().is_some_and(|r| r.chosen.is_some()), now);
        }
        if self.outro.as_mut().is_some_and(|o| o.advance(dt, &self.audio)) {
            self.open(Page::Complete);
        }
    }

    /// Something happened while nobody was playing.
    fn hear(&mut self, h: Happened, now: Instant, area: (f32, f32, f32, f32)) {
        self.hands.feel(h.what, &self.settings.bindings);
        let (restart, pause) = (std::mem::take(&mut self.hands.restart), std::mem::take(&mut self.hands.pause));
        let pressed = match h.what {
            What::Key(k, down) => down && k != KeyCode::F3,
            What::Pad(_, down) | What::Click(down) => down,
            _ => false,
        };
        if self.page == Page::Builder {
            self.hear_builder(&h, now, area);
        } else if let Some(outro) = &mut self.outro {
            if pressed && outro.press() {
                self.open(Page::Complete);
            }
        } else if let Some(photo) = self.photo.as_ref().filter(|_| self.run.is_some()) {
            if pressed && photo.may_skip() {
                self.move_on(now);
            }
        } else if let Some(act) = self.waiting_for {
            self.bind(act, h.what);
        } else if restart && self.results.is_some() {
            self.act(Do::Restart, now);
            // The same as in the middle of a level: what is held through it counts.
            self.hands.stale = false;
        } else if pause && self.paused && self.page == Page::Level {
            self.pause(false, now);
        } else {
            match self.menu.hear(&h, area) {
                Some(Ask::Do(what)) => self.act(what, now),
                Some(Ask::Adjust(Do::Set(s), by)) => self.adjust(s, by),
                Some(Ask::Back) => self.back(now),
                _ => {}
            }
        }
    }

    fn hear_builder(&mut self, h: &Happened, now: Instant, area: (f32, f32, f32, f32)) {
        let Some(b) = &mut self.builder else { return };
        let mut desk = Desk { audio: &mut self.audio, clipboard: &mut self.clipboard, art: &self.art, now };
        match b.hear(h, area, &mut desk) {
            None => {}
            Some(Wish::Play(from)) => self.try_out(from, now),
            Some(Wish::Leave) => self.leave_drawing(),
            Some(Wish::Settings) => self.open(Page::Settings),
            Some(Wish::Export) => {
                let done = self.library.export(&b.plan);
                b.tell(match done {
                    Ok(path) => format!("Saved as {}", path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned())),
                    Err(e) => e,
                });
            }
            Some(Wish::Folder) => match self.library.shared() {
                Some(folder) => self.show_folder(Some(folder)),
                None => b.tell("There is nothing in it yet. Save one first.".into()),
            },
        }
    }

    /// How much is going on, for the band: a little before the first press and between attempts, and
    /// more with every colour of the tail.
    fn heat(&self) -> f32 {
        match &self.play {
            _ if self.outro.is_some() => 0.9,
            Some(p) if !self.paused && self.photo.is_none() && self.results.is_none() && self.page == Page::Level => {
                if p.waiting { 0.25 } else { 0.45 + 0.55 * (p.tail.lit() / 7.0).min(1.0) }
            }
            _ => 0.25,
        }
    }

    fn animate(&mut self, dt: f32, now: Instant) {
        let (Some(play), Some(cues), Some(hud)) = (&mut self.play, &mut self.cues, &mut self.hud) else { return };
        // Everything seen slows down along with time, and the sound with it.
        let pace = play.pace as f32;
        self.audio.set_tempo(if self.photo.is_some() { 1.0 } else { 0.45 + 0.55 * pace });
        let to = 1.0 + CLOSER * if self.photo.is_some() { 1.0 } else { 1.0 - pace };
        self.zoom += (to - self.zoom) * (1.0 - (-9.0 * dt).exp());
        if let Some(photo) = &mut self.photo {
            photo.animate(dt);
        }
        let t = play.between(now);
        // Nothing moves in a photograph, or hardly.
        play.animate(if self.photo.is_some() { dt * 0.04 } else { dt * pace }, dt, t);
        if std::mem::take(&mut play.restarted) {
            *cues = Cues::new(play);
            self.zoom = 1.0;
        }
        if cues.update(play, dt) {
            self.audio.play("sfx_blink_ready", 0.0);
        }
        hud.update(play.sim.hp, play.start_hp, dt);
        play.was_hurt = false;
    }

    fn bind(&mut self, act: Act, what: What) {
        match what {
            What::Key(KeyCode::Escape, true) if act != Act::Pause => {}
            What::Key(k, true) => self.settings.bindings.bind_key(act, k),
            What::Pad(b, true) => self.settings.bindings.bind_button(act, b),
            _ => return,
        }
        self.waiting_for = None;
        self.hands.forget_presses();
        self.shelf.keep_settings(&self.settings);
    }

    // ------------------------------------------------------------ drawing

    pub fn draw(&mut self, now: Instant) {
        self.canvas.clear();
        self.camera = Camera::default();
        if let Some(outro) = &self.outro {
            self.camera = outro.draw(&mut self.canvas, &mut self.text, &self.art);
        }
        if matches!(self.page, Page::Level | Page::Review) {
            self.draw_level(now);
        }
        // Neither is worth asking every frame of a level.
        let carnival_open = matches!(self.page, Page::Main | Page::Complete | Page::Remix) && self.carnival_is_open();
        let more = self.results.is_some() && self.play.as_ref().is_some_and(|p| self.may_go_to(p.index + 1));
        if self.page == Page::Builder
            && let Some(b) = &mut self.builder
        {
            let (keys, on_pad) = (&self.settings.bindings, self.hands.on_pad);
            b.draw(&mut self.canvas, &mut self.text, &self.art, now, &|words| signed(words, keys, on_pad));
            self.camera = b.camera();
        }
        let leave = match &self.trying {
            Some(t) if t.drawing => "Keep drawing",
            Some(_) => "My levels",
            None => "Levels",
        };
        let mut pen = Pen { canvas: &mut self.canvas, text: &mut self.text, art: &self.art, menu: &mut self.menu };
        pen.canvas.in_world(false);
        match self.page {
            Page::Main => {
                let open = self.runs.open.as_ref().map(|o| {
                    let at = o.legs.last().map_or(0, |l| self.levels.iter().position(|m| m.id == l.level).map_or(0, |i| i + 1));
                    let level = &self.levels[at.min(self.carnival - 1)];
                    format!("{}  {},  {}", level.id, level.name, long_clock(o.legs.iter().map(|l| l.ticks).sum()))
                });
                pages::main_menu(&mut pen, open.as_deref(), carnival_open);
            }
            Page::Difficulty => pages::difficulty(&mut pen, &self.runs, self.carnival),
            Page::Levels => pages::level_list(&mut pen, &self.levels[..self.carnival], &self.medals, &self.records),
            Page::Carnival => {
                let courses = &self.levels[self.carnival..];
                let bill = carnival::Bill { courses, first: self.carnival, medals: &self.medals, records: &self.records, runs: &self.runs };
                carnival::page(&mut pen, &bill);
            }
            Page::Settings => pages::settings(&mut pen, &self.settings, self.audio.song()),
            Page::Controls => pages::controls(&mut pen, &self.settings, self.waiting_for),
            Page::Review => {
                if let Some(r) = &self.review {
                    pages::review(&mut pen, r);
                }
            }
            Page::Story => {
                if let (Some(run), Some(giving)) = (&self.run, &mut self.giving)
                    && let Some(level) = self.levels.get(run.next())
                    && let Some(scene) = self.story.before(&level.id)
                {
                    let before = &run.gifts[..run.gifts.len() - run.chosen.is_some() as usize];
                    let told = Told {
                        biome: &BIOMES[biome::of(level)],
                        scene,
                        upshots: scene.choices.iter().map(|c| self.story.upshots(before, c)).collect(),
                        gifts: gifts(&self.story, run),
                        chosen: run.chosen,
                        split: run.tape.last().map_or(0, |t| t.split),
                        total: run.ticks(),
                    };
                    gifts::page(&mut pen, giving, &told, now);
                }
            }
            Page::Workshop => workshop::page(&mut pen, &mut self.workshop, &self.library, &self.records),
            Page::Remix => {
                // Nothing is given away that has not been opened yet.
                let courses = if carnival_open { self.levels.len() } else { self.carnival };
                workshop::remix(&mut pen, &self.levels[..courses]);
            }
            Page::Outro | Page::Builder => {}
            Page::Complete => {
                if let Some(run) = &self.run {
                    let gifts = gifts(&self.story, run);
                    let done = Finished { takes: &run.tape, ticks: run.ticks(), hp: run.hp, show: run.show, gifts, best: run.best.as_ref(), carnival: carnival_open };
                    pages::complete(&mut pen, &done, &self.levels);
                }
            }
            Page::Level if self.paused => {
                if let Some(play) = &self.play {
                    let leave = if self.run.is_some() { "Save and quit" } else if self.trying.is_some() { leave } else { "Quit to menu" };
                    pages::pause_menu(&mut pen, play.level(), leave, self.audio.song());
                }
            }
            Page::Level => {
                if let Some(r) = &self.results {
                    pages::results(&mut pen, r, more, leave);
                } else if let (Some(_), Some(run)) = (&self.photo, &self.run)
                    && let Some(take) = run.tape.last()
                {
                    pages::passed(&mut pen, take, run.ticks());
                }
            }
        }
        self.menu.done();
        if self.settings.show_fps {
            let style = Style::new(20.0, Colour::WHITE).outlined(2.0).even();
            self.text.line(&mut self.canvas, &self.fps, 16.0, SCREEN.1 - 40.0, Align::Left, style);
        }
        self.canvas.finish();
    }

    /// Where to look from: `t` is how far the frame is between two ticks.
    fn look(&self, play: &Play, t: f64) -> (Camera, (f32, f32)) {
        let usual = play.camera_at(t);
        let far = usual - HALF_SCREEN;
        let far = (far.x as f32, far.y as f32);
        let size = play.level().size_px();
        let (middle, zoom) = match &self.review {
            Some(r) => {
                let (x, y) = r.centre();
                (V2::new(x as f64, y as f64), review::ZOOM as f64)
            }
            None => {
                // Closing in on the finish: towards the unicorn and the goal, both in the picture.
                let near = ((self.zoom - 1.0) / CLOSER).clamp(0.0, 1.0) as f64;
                let goal = finish::goal(play.level()).centre();
                let both = (play.player_at(t) + V2::new(21.0, -40.0)).lerp(goal, 0.35);
                let zoom = self.zoom as f64;
                let half = HALF_SCREEN / zoom;
                (usual.lerp(both, near * 0.85).clamp(half, size - half), zoom)
            }
        };
        let corner = middle - HALF_SCREEN / zoom;
        let sepia = if self.review.is_some() { 0.0 } else { self.photo.as_ref().map_or(0.0, Photo::sepia) };
        (Camera { x: corner.x as f32, y: corner.y as f32, zoom: zoom as f32, sepia }, far)
    }

    fn draw_level(&mut self, now: Instant) {
        let (Some(play), Some(cues), Some(hud)) = (&self.play, &self.cues, &self.hud) else { return };
        let t = if self.paused { 1.0 } else { play.between(now) };
        let (camera, far) = self.look(play, t);
        self.camera = camera;
        let (b, on_pad) = (&self.settings.bindings, self.hands.on_pad);
        let sign = |words: &str| signed(words, b, on_pad);
        let span = (SCREEN.0 / camera.zoom, SCREEN.1 / camera.zoom);
        let mut view = View { canvas: &mut self.canvas, text: &mut self.text, art: &self.art, corner: (camera.x, camera.y), span, far };
        view.world(play, &self.scenery, t, &sign);
        if let Some(review) = &self.review {
            return review.draw(&mut view);
        }
        let rival = match self.settings.ghost {
            Rival::Best => self.rivals.best.as_ref(),
            Rival::Author => self.rivals.author.as_ref(),
            Rival::Nobody => None,
        };
        if let Some(trace) = rival.filter(|_| self.photo.is_none())
            && let Some(p) = trace.at(play.sim.ticks as f64 - 1.0 + t)
        {
            // It steps aside when it is right on top of you.
            let apart = (p.x - play.player_at(t).x as f32).hypot(p.y - play.player_at(t).y as f32);
            view.ghost(&p, Colour(0.85, 0.95, 1.0, 0.42 * (apart / 70.0).min(1.0)));
        }
        if let Some(photo) = &self.photo {
            photo.draw(&mut view);
        }
        view.player(play, cues, t, self.run.as_ref().map_or(&[], |r| &r.gifts));
        self.canvas.in_world(false);
        if let Some(photo) = &self.photo {
            if !self.paused {
                photo.label(&mut self.canvas, &mut self.text, &camera);
            }
            return;
        }
        let level = play.level();
        let medals = self.medals_of(level);
        let best = match &self.trying {
            Some(t) if t.drawing => t.beat.filter(|_| !t.practice),
            _ => self.records.best(&level.id),
        };
        let trial = self.run.is_none().then_some((medals.as_ref(), best));
        let story = self.run.as_ref().map(|r| (r.gifts.as_slice(), r.ticks() + (play.lost + play.sim.ticks) as u64));
        timing(&mut self.canvas, play);
        hud.draw(&mut self.canvas, &mut self.text, &self.art, &play.sim, trial, story);
    }
}

/// What a sign says, with the names of the controls in it.
fn signed(words: &str, b: &Bindings, on_pad: bool) -> String {
    let moves = if on_pad { "Left stick".into() } else { format!("{} / {}", b.short(Act::Left, false), b.short(Act::Right, false)) };
    words
        .replace("{move}", &moves)
        .replace("{jump}", &b.short(Act::Jump, on_pad))
        .replace("{kick}", &b.short(Act::Kick, on_pad))
        .replace("{restart}", &b.short(Act::Restart, on_pad))
}

/// How many gifts have been given by the time this level is played.
fn given(levels: &[Arc<Level>], story: &Story, level: usize) -> usize {
    levels[..=level].iter().filter(|l| story.before(&l.id).is_some()).count()
}

/// The gifts of a run: which of the two each was, and its name.
fn gifts<'a>(story: &'a Story, run: &'a Run) -> Vec<(usize, &'a str)> {
    run.gifts.iter().copied().zip(story.gifts(&run.gifts).map(|g| g.name.as_str())).collect()
}

/// Where the fast line goes.
fn author(level: &Arc<Level>) -> Trace {
    let mut trace = Trace::default();
    bot::run(level, bot::Style::Fast, TRIAL_HP, &Mods::default(), PLAY_RATE.hz() * 90, |s| trace.note(s));
    trace
}
