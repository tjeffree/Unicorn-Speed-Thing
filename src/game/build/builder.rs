//! The builder: a level being drawn. The mouse does most of it, and what it does goes by the tool in hand. How it all
//! looks is in `paint.rs`.
//!
//! Whatever is drawn is a real level a moment later: the ground is the ground, wind blows, and the eyes in the ground
//! follow the pointer. Unicorns may be running through it meanwhile, and have to put up with it.

use super::super::biome::{BIOMES, of};
use super::super::crowd::Crowd;
use super::super::play::Play;
use super::super::save::Audience;
use super::super::trace::Trace;
use super::super::view::{MIDDLE, Scenery};
use super::code;
use super::edit::{self, Clip, between, blot, span};
use super::parts::{Part, SCENERY, Stuff, TABS, parts};
use super::plan::{Kind, LEAST, MOST, Plan, SEEDS, Sits, Thing, Tile, UP, LEFT, RIGHT};
use super::racers::Racers;
use super::scout::Scout;
use crate::engine::art::Art;
use crate::engine::audio::Audio;
use crate::engine::canvas::{Area, Colour};
use crate::engine::clipboard::Clipboard;
use crate::engine::gfx::{Camera, Quad, SCREEN};
use crate::engine::input::{Button as Pad, Happened, KeyCode, What};
use crate::sim::level::{Level, Material};
use crate::sim::mods::Mods;
use crate::sim::tape::Tape;
use crate::sim::{MOST_HEARTS, V2};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use std::time::Instant;

/// The bars along the top and the foot of the screen, and the columns of buttons down its sides. The level shows in
/// between.
pub const TOP: f32 = 72.0;
pub const DOCK: f32 = 902.0;
pub const SIDE: f32 = 84.0;
/// The closest and the furthest the level can be seen from.
const ZOOMS: (f32, f32) = (0.05, 2.0);
/// Steps that can be taken back.
const MOST_UNDO: usize = 200;
/// Seconds without a change before a level is looked over and kept.
const SETTLED: f32 = 0.8;
/// Within this many pixels something can be taken hold of.
const REACH: f32 = 17.0;
/// Seconds between the notes of a stroke.
const NOTE_GAP: f32 = 0.045;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Draw,
    Box,
    Fill,
    Rub,
    Select,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Left,
    Top,
    Right,
    Bottom,
}

impl Edge {
    pub const ALL: [Edge; 4] = [Edge::Left, Edge::Top, Edge::Right, Edge::Bottom];
}

/// A part of a thing that can be pulled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
    Left,
    Right,
    /// Whether it is on the right, and at the bottom.
    Corner(bool, bool),
    /// Its number: how high a spring throws, which way a cannon points.
    Number,
}

/// What is chosen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Picked {
    Nothing,
    Thing(usize),
    /// A rectangle of tiles and what is in it.
    Piece((i32, i32, i32, i32)),
}

/// What the mouse is in the middle of.
#[derive(Debug, Clone, PartialEq)]
pub enum Hand {
    Empty,
    /// `eased` is every tile of the stroke so far, if small ramps go with it.
    Paint { last: (i32, i32), tile: Tile, eased: Option<BTreeSet<(i32, i32)>> },
    Rub { last: (i32, i32) },
    Sculpt { last: (i32, i32), line: BTreeMap<i32, i32> },
    Ramp { from: (i32, i32) },
    Box { from: (i32, i32), rub: bool },
    /// A new thing, as long as the pointer has gone from where it was put down.
    Stretch { thing: usize, from: (i32, i32) },
    /// `grab` is where in the thing the pointer has hold of it.
    Carry { thing: usize, grab: (f64, f64) },
    Grip { thing: usize, grip: Grip },
    Start { grab: (f64, f64) },
    Goal { grab: (f64, f64) },
    Marquee { from: (i32, i32) },
    Piece { clip: Clip, grab: (i32, i32) },
    Edge { edge: Edge, from: (f64, f64) },
    Pan,
    Map,
}

/// A page in front of the level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sheet {
    Menu,
    /// Its name, its biome, its size and its scenery.
    About,
    Share,
    Help,
}

/// What is being typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    By,
    Sign(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Typing {
    pub field: Field,
    pub text: String,
}

/// What the buttons do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tap {
    /// Nothing, but it is not the level either.
    Nothing,
    Open(Sheet),
    Close,
    Leave,
    Settings,
    Play,
    Tool(Tool),
    Across(i32),
    /// Blocks as they are, or with small ramps to their steps.
    Ramps,
    Undo,
    Redo,
    Tab(usize),
    Part(usize),
    Grid,
    Jumps,
    Race,
    RaceNow,
    Scout,
    Shuffle,
    Fit,
    Flag,
    Type(Field),
    Biome(usize),
    Lush(i32),
    /// How many everybody gets.
    Hearts(i32),
    Grow(Edge, i32),
    CopyCode,
    Export,
    Folder,
    /// The first or the second number of the thing that is chosen, up or down.
    Knob(bool, i32),
    Turn,
    Gold,
    Bin,
    Twin,
    Mirror,
    Map,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Button {
    pub area: Area,
    pub tap: Tap,
    pub tip: String,
}

/// What the builder cannot do by itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wish {
    /// Play it, from the start or from somewhere else.
    Play(Option<(i32, i32)>),
    Leave,
    Settings,
    /// Write it to a file to send to somebody.
    Export,
    /// Show the folder those are in.
    Folder,
}

/// What it uses that is not its own.
pub struct Desk<'a> {
    pub audio: &'a mut Audio,
    pub clipboard: &'a mut Clipboard,
    pub art: &'a Art,
    pub now: Instant,
}

/// Something that has just been put down, which shows for a moment.
pub struct Pop {
    pub at: (f64, f64, f64, f64),
    pub age: f32,
    pub gone: bool,
}

/// What the ground is drawn with on a small map.
pub type Map = Vec<((i32, i32, i32, i32), Colour)>;

pub struct Builder {
    pub plan: Plan,
    /// Its file in the library, once it has one.
    pub file: Option<String>,
    /// Set by every change, until somebody has kept it.
    pub unsaved: bool,
    pub(super) level: Arc<Level>,
    pub(super) scenery: Scenery,
    upload: Option<Vec<Quad>>,
    /// The level with nobody in it.
    pub(super) still: Play,
    pub(super) crowd: Crowd,
    pub(super) map: Map,
    pub(super) notes: Vec<super::notes::Note>,
    /// The plan has changed since the level was made from it.
    stale: bool,
    since_change: f32,
    looked_over: bool,
    /// How many ticks its run takes, if it has one.
    pub cleared: Option<u32>,
    undo: Vec<Plan>,
    redo: Vec<Plan>,
    /// The plan as it was when the mouse was pressed.
    before: Option<Plan>,

    pub(super) tool: Tool,
    pub(super) tab: usize,
    pub(super) part: Part,
    pub(super) parts: Vec<Part>,
    /// The last land that was in hand, for ramps and boxes.
    pub(super) land: Material,
    pub(super) across: i32,
    /// Whether steps in rock, wood and bedrock get small ramps as they are drawn.
    pub(super) ramps: bool,
    /// Which way a new thing faces, if it has been turned in the hand.
    pub(super) turned: Option<Thing>,
    pub(super) hand: Hand,
    pub(super) picked: Picked,
    clip: Option<Clip>,
    /// Where tests begin, if not at the start.
    pub flag: Option<(i32, i32)>,

    pub(super) mouse: (f32, f32),
    pad: (f32, f32),
    keys: HashSet<KeyCode>,
    pub(super) eye: Camera,
    want: f32,
    pub(super) buttons: Vec<Button>,
    pub(super) sheet: Option<Sheet>,
    pub(super) typing: Option<Typing>,
    pub(super) grid: bool,
    /// Which way the jumps from the pointer are shown: 1 is right, -1 left, and 0 not at all.
    pub(super) jumps: i32,

    pub(super) racers: Racers,
    pub(super) scout: Scout,
    /// The way the player went when they last tried it.
    pub(super) trail: Option<Trace>,
    pub(super) pops: Vec<Pop>,
    pub(super) toast: Option<(String, f32)>,
    pub(super) age: f32,
    since_note: f32,
    /// The code to pass on, or why there is none. Made when the page for it is opened.
    pub(super) code: Result<String, String>,
}

impl Builder {
    pub fn new(plan: Plan, file: Option<String>, art: &Art, now: Instant) -> Self {
        let level = Arc::new(plan.to_level().unwrap_or_default());
        let land = parts(0, plan.biome);
        let mut b = Self {
            still: Play::new(level.clone(), 0, 5, Mods::default(), now),
            racers: Racers::new(level.clone()),
            level,
            file,
            unsaved: false,
            scenery: Scenery::default(),
            upload: None,
            crowd: Crowd::nobody(Audience::Full),
            map: Vec::new(),
            notes: Vec::new(),
            stale: false,
            since_change: 0.0,
            looked_over: false,
            cleared: None,
            undo: Vec::new(),
            redo: Vec::new(),
            before: None,
            tool: Tool::Draw,
            tab: 0,
            part: land[0],
            parts: land,
            land: Material::Rock,
            across: 1,
            ramps: false,
            turned: None,
            hand: Hand::Empty,
            picked: Picked::Nothing,
            clip: None,
            flag: None,
            mouse: (SCREEN.0 / 2.0, SCREEN.1 / 2.0),
            pad: (0.0, 0.0),
            keys: HashSet::new(),
            eye: Camera::default(),
            want: 1.0,
            buttons: Vec::new(),
            sheet: None,
            typing: None,
            grid: true,
            jumps: 0,
            scout: Scout::default(),
            trail: None,
            pops: Vec::new(),
            toast: None,
            age: 0.0,
            since_note: 1.0,
            code: Err(String::new()),
            plan,
        };
        b.refresh(art, now);
        // As close as in play, or closer if that shows all of it, with the start in view.
        let whole = b.whole().zoom;
        b.set_zoom(whole.clamp(0.62, 1.0));
        b.look_at(b.plan.spawn.0 as f64 + 0.36 * SCREEN.0 as f64 / 64.0 / b.eye.zoom as f64, b.plan.spawn.1 as f64 - 4.0);
        b
    }

