//! The whole game apart from the window: which screen is showing and what leads to what.

use super::biome::{self, BIOMES};
use super::build::builder::{Builder, Desk, Wish};
use super::build::code;
use super::build::library::{self, Library};
use super::build::names::a_name;
use super::build::parcel::{self, Left, Opened, Parcel};
use super::build::plan::{Plan, SEEDS};
use super::build::tour::{self, Tour};
use super::build::workshop::{self, Heard, Item, Naming, Own, Step, Workshop};
use super::carnival;
use super::adventures::{self, Card, State};
use super::lakeside;
use super::nightsky;
use super::crowd::Crowd;
use super::gifts::{self, Giving, Told};
use super::hud::{Hud, timing, verdict};
use super::menu::{Ask, Menu, Pen};
use super::outro::{Outro, rehearse};
use super::pages::{self, Chapter, Finished};
use super::photo::Photo;
use super::play::{HALF_SCREEN, Play, Signal};
use super::review::{self, Review};
use super::save::{
    Audience, CAPS, Done, Ghosts, Kept, Leg, Medal, Medals, Open, Records, Rival, Runs, Settings, Shelf, long_clock, Which};
use super::story::Story;
use super::trace::{Attempt, Take, Trace};
use super::update::{Answer, News, Updates, Version};
use super::view::{Cues, Scenery, View};
use crate::engine::art::Art;
use crate::engine::assets;
use crate::engine::audio::Audio;
use crate::engine::canvas::{Canvas, Colour};
use crate::engine::clipboard::Clipboard;
use crate::engine::gfx::{Camera, Quad, SCREEN, VSync};
use crate::engine::input::{self, Act, Bindings, Hands, Happened, KeyCode, What};
use crate::engine::records::MENU;
use crate::engine::text::{Align, Style, Type};
use crate::sim::bot;
use crate::sim::level::Level;
use crate::sim::mods::Mods;
use crate::sim::tape::Tape;
use crate::sim::{HEARTS, PLAY_RATE, V2, finish};
use crate::threads;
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
    /// What there is besides the story.
    More,
    Carnival,
    Sky,
    Lake,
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
    Updates,
}

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Do {
    Open(Page),
    /// Start a story run with this much health.
    Start(i32),
    /// Go back to the story run that was put aside.
    Continue,
    /// Start the carnival's whole show, or the whole sky.
    Whole(Which),
    /// Go back to one of those that was put aside.
    Again(Which),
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
    /// Get the new version, or start it if it is here.
    Update,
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

/// A run through every level of the story, of the carnival or of the night sky, or a group of the player's own levels.
#[derive(Default)]
struct Run {
    hp: i32,
    which: Which,
    /// The group, if it is through one. Its levels are then what the places in here count.
    tour: Option<Tour>,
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

    /// Through a group of the player's own levels, with so much of it done already.
    fn through(tour: Tour, tape: Vec<Take>) -> Self {
        Self { hp: TRIAL_HP, levels: 0..tour.levels.len(), tour: Some(tour), tape, ..Self::default() }
    }

    /// Keeps it to go back to, or keeps nothing any more.
    fn put_aside(&self, runs: &mut Runs, open: Option<Open>) {
        match &self.tour {
            Some(tour) => tour.put_aside(runs, open),
            None => *runs.aside(self.which) = open,
        }
    }

    /// The page to go to when it is over.
    fn home(&self) -> Page {
        if self.tour.is_some() { Page::Workshop } else { Page::Main }
    }

    /// The list of levels it goes by. `game` has the game's own.
    fn list<'a>(&'a self, game: &'a [Arc<Level>]) -> &'a [Arc<Level>] {
        self.tour.as_ref().map_or(game, |t| &t.levels)
    }
}

/// The levels of a run that was put aside, each with its place in the list. Only presses were kept, and playing them
/// through again shows where they led.
fn revive(legs: &[(usize, &Leg)], levels: &[Arc<Level>], terms: impl Fn(usize) -> (i32, Mods) + Sync) -> Vec<Take> {
    threads::parallel(legs, threads::spare(), |_, (i, leg)| {
        let (level, (hp, mods)) = (&levels[*i], terms(*i));
        let play = |t| Attempt::replay(t, level, hp, &mods);
        Take {
            level: *i,
            split: leg.split,
            ticks: leg.ticks,
            tries: leg.tries,
            run: leg.run.finish(level, hp, &mods, leg.split).map(play).unwrap_or_default(),
            failed: leg.failed.iter().filter_map(|k| k.failure(level)).map(play).collect(),
        }
    })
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
    /// Start again after that, which starts the new version if there is one.
    pub restart: bool,
    /// Open the page to get the game from.
    pub open_page: bool,
    pub display_changed: bool,
    pub scenery: Option<Vec<Quad>>,
}

/// Where in the list of levels the story is, and each of the chapters besides it. One that is not in this build has none.
#[derive(Default)]
struct Sets([Range<usize>; Which::ALL.len()]);

impl Sets {
    fn of(&self, which: Which) -> Range<usize> {
        self.0[which as usize].clone()
    }

    /// The one that has the level at this place in the list.
    fn whose(&self, i: usize) -> Option<Which> {
        Which::ALL.into_iter().find(|w| self.0[*w as usize].contains(&i))
    }
}

pub struct App {
    pub canvas: Canvas,
    pub text: Type,
    pub camera: Camera,
    pub settings: Settings,
    pub orders: Orders,
    /// Drawn in the corner when asked for.
    pub fps: String,
    pub art: Arc<Art>,
    /// All of the game's own levels, and which of them belong together.
    levels: Vec<Arc<Level>>,
    sets: Sets,
    /// When the game began, for what moves on a page.
    began: Instant,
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
    pub updates: Updates,
    /// How close the picture is, 1 being as usual.
    zoom: f32,
    last: Instant,
    pub autoplay: Option<bot::Style>,
}

impl App {
    pub fn new(art: Arc<Art>, shelf: Shelf, mut audio: Audio, now: Instant) -> Result<Self, String> {
        let (mut levels, mut medals, mut sets) = (Vec::new(), BTreeMap::new(), Sets::default());
        for which in Which::ALL {
            let some = super::read(which.folder())?;
            if !some.is_empty() {
                medals.append(&mut Medals::all(&assets::text(&format!("{}times.json", which.folder())))?);
            }
            sets.0[which as usize] = levels.len()..levels.len() + some.len();
            levels.extend(some);
        }
        if sets.of(Which::Story).is_empty() {
            return Err("there are no levels".into());
        }
        if let Some(l) = levels.iter().find(|l| !medals.contains_key(&l.id)) {
            return Err(format!("times.json has no times for level {}", l.id));
        }
        let settings = shelf.settings();
        audio.set_volumes(settings.sfx, settings.music);
        audio.set_music(Some(MENU));
        Ok(Self {
            canvas: Canvas::default(),
            text: Type::default(),
            camera: Camera::default(),
            settings,
            orders: Orders::default(),
            fps: String::new(),
            art,
            levels,
            sets,
            began: now,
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
            updates: Updates::default(),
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

    /// Where the middle of the button for something is on the page, if there is one.
    pub fn place_of(&self, what: Own) -> Option<(f32, f32)> {
        self.menu.place_of(|c| *c == Do::Own(what)).map(|a| a.middle())
    }

    /// Where the player is on the page with them.
    pub fn workshop(&self) -> &Workshop {
        &self.workshop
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
            self.workshop.back_to = None;
        }
        // The original has the hardest difficulty chosen to begin with. And whoever comes back from somewhere is still at it.
        let back = if page == Page::More { self.besides().iter().filter(|b| b.1 == State::Open).position(|b| adventures::page_of(b.0) == self.page) } else { None };
        self.menu.turn_to(if page == Page::Difficulty { 2 } else { back.unwrap_or(0) });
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
        self.audio.set_music(self.music());
        self.audio.set_tempo(1.0);
    }

    /// What should be playing: the band in a level, and recordings in the menus.
    fn music(&self) -> Option<&'static str> {
        match (&self.play, self.page) {
            (Some(p), _) => Some(BIOMES[biome::of(p.level())].key),
            (None, Page::Outro) => Some(FINALE),
            // The story is told in quiet, and the builder has the music of what is being built.
            (None, Page::Story | Page::Complete | Page::Builder) => None,
            _ => Some(MENU),
        }
    }

    fn enter_level(&mut self, index: usize, hp: i32, mods: Mods, now: Instant) {
        self.trying = None;
        let level = self.levels[index].clone();
        let title = carnival::title(&level, "   ");
        self.enter(level, index, title, hp, mods, now);
    }

    fn enter(&mut self, level: Arc<Level>, index: usize, title: String, hp: i32, mods: Mods, now: Instant) {
        // The old one goes first, or there might not be room for the pictures of both.
        self.scenery = Scenery::default();
        self.scenery = Scenery::for_play(&level, &self.art);
        self.orders.scenery = Some(std::mem::take(&mut self.scenery.quads));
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

    /// The levels of the story, or of a chapter.
    fn levels_in(&self, which: Which) -> &[Arc<Level>] {
        &self.levels[self.sets.of(which)]
    }

    /// How many of them can be played, which are always the first so many.
    fn open_in(&self, which: Which) -> usize {
        let levels = self.levels_in(which);
        match which {
            Which::Story => levels.len(),
            Which::Show => carnival::open(levels, &self.records),
            Which::Sky => nightsky::open(levels, &self.records),
            Which::Lake => lakeside::open(levels, &self.records),
        }
    }

    /// Whether the level at this place in the list has been opened yet.
    pub fn may_play(&self, i: usize) -> bool {
        self.sets.whose(i).is_some_and(|w| i < self.sets.of(w).start + self.open_in(w))
    }

    /// Whether there is a level after the one at this place for somebody to go on to. Nobody goes on from one chapter to another.
    fn may_go_on_from(&self, i: usize) -> bool {
        self.sets.whose(i).is_some_and(|w| i + 1 < self.sets.of(w).start + self.open_in(w))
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
            let (hp, mods) = level.terms();
            let tape = best.and_then(|(ticks, kept)| kept.finish(&level, hp, &mods, ticks));
            let best = tape.map(|t| Attempt::replay(t, &level, hp, &mods).trace);
            let author = match own {
                None => Some(author(&level)),
                Some(run) => run.map(|t| Attempt::replay((*t).clone(), &level, hp, &mods).trace),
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
        self.enter_own(level, now);
    }

    /// Enters one of the player's own levels by itself.
    fn enter_own(&mut self, level: Arc<Level>, now: Instant) {
        let (title, (hp, mods)) = (level.name.clone(), level.terms());
        self.enter(level, self.levels.len(), title, hp, mods, now);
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
            Ok(file) => {
                // A new level belongs where it was begun.
                if b.file.is_none()
                    && self.workshop.group.is_some()
                    && let Err(e) = self.library.put(&file, self.workshop.group)
                {
                    log::warn!("{e}");
                }
                (b.file, b.unsaved) = (Some(file), false);
            }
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
        (self.workshop.picked, self.workshop.step) = (None, None);
        self.workshop.turn_to_level(&self.library, file.as_deref().unwrap_or(""));
        self.open(Page::Workshop);
    }

    /// Takes in what somebody else has sent, a level or a whole group, whether it is a code or a file.
    fn take_in(&mut self, text: &str) {
        self.take_name();
        let came = parcel::read(text).and_then(|p| match p {
            Parcel::Level(plan) => self.take_in_level(&plan),
            Parcel::Group(g) => self.take_in_group(g),
        });
        match came {
            Ok(words) => {
                self.workshop.say(words);
                self.audio.play_home("sfx_sparkle", 0.0);
            }
            Err(e) => {
                self.workshop.say(e);
                self.audio.play("sfx_hurt", 0.0);
            }
        }
        self.menu.turn_to(0);
    }

    /// Returns what to say about it. If a group is open, that is where it goes.
    fn take_in_level(&mut self, plan: &Plan) -> Result<String, String> {
        let file = self.library.keep(None, plan)?;
        let mut words = format!("Here it is: {}", plan.title());
        if self.workshop.group.is_some()
            && let Err(e) = self.library.put(&file, self.workshop.group)
        {
            words += &format!(". {e}");
        }
        self.workshop.step = None;
        self.workshop.turn_to_level(&self.library, &file);
        self.workshop.picked = Some(file);
        Ok(words)
    }

    /// A group is always one by itself, and is opened at once.
    fn take_in_group(&mut self, sent: Opened) -> Result<String, String> {
        let (all, mut left, mut files) = (sent.levels.len() + sent.left.len(), sent.left, Vec::new());
        let names: Vec<String> = sent.levels.iter().map(|p| p.title().into()).collect();
        for (name, kept) in names.into_iter().zip(self.library.take_in(sent.levels)) {
            match kept {
                Ok(file) => files.push(file),
                Err(why) => left.push(Left { name, why }),
            }
        }
        if files.is_empty() {
            return Err(left.pop().map_or(String::new(), |l| l.why));
        }
        let made = self.library.group(&sent.name, &files);
        self.workshop.show(Some(0));
        // The one that was open may have been empty.
        self.library.drop_empty();
        let came = if left.is_empty() { format!("Here they are: {}.", workshop::levels(all)) } else { format!("Here are {} of its {all} levels.", files.len()) };
        Ok(format!("{came}{}{}", parcel::excuse(&left), made.map_or_else(|e| format!(" {e}"), |()| String::new())))
    }

    /// Takes the name of the group that is open as far as it has been written.
    fn take_name(&mut self) {
        if let (Some(n), Some(g)) = (self.workshop.naming.take(), self.workshop.group)
            && let Err(e) = self.library.rename(g, &n.text)
        {
            self.workshop.say(e);
        }
    }

    /// Whether what happened was all about the name of a group.
    fn hear_name(&mut self, what: What) -> bool {
        match self.workshop.hear(what, || self.clipboard.get()) {
            Heard::Ignored => false,
            Heard::Written => true,
            done => {
                self.take_name();
                done == Heard::Done
            }
        }
    }

    /// One step back on the page with the player's levels, if it is not at its beginning.
    fn step_back(&mut self) -> bool {
        let w = &mut self.workshop;
        match (w.step, w.group) {
            (Some(Step::PutIn), _) => {
                w.step = None;
                let file = w.picked.clone().unwrap_or_default();
                w.turn_to_level(&self.library, &file);
            }
            _ if w.picked.is_some() => (w.picked, w.step) = (None, None),
            (Some(_), group) => w.show(group),
            (None, Some(g)) => {
                w.group = None;
                w.turn_to(&self.library, |i| i == Item::Group(g));
                self.library.drop_empty();
            }
            (None, None) => return false,
        }
        self.menu.turn_to(0);
        true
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
                _ => self.workshop.say("There is no level in that file."),
            }
        }
    }

    fn own(&mut self, what: Own, now: Instant) {
        let picked = self.workshop.picked.as_ref().and_then(|f| self.library.find(f));
        // Most of what can be done answers what was asked, or has nothing to do with it.
        if !matches!(what, Own::Pick(_) | Own::Turn(_) | Own::GroupCode | Own::GroupFile | Own::Sent) {
            self.workshop.step = None;
        }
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
            Own::Pick(i) => self.pick(i),
            Own::PlayTile(i) => {
                let at = self.menu.focus;
                self.pick(i);
                if self.workshop.picked.is_some() {
                    // Back to the tile afterwards, for nobody has asked to see its page.
                    self.workshop.back_to = Some(at);
                    self.own(Own::Play, now);
                } else if self.workshop.group.is_some() {
                    self.own(Own::PlayAll, now);
                }
            }
            Own::EditTile(i) => {
                self.pick(i);
                if self.workshop.picked.is_some() {
                    self.own(Own::Edit, now);
                }
            }
            Own::Play => {
                if let Some(k) = picked {
                    let trying = Trying { drawing: false, practice: false, run: k.plan.finish.as_ref().map(|f| f.tape.clone()), beat: k.cleared };
                    let level = k.level.clone();
                    (self.run, self.trying) = (None, Some(trying));
                    self.enter_own(level, now);
                }
            }
            Own::Edit => {
                if let Some(k) = picked {
                    let (plan, file) = (k.plan.clone(), k.file.clone());
                    self.draw_on(plan, Some(file), now);
                }
            }
            Own::Copy => {
                if let Some(k) = picked {
                    let mut plan = k.plan.clone();
                    plan.name = format!("{} copy", plan.title());
                    let words = self.take_in_level(&plan).map_or_else(|e| e, |_| "This is the copy.".into());
                    self.workshop.say(words);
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
            Own::Bin => self.ask(Step::Bin),
            Own::ReallyBin => {
                if let Some(f) = self.workshop.picked.take()
                    && self.library.remove(&f)
                {
                    self.workshop.say("Gone. It is in the folder called removed, if you want it back.");
                }
                self.menu.turn_to(0);
            }
            // The page itself knows how many there are.
            Own::Turn(by) => self.workshop.page = self.workshop.page.saturating_add_signed(by as isize),
            Own::NewGroup => {
                self.regroup(|l| l.group("", &[]));
                self.workshop.group = Some(0);
                self.ask(Step::Fill);
            }
            Own::PutIn => self.ask(Step::PutIn),
            Own::PutInNew => {
                if let Some(file) = self.workshop.picked.take() {
                    self.workshop.say("Here is the new group. Add more levels, or give it a name.");
                    self.regroup(|l| l.group("", &[file]));
                    self.workshop.show(Some(0));
                }
                self.menu.turn_to(0);
            }
            Own::TakeOut => {
                if let Some(file) = self.workshop.picked.take() {
                    self.workshop.say("It is in no group now.");
                    self.regroup(|l| l.put(&file, None));
                }
                self.menu.turn_to(0);
            }
            Own::Move(by) => {
                if let Some(file) = &self.workshop.picked {
                    match self.library.shift(file, by) {
                        Ok(true) => self.workshop.turn_to_level(&self.library, &file.clone()),
                        Ok(false) => self.workshop.say(if by < 0 { "It is the first already." } else { "It is the last already." }),
                        Err(e) => self.workshop.say(e),
                    }
                }
            }
            Own::Fill => self.ask(Step::Fill),
            Own::Name => {
                let text = self.workshop.group.and_then(|g| self.library.groups.get(g)).map_or(String::new(), |g| g.name.clone());
                self.workshop.naming = Some(Naming::of(text));
            }
            Own::Named => {}
            Own::PassOn => {
                self.workshop.packed = self.workshop.group.map(|g| self.library.pack(g));
                self.ask(Step::PassOn);
            }
            Own::GroupCode => {
                if let Some(Ok(p)) = &self.workshop.packed {
                    let words = if self.clipboard.set(&p.code) { workshop::copied(p) } else { "The clipboard is busy. Try again.".into() };
                    self.workshop.say(words);
                }
            }
            Own::GroupFile => {
                if let (Some(Ok(p)), Some(g)) = (&self.workshop.packed, self.workshop.group) {
                    let words = match self.library.export_group(g, p) {
                        Ok(path) => format!("Saved as {}, with {} in it.{}", path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()), workshop::levels(p.levels), parcel::excuse(&p.left)),
                        Err(e) => e,
                    };
                    self.workshop.say(words);
                }
            }
            Own::Sent => match self.library.shared() {
                Some(folder) => self.show_folder(Some(folder)),
                None => self.workshop.say("There is nothing in it yet. Save the file first."),
            },
            Own::PlayAll => {
                let tour = self.workshop.tour(&self.library);
                if tour.is_some_and(|t| t.aside(&self.runs).is_some()) { self.ask(Step::Play) } else { self.begin_tour(false, now) }
            }
            Own::GoOn => self.begin_tour(true, now),
            Own::Afresh => self.begin_tour(false, now),
            Own::Apart => self.ask(Step::Apart),
            Own::ReallyApart => {
                if let Some(g) = self.workshop.group {
                    self.workshop.say("Its levels are each by themselves again.");
                    self.regroup(|l| l.take_apart(g));
                }
                self.workshop.show(None);
                self.menu.turn_to(0);
            }
        }
    }

    /// Has the page ask something, from its first button on.
    fn ask(&mut self, step: Step) {
        (self.workshop.step, self.workshop.page) = (Some(step), 0);
        self.menu.turn_to(0);
    }

    /// Changes something about the groups. If that cannot be saved, there is nothing more important to say.
    fn regroup(&mut self, change: impl FnOnce(&mut Library) -> Result<(), String>) {
        if let Err(e) = change(&mut self.library) {
            self.workshop.say(e);
        }
    }

    /// Somebody has chosen one of the tiles.
    fn pick(&mut self, place: usize) {
        let Some(item) = self.workshop.items(&self.library).get(place).copied() else { return };
        match (item, self.workshop.step) {
            (Item::Group(g), Some(Step::PutIn)) => {
                self.workshop.step = None;
                if let Some(file) = self.workshop.picked.take() {
                    self.workshop.say(format!("It is in {} now.", self.library.title(g)));
                    self.regroup(|l| l.put(&file, Some(g)));
                }
                self.workshop.turn_to(&self.library, |i| i == item);
            }
            (Item::Group(g), _) => self.workshop.show(Some(g)),
            (Item::Level(i), Some(Step::Fill)) => {
                let file = self.library.levels[i].file.clone();
                let to = self.workshop.group.filter(|_| self.library.group_of(&file).is_none());
                // The next one to choose is likely beside it, so the keys stay where they are.
                return self.regroup(|l| l.put(&file, to));
            }
            (Item::Level(i), _) => self.workshop.picked = Some(self.library.levels[i].file.clone()),
        }
        self.menu.turn_to(0);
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

    /// Plays a level from a file, to try out something new. No times of it are kept.
    pub fn start_file(&mut self, file: &std::path::Path, now: Instant) -> Result<(), String> {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let name = file.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let level = Level::parse(&name, &text)?;
        (self.run, self.trying) = (None, Some(Trying { drawing: false, practice: true, run: None, beat: None }));
        self.enter_own(Arc::new(level), now);
        Ok(())
    }

    pub fn start_run(&mut self, hp: i32, now: Instant) {
        self.begin(Which::Story, hp, now);
    }

    /// Starts the whole show, the whole sky, or the whole way across the water.
    pub fn begin_whole(&mut self, which: Which, now: Instant) {
        self.begin(which, TRIAL_HP, now);
    }

    fn begin(&mut self, which: Which, hp: i32, now: Instant) {
        let run = self.new_run(which, hp);
        let first = run.next();
        self.run = Some(run);
        self.enter_level(first, hp, self.story.rules(hp, &[]), now);
    }

    /// A run of the story, or of a whole chapter, before its first level.
    fn new_run(&self, which: Which, hp: i32) -> Run {
        Run { hp, which, levels: self.sets.of(which), ..Run::default() }
    }

    /// The carnival opens once the story has been finished, one way or the other.
    pub fn carnival_is_open(&self) -> bool {
        let story = self.levels_in(Which::Story);
        let through = |d: &Done| d.splits.len() >= FULL_STORY && story.iter().any(|l| l.id == d.splits[0].0);
        self.runs.done.iter().any(through) || self.records.finished(story) == story.len()
    }

    /// The night sky opens once the carnival's finale has been finished, by itself or in a whole show.
    pub fn sky_is_open(&self) -> bool {
        let Some(finale) = self.levels_in(Which::Show).last().filter(|_| !self.sets.of(Which::Sky).is_empty()) else { return false };
        self.records.best(&finale.id).is_some() || self.runs.done.iter().any(|d| d.splits.last().is_some_and(|s| s.0 == finale.id))
    }

    /// What there is besides the story once that is finished, and will be, in the order it comes out. Before then there is
    /// nothing.
    pub fn besides(&self) -> Vec<(Which, State)> {
        if !self.carnival_is_open() {
            return Vec::new();
        }
        let water = if super::HAS_WATER { State::Open } else { State::Soon };
        let sky = match super::HAS_SKY {
            false => State::Soon,
            true if self.sky_is_open() => State::Open,
            true => State::Shut("Opens after the carnival's finale"),
        };
        vec![(Which::Show, State::Open), (Which::Lake, water), (Which::Sky, sky)]
    }

    /// Goes back to a run that was put aside.
    pub fn carry_on_with(&mut self, which: Which, now: Instant) {
        let Some(open) = self.runs.aside(which).clone() else { return };
        let (levels, story) = (&self.levels, &self.story);
        let place = |id: &str| levels.iter().position(|l| l.id == id);
        let jobs: Vec<(usize, &Leg)> = open.legs.iter().filter_map(|l| Some((place(&l.level)?, l))).collect();
        let tape = revive(&jobs, levels, |i| (open.hp, story.rules(open.hp, &open.gifts[..given(levels, story, i).min(open.gifts.len())])));
        // The gift for the next level may have been taken already.
        let chosen = (open.gifts.len() > tape.last().map_or(0, |t| given(levels, story, t.level))).then(|| *open.gifts.last().unwrap_or(&0));
        self.run = Some(Run { gifts: open.gifts, tape, chosen, ..self.new_run(which, open.hp) });
        self.move_on(now);
    }

    /// Plays the group that is open from one end to the other, or on from where that was left off.
    fn begin_tour(&mut self, on: bool, now: Instant) {
        let Some(tour) = self.workshop.tour(&self.library) else { return };
        let open = tour.aside(&self.runs).filter(|_| on);
        let tape = open.map_or(Vec::new(), |o| revive(&o.legs.iter().enumerate().collect::<Vec<_>>(), &tour.levels, |i| tour.levels[i].terms()));
        self.run = Some(Run::through(tour, tape));
        // Places count in the group now, and have nothing to do with the level played last.
        self.last_level = None;
        self.move_on(now);
    }

    /// Puts the run somewhere safe, after every level and every gift.
    fn keep_run(&mut self) {
        let Some(run) = self.run.as_ref().filter(|_| self.autoplay.is_none()) else { return };
        let levels = run.list(&self.levels);
        let leg = |t: &Take| {
            let level = &levels[t.level];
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
        run.put_aside(&mut self.runs, open);
        self.shelf.keep_runs(&self.runs);
    }

    /// After a level in a run: a story screen, the next level, or the end.
    fn move_on(&mut self, now: Instant) {
        let Some(run) = &mut self.run else { return self.open(Page::Main) };
        let next = run.next();
        if !run.levels.contains(&next) {
            return self.watch();
        }
        let level = run.list(&self.levels)[next].clone();
        if run.chosen.is_none() && self.story.before(&level.id).is_some() {
            return self.open(Page::Story);
        }
        run.chosen = None;
        // In a group everybody gets on each level what they would get on it by itself.
        let (title, (hp, mods)) = match &run.tour {
            Some(tour) => (format!("{} of {}   {}", next + 1, tour.levels.len(), level.name), level.terms()),
            None => (carnival::title(&level, "   "), (run.hp, self.story.rules(run.hp, &run.gifts))),
        };
        self.trying = None;
        self.enter(level, next, title, hp, mods, now);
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
        let outro = self.run.as_ref().and_then(|r| Outro::new(&r.tape, r.list(&self.levels), &self.art, &mut self.text));
        log::info!("outro ready after {:?}", began.elapsed());
        let Some(mut outro) = outro else { return self.open(Page::Complete) };
        self.orders.scenery = Some(std::mem::take(&mut outro.quads));
        self.outro = Some(outro);
        self.open(Page::Outro);
    }

    /// The run is over: remember it.
    fn run_finished(&mut self) {
        let Some(run) = self.run.as_mut() else { return };
        run.best = match &run.tour {
            Some(tour) => tour.best(&self.runs),
            None => self.runs.best(run.hp, &self.levels[run.levels.clone()]),
        }
        .cloned();
        if self.autoplay.is_some() {
            return;
        }
        let splits = run.tape.iter().map(|t| (run.list(&self.levels)[t.level].id.clone(), t.ticks)).collect();
        let done = Done { hp: run.hp, ticks: run.ticks(), gifts: run.gifts.clone(), splits };
        match &run.tour {
            Some(tour) => tour.finished(&mut self.runs, done),
            None => self.runs.done.push(done),
        }
        run.put_aside(&mut self.runs, None);
        self.shelf.keep_runs(&self.runs);
    }

    /// The one of the player's own levels that a run is the first to finish, if there is one: then it is what others have to
    /// beat. As long as they stay at a level nobody had finished when they began, a better one takes its place.
    fn finishes(&self, level: &Level, ticks: u32) -> Option<String> {
        let same = |k: &&library::Kept| k.level.id == level.id;
        let first = self.trying.as_ref().is_some_and(|t| t.beat.is_none());
        let here = self.workshop.picked.as_deref().filter(|_| first).and_then(|f| self.library.find(f)).filter(same);
        // It may be there twice, and each of them has to be finished.
        let open = || self.library.levels.iter().find(|k| same(k) && k.cleared.is_none());
        here.filter(|k| k.cleared.is_none_or(|c| ticks < c)).or_else(open).map(|k| k.file.clone())
    }

    /// Keeps a run by hand to the end of a level, wherever it is of use, and says whether it was the best yet.
    fn keep_time(&mut self, level: &Arc<Level>, ticks: u32, tape: &Tape) -> bool {
        // Whether the level is finished has nothing to do with records: there may be a better one from another day.
        if let Some(file) = self.finishes(level, ticks)
            && let Err(e) = self.library.finish(&file, tape)
        {
            log::warn!("the run could not be kept: {e}");
        }
        if !self.records.submit(&level.id, ticks) {
            return false;
        }
        self.shelf.keep_records(&self.records);
        self.ghosts.keep(level, tape);
        self.shelf.keep_ghosts(&self.ghosts);
        true
    }

    fn finished(&mut self) {
        let Some(play) = &mut self.play else { return };
        self.audio.play_at("sfx_shutter", 1.0);
        self.audio.play_home("sfx_goal", 0.0);
        let mut photo = Photo::new(&play.sim);
        let ticks = play.sim.ticks;
        if let Some(run) = &mut self.run {
            let spent = (play.lost + ticks) as u64;
            // Levels in a group are no easier or harder than by themselves, so a time in one is as good as any other.
            let own = (run.tour.is_some() && play.bot.is_none()).then(|| (play.level().clone(), play.attempt.tape.clone()));
            let more = run.levels.end > play.index + 1;
            run.tape.push(Take {
                level: play.index,
                run: std::mem::take(&mut play.attempt),
                failed: std::mem::take(&mut play.failed),
                split: ticks,
                tries: play.tries,
                ticks: spent,
            });
            self.photo = Some(photo);
            if let Some((level, tape)) = own {
                self.keep_time(&level, ticks, &tape);
            }
            if more { self.keep_run() } else { self.run_finished() }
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
        } else if by_hand {
            let (tape, trace) = (play.attempt.tape.clone(), play.attempt.trace.clone());
            if self.keep_time(&level, ticks, &tape) {
                self.rivals.best = Some(trace);
                if medal.is_some() {
                    self.audio.play_home("sfx_medal", 0.0);
                }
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
            Do::Continue => self.carry_on_with(Which::Story, now),
            Do::Whole(which) => self.begin_whole(which, now),
            Do::Again(which) => self.carry_on_with(which, now),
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
            Do::Leave if self.trying.is_some() => {
                let back_to = self.workshop.back_to.take();
                self.open(Page::Workshop);
                if let Some(at) = back_to {
                    self.workshop.picked = None;
                    self.menu.turn_to(at);
                }
            }
            Do::Leave => {
                let home = match self.play.as_ref().map(|p| p.level()) {
                    Some(l) if l.is_course() => Page::Carnival,
                    Some(l) if l.is_star() => Page::Sky,
                    Some(l) if l.is_lake() => Page::Lake,
                    _ => self.run.as_ref().map_or(Page::Levels, Run::home),
                };
                self.open(home);
            }
            Do::Next => {
                if let Some(i) = self.play.as_ref().map(|p| p.index).filter(|i| self.may_go_on_from(*i)) {
                    self.start_trial(i + 1, now);
                }
            }
            Do::Review => {
                if let Some(p) = &self.play {
                    self.review = Some(Review::new(p.level(), &p.attempt));
                    self.open(Page::Review);
                }
            }
            Do::Fix(_) => {}
            Do::Watch => self.watch(),
            Do::Back => self.back(now),
            Do::Quit => self.orders.quit = true,
            Do::Update => match self.updates.press() {
                Answer::Restart => (self.orders.quit, self.orders.restart) = (true, true),
                Answer::OpenPage => self.orders.open_page = true,
                Answer::Nothing => {}
            },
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
        // As somebody sees it who has finished everything: main-full, sky-full.
        if let Some(page) = page.strip_suffix("-full") {
            for (i, l) in self.levels.clone().iter().enumerate() {
                let m = &self.medals[&l.id];
                self.records.submit(&l.id, m.time(Medal::ALL[i * 5 % 4]));
            }
            return self.show(page, now);
        }
        match page {
            "" => {}
            _ if page.starts_with("sky") && !super::HAS_SKY => return Err("the night sky is not in this build".into()),
            _ if page.starts_with("water") && !super::HAS_WATER => return Err("the chapter on water is not in this build".into()),
            "main" => self.open(Page::Main),
            "more" => {
                // As somebody sees it who has just finished the story.
                for l in &self.levels[self.sets.of(Which::Story)] {
                    self.records.submit(&l.id, self.medals[&l.id].time(Medal::Bronze));
                }
                self.open(Page::More);
            }
            "main-update" | "main-updating" | "main-updated" | "main-not-updated" => {
                let v = Version(1, 23, 0);
                self.updates.news = match page {
                    "main-update" => News::Out(v),
                    "main-updating" => News::Coming(v, 45),
                    "main-updated" => News::Here(v),
                    _ => News::Failed(v),
                };
                self.open(Page::Main);
            }
            "difficulty" => self.open(Page::Difficulty),
            "levels" => {
                for (i, l) in self.levels.clone().iter().enumerate().take(29) {
                    let m = &self.medals[&l.id];
                    self.records.submit(&l.id, [m.time(Medal::Bronze), m.time(Medal::Gold), m.time(Medal::Author), 99_999][i % 4]);
                }
                self.open(Page::Levels);
            }
            "carnival" => {
                for (i, l) in self.levels[self.sets.of(Which::Show)].iter().enumerate().take(7) {
                    let m = &self.medals[&l.id];
                    self.records.submit(&l.id, [m.time(Medal::Silver), m.time(Medal::Gold), m.time(Medal::Author)][i % 3]);
                }
                self.open(Page::Carnival);
            }
            "sky" => {
                for (i, l) in self.levels[self.sets.of(Which::Sky)].iter().enumerate().take(18).filter(|l| l.0 % 7 != 3) {
                    self.records.submit(&l.id, self.medals[&l.id].time(Medal::ALL[i * 5 % 4]));
                }
                self.open(Page::Sky);
            }
            "water" => {
                for (i, l) in self.levels[self.sets.of(Which::Lake)].iter().enumerate().take(3) {
                    self.records.submit(&l.id, self.medals[&l.id].time(Medal::ALL[i % 4]));
                }
                self.open(Page::Lake);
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
            _ if page.starts_with("workshop-") => self.show_groups(&page[9..], now)?,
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
                self.run = Some(Run { gifts, tape: (0..next).map(take).collect(), ..self.new_run(Which::Story, TRIAL_HP) });
                self.open(Page::Story);
                match &rest[digits.len()..] {
                    "a" => self.act(Do::Choose(0), now),
                    "b" => self.act(Do::Choose(1), now),
                    _ => {}
                }
            }
            "outro" | "complete" | "show-outro" | "show-complete" | "sky-outro" | "sky-complete" | "water-outro" | "water-complete" => {
                let which = if page.starts_with("show") { Which::Show } else if page.starts_with("sky") { Which::Sky } else if page.starts_with("water") { Which::Lake } else { Which::Story };
                let run = self.new_run(which, TRIAL_HP);
                let gifts = if which == Which::Story { vec![0, 1, 1, 0, 1, 0, 1] } else { vec![] };
                self.run = Some(Run { gifts, tape: rehearse(&self.levels, run.levels.clone()), ..run });
                if page.ends_with("outro") { self.watch() } else { self.open(Page::Complete) }
            }
            other => return Err(format!("there is no page called {other}")),
        }
        Ok(())
    }

    /// The page with the player's levels, with some of them in groups, or one of the pages about a group.
    fn show_groups(&mut self, what: &str, now: Instant) -> Result<(), String> {
        self.read_library();
        let mut files = Vec::new();
        for (i, l) in self.levels.iter().enumerate().take(if what == "many" { 48 } else { 14 }) {
            let mut plan = Plan::from_level(l);
            if i % 3 != 1 {
                let (_, tape) = bot::run(l, bot::Style::Fast, HEARTS, &Mods::default(), 60 * 240, |_| ());
                plan.finished_by(&tape);
            }
            if i % 6 == 4 {
                plan.name = "WWWW, a name as long as they go".into();
            }
            files.push(self.library.keep(None, &plan)?);
        }
        let groups: &[(&str, Range<usize>)] = &[("", 3..5), ("WWWW, a name as long as they go", 5..6), ("Tony's Week", 6..12)];
        if what == "many" {
            for i in 0..19 {
                self.library.group(["", "Hard ones", "For Bean, who likes long names"][i % 3], &files[i * 2..i * 2 + 1 + i % 2])?;
            }
        } else {
            groups.iter().try_for_each(|(name, at)| self.library.group(name, &files[at.clone()]))?;
        }
        self.open(Page::Workshop);
        let last = self.workshop.items(&self.library).len() - 1;
        let steps: &[Own] = match what {
            "groups" | "many" | "tile" | "stack" => &[],
            "group" | "tool" => &[Own::Pick(0)],
            "name" => &[Own::Pick(0), Own::Name],
            "fill" => &[Own::Pick(0), Own::Fill],
            "level" => &[Own::Pick(0), Own::Pick(1)],
            "pass" => &[Own::Pick(0), Own::PassOn, Own::GroupCode],
            "one" => &[Own::Pick(1), Own::PassOn],
            "apart" => &[Own::Pick(0), Own::Apart],
            "put" => &[Own::Pick(last), Own::PutIn],
            "new" => &[Own::NewGroup],
            "play" => &[Own::Pick(0), Own::PlayAll],
            "over" | "again" | "go-on" => {
                // Played by the bots, every one that they have finished.
                self.own(Own::Pick(0), now);
                let mut tour = self.workshop.tour(&self.library).ok_or("there is no group")?;
                tour.levels.retain(|l| l.finished.is_some());
                let tape = rehearse(&tour.levels, 0..tour.levels.len());
                self.run = Some(Run::through(tour, tape));
                match what {
                    "again" => self.watch(),
                    "over" => self.open(Page::Complete),
                    _ => {
                        // Only the first is as it is in the group, for the second is not finished.
                        self.run.iter_mut().for_each(|r| r.tape.truncate(1));
                        self.keep_run();
                        self.own(Own::PlayAll, now);
                    }
                }
                return Ok(());
            }
            other => return Err(format!("there is no page called workshop-{other}")),
        };
        steps.iter().for_each(|s| self.own(*s, now));
        // With something else chosen than the first button: a level, a group, or how to share one.
        match what {
            "tile" => self.menu.turn_to(7),
            "stack" => self.menu.turn_to(4),
            "tool" => self.menu.turn_to(5),
            _ => {}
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
            Setting::Updates => {
                s.updates = !s.updates;
                if s.updates {
                    self.updates.look();
                }
            }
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
            Page::Workshop => {
                if !self.step_back() {
                    self.open(Page::Main);
                }
            }
            Page::Remix => self.open(Page::Workshop),
            Page::Complete => self.open(self.run.as_ref().map_or(Page::Main, Run::home)),
            Page::Carnival | Page::Sky | Page::Lake => self.open(Page::More),
            Page::Difficulty | Page::Levels | Page::More | Page::Settings => self.open(Page::Main),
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
        self.updates.listen();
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
        } else if self.page == Page::Workshop && self.hear_name(h.what) {
            // Letters are not for the buttons while there is a name to write.
        } else if let Some(what) = self.short_cut(h.what) {
            self.own(what, now);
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

    /// Keys for what people do most with a level or a group, whether its tile is chosen or its page is open.
    fn short_cut(&self, what: What) -> Option<Own> {
        let play = match what {
            What::Key(KeyCode::KeyP, true) | What::Pad(input::Button::North, true) => true,
            What::Key(KeyCode::KeyE, true) | What::Pad(input::Button::West, true) => false,
            _ => return None,
        };
        let w = &self.workshop;
        if self.page != Page::Workshop || w.step.is_some() {
            return None;
        }
        match self.menu.focused() {
            _ if w.picked.is_some() => Some(if play { Own::Play } else { Own::Edit }),
            Some(Do::Own(Own::Pick(i))) => Some(if play { Own::PlayTile(i) } else { Own::EditTile(i) }),
            _ if play && w.group.is_some_and(|g| !self.library.members(g).is_empty()) => Some(Own::PlayAll),
            _ => None,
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
        // None of this is worth asking every frame of a level.
        let besides = if matches!(self.page, Page::Main | Page::More) { self.besides() } else { Vec::new() };
        let carnival_open = matches!(self.page, Page::Complete | Page::Remix) && self.carnival_is_open();
        let sky_open = carnival_open && self.sky_is_open();
        let more = self.results.is_some() && self.play.as_ref().is_some_and(|p| self.may_go_on_from(p.index));
        self.workshop.on_pad = self.hands.on_pad;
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
        let time = now.saturating_duration_since(self.began).as_secs_f32();
        let chapter = |which: Which| {
            let levels = self.sets.of(which);
            Chapter { first: levels.start, levels: &self.levels[levels], medals: &self.medals, records: &self.records, runs: &self.runs, time }
        };
        match self.page {
            Page::Main => {
                let open = self.runs.open.as_ref().map(|o| {
                    let at = o.legs.last().map_or(0, |l| self.levels.iter().position(|m| m.id == l.level).map_or(0, |i| i + 1));
                    let level = &self.levels[at.min(self.sets.of(Which::Story).end - 1)];
                    format!("{}  {},  {}", level.id, level.name, long_clock(o.legs.iter().map(|l| l.ticks).sum()))
                });
                pages::main_menu(&mut pen, open.as_deref(), !besides.is_empty());
                // Whoever does not want to hear of new ones still hears how the one is doing that they asked for.
                let news = match self.updates.news {
                    News::Out(_) if !self.settings.updates => News::Nothing,
                    n => n,
                };
                pages::version(&mut pen, Version::this(), news);
            }
            Page::Difficulty => pages::difficulty(&mut pen, &self.runs, &self.levels[self.sets.of(Which::Story)]),
            Page::Levels => pages::level_list(&mut pen, &self.levels[self.sets.of(Which::Story)], &self.medals, &self.records),
            Page::More => {
                let cards: Vec<Card> = besides.iter().map(|(which, state)| Card { which: *which, state: *state, levels: chapter(*which).levels }).collect();
                adventures::page(&mut pen, &cards, &self.records, time);
            }
            Page::Carnival => carnival::page(&mut pen, &chapter(Which::Show)),
            Page::Sky => nightsky::page(&mut pen, &chapter(Which::Sky)),
            Page::Lake => lakeside::page(&mut pen, &chapter(Which::Lake)),
            Page::Settings => pages::settings(&mut pen, &self.settings, self.audio.song(), self.updates.has_setting()),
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
            Page::Workshop => workshop::page(&mut pen, &mut self.workshop, &self.library, &self.records, &self.runs),
            Page::Remix => {
                // Nothing is given away that has not been opened yet. Those on water are not there, for the builder has none.
                let all = self.sets.of(if sky_open { Which::Sky } else if carnival_open { Which::Show } else { Which::Story }).end;
                workshop::remix(&mut pen, &self.levels[..all]);
            }
            Page::Outro | Page::Builder => {}
            Page::Complete => {
                if let Some(run) = &self.run
                    && let Some(tour) = &run.tour
                {
                    tour::over(&mut pen, tour, &run.tape, run.best.as_ref());
                } else if let Some(run) = &self.run {
                    let gifts = gifts(&self.story, run);
                    let done = Finished { takes: &run.tape, ticks: run.ticks(), hp: run.hp, which: run.which, gifts, best: run.best.as_ref(), carnival: carnival_open, sky: sky_open };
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
            play.waters.in_front(&mut view);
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
        let gifts: &[usize] = self.run.as_ref().map_or(&[], |r| &r.gifts);
        view.lead(play, cues, t, gifts);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Controls;

    #[test]
    fn menus_have_recordings_and_levels_have_the_band() {
        let now = Instant::now();
        let mut app = App::new(Arc::new(Art::load()), Shelf::nowhere(), Audio::silent(), now).unwrap();
        assert_eq!(app.music(), Some(MENU), "the title screen, before anything is opened");
        for page in [Page::Levels, Page::Settings, Page::Workshop, Page::Main] {
            app.open(page);
            assert_eq!(app.music(), Some(MENU), "{page:?}");
        }
        app.open(Page::Story);
        assert_eq!(app.music(), None);
        app.enter_level(0, TRIAL_HP, Mods::default(), now);
        assert_eq!(app.music(), Some("pinelight"));
        // The settings of a level that is only paused keep its music.
        app.open(Page::Settings);
        assert_eq!(app.music(), Some("pinelight"));
        app.open(Page::Levels);
        assert_eq!(app.music(), Some(MENU));
    }

    /// Somebody else's program may put anything in a group.
    #[test]
    fn what_a_group_cannot_bring_along_is_said() {
        let now = Instant::now();
        let mut app = App::new(Arc::new(Art::load()), Shelf::nowhere(), Audio::silent(), now).unwrap();
        app.open(Page::Workshop);
        let mut plan = Plan::fresh();
        plan.name = "Straight On".into();
        plan.fill((0, 19, 80, 5), super::super::build::plan::Tile::ROCK);
        let mut tape = Tape::blank(true);
        (0..3000).for_each(|_| tape.note(&Controls { x: 1.0, ..Default::default() }));
        plan.finished_by(&tape).expect("nothing is in the way");
        let left = |name: &str| Left { name: name.into(), why: "Nobody has finished it.".into() };
        // From inside a group that is still empty, which goes when nobody looks at it any more.
        app.own(Own::NewGroup, now);
        assert_eq!((app.library.groups.len(), app.workshop.group), (1, Some(0)));
        let words = app.take_in_group(Opened { name: "Sent".into(), levels: vec![plan.clone(), plan], left: vec![left("Sock"), left("number 4")] }).unwrap();
        assert_eq!(words, "Here are 2 of its 4 levels. Left out: Sock and number 4. Nobody has finished it.");
        assert_eq!((app.library.groups.len(), app.workshop.group, app.workshop.step), (1, Some(0), None));
        assert_eq!((app.library.title(0).as_str(), app.library.members(0).len()), ("Sent", 2));
        app.draw(now);
    }
}