    // ------------------------------------------------------------ where things are

    /// A place on the screen, in tiles.
    pub(super) fn tiles_at(&self, (x, y): (f32, f32)) -> (f64, f64) {
        (((self.eye.x + x / self.eye.zoom) / 64.0) as f64, ((self.eye.y + y / self.eye.zoom) / 64.0) as f64)
    }

    /// A place in the level, in tiles, on the screen.
    pub fn on_screen(&self, x: f64, y: f64) -> (f32, f32) {
        ((x as f32 * 64.0 - self.eye.x) * self.eye.zoom, (y as f32 * 64.0 - self.eye.y) * self.eye.zoom)
    }

    /// Where the pointer is, in tiles.
    pub(super) fn pointer(&self) -> (f64, f64) {
        self.tiles_at(self.mouse)
    }

    /// The tile it is over.
    pub(super) fn square(&self) -> (i32, i32) {
        let (x, y) = self.pointer();
        (x.floor() as i32, y.floor() as i32)
    }

    /// The part of the screen the level shows in.
    fn room() -> Area {
        Area::new(SIDE, TOP, SCREEN.0 - 2.0 * SIDE, DOCK - TOP)
    }

    /// Whether the pointer is over the level, and not over a bar, a button or a page.
    pub(super) fn over_level(&self) -> bool {
        self.sheet.is_none() && self.mouse.1 >= TOP && self.mouse.1 < DOCK && !self.buttons.iter().any(|b| b.area.has(self.mouse.0, self.mouse.1))
    }

    /// Where the middle of a button is on the screen, if there is one that does this.
    pub fn place_of(&self, tap: Tap) -> Option<(f32, f32)> {
        self.buttons.iter().rev().find(|b| b.tap == tap).map(|b| b.area.middle())
    }

    /// The button under the pointer. Later ones are on top.
    pub(super) fn under(&self) -> Option<&Button> {
        self.buttons.iter().rev().find(|b| b.area.has(self.mouse.0, self.mouse.1))
    }

    /// Somewhere from which all of it can be seen.
    fn whole(&self) -> Camera {
        let (w, h) = self.plan.size();
        let (w, h, room) = (w as f32 * 64.0, h as f32 * 64.0, Self::room().grow(-36.0));
        let zoom = (room.w / w).min(room.h / h).clamp(ZOOMS.0, 1.0);
        let (mx, my) = room.middle();
        Camera { x: w / 2.0 - mx / zoom, y: h / 2.0 - my / zoom, zoom, sepia: 0.0 }
    }

    fn set_zoom(&mut self, zoom: f32) {
        self.want = zoom.clamp(ZOOMS.0, ZOOMS.1);
        self.eye.zoom = self.want;
    }

    /// Puts a spot in the middle of the room.
    pub fn look_at(&mut self, x: f64, y: f64) {
        let (mx, my) = Self::room().middle();
        (self.eye.x, self.eye.y) = (x as f32 * 64.0 - mx / self.eye.zoom, y as f32 * 64.0 - my / self.eye.zoom);
        self.keep_in_sight();
    }

    /// The level never leaves the screen altogether.
    fn keep_in_sight(&mut self) {
        let (w, h) = self.plan.size();
        let room = Self::room();
        let hold = |at: f32, from: f32, long: f32, size: f32, zoom: f32| {
            // At least this much of it stays in the room.
            let least = (long * 0.35).min(size * 64.0 * zoom * 0.5);
            let (lo, hi) = ((least - from - long) / zoom, size * 64.0 - (from + least) / zoom);
            at.clamp(lo.min(hi), hi.max(lo))
        };
        self.eye.x = hold(self.eye.x, room.x, room.w, w as f32, self.eye.zoom);
        self.eye.y = hold(self.eye.y, room.y, room.h, h as f32, self.eye.zoom);
    }

    pub(super) fn say(&mut self, words: impl Into<String>) {
        self.toast = Some((words.into(), 0.0));
    }

    pub fn tell(&mut self, words: String) {
        self.say(words);
    }

    // ------------------------------------------------------------ making it real

    /// Makes the level from the plan again, with everything that goes by it.
    fn refresh(&mut self, art: &Art, now: Instant) {
        self.stale = false;
        let level = match self.plan.to_level() {
            Ok(l) => Arc::new(l),
            Err(e) => {
                // It should not happen, and must not cost anybody their level.
                log::error!("{e}");
                return self.say("Something in this level is broken. Try undo.");
            }
        };
        if level.id != self.level.id {
            self.scout.forget();
        }
        // Whatever is played has changed since, so it has to be finished again. Undo brings the time back.
        if self.plan.finish.as_ref().is_none_or(|f| f.on != level.id) {
            self.cleared = None;
        }
        if (level.w, level.h) != (self.level.w, self.level.h) {
            self.racers.start_over();
        }
        if level.biome != self.level.biome {
            // Nothing in it is of any use to the new one, and there might not be room for the pictures of both.
            self.scenery = Scenery::default();
        }
        self.level = level.clone();
        self.scenery = Scenery::new(&level, art);
        self.upload = Some(std::mem::take(&mut self.scenery.quads));
        let age = self.still.age;
        self.still = Play::new(level.clone(), 0, 5, Mods::default(), now);
        self.still.age = age;
        self.crowd = Crowd::new(&level, BIOMES[of(&level)].eyes, Audience::Full);
        self.map = map_of(&self.plan, art);
        self.notes = super::notes::notes(&self.plan);
        self.racers.refit(self.track());
    }

    /// The level as tests run it: from the flag, if there is one.
    pub fn track(&self) -> Arc<Level> {
        match self.flag {
            Some(at) if at != self.level.spawn => Arc::new(self.level.begun_at(at)),
            _ => self.level.clone(),
        }
    }

    /// The scenery to upload, if it has changed.
    pub fn take_upload(&mut self) -> Option<Vec<Quad>> {
        self.upload.take()
    }

    /// Something else has been drawn meanwhile, so the scenery has to be uploaded again.
    pub fn come_back(&mut self, art: &Art, now: Instant) {
        self.keys.clear();
        self.hand = Hand::Empty;
        self.refresh(art, now);
        self.racers.rest(now);
    }

    /// The builder carries on where the unicorn was, with the way it went drawn in.
    pub fn tried(&mut self, trace: Trace, at: V2) {
        self.trail = Some(trace).filter(|t| t.points.len() > 1);
        self.look_at(at.x / 64.0, at.y / 64.0 - 1.0);
    }

    /// Somebody has got to the goal. The best way there goes with the level, for others to race.
    pub fn finished(&mut self, tape: &Tape, ticks: u32) {
        let first = self.cleared.is_none();
        if self.cleared.is_none_or(|t| ticks < t)
            && let Some(ticks) = self.plan.finished_by(tape)
        {
            (self.cleared, self.unsaved) = (Some(ticks), true);
            self.say(if first { "You finished it, so you can share it now." } else { "That is the new time to beat." });
        }
    }

    /// Sees whether it may be passed on, and makes the code if so.
    fn look_over(&mut self) {
        self.code = code::share(&self.plan);
        self.cleared = self.plan.may_be_shared().ok();
    }

    /// Whether it is time to put it somewhere safe.
    pub fn wants_keeping(&self) -> bool {
        self.unsaved && self.since_change > SETTLED && self.hand == Hand::Empty && self.typing.is_none()
    }

    pub fn animate(&mut self, dt: f32, desk: &mut Desk) {
        self.age += dt;
        self.since_change += dt;
        self.since_note += dt;
        self.pops.iter_mut().for_each(|p| p.age += dt);
        self.pops.retain(|p| p.age < 0.35);
        if let Some((_, age)) = &mut self.toast {
            *age += dt;
        }
        self.toast.take_if(|t| t.1 > 2.0 + t.0.len() as f32 * 0.05);
        self.move_eye(dt, desk);
        if self.stale {
            self.refresh(desk.art, desk.now);
        }
        if !self.looked_over && self.since_change > SETTLED && self.hand == Hand::Empty {
            self.looked_over = true;
            self.cleared = self.plan.cleared(&self.level);
        }
        self.still.animate(dt, dt, 1.0);
        let ((px, py), free) = (self.pointer(), self.hand == Hand::Empty);
        for (open, (x, y, _)) in self.still.hints.iter_mut().zip(&self.level.hints) {
            // Signs open for the pointer.
            let (sx, sy) = (*x as f64, *y as f64);
            let near = px >= sx && px < sx + 1.0 && py >= sy - 1.0 && py < sy && free;
            *open = (*open + if near { dt * 6.0 } else { -dt * 6.0 }).clamp(0.0, 1.0);
        }
        self.crowd.animate(dt, V2::new(px * 64.0 - MIDDLE.0 as f64, py * 64.0 - MIDDLE.1 as f64), 0.0, false);
        if self.sheet.is_none()
            && let Some(words) = self.racers.animate(dt, desk.now)
        {
            self.say(words);
        }
        if let Some(words) = self.scout.look(&self.level) {
            self.say(words);
        }
    }

    fn held(&self, k: KeyCode) -> bool {
        self.keys.contains(&k)
    }

    pub(super) fn ctrl(&self) -> bool {
        self.held(KeyCode::ControlLeft) || self.held(KeyCode::ControlRight)
    }

    pub(super) fn shift(&self) -> bool {
        self.held(KeyCode::ShiftLeft) || self.held(KeyCode::ShiftRight)
    }

    fn move_eye(&mut self, dt: f32, desk: &mut Desk) {
        use KeyCode as K;
        // Closer or further, about the pointer.
        let was = self.tiles_at(self.mouse);
        let zoom = self.eye.zoom + (self.want - self.eye.zoom) * (1.0 - (-18.0 * dt).exp());
        self.eye.zoom = if (zoom / self.want - 1.0).abs() < 0.002 { self.want } else { zoom };
        let now = self.tiles_at(self.mouse);
        self.eye.x += (was.0 - now.0) as f32 * 64.0;
        self.eye.y += (was.1 - now.1) as f32 * 64.0;
        let mut go = (0.0f32, 0.0f32);
        if self.typing.is_none() && self.sheet.is_none() && !self.ctrl() {
            let on = |a: K, b: K| (self.held(a) || self.held(b)) as i32 as f32;
            go = (on(K::KeyD, K::ArrowRight) - on(K::KeyA, K::ArrowLeft), on(K::KeyS, K::ArrowDown) - on(K::KeyW, K::ArrowUp));
        }
        // Something being dragged to the side of the screen takes the level along.
        let mut dragged = false;
        if !matches!(self.hand, Hand::Empty | Hand::Pan | Hand::Map) {
            // The handles on the edges are often near the side already, so for those it takes the very edge of the screen.
            let r = if matches!(self.hand, Hand::Edge { .. }) { Area::new(0.0, 0.0, SCREEN.0, SCREEN.1).grow(34.0) } else { Self::room() };
            let (x, y) = self.mouse;
            let push = |v: f32, from: f32, to: f32| ((v - (to - 46.0)).max(0.0) - ((from + 46.0) - v).max(0.0)).clamp(-46.0, 46.0) / 46.0;
            let by = (push(x, r.x, r.x + r.w), push(y, r.y, r.y + r.h));
            dragged = by != (0.0, 0.0);
            go = (go.0 + by.0, go.1 + by.1);
        }
        let fast = if self.shift() { 2600.0 } else { 1300.0 };
        self.eye.x += go.0 * fast * dt / self.eye.zoom;
        self.eye.y += go.1 * fast * dt / self.eye.zoom;
        if self.pad != (0.0, 0.0) {
            // On a controller the stick is the mouse.
            let to = (self.mouse.0 + self.pad.0 * 1100.0 * dt, self.mouse.1 + self.pad.1 * 1100.0 * dt);
            self.mouse = (to.0.clamp(0.0, SCREEN.0 - 1.0), to.1.clamp(0.0, SCREEN.1 - 1.0));
            dragged = true;
        }
        self.keep_in_sight();
        if dragged && self.hand != Hand::Empty {
            self.drag(desk);
        }
    }

    // ------------------------------------------------------------ changing it

    /// The plan is about to change.
    fn begin(&mut self) {
        self.before.get_or_insert_with(|| self.plan.clone());
    }

    /// It has, perhaps.
    fn changed(&mut self) {
        (self.stale, self.since_change, self.looked_over, self.unsaved) = (true, 0.0, false, true);
    }

    /// The end of one step, as undo counts them.
    fn finish(&mut self) {
        let Some(before) = self.before.take() else { return };
        if before == self.plan {
            return;
        }
        if self.undo.len() == MOST_UNDO {
            self.undo.remove(0);
        }
        self.undo.push(before);
        self.redo.clear();
        self.changed();
    }

    /// One whole step.
    fn step(&mut self, change: impl FnOnce(&mut Plan)) {
        self.begin();
        change(&mut self.plan);
        self.finish();
    }

    pub(super) fn can(&self) -> (bool, bool) {
        (!self.undo.is_empty(), !self.redo.is_empty())
    }

    fn step_back(&mut self, forward: bool, audio: &mut Audio) {
        self.let_go();
        let (from, to) = if forward { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        let Some(plan) = from.pop() else { return };
        to.push(std::mem::replace(&mut self.plan, plan));
        self.picked = Picked::Nothing;
        self.parts = parts(self.tab, self.plan.biome);
        audio.play_at("sfx_blink", if forward { 1.25 } else { 0.85 });
        self.changed();
    }

    /// Ends whatever the mouse was doing, as it stands.
    fn let_go(&mut self) {
        self.hand = Hand::Empty;
        self.finish();
    }

    /// Ends it as if it had never begun.
    pub(super) fn take_back(&mut self) {
        self.hand = Hand::Empty;
        if let Some(before) = self.before.take() {
            self.plan = before;
            self.picked = Picked::Nothing;
            self.changed();
        }
    }

    /// Notes for a stroke: higher up the screen is further up the scale.
    fn note(&mut self, audio: &Audio, row: i32) {
        if self.since_note > NOTE_GAP {
            self.since_note = 0.0;
            audio.play_step("sfx_note", (self.plan.size().1 - row).rem_euclid(8) as usize);
        }
    }

    fn pop(&mut self, (x, y, w, h): (i32, i32, i32, i32), gone: bool) {
        self.pops.push(Pop { at: (x as f64, y as f64, w as f64, h as f64), age: 0.0, gone });
        if self.pops.len() > 80 {
            self.pops.remove(0);
        }
    }

    /// Where a thing goes if it is held at a spot: on the floor below it, under the ceiling above it, or right there.
    pub(super) fn settle(&self, t: &mut Thing, (x, y): (f64, f64)) {
        let (col, row) = (x.floor() as i32, (y.floor() as i32).clamp(0, self.plan.size().1 - 1));
        let half = |v: f64| ((v - 0.5) * 2.0).round() / 2.0;
        match t.kind.nature().sits {
            Sits::OnFloor => {
                let air = |r: i32| self.plan.tile(col, r).is_air();
                let floor = if air(row) { (row..self.plan.size().1).find(|r| !air(*r)) } else { (0..=row).rev().find(|r| *r == 0 || air(r - 1)) };
                t.y = floor.unwrap_or(row + 1) as f64;
                t.x = if t.kind == Kind::Prop { (x * 4.0).round() / 4.0 } else { col as f64 };
            }
            _ if t.kind == Kind::Shard => {
                let solid = |r: i32| !self.plan.tile(col, r).is_air();
                let under = if solid(row) { (row..self.plan.size().1).find(|r| !solid(*r)) } else { (0..=row).rev().find(|r| *r > 0 && solid(r - 1)) };
                (t.x, t.y) = (col as f64, under.unwrap_or(row) as f64);
            }
            _ if t.kind == Kind::Kicker => {
                (t.x, t.y) = (col as f64, row as f64);
                // It faces away from the wall it is put on.
                let wall = |x: i32| !self.plan.tile(x, row).is_air();
                if wall(col - 1) != wall(col + 1) {
                    t.way = if wall(col + 1) { LEFT } else { RIGHT };
                }
            }
            Sits::InTile | Sits::Over => (t.x, t.y) = (col as f64, row as f64),
            Sits::Anywhere => (t.x, t.y) = (half(x), half(y)),
        }
    }

    /// What a click would put down here.
    pub(super) fn in_hand(&self) -> Option<Thing> {
        let mut t = self.turned.clone().or_else(|| self.part.thing(0.0, 0.0))?;
        self.settle(&mut t, self.pointer());
        Some(t)
    }

    /// The parts of a thing that can be pulled, and where they are.
    pub(super) fn grips(t: &Thing) -> Vec<(Grip, (f64, f64))> {
        let (x, y, w, h) = t.area();
        let mut out = Vec::new();
        match t.kind {
            Kind::Wire => return vec![(Grip::Left, (t.x + 0.5, t.y + 0.5)), (Grip::Right, (t.x + t.n + 0.5, t.y + t.m + 0.5))],
            Kind::Kicker => out.push((Grip::Right, (x + 0.5, y + h))),
            Kind::Wind | Kind::Paper | Kind::Wink => {
                out.extend([(false, false), (true, false), (false, true), (true, true)].map(|(r, b)| (Grip::Corner(r, b), (x + if r { w } else { 0.0 }, y + if b { h } else { 0.0 }))));
            }
            _ if t.kind.nature().long.is_some() => out.extend([(Grip::Left, (x, y + 0.5)), (Grip::Right, (x + w, y + 0.5))]),
            _ => {}
        }
        let (mx, my) = (x + w / 2.0, y + h / 2.0);
        match t.kind {
            Kind::Spring => out.push((Grip::Number, (mx, t.y - t.n))),
            Kind::Balloon => out.push((Grip::Number, (mx, my - t.n))),
            Kind::Swing => out.push((Grip::Number, (mx, my + t.n))),
            Kind::Shard => out.push((Grip::Number, (mx + t.n, my))),
            Kind::Cannon => {
                let (s, c) = t.n.to_radians().sin_cos();
                out.push((Grip::Number, (mx + c * 2.6, my - s * 2.6)));
            }
            _ => {}
        }
        out
    }

    fn pull(t: &mut Thing, grip: Grip, (px, py): (f64, f64)) {
        let (x, y, w, h) = t.area();
        let (right, bottom) = (x + w, y + h);
        if t.kind == Kind::Wire {
            // The end that is not being pulled stays where it is.
            let (hx, hy) = ((px * 2.0 - 1.0).round() / 2.0, (py * 2.0 - 1.0).round() / 2.0);
            let (first, last) = ((t.x, t.y), (t.x + t.n, t.y + t.m));
            let (first, last) = if grip == Grip::Left { ((hx, hy), last) } else { (first, (hx, hy)) };
            if (last.0 - first.0).hypot(last.1 - first.1) >= 1.0 {
                (t.x, t.y, t.n, t.m) = (first.0, first.1, last.0 - first.0, last.1 - first.1);
            }
            return;
        }
        if t.kind == Kind::Kicker {
            // As it has only just been put down, the pointer is still in its first tile.
            if py >= y + 1.0 {
                t.h = (py - y).round() as i32;
            }
            return;
        }
        let left = |t: &mut Thing| {
            let to = px.round().clamp(0.0, right - 1.0);
            (t.x, t.w) = (to, (right - to) as i32);
        };
        match grip {
            Grip::Left => left(t),
            Grip::Right => t.w = (px - x).round().max(1.0) as i32,
            Grip::Corner(r, b) => {
                if r { t.w = (px - x).round().max(1.0) as i32 } else { left(t) }
                if b {
                    t.h = (py - y).round().max(1.0) as i32;
                } else {
                    let to = py.round().clamp(0.0, bottom - 1.0);
                    (t.y, t.h) = (to, (bottom - to) as i32);
                }
                if t.kind == Kind::Paper && t.w > 1 && t.h > 1 {
                    if t.w > t.h { t.h = 1 } else { t.w = 1 }
                }
            }
            Grip::Number => {
                let (dx, dy) = (px - (x + w / 2.0), py - (y + h / 2.0));
                let v = match t.kind {
                    Kind::Spring => t.y - py,
                    Kind::Balloon => -dy,
                    Kind::Shard => dx.abs(),
                    Kind::Cannon => (-dy).atan2(dx).to_degrees().rem_euclid(360.0),
                    _ => dx.hypot(dy),
                };
                if let Some(k) = t.kind.nature().n {
                    let step = if t.kind == Kind::Cannon { 5.0 } else { 0.5 };
                    let v = (v / step).round() * step;
                    t.n = if t.kind == Kind::Cannon { v.rem_euclid(360.0) } else { v.clamp(k.from, k.to) };
                }
            }
        }
    }

    /// The grip under the pointer, if something is chosen that has them.
    fn grip_at(&self) -> Option<(usize, Grip)> {
        let Picked::Thing(i) = self.picked else { return None };
        let near = |(x, y): (f64, f64)| {
            let (sx, sy) = self.on_screen(x, y);
            (sx - self.mouse.0).hypot(sy - self.mouse.1) < REACH
        };
        Self::grips(self.plan.things.get(i)?).into_iter().find(|(_, at)| near(*at)).map(|(g, _)| (i, g))
    }

    /// Where the handle on each edge of the level is on the screen: in the middle of as much of the edge as shows.
    pub fn edge_at(&self, e: Edge) -> Option<(f32, f32)> {
        let (w, h) = self.plan.size();
        let ((l, t), (r, b)) = (self.on_screen(0.0, 0.0), self.on_screen(w as f64, h as f64));
        let room = Self::room().grow(-14.0);
        let middle = |from: f32, to: f32, lo: f32, hi: f32| (from.max(lo) + to.min(hi)) / 2.0;
        let (x, y) = match e {
            Edge::Left => (l - 16.0, middle(t, b, room.y, room.y + room.h)),
            Edge::Right => (r + 16.0, middle(t, b, room.y, room.y + room.h)),
            Edge::Top => (middle(l, r, room.x, room.x + room.w), t - 16.0),
            Edge::Bottom => (middle(l, r, room.x, room.x + room.w), b + 16.0),
        };
        room.has(x, y).then_some((x, y))
    }

    fn over_edge(&self) -> Option<Edge> {
        let near = |e: &Edge| self.edge_at(*e).is_some_and(|(x, y)| (x - self.mouse.0).abs() < 30.0 && (y - self.mouse.1).abs() < 30.0);
        Edge::ALL.into_iter().find(near)
    }

    /// A thing the pointer can take hold of. Wind only by its border, or nobody could draw inside one.
    pub(super) fn thing_under(&self) -> Option<usize> {
        let (x, y) = self.pointer();
        let i = self.plan.thing_at(x, y)?;
        let t = &self.plan.things[i];
        let (l, top, w, h) = t.area();
        let rim = (x - l).min(l + w - x).min(y - top).min(top + h - y);
        let whole = t.kind != Kind::Wind || self.tool == Tool::Select || matches!(self.part.stuff, Stuff::Thing(Kind::Wind, ..));
        (whole || rim < 0.35).then_some(i)
    }

    pub(super) fn over_start(&self) -> bool {
        let ((x, y), (sx, sy)) = (self.pointer(), self.plan.spawn);
        x >= sx as f64 - 0.1 && x < sx as f64 + 1.1 && y >= sy as f64 - 1.1 && y < sy as f64
    }

    pub(super) fn over_goal(&self) -> bool {
        let ((x, y), (gx, gy)) = (self.pointer(), self.plan.goal);
        x >= gx as f64 - 0.5 && x < gx as f64 + 1.5 && y >= gy as f64 - 1.75 && y < gy as f64
    }

    /// The tile a click draws with.
    fn tile(&self) -> Tile {
        Tile::flat(if let Stuff::Ground(m) = self.part.stuff { m } else { self.land })
    }

    /// Whether what is in hand is drawn in blocks that can have small ramps to their steps.
    pub(super) fn in_blocks(&self) -> bool {
        matches!(self.tool, Tool::Draw | Tool::Box) && matches!(self.part.stuff, Stuff::Ground(m) if edit::takes_ramps(m))
    }

    /// Whether they get them now. Shift draws without, as it does for hills.
    fn eases(&self) -> bool {
        self.ramps && self.in_blocks() && !self.shift()
    }

    fn press(&mut self, rub: bool, desk: &mut Desk) {
        let (at, square) = (self.pointer(), self.square());
        let grabbing = |t: &Thing| (at.0 - t.x, at.1 - t.y);
        self.typing = None;
        if !rub {
            if let Some((thing, grip)) = self.grip_at() {
                self.begin();
                self.hand = Hand::Grip { thing, grip };
                return;
            }
            if let Some(edge) = self.over_edge() {
                self.begin();
                self.hand = Hand::Edge { edge, from: at };
                return;
            }
        }
        if rub || self.tool == Tool::Rub {
            self.begin();
            self.picked = Picked::Nothing;
            self.hand = if self.tool == Tool::Box { Hand::Box { from: square, rub: true } } else { Hand::Rub { last: square } };
            return self.drag(desk);
        }
        // Whatever tool is in hand, the start and the goal can be moved.
        if self.over_goal() {
            self.begin();
            self.picked = Picked::Nothing;
            self.hand = Hand::Goal { grab: (at.0 - self.plan.goal.0 as f64, at.1 - self.plan.goal.1 as f64) };
            return desk.audio.play_at("sfx_jump", 0.8);
        }
        if self.over_start() {
            self.begin();
            self.picked = Picked::Nothing;
            self.hand = Hand::Start { grab: (at.0 - self.plan.spawn.0 as f64, at.1 - self.plan.spawn.1 as f64) };
            return desk.audio.play_at("sfx_jump", 1.0);
        }
        if let Picked::Piece(r) = self.picked {
            if square.0 >= r.0 && square.0 < r.0 + r.2 && square.1 >= r.1 && square.1 < r.1 + r.3 {
                self.begin();
                let clip = if self.ctrl() { Clip::of(&self.plan, r) } else { edit::lift(&mut self.plan, r) };
                // What is under it is what the plan was before it was picked up.
                self.hand = Hand::Piece { clip, grab: (square.0 - r.0, square.1 - r.1) };
                return;
            }
            self.picked = Picked::Nothing;
        }
        if self.tool != Tool::Fill
            && let Some(i) = self.thing_under()
        {
            self.begin();
            self.picked = Picked::Thing(i);
            self.hand = Hand::Carry { thing: i, grab: grabbing(&self.plan.things[i]) };
            return desk.audio.play_at("sfx_stick", 1.3);
        }
        self.picked = Picked::Nothing;
        match self.tool {
            Tool::Select => self.hand = Hand::Marquee { from: square },
            Tool::Fill => {
                let tile = self.tile();
                self.begin();
                if edit::bucket(&mut self.plan, square, tile) {
                    desk.audio.play("sfx_load", 0.05);
                } else if self.plan.tile(square.0, square.1).is_air() {
                    self.say("That is open sky. Draw a border round it first.");
                }
                self.finish();
            }
            Tool::Box if self.part.is_land() => {
                self.begin();
                self.hand = Hand::Box { from: square, rub: false };
            }
            _ => match self.part.stuff {
                Stuff::Hills => {
                    self.begin();
                    self.hand = Hand::Sculpt { last: square, line: BTreeMap::from([(square.0, square.1)]) };
                    self.drag(desk);
                }
                Stuff::Ramp => {
                    self.begin();
                    self.hand = Hand::Ramp { from: square };
                    self.drag(desk);
                }
                Stuff::Ground(_) => {
                    self.begin();
                    self.hand = Hand::Paint { last: square, tile: self.tile(), eased: self.eases().then(BTreeSet::new) };
                    self.drag(desk);
                }
                Stuff::Thing(..) | Stuff::Prop(_) => self.put_down(desk),
            },
        }
    }

    fn put_down(&mut self, desk: &mut Desk) {
        let Some(t) = self.in_hand() else { return };
        if self.plan.things.len() >= super::plan::MOST_THINGS {
            return self.say("That is as much as fits in one level.");
        }
        self.begin();
        let (x, y, w, h) = t.area();
        self.pop((x.floor() as i32, y.floor() as i32, w as i32, h as i32), false);
        let sound = match t.kind {
            Kind::Spring => "sfx_spring",
            Kind::Bell | Kind::Chime => "sfx_bell",
            Kind::Balloon => "sfx_pop",
            Kind::Cannon => "sfx_load",
            Kind::Swing => "sfx_hook",
            Kind::Paper => "sfx_tear",
            Kind::Crumble => "sfx_crumble",
            Kind::Sparkle | Kind::Speed => "sfx_blink_ready",
            Kind::Shard => "sfx_shatter",
            Kind::Kicker => "sfx_kicker",
            Kind::Wire => "sfx_hook",
            Kind::Wink => "sfx_wink",
            Kind::Firefly => "sfx_firefly",
            Kind::Dark => "sfx_dark",
            _ => "sfx_stick",
        };
        desk.audio.play(sound, 0.08);
        let pulls = matches!(t.kind, Kind::Wire | Kind::Kicker);
        let (long, grab) = (t.kind.nature().long.is_some(), (self.pointer().0 - t.x, self.pointer().1 - t.y));
        self.plan.things.push(t);
        let thing = self.plan.things.len() - 1;
        self.picked = Picked::Thing(thing);
        self.hand = if pulls {
            // One end is down, and the other goes along until the button is let go.
            Hand::Grip { thing, grip: Grip::Right }
        } else if long {
            Hand::Stretch { thing, from: self.square() }
        } else {
            Hand::Carry { thing, grab }
        };
        self.changed();
    }

    /// The pointer has moved, or the level under it, while the mouse is down.
    fn drag(&mut self, desk: &mut Desk) {
        let (at, square) = (self.pointer(), self.square());
        let mut hand = std::mem::replace(&mut self.hand, Hand::Empty);
        match &mut hand {
            Hand::Empty | Hand::Marquee { .. } => {}
            Hand::Pan => {}
            Hand::Map => self.go_by_map(),
            Hand::Paint { last, tile, eased } => {
                let mut any = None;
                let long = eased.as_ref().map_or(0, BTreeSet::len);
                for s in between(*last, square) {
                    let b = blot(s, self.across);
                    if self.plan.fill(b, *tile) {
                        self.pop(b, false);
                        any = Some(s.1);
                    }
                    if let Some(drawn) = eased {
                        drawn.extend(edit::squares(&self.plan, b));
                    }
                }
                *last = square;
                if let (Some(drawn), Some(base), Some(m)) = (eased, &self.before, tile.material())
                    && drawn.len() > long
                {
                    // All of the stroke again, for its ramps move as it goes on.
                    let plan = edit::ease(base, drawn, m);
                    // Going over old ground may add no more than a ramp.
                    any = any.or((plan != self.plan).then_some(square.1));
                    self.plan = plan;
                }
                if let Some(row) = any {
                    self.note(desk.audio, row);
                    self.changed();
                }
            }
            Hand::Rub { last } => {
                let mut any = false;
                for s in between(*last, square) {
                    let b = blot(s, self.across);
                    if edit::erase(&mut self.plan, b, false) {
                        self.pop(b, true);
                        any = true;
                    }
                }
                *last = square;
                if any {
                    if self.since_note > NOTE_GAP {
                        self.since_note = 0.0;
                        desk.audio.play_at("sfx_letgo", 1.5);
                    }
                    self.changed();
                }
            }
            Hand::Sculpt { last, line } => {
                let long = line.len();
                line.extend(between(*last, square).filter(|s| s.0 >= 0 && s.0 < self.plan.size().0).map(|(x, y)| (x, y.clamp(1, self.plan.size().1 - 1))));
                let new = *last != square || long == 1;
                *last = square;
                if let Some(base) = self.before.clone().filter(|_| new) {
                    let smooth = !self.shift();
                    self.plan = base.clone();
                    edit::sculpt(&mut self.plan, &base, line, self.land, smooth);
                    self.note(desk.audio, square.1);
                    self.changed();
                }
            }
            Hand::Ramp { from } => {
                if let Some(base) = self.before.clone() {
                    self.plan = base;
                    edit::ramp(&mut self.plan, *from, square, self.land, self.turned.is_some());
                    self.changed();
                }
            }
            Hand::Box { .. } => {}
            Hand::Stretch { thing, from } => {
                let (part, turned) = (self.part, self.turned.clone());
                if let Some(t) = self.plan.things.get_mut(*thing)
                    && square != *from
                {
                    let (x, y, w, h) = span(*from, square);
                    (t.x, t.w) = (x as f64, w);
                    if t.kind.nature().sits == Sits::Over {
                        (t.y, t.h) = (y as f64, h);
                        if t.kind == Kind::Paper && w > 1 && h > 1 {
                            if w > h { t.h = 1 } else { t.w = 1 }
                        }
                    }
                    self.changed();
                } else if let (Some(t), Some(new)) = (self.plan.things.get_mut(*thing), turned.or_else(|| part.thing(0.0, 0.0))) {
                    // Back where it began, it is as big as it was.
                    if (t.w, t.h) != (new.w, new.h) {
                        (t.w, t.h, t.x) = (new.w, new.h, from.0 as f64);
                        self.changed();
                    }
                }
            }
            Hand::Carry { thing, grab } => {
                if let Some(mut t) = self.plan.things.get(*thing).cloned() {
                    // Where its own spot is, going by where the pointer has hold of it.
                    let hold = match t.kind.nature().sits {
                        _ if t.kind == Kind::Prop => (at.0 - grab.0, at.1),
                        Sits::Anywhere => (at.0 - grab.0 + 0.5, at.1 - grab.1 + 0.5),
                        Sits::Over => (at.0 - grab.0.floor(), at.1 - grab.1.floor()),
                        _ => (at.0 - grab.0.floor(), at.1),
                    };
                    self.settle(&mut t, hold);
                    if self.plan.things[*thing] != t {
                        self.plan.things[*thing] = t;
                        self.changed();
                    }
                }
            }
            Hand::Grip { thing, grip } => {
                if let Some(t) = self.plan.things.get_mut(*thing) {
                    let was = t.clone();
                    Self::pull(t, *grip, at);
                    if *t != was {
                        let n = (t.n * 2.0) as i32;
                        self.changed();
                        self.note(desk.audio, -n);
                    }
                }
            }
            Hand::Start { grab } => {
                // Up and down, and with Shift anywhere.
                let (w, h) = self.plan.size();
                let x = if self.shift() { (at.0 - grab.0).round() as i32 } else { self.plan.spawn.0 };
                let to = (x.clamp(0, w - 1), ((at.1 - grab.1).round() as i32).clamp(1, h));
                if self.plan.spawn != to {
                    self.plan.spawn = to;
                    self.changed();
                    self.note(desk.audio, to.1);
                }
            }
            Hand::Goal { grab } => {
                let (w, h) = self.plan.size();
                let to = (((at.0 - grab.0).round() as i32).clamp(1, w - 2), ((at.1 - grab.1).round() as i32).clamp(2, h));
                if self.plan.goal != to {
                    self.plan.goal = to;
                    self.changed();
                    self.note(desk.audio, to.1);
                }
            }
            Hand::Piece { .. } => {}
            Hand::Edge { edge, from } => {
                if let Some(base) = self.before.clone() {
                    let by = ((at.0 - from.0).round() as i32, (at.1 - from.1).round() as i32);
                    let (w, h) = base.size();
                    // Pulling the left or the top edge moves the level along under the pointer, so that is counted from where it
                    // was on the screen.
                    let (dw, dh) = (|d: i32| d.clamp(LEAST.0 - w, MOST.0 - w), |d: i32| d.clamp(LEAST.1 - h, MOST.1 - h));
                    let was = self.plan.size();
                    let grow = match edge {
                        Edge::Left => (dw(-by.0 + was.0 - w), 0, 0, 0),
                        Edge::Top => (0, dh(-by.1 + was.1 - h), 0, 0),
                        Edge::Right => (0, 0, dw(by.0), 0),
                        Edge::Bottom => (0, 0, 0, dh(by.1)),
                    };
                    let mut plan = base;
                    plan.grow(grow.0, grow.1, grow.2, grow.3);
                    if plan.size() != was {
                        let (dx, dy) = (plan.size().0 - was.0, plan.size().1 - was.1);
                        if *edge == Edge::Left {
                            self.eye.x += dx as f32 * 64.0;
                        }
                        if *edge == Edge::Top {
                            self.eye.y += dy as f32 * 64.0;
                        }
                        self.plan = plan;
                        self.picked = Picked::Nothing;
                        self.changed();
                        self.note(desk.audio, self.plan.size().0 + self.plan.size().1);
                    }
                }
            }
        }
        self.hand = hand;
    }

    fn fill_box(&mut self, r: (i32, i32, i32, i32)) -> bool {
        let tile = self.tile();
        let Some(m) = tile.material().filter(|_| self.eases()) else { return self.plan.fill(r, tile) };
        let plan = edit::ease(&self.plan, &edit::squares(&self.plan, r).collect(), m);
        let changed = plan != self.plan;
        self.plan = plan;
        changed
    }

    fn release(&mut self, desk: &mut Desk) {
        let square = self.square();
        match std::mem::replace(&mut self.hand, Hand::Empty) {
            Hand::Box { from, rub } => {
                let r = span(from, square);
                let done = if rub { edit::erase(&mut self.plan, r, false) } else { self.fill_box(r) };
                if done {
                    self.pop(r, rub);
                    desk.audio.play(if rub { "sfx_rip" } else { "sfx_load" }, 0.05);
                    self.changed();
                }
            }
            Hand::Marquee { from } => {
                let (w, h) = self.plan.size();
                let r = span(from, square);
                let (x, y) = (r.0.max(0), r.1.max(0));
                let r = (x, y, (r.0 + r.2).min(w) - x, (r.1 + r.3).min(h) - y);
                self.picked = if r.2 > 0 && r.3 > 0 && (from != square || !self.plan.tile(from.0, from.1).is_air()) { Picked::Piece(r) } else { Picked::Nothing };
            }
            Hand::Piece { clip, grab } => {
                let (x, y) = (square.0 - grab.0, square.1 - grab.1);
                clip.put(&mut self.plan, x, y);
                self.picked = Picked::Piece((x, y, clip.w, clip.h));
                desk.audio.play("sfx_stick", 0.05);
                self.changed();
            }
            Hand::Ramp { .. } | Hand::Sculpt { .. } => desk.audio.play("sfx_stick", 0.05),
            Hand::Carry { thing, .. } => {
                // A click on a sign that has not been moved is for writing on it.
                let still = self.before.as_ref().is_some_and(|b| b.things.get(thing) == self.plan.things.get(thing));
                if still && self.plan.things.get(thing).is_some_and(|t| t.kind == Kind::Hint) {
                    self.type_in(Field::Sign(thing));
                }
            }
            _ => {}
        }
        self.finish();
    }

    // ------------------------------------------------------------ choosing

    fn choose_tab(&mut self, tab: usize) {
        self.tab = tab % TABS.len();
        self.parts = parts(self.tab, self.plan.biome);
    }

    fn choose_part(&mut self, i: usize, audio: &Audio) {
        let Some(p) = self.parts.get(i).copied() else { return };
        (self.part, self.turned) = (p, None);
        if let Stuff::Ground(m) = p.stuff {
            self.land = m;
        }
        if !matches!(self.tool, Tool::Draw | Tool::Box | Tool::Fill) || !p.is_land() || matches!(p.stuff, Stuff::Hills | Stuff::Ramp) {
            self.tool = Tool::Draw;
        }
        self.picked = Picked::Nothing;
        audio.play_step("sfx_note", i % 8);
    }

    /// Takes whatever is under the pointer in hand.
    fn pick_up(&mut self, audio: &Audio) {
        let (x, y) = self.pointer();
        let (tab, part, turned) = if let Some(t) = self.plan.thing_at(x, y).map(|i| self.plan.things[i].clone()) {
            let all = (0..TABS.len()).flat_map(|tab| parts(tab, self.plan.biome).into_iter().map(move |p| (tab, p)));
            let like = |p: &Part| match p.stuff {
                Stuff::Prop(name) => t.kind == Kind::Prop && t.words == name,
                Stuff::Thing(kind, way, gold) => kind == t.kind && (kind != Kind::Wind || (way == UP) == (t.way == UP)) && (kind == Kind::Paper || gold == t.gold) && (!matches!(kind, Kind::Arrow | Kind::Wink) || way == t.way),
                _ => false,
            };
            let Some((tab, p)) = all.into_iter().find(|(_, p)| like(p)) else { return };
            (tab, p, Some(t))
        } else {
            let square = self.square();
            let Some(m) = self.plan.tile(square.0, square.1).material() else { return };
            let Some(p) = parts(0, 0).into_iter().find(|p| p.stuff == Stuff::Ground(m)) else { return };
            self.land = m;
            (0, p, None)
        };
        self.choose_tab(tab);
        (self.part, self.turned, self.tool, self.picked) = (part, turned, Tool::Draw, Picked::Nothing);
        audio.play_at("sfx_pop", 1.4);
    }

    fn turn(&mut self, audio: &Audio) {
        let back = self.shift();
        audio.play_at("sfx_letgo", if back { 0.9 } else { 1.1 });
        match (self.picked, &self.hand) {
            (Picked::Thing(i), _) if i < self.plan.things.len() => {
                if self.before.is_some() {
                    edit::turn(&mut self.plan.things[i], back);
                    self.changed();
                } else {
                    self.step(|p| edit::turn(&mut p.things[i], back));
                }
            }
            (Picked::Piece(_), Hand::Piece { clip, grab }) => self.hand = Hand::Piece { clip: clip.mirrored(), grab: (clip.w - 1 - grab.0, grab.1) },
            (Picked::Piece(r), _) => self.step(|p| {
                let clip = edit::lift(p, r);
                clip.mirrored().put(p, r.0, r.1);
            }),
            _ if self.in_blocks() => self.swap_ramps(),
            _ if self.part.stuff == Stuff::Ramp => {
                // For a ramp it is only yes or no.
                self.turned = if self.turned.is_some() { None } else { Some(Thing::new(Kind::Bell, 0.0, 0.0)) };
            }
            _ => {
                if let Some(mut t) = self.turned.take().or_else(|| self.part.thing(0.0, 0.0)) {
                    edit::turn(&mut t, back);
                    self.turned = Some(t);
                }
            }
        }
    }

    fn swap_ramps(&mut self) {
        self.ramps = !self.ramps;
        self.say(if self.ramps { "Steps get small ramps as you draw. Shift leaves them out." } else { "Plain blocks." });
    }

    fn throw_away(&mut self, audio: &mut Audio) {
        match self.picked {
            Picked::Thing(i) if i < self.plan.things.len() => self.step(|p| drop(p.things.remove(i))),
            Picked::Piece(r) => self.step(|p| drop(edit::lift(p, r))),
            _ => return,
        }
        self.picked = Picked::Nothing;
        audio.play("sfx_rip", 0.05);
    }

    fn copy(&mut self) -> bool {
        self.clip = match self.picked {
            Picked::Piece(r) => Some(Clip::of(&self.plan, r)).filter(|c| !c.is_empty()),
            Picked::Thing(i) => self.plan.things.get(i).map(|t| {
                let (x, y, w, h) = t.area();
                let at = (x.floor() as i32, y.floor() as i32, (w.ceil() as i32).max(1), (h.ceil() as i32).max(1));
                let mut c = Clip::of(&Plan::blank(0, 0), (0, 0, at.2, at.3));
                c.things = vec![Thing { x: t.x - at.0 as f64, y: t.y - at.1 as f64, ..t.clone() }];
                c
            }),
            Picked::Nothing => return false,
        };
        self.clip.is_some()
    }

    /// Hangs the copy on the pointer, to be put down with a click.
    fn paste(&mut self) {
        let Some(clip) = self.clip.clone() else { return };
        self.let_go();
        self.begin();
        let square = self.square();
        let grab = (clip.w / 2, clip.h / 2);
        self.tool = Tool::Select;
        self.picked = Picked::Piece((square.0 - grab.0, square.1 - grab.1, clip.w, clip.h));
        self.hand = Hand::Piece { clip, grab };
    }

    /// The other half of the same thing, right beside it.
    fn twin(&mut self) {
        if self.copy() {
            self.paste();
        }
    }

    // ------------------------------------------------------------ typing

    fn type_in(&mut self, field: Field) {
        let text = match field {
            Field::Name => self.plan.name.clone(),
            Field::By => self.plan.by.clone(),
            Field::Sign(i) => self.plan.things.get(i).map_or(String::new(), |t| t.words.clone()),
        };
        self.keys.clear();
        self.typing = Some(Typing { field, text });
    }

    /// Takes what has been typed so far.
    fn typed(&mut self) {
        let Some(t) = self.typing.take() else { return };
        let sharing = self.sheet == Some(Sheet::Share);
        self.step(|p| match t.field {
            Field::Name => p.name = super::plan::one_line(&t.text, super::plan::NAME_LONG),
            Field::By => p.by = super::plan::one_line(&t.text, super::plan::BY_LONG),
            Field::Sign(i) => {
                if let Some(s) = p.things.get_mut(i).filter(|s| s.kind == Kind::Hint) {
                    s.words = if t.text.trim().is_empty() { "Hello!".into() } else { t.text.trim().chars().take(super::plan::SIGN_LONG).collect() };
                }
            }
        });
        if sharing {
            // The name is in the code.
            self.look_over();
        }
    }

    fn hear_typing(&mut self, what: What, desk: &mut Desk) {
        use KeyCode as K;
        let Some(t) = &mut self.typing else { return };
        let most = match t.field {
            Field::Name => super::plan::NAME_LONG,
            Field::By => super::plan::BY_LONG,
            Field::Sign(_) => super::plan::SIGN_LONG,
        };
        match what {
            What::Char(c) if t.text.chars().count() < most && !c.is_control() && c != '#' => t.text.push(c),
            What::Key(K::Backspace, true) | What::Again(K::Backspace) => drop(t.text.pop()),
            // A sign has room for more than one line.
            What::Key(K::Enter, true) if matches!(t.field, Field::Sign(_)) && (self.keys.contains(&K::ShiftLeft) || self.keys.contains(&K::ShiftRight)) => t.text.push('\n'),
            What::Key(K::Enter | K::NumpadEnter | K::Tab, true) => self.typed(),
            What::Key(K::Escape, true) => self.typing = None,
            What::Key(K::KeyV, true) if self.keys.contains(&K::ControlLeft) || self.keys.contains(&K::ControlRight) => {
                let room = most.saturating_sub(t.text.chars().count());
                let new = desk.clipboard.get().unwrap_or_default();
                t.text.extend(new.chars().map(|c| if c.is_control() { ' ' } else { c }).filter(|c| *c != '#').take(room));
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ what happens

    /// `area` is where the virtual screen sits in the window.
    pub fn hear(&mut self, h: &Happened, area: (f32, f32, f32, f32), desk: &mut Desk) -> Option<Wish> {
        match h.what {
            What::Key(k, true) => drop(self.keys.insert(k)),
            What::Key(k, false) => drop(self.keys.remove(&k)),
            What::Focus(there) => {
                self.racers.awake = there;
                self.keys.clear();
                self.pad = (0.0, 0.0);
                self.let_go();
            }
            _ => {}
        }
        match h.what {
            What::Mouse(x, y) => {
                let was = self.mouse;
                self.mouse = ((x - area.0) * SCREEN.0 / area.2, (y - area.1) * SCREEN.1 / area.3);
                if self.hand == Hand::Pan {
                    self.eye.x -= (self.mouse.0 - was.0) / self.eye.zoom;
                    self.eye.y -= (self.mouse.1 - was.1) / self.eye.zoom;
                    self.keep_in_sight();
                } else if self.hand != Hand::Empty {
                    self.drag(desk);
                }
                None
            }
            What::Click(true) => self.click(desk),
            What::Click(false) => {
                self.release(desk);
                None
            }
            What::Right(true) if self.over_level() && self.hand == Hand::Empty => {
                self.press(true, desk);
                None
            }
            What::Right(false) if matches!(self.hand, Hand::Rub { .. } | Hand::Box { rub: true, .. }) => {
                self.release(desk);
                None
            }
            What::Middle(true) if self.sheet.is_none() => {
                self.let_go();
                self.hand = Hand::Pan;
                None
            }
            What::Middle(false) => {
                if self.hand == Hand::Pan {
                    self.hand = Hand::Empty;
                }
                None
            }
            What::Wheel(x, y) => {
                self.wheel(x, y);
                None
            }
            What::Stick(x, y) => {
                let lean = |v: f32| if v.abs() < 0.2 { 0.0 } else { (v.abs() - 0.2) / 0.8 * v.signum() };
                self.pad = (lean(x) * x.abs(), lean(y) * y.abs());
                None
            }
            What::Pad(b, down) => self.pressed_pad(b, down, desk),
            what if self.typing.is_some() => {
                self.hear_typing(what, desk);
                None
            }
            What::Key(k, true) => self.key(k, desk),
            What::Again(k @ (KeyCode::KeyZ | KeyCode::KeyY)) => self.key(k, desk),
            _ => None,
        }
    }

    fn click(&mut self, desk: &mut Desk) -> Option<Wish> {
        if self.typing.is_some() {
            self.typed();
        }
        // Something from the clipboard hangs on the pointer, and this puts it down.
        if matches!(self.hand, Hand::Piece { .. }) {
            return None;
        }
        if let Some(tap) = self.under().map(|b| b.tap) {
            return self.tap(tap, desk);
        }
        if self.sheet.is_some() {
            self.sheet = None;
        } else if self.held(KeyCode::Space) {
            self.hand = Hand::Pan;
        } else if self.over_level() {
            self.press(false, desk);
        }
        None
    }

    fn wheel(&mut self, x: f32, y: f32) {
        if self.sheet.is_some() {
            return;
        }
        if self.mouse.1 >= DOCK {
            let n = TABS.len();
            return self.choose_tab((self.tab + if y > 0.0 { 1 } else { n - 1 }) % n);
        }
        if self.shift() || x != 0.0 {
            self.eye.x += (x + if self.shift() { y } else { 0.0 }) * 160.0 / self.eye.zoom;
            return self.keep_in_sight();
        }
        self.want = (self.want * 1.18f32.powf(-y)).clamp(ZOOMS.0, ZOOMS.1);
        // Life size is worth stopping at.
        if (self.want - 1.0).abs() < 0.08 {
            self.want = 1.0;
        }
    }

    fn pressed_pad(&mut self, b: Pad, down: bool, desk: &mut Desk) -> Option<Wish> {
        match (b, down) {
            (Pad::South, true) => return self.click(desk),
            (Pad::South, false) => self.release(desk),
            (Pad::West, true) if self.over_level() && self.hand == Hand::Empty => self.press(true, desk),
            (Pad::West, false) if matches!(self.hand, Hand::Rub { .. } | Hand::Box { rub: true, .. }) => self.release(desk),
            (Pad::North, true) => return self.tap(Tap::Play, desk),
            (Pad::East, true) => return self.key(KeyCode::Escape, desk),
            (Pad::Start, true) => return self.tap(Tap::Open(Sheet::Menu), desk),
            (Pad::Select, true) => return self.tap(Tap::Undo, desk),
            (Pad::L1 | Pad::R1, true) => {
                let n = self.parts.len();
                let at = self.parts.iter().position(|p| *p == self.part).unwrap_or(0);
                self.choose_part((at + if b == Pad::R1 { 1 } else { n - 1 }) % n, desk.audio);
            }
            (Pad::L2, true) => self.wheel(0.0, 2.0),
            (Pad::R2, true) => self.wheel(0.0, -2.0),
            (Pad::L3, true) => self.turn(desk.audio),
            (Pad::Up | Pad::Down | Pad::Left | Pad::Right, _) => {
                let k = [(Pad::Up, KeyCode::ArrowUp), (Pad::Down, KeyCode::ArrowDown), (Pad::Left, KeyCode::ArrowLeft), (Pad::Right, KeyCode::ArrowRight)];
                let k = k.iter().find(|p| p.0 == b).map_or(KeyCode::ArrowUp, |p| p.1);
                if down { self.keys.insert(k) } else { self.keys.remove(&k) };
            }
            _ => {}
        }
        None
    }

    fn key(&mut self, k: KeyCode, desk: &mut Desk) -> Option<Wish> {
        use KeyCode as K;
        if k == K::Escape {
            if self.sheet.is_some() {
                self.sheet = None;
            } else if self.hand != Hand::Empty {
                self.take_back();
            } else if self.picked != Picked::Nothing {
                self.picked = Picked::Nothing;
            } else {
                self.sheet = Some(Sheet::Menu);
            }
            return None;
        }
        if self.sheet.is_some() {
            return if k == K::F1 { self.tap(Tap::Close, desk) } else { None };
        }
        if self.ctrl() {
            match k {
                K::KeyZ => self.step_back(self.shift(), desk.audio),
                K::KeyY => self.step_back(true, desk.audio),
                K::KeyC => {
                    if self.copy() {
                        self.say("Copied. Ctrl+V to put it down.");
                    }
                }
                K::KeyX => {
                    if self.copy() {
                        self.throw_away(desk.audio);
                    }
                }
                K::KeyV => self.paste(),
                K::KeyD => self.twin(),
                K::KeyA => {
                    let (w, h) = self.plan.size();
                    (self.tool, self.picked) = (Tool::Select, Picked::Piece((0, 0, w, h)));
                }
                K::KeyS => {
                    self.since_change = SETTLED * 2.0;
                    self.say("Kept. It is kept by itself, too.");
                }
                _ => {}
            }
            return None;
        }
        if let Some(n) = [K::Digit1, K::Digit2, K::Digit3, K::Digit4, K::Digit5, K::Digit6, K::Digit7, K::Digit8, K::Digit9, K::Digit0].iter().position(|d| *d == k) {
            self.choose_part(n, desk.audio);
            return None;
        }
        let tap = match k {
            K::Enter | K::NumpadEnter | K::Tab | K::KeyP => {
                // With Shift, from right here.
                return if self.shift() && self.over_level() {
                    let (x, y) = self.pointer();
                    let mut here = Thing::new(Kind::Arrow, 0.0, 0.0);
                    self.settle(&mut here, (x, y));
                    self.let_go();
                    Some(Wish::Play(Some((here.x as i32, here.y as i32))))
                } else {
                    self.tap(Tap::Play, desk)
                };
            }
            K::KeyB => Tap::Tool(Tool::Draw),
            K::KeyX => Tap::Tool(Tool::Box),
            K::KeyF => Tap::Tool(Tool::Fill),
            K::KeyE => Tap::Tool(Tool::Rub),
            K::KeyV => Tap::Tool(Tool::Select),
            K::KeyG => Tap::Grid,
            K::KeyJ => Tap::Jumps,
            K::KeyT => Tap::Race,
            K::KeyN => Tap::RaceNow,
            K::KeyL => Tap::Scout,
            K::KeyK => Tap::Shuffle,
            K::KeyC => Tap::Fit,
            K::KeyH => Tap::Flag,
            K::F1 => Tap::Open(Sheet::Help),
            K::BracketLeft => Tap::Across(-1),
            K::BracketRight => Tap::Across(1),
            K::Delete | K::Backspace => Tap::Bin,
            K::PageDown => Tap::Tab((self.tab + 1) % TABS.len()),
            K::PageUp => Tap::Tab((self.tab + TABS.len() - 1) % TABS.len()),
            K::KeyR => {
                self.turn(desk.audio);
                return None;
            }
            K::KeyQ => {
                if self.over_level() {
                    self.pick_up(desk.audio);
                }
                return None;
            }
            _ => return None,
        };
        self.tap(tap, desk)
    }

    fn go_by_map(&mut self) {
        let a = self.map_area();
        let (w, h) = self.plan.size();
        let at = |v: f32, from: f32, long: f32, size: i32| ((v - from) / long).clamp(0.0, 1.0) as f64 * size as f64;
        self.look_at(at(self.mouse.0, a.x, a.w, w), at(self.mouse.1, a.y, a.h, h));
    }

    /// Where the small map of the whole level is on the screen.
    pub(super) fn map_area(&self) -> Area {
        let (w, h) = self.plan.size();
        let most = Area::new(1510.0, DOCK + 40.0, 384.0, 128.0);
        let fit = (most.w / w as f32).min(most.h / h as f32);
        let (x, y) = most.middle();
        Area::centred(x, y, w as f32 * fit, h as f32 * fit)
    }

    fn tap(&mut self, tap: Tap, desk: &mut Desk) -> Option<Wish> {
        match tap {
            Tap::Nothing => {}
            Tap::Open(s) => {
                self.let_go();
                if s == Sheet::Share {
                    self.look_over();
                }
                self.sheet = Some(s);
            }
            Tap::Close => self.sheet = None,
            Tap::Leave => return Some(Wish::Leave),
            Tap::Settings => return Some(Wish::Settings),
            Tap::Play => {
                self.let_go();
                // Whoever wants to share it has to begin at the start, wherever the flag is.
                let from = self.flag.filter(|_| self.sheet != Some(Sheet::Share));
                self.sheet = None;
                return Some(Wish::Play(from));
            }
            Tap::Tool(t) => {
                self.tool = t;
                if t != Tool::Select {
                    self.picked = Picked::Nothing;
                }
                // A box and a bucket are for land.
                if matches!(t, Tool::Box | Tool::Fill) && !matches!(self.part.stuff, Stuff::Ground(_)) {
                    self.choose_tab(0);
                    if let Some(p) = self.parts.iter().find(|p| p.stuff == Stuff::Ground(self.land)) {
                        (self.part, self.turned) = (*p, None);
                    }
                }
                desk.audio.play_step("sfx_note", t as usize);
            }
            Tap::Across(by) => self.across = (self.across + by).clamp(1, 9),
            Tap::Ramps => {
                self.swap_ramps();
                desk.audio.play_at("sfx_letgo", 1.1);
            }
            Tap::Undo => self.step_back(false, desk.audio),
            Tap::Redo => self.step_back(true, desk.audio),
            Tap::Tab(t) => self.choose_tab(t),
            Tap::Part(i) => self.choose_part(i, desk.audio),
            Tap::Grid => self.grid = !self.grid,
            Tap::Jumps => {
                // Right first wherever the goal is, for a level may set off one way and come back the other.
                self.jumps = match self.jumps {
                    0 => 1,
                    1 => -1,
                    _ => 0,
                };
                match self.jumps {
                    1 => self.say("From the pointer, to the right: a run, a gallop and a launch. J again turns them round."),
                    -1 => self.say("To the left now. J again takes them away."),
                    _ => {}
                }
            }
            Tap::Race => {
                let on = self.racers.toggle();
                self.say(if on { "A unicorn sets off every five seconds. Keep drawing." } else { "No more unicorns." });
            }
            Tap::RaceNow => self.racers.send(),
            Tap::Scout => {
                let words = self.scout.start(&self.level);
                self.say(words);
            }
            Tap::Shuffle => {
                self.step(|p| p.scatter.seed = (p.scatter.seed % SEEDS + 3571) % SEEDS);
                desk.audio.play("sfx_blink_ready", 0.1);
            }
            Tap::Fit => {
                let whole = self.whole();
                // Again goes back to life size.
                if (self.eye.zoom - whole.zoom).abs() < 0.01 {
                    let (x, y) = self.tiles_at(Self::room().middle());
                    self.set_zoom(1.0);
                    self.look_at(x, y);
                } else {
                    (self.eye, self.want) = (whole, whole.zoom);
                }
            }
            Tap::Flag => {
                if self.flag.take().is_none() && self.over_level() {
                    let mut here = Thing::new(Kind::Arrow, 0.0, 0.0);
                    self.settle(&mut here, self.pointer());
                    self.flag = Some((here.x as i32, here.y as i32));
                    self.say("Tests begin at the flag now. H again takes it away.");
                } else if self.flag.is_none() {
                    self.say("Point at a spot and press H, and tests begin there.");
                }
                self.stale = true;
            }
            Tap::Type(f) => self.type_in(f),
            Tap::Biome(b) => {
                self.step(|p| p.biome = b);
                if self.tab == SCENERY {
                    self.choose_tab(SCENERY);
                }
                if matches!(self.part.stuff, Stuff::Prop(_)) {
                    (self.part, self.turned) = (parts(0, b)[0], None);
                }
                desk.audio.play_step("sfx_note", b % 8);
            }
            Tap::Lush(by) => self.step(|p| p.scatter.lush = (p.scatter.lush + by as f64 * 0.5).clamp(0.0, 3.0)),
            Tap::Hearts(n) => {
                self.step(|p| p.hearts = n.clamp(1, MOST_HEARTS));
                desk.audio.play_step("sfx_note", self.plan.hearts as usize % 8);
            }
            Tap::Grow(e, by) => {
                self.step(|p| match e {
                    Edge::Left => p.grow(by, 0, 0, 0),
                    Edge::Top => p.grow(0, by, 0, 0),
                    Edge::Right => p.grow(0, 0, by, 0),
                    Edge::Bottom => p.grow(0, 0, 0, by),
                });
                self.picked = Picked::Nothing;
            }
            Tap::CopyCode => match &self.code {
                Ok(code) => {
                    let done = desk.clipboard.set(code);
                    self.say(if done { "Copied. Paste it anywhere." } else { "The clipboard is busy. Try again." });
                    desk.audio.play_home("sfx_sparkle", 0.0);
                }
                Err(e) => self.say(e.clone()),
            },
            Tap::Export => return Some(Wish::Export),
            Tap::Folder => return Some(Wish::Folder),
            Tap::Knob(second, by) => {
                if let Picked::Thing(i) = self.picked
                    && let Some(t) = self.plan.things.get(i)
                {
                    let nature = t.kind.nature();
                    let Some(k) = (if second { nature.m } else { nature.n }) else { return None };
                    let round = t.kind == Kind::Cannon && !second;
                    self.step(|p| {
                        let v = if second { &mut p.things[i].m } else { &mut p.things[i].n };
                        let to = *v + by as f64 * k.step;
                        *v = if round { to.rem_euclid(360.0) } else { ((to * 100.0).round() / 100.0).clamp(k.from, k.to) };
                    });
                }
            }
            Tap::Turn | Tap::Mirror => self.turn(desk.audio),
            Tap::Gold => {
                if let Picked::Thing(i) = self.picked
                    && i < self.plan.things.len()
                {
                    self.step(|p| p.things[i].gold = !p.things[i].gold);
                }
            }
            Tap::Bin => self.throw_away(desk.audio),
            Tap::Twin => self.twin(),
            Tap::Map => {
                self.hand = Hand::Map;
                self.go_by_map();
            }
        }
        None
    }

    /// Whatever is going on elsewhere has to stop: the builder is being left.
    pub fn close(&mut self) {
        self.typed();
        self.let_go();
        self.scout.forget();
    }

    /// Opens a page by its name, or gets something going. For taking pictures.
    pub fn show(&mut self, what: &str) {
        if what == "shared" {
            // Flat ground, and somebody who has run along it.
            let (w, _) = self.plan.size();
            self.plan.fill((0, self.plan.spawn.1, w, 5), Tile::ROCK);
            let mut tape = Tape::blank(true);
            (0..6000).for_each(|_| tape.note(&crate::sim::Controls { x: 1.0, ..Default::default() }));
            self.plan.finished_by(&tape);
            self.changed();
        }
        self.sheet = match what {
            "menu" => Some(Sheet::Menu),
            "about" => Some(Sheet::About),
            "help" => Some(Sheet::Help),
            "share" | "shared" => {
                self.look_over();
                Some(Sheet::Share)
            }
            _ => None,
        };
        if what == "race" {
            self.racers.toggle();
        }
        if what == "jumps" {
            (self.jumps, self.mouse) = (1, (700.0, 560.0));
        }
        if what == "jumps-left" {
            (self.jumps, self.mouse) = (-1, (1220.0, 560.0));
        }
        if what == "thing" {
            self.picked = self.plan.things.iter().position(|t| t.kind.nature().n.is_some()).map_or(Picked::Nothing, Picked::Thing);
            if let Picked::Thing(i) = self.picked {
                let (x, y, ..) = self.plan.things[i].area();
                self.look_at(x, y);
            }
        }
        if what == "ramps" {
            // The same blocks twice, as they are and with ramps, on the ground and on a ledge.
            (self.part, self.ramps) = (self.parts[1], true);
            let (w, _) = self.plan.size();
            let (x, y) = self.plan.spawn;
            self.plan.fill((0, y, w, 5), Tile::ROCK);
            for (k, m) in [Material::Rock, Material::Wood, Material::Bedrock].into_iter().enumerate() {
                for (from, eased) in [(3, false), (19, true)] {
                    let foot = y - 4 * k as i32;
                    if k > 0 {
                        self.plan.fill((x + from, foot, 14, 1), Tile::flat(m));
                    }
                    let blocks = [(3, 1, 1, 1), (7, 1, 5, 1), (9, 2, 3, 1)].map(|(dx, up, w, h)| (x + from + dx, foot - up, w, h));
                    if eased {
                        let drawn = blocks.iter().flat_map(|r| edit::squares(&self.plan, *r)).collect();
                        self.plan = edit::ease(&self.plan, &drawn, m);
                        continue;
                    }
                    for r in blocks {
                        self.plan.fill(r, Tile::flat(m));
                    }
                }
            }
            self.changed();
        }
        if what == "whole" {
            let whole = self.whole();
            (self.eye, self.want) = (whole, whole.zoom);
        }
        if let Some(n) = what.strip_prefix("tab").and_then(|n| n.parse().ok()) {
            self.choose_tab(n);
        }
    }

    /// How many unicorns are running through it.
    pub fn runners(&self) -> usize {
        self.racers.all.len()
    }

    pub fn level(&self) -> &Arc<Level> {
        &self.level
    }

    pub fn camera(&self) -> Camera {
        self.eye
    }
}

/// The land as a few rectangles in its own colours, for showing it small.
pub fn map_of(plan: &Plan, art: &Art) -> Map {
    let inside = super::super::view::insides(art, BIOMES[plan.biome].key);
    let colour = |t: Tile| t.material().map_or(Colour::WHITE, |m| if m == Material::Rainbow { Colour::hex(0xB98CE8) } else { inside[m as usize] });
    let (w, h) = plan.size();
    let slopes = (0..w * h).map(|i| (i % w, i / w)).filter(|(x, y)| plan.tile(*x, *y).slope().is_some());
    let slopes = slopes.map(|(x, y)| ((x, y, 1, 1), colour(plan.tile(x, y))));
    plan.blocks().into_iter().map(|(r, t)| (r, colour(t))).chain(slopes).collect()
}
