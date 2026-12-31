//! What the builder looks like. The level is drawn by the same hands as in play. Everything laid over it is drawn in
//! screen pixels, so that lines are as thick from far away as from near.

use super::super::biome::{BIOMES, on_offer};
use super::super::menu::PALE;
use super::super::save::clock;
use super::super::story::DIFFICULTIES;
use super::super::trace::Trace;
use super::super::view::{BACKDROP_FALL, GOLD, INK, MIDDLE, View, backdrop, unicorn};
use super::builder::{Builder, Button, DOCK, Edge, Field, Grip, Hand, Picked, SIDE, Sheet, TOP, Tap, Tool};
use super::edit::{blot, span};
use super::icons::{self, Icon};
use super::parcel::ONE_MESSAGE;
use super::parts::{Part, Stuff, TABS};
use super::plan::{Kind, MOST, Thing, UP, LEFT, NIGHT};
use super::racers::{EVERY, Fate, MARKED, Way};
use super::reach::arcs;
use crate::engine::art::Art;
use crate::engine::canvas::{Area, Canvas, Colour};
use crate::engine::gfx::{Camera, SCREEN};
use crate::engine::text::{Align, Face, Style, Type};
use crate::sim::{HEARTS, MOST_HEARTS, V2};
use crate::sim::level::Material;
use crate::sim::player::{FALL_GRAVITY, GOLD_SHOT, GRAVITY, Pose, SHOT, pointing};
use std::time::Instant;

const BAR: Colour = Colour(0.078, 0.067, 0.118, 0.95);
const CARD: Colour = Colour(0.105, 0.092, 0.155, 0.98);
const RIM: Colour = Colour(1.0, 1.0, 1.0, 0.13);
const REST: Colour = Colour(1.0, 1.0, 1.0, 0.07);
const OVER: Colour = Colour(1.0, 1.0, 1.0, 0.17);
pub const LIT: Colour = Colour(0.84, 0.95, 0.39, 1.0);
pub(super) const DARK: Colour = Colour(0.10, 0.09, 0.14, 1.0);
pub(super) const GO: Colour = Colour(0.36, 0.80, 0.42, 1.0);
const BAD: Colour = Colour(1.0, 0.42, 0.42, 1.0);
/// The way the player went, the way the last test unicorn went, and the way the solver found.
const MINE: Colour = Colour(0.55, 0.88, 1.0, 1.0);
const THEIRS: Colour = Colour(1.0, 0.62, 0.84, 1.0);
const FOUND: Colour = GOLD;

pub(super) const fn strong(size: f32, colour: Colour) -> Style {
    Style::new(size, colour).face(Face::Strong)
}

/// How many hearts, in words.
pub(super) fn hearts(n: i32) -> String {
    if n == 1 { "1 heart".into() } else { format!("{n} hearts") }
}

/// How a button is just now.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Rest,
    On,
    /// There is nothing it could do.
    Off,
    /// The one that matters.
    Go,
}

/// The canvas with everything needed to lay buttons on it.
struct Ui<'a> {
    c: &'a mut Canvas,
    text: &'a mut Type,
    art: &'a Art,
    buttons: Vec<Button>,
    mouse: (f32, f32),
    /// Something is being dragged, so nothing lights up on the way.
    busy: bool,
}

impl Ui<'_> {
    /// Text around the middle of a box, or from its left.
    fn words(&mut self, a: Area, words: &str, align: Align, style: Style) -> f32 {
        let y = a.y + (a.h - self.text.line_height(style.face, style.size)) / 2.0;
        let x = match align {
            Align::Left => a.x,
            Align::Centre => a.middle().0,
            Align::Right => a.x + a.w,
        };
        self.text.line(self.c, words, x, y, align, style)
    }

    /// As large as fits.
    fn fitted(&mut self, a: Area, words: &str, align: Align, style: Style) {
        let wide = self.text.width(style, words);
        let size = if wide > a.w { (style.size * a.w / wide).max(9.0) } else { style.size };
        self.words(a, words, align, Style { size, ..style });
    }

    /// An empty button. Returns the colour for what is on it.
    fn frame(&mut self, a: Area, tap: Tap, tip: &str, look: Look) -> Colour {
        let over = !self.busy && look != Look::Off && a.has(self.mouse.0, self.mouse.1);
        let fill = match look {
            Look::On => LIT,
            Look::Go if over => Colour(0.45, 0.90, 0.50, 1.0),
            Look::Go => GO,
            Look::Off => REST.fade(0.5),
            Look::Rest if over => OVER,
            Look::Rest => REST,
        };
        self.c.fill(a, fill);
        if over {
            self.c.outline(a, 1.0, 2.0, Colour::WHITE.fade(0.55));
        }
        self.buttons.push(Button { area: a, tap: if look == Look::Off { Tap::Nothing } else { tap }, tip: tip.into() });
        match look {
            Look::On => DARK,
            Look::Off => Colour::WHITE.fade(0.25),
            _ => Colour::WHITE,
        }
    }

    fn icon(&mut self, a: Area, icon: Icon, tap: Tap, tip: &str, look: Look) {
        let colour = self.frame(a, tap, tip, look);
        icons::draw(self.c, icon, a.middle(), 33.0, colour);
    }

    fn button(&mut self, a: Area, words: &str, tap: Tap, tip: &str, look: Look) {
        let colour = self.frame(a, tap, tip, look);
        self.fitted(a.grow(-6.0), words, Align::Centre, strong(20.0, colour));
    }

    /// Something behind buttons, which takes clicks so that they do not reach the level.
    fn slab(&mut self, a: Area, colour: Colour) {
        self.c.fill(a, colour);
        self.buttons.push(Button { area: a, tap: Tap::Nothing, tip: String::new() });
    }

    fn card(&mut self, a: Area) {
        self.c.fill(a.grow(3.0), INK.fade(0.6));
        self.slab(a, CARD);
        self.c.outline(a, 1.0, 2.0, RIM);
    }

    /// A pill with a word in it, with its middle here.
    fn tag(&mut self, (x, y): (f32, f32), words: &str, colour: Colour) {
        let style = strong(16.0, DARK);
        let wide = self.text.width(style, words) + 16.0;
        let a = Area::centred(x, y, wide, 23.0);
        self.c.fill(a.grow(2.0), INK.fade(0.8 * colour.3));
        self.c.fill(a, colour);
        self.words(a, words, Align::Centre, Style { colour: DARK.fade(colour.3), ..style });
    }

    fn dashes(&mut self, from: (f32, f32), to: (f32, f32), colour: Colour) {
        let long = (to.0 - from.0).hypot(to.1 - from.1);
        let n = (long / 14.0).ceil().clamp(1.0, 200.0);
        let at = |t: f32| (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        for i in 0..n as i32 {
            self.c.stroke(at(i as f32 / n), at((i as f32 + 0.55) / n), 3.0, colour);
        }
    }

    /// One line of a page where something is typed.
    fn field(&mut self, a: Area, words: &str, typed: Option<&str>, tap: Tap, age: f32) {
        let on = typed.is_some();
        self.c.fill(a, if on { Colour(0.0, 0.0, 0.0, 0.55) } else { REST });
        self.c.outline(a, 1.0, 2.0, if on { LIT } else { RIM });
        self.buttons.push(Button { area: a, tap: if on { Tap::Nothing } else { tap }, tip: "Click to change it".into() });
        let style = strong(23.0, if on || !words.is_empty() { Colour::WHITE } else { Colour::WHITE.fade(0.4) });
        let inner = Area::new(a.x + 14.0, a.y, a.w - 28.0, a.h);
        match typed {
            None => self.fitted(inner, if words.is_empty() { "Click to write" } else { words }, Align::Left, style),
            Some(t) => {
                let caret = if age % 1.0 < 0.55 { "|" } else { "" };
                let last = t.rsplit('\n').next().unwrap_or("");
                // The end is what is being looked at.
                let mut shown = last;
                while self.text.width(style, shown) > inner.w - 10.0 && !shown.is_empty() {
                    shown = &shown[shown.chars().next().map_or(1, char::len_utf8)..];
                }
                self.words(inner, &format!("{shown}{caret}"), Align::Left, style);
            }
        }
    }
}

/// A picture of a thing that is not in the level, standing where it would be.
pub fn sketch(v: &mut View, t: &Thing, biome: usize, c: Colour) {
    let art = v.art;
    let px = |v: f64| (v * 64.0) as f32;
    let (x, y) = (px(t.x), px(t.y));
    let tile = |i: i32, up: f32| Area::new(x + i as f32 * 64.0, y - up, 64.0, 64.0);
    let biome = &BIOMES[biome.min(BIOMES.len() - 1)];
    match t.kind {
        Kind::Bramble => (0..t.w).for_each(|i| v.put(&art.get(biome.thorns[i as usize % biome.thorns.len()]).frame(0, 2), tile(i, 60.0), c)),
        Kind::Anemone => (0..t.w).for_each(|i| v.put(&art.get("shared/anemone").frame(2, 4), tile(i, 60.0), c)),
        Kind::Shard => {
            let s = art.get("shared/shard");
            v.put(&s.frame(0, 3), Area::new(x - 8.0, y - 28.0, s.w() / 3.0, s.h()), c);
        }
        Kind::Spring => v.centred(&art.get("shared/spring").frame(0, 2), x + 32.0, y - 36.0, 1.0, c),
        Kind::Crumble => (0..t.w).for_each(|i| v.put(&art.get("shared/crumble"), tile(i, 0.0).facing(i % 2 == 1), c)),
        Kind::Chime => (0..t.w).for_each(|i| v.put(&art.get("shared/chime").frame(0, 3), tile(i, 0.0), c)),
        Kind::Bell => v.put(&art.get("shared/bell").frame(0, 4), tile(0, 0.0), c),
        Kind::Sparkle => v.centred(&art.get("sparkles"), x + 32.0, y + 32.0, 1.0, c),
        Kind::Speed => v.centred(&art.get("ui/hud/speed"), x + 32.0, y + 32.0, 1.0, c),
        Kind::Swing => v.centred(&art.get("shared/trapeze").frame(0, 2), x + 32.0, y + 32.0, 1.0, if t.gold { c.times(Colour(1.0, 0.80, 0.34, 1.0)) } else { c }),
        Kind::Balloon => v.put(&art.get("shared/balloon").frame((t.x.max(0.0) as u16 + t.y.max(0.0) as u16 * 3) % 4, 4), Area::new(x, y + 2.0, 64.0, 80.0), c),
        Kind::Cannon => {
            let way = pointing(t.n);
            let (bx, by) = (x + 32.0 + way.x as f32 * 24.0, y + 32.0 + way.y as f32 * 24.0);
            v.canvas.turned(&art.get("shared/cannon"), bx, by, 1.0, (way.y as f32, -way.x as f32), if t.gold { c.times(Colour(1.0, 0.80, 0.34, 1.0)) } else { c });
            v.centred(&art.get("shared/cannon_base"), x + 32.0, y + 44.0, 1.0, c);
        }
        Kind::Paper => {
            let (flat, gold) = (t.w > t.h, t.n > 1200.0);
            let s = art.get(match (flat, gold) {
                (false, false) => "shared/paper",
                (false, true) => "shared/paper_gold",
                (true, false) => "shared/paper_flat",
                (true, true) => "shared/paper_flat_gold",
            });
            let long = t.w.max(t.h);
            for i in 0..long {
                let part = if long == 1 { 3 } else if i == 0 { 0 } else if i + 1 == long { 2 } else { 1 };
                let a = if flat { tile(i, 0.0) } else { Area::new(x, y + i as f32 * 64.0, 64.0, 64.0) };
                v.put(&s.frame(part, 8), a, c);
            }
        }
        Kind::Wind => {
            let s = art.get("shared/wind_streak");
            let dir = [(1.0, 0.0), (-1.0, 0.0), (0.0, -1.0)][t.way as usize % 3];
            for j in 0..t.h.min(20) {
                for i in 0..t.w.min(40) {
                    if (i + j) % 2 == 0 {
                        v.canvas.turned(&s, x + i as f32 * 64.0 + 32.0, y + j as f32 * 64.0 + 32.0, 1.0, dir, c);
                    }
                }
            }
        }
        Kind::Hint => v.put(&art.get("shared/sign"), Area::new(x + 8.0, y - 54.0, art.get("shared/sign").w(), art.get("shared/sign").h()), c),
        Kind::Arrow => v.centred(&art.get(["shared/sign_right", "shared/sign_left", "shared/sign_up"][t.way as usize % 3]), x + 32.0, y - 26.0, 1.0, c),
        Kind::Prop => {
            if let Some(s) = art.find(&format!("biomes/{}/props/{}", biome.key, t.words)) {
                v.put(&s, Area::centred(x, y - s.h() / 2.0 + 6.0, s.w(), s.h()).facing(t.gold), c);
            }
        }
        Kind::Kicker => {
            let s = art.get("shared/kicker");
            for i in 0..t.h {
                let part = if t.h == 1 { 3 } else if i == 0 { 0 } else if i + 1 == t.h { 2 } else { 1 };
                v.put(&s.frame(part, 8), Area::new(x, y + i as f32 * 64.0, 64.0, 64.0).facing(t.way == LEFT), c);
            }
        }
        Kind::Wire => {
            let (a, b) = ((x + 32.0, y + 32.0), (px(t.x + t.n) + 32.0, px(t.y + t.m) + 32.0));
            v.canvas.stroke(a, b, 13.0, INK.fade(c.3));
            v.canvas.stroke(a, b, 6.0, if t.gold { GOLD } else { Colour::hex(0xC9D3F0) }.fade(c.3));
            for (px, py) in [a, b] {
                v.centred(&art.get("shared/peg").frame(t.gold as u16, 2), px, py, 1.0, c);
            }
        }
        Kind::Wink => {
            let s = art.get("shared/wink").frame((t.way == NIGHT) as u16, 2);
            for (i, j) in (0..t.w).flat_map(|i| (0..t.h).map(move |j| (i, j))) {
                v.put(&s, Area::new(x + i as f32 * 64.0, y + j as f32 * 64.0, 64.0, 64.0), c);
            }
            let whole = Area::new(x, y, t.w as f32 * 64.0, t.h as f32 * 64.0);
            v.canvas.outline(whole.grow(-1.0), 8.0, 4.0, Colour::hex(if t.way == NIGHT { 0x9A9CFF } else { 0xFFD572 }).fade(c.3));
        }
        Kind::Firefly => v.centred(&art.get("shared/firefly").frame(0, 4), x + 32.0, y + 32.0, 1.0, c),
        Kind::Dark => {
            let s = art.get("shared/wisp");
            for (dx, dy, size, colour) in [(6.0, -8.0, 84.0, 0x8E1238), (0.0, 0.0, 78.0, 0x1A0F2A)] {
                v.canvas.shape(&s, Area::centred(x + 32.0 + dx, y + 32.0 + dy, size, size), Colour::hex(colour).fade(c.3));
            }
            for side in [-1.0, 1.0] {
                v.canvas.oval(x + 32.0 + side * 14.0, y + 30.0, 9.0, 7.0, Colour::hex(0xFFB84A).fade(c.3));
            }
        }
        Kind::Eye => {
            let scale = t.n as f32;
            v.centred(&art.get("biomes/deep/eye_lids").frame(3, 4), x, y, scale, c);
            v.centred(&art.get("biomes/deep/eye_pupil"), x, y, scale, c);
        }
    }
}

/// Draws a part of the palette in a box, as large as fits.
fn picture(ui: &mut Ui, p: &Part, biome: usize, to: Area) {
    let first = ui.c.quads.len();
    let art = ui.art;
    let key = BIOMES[biome.min(BIOMES.len() - 1)].key;
    let sheet = |m: Material| match m {
        Material::Rock => art.get(&format!("biomes/{key}/terrain_rock")),
        Material::Wood => art.get(&format!("biomes/{key}/terrain_wood")),
        Material::Pool => art.get("shared/pool"),
        Material::Rainbow => art.get("biomes/rainbow/terrain_rainbow"),
        Material::Rubber => art.get("shared/terrain_rubber"),
        Material::Bedrock => art.get(&format!("biomes/{key}/terrain_bedrock")),
        Material::Cloud => art.get("shared/terrain_cloud"),
    };
    let tile = |ui: &mut Ui, m: Material, id: u16, x: f32, y: f32| ui.c.sprite(&sheet(m).part(id % 8 * 64, id / 8 * 64, 64, 64), Area::new(x * 64.0, y * 64.0, 64.0, 64.0), Colour::WHITE);
    match p.stuff {
        Stuff::Hills => {
            for (id, x, y) in [(64, 0.0, 0.0), (66, 1.0, 0.0), (65, 0.0, 1.0), (67, 1.0, 1.0)] {
                tile(ui, Material::Rock, id, x, y);
            }
        }
        Stuff::Ramp => {
            for (id, x, y) in [(72, 0.0, 0.0), (73, 1.0, 0.0), (74, 0.0, 1.0), (75, 1.0, 1.0)] {
                tile(ui, Material::Rock, id, x, y);
            }
        }
        Stuff::Ground(Material::Pool) => tile(ui, Material::Pool, 0, 0.0, 0.0),
        Stuff::Ground(m) => tile(ui, m, 6, 0.0, 0.0),
        Stuff::Thing(..) | Stuff::Prop(_) => {
            if let Some(mut t) = p.thing(0.0, 0.0) {
                (t.w, t.h) = (t.w.min(2), t.h.min(2));
                if t.kind == Kind::Wire {
                    (t.n, t.m) = (1.6, if t.gold { -0.9 } else { 0.9 });
                }
                let mut v = View { canvas: ui.c, text: ui.text, art, corner: (-4000.0, -4000.0), span: (8000.0, 8000.0), far: (0.0, 0.0) };
                sketch(&mut v, &t, biome, Colour::WHITE);
            }
        }
    }
    // Then all of it is moved and shrunk to where it goes.
    let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for q in &ui.c.quads[first..] {
        let reach = (q.right[0].abs() + q.down[0].abs(), q.right[1].abs() + q.down[1].abs());
        lo = (lo.0.min(q.centre[0] - reach.0), lo.1.min(q.centre[1] - reach.1));
        hi = (hi.0.max(q.centre[0] + reach.0), hi.1.max(q.centre[1] + reach.1));
    }
    let fit = (to.w / (hi.0 - lo.0)).min(to.h / (hi.1 - lo.1)).min(1.0);
    let ((mx, my), (cx, cy)) = (to.middle(), ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0));
    for q in &mut ui.c.quads[first..] {
        q.centre = [mx + (q.centre[0] - cx) * fit, my + (q.centre[1] - cy) * fit];
        q.right = q.right.map(|v| v * fit);
        q.down = q.down.map(|v| v * fit);
    }
}

/// A number of a thing, as people would say it.
fn said(t: &Thing, second: bool) -> String {
    let v = if second { t.m } else { t.n };
    let tiles = |v: f64| if v == 1.0 { "1 tile".into() } else { format!("{v} tiles") };
    match (t.kind, second) {
        (Kind::Spring | Kind::Balloon | Kind::Swing | Kind::Shard | Kind::Wire, _) => tiles(v),
        (Kind::Dark, _) => format!("{v} a second"),
        (Kind::Cannon, false) => format!("{v}\u{b0}"),
        (Kind::Cannon, true) if v == 0.0 => "Fires by itself".into(),
        (Kind::Cannon, true) => format!("{v:.1} s"),
        (Kind::Anemone, _) => format!("+{:.1} s", v / 60.0),
        (Kind::Wind, _) if t.way == UP => if v < 0.0 { format!("Lifts {:.0}%", -v * 100.0) } else { format!("Falls {:.0}%", v * 100.0) },
        (Kind::Wind | Kind::Eye, _) => format!("x{v}"),
        _ => format!("{v}"),
    }
}

/// A small map of a level, as large as fits in a box, with its foot at the foot of the box.
pub fn small_map(c: &mut Canvas, map: &super::builder::Map, (w, h): (i32, i32), a: Area) {
    let fit = (a.w / w as f32).min(a.h / h as f32);
    let (left, top) = (a.middle().0 - w as f32 * fit / 2.0, a.y + a.h - h as f32 * fit);
    for ((x, y, tw, th), colour) in map {
        c.fill(Area::new(left + *x as f32 * fit, top + *y as f32 * fit, *tw as f32 * fit, (*th as f32 * fit).max(1.0)), *colour);
    }
}

/// A look at a biome through a window.
pub fn window_on(c: &mut Canvas, art: &Art, biome: usize, a: Area) {
    let mut world = Canvas::default();
    backdrop(&mut world, art, BIOMES[biome].key, (260.0, 1500.0), 1.0);
    world.finish();
    c.window(&world, &[], Camera::default(), a);
}

impl Builder {
    pub fn draw(&mut self, c: &mut Canvas, text: &mut Type, art: &Art, now: Instant, sign: &dyn Fn(&str) -> String) {
        self.draw_world(c, text, art, now, sign);
        c.in_world(false);
        let busy = !matches!(self.hand, Hand::Empty);
        let mut ui = Ui { c, text, art, buttons: Vec::new(), mouse: self.mouse, busy };
        self.draw_over(&mut ui);
        if self.sheet.is_none() {
            self.draw_card(&mut ui);
        }
        self.draw_bars(&mut ui);
        if let Some(sheet) = self.sheet {
            // Nothing behind a page can be clicked.
            ui.buttons.clear();
            ui.c.fill(Area::new(0.0, 0.0, SCREEN.0, SCREEN.1), Colour(0.03, 0.03, 0.07, 0.62));
            match sheet {
                Sheet::Menu => self.draw_menu(&mut ui),
                Sheet::About => self.draw_about(&mut ui),
                Sheet::Share => self.draw_share(&mut ui),
                Sheet::Help => self.draw_help(&mut ui),
            }
        }
        self.draw_toast(&mut ui);
        self.buttons = std::mem::take(&mut ui.buttons);
    }

    // ------------------------------------------------------------ the level

    fn draw_world(&mut self, c: &mut Canvas, text: &mut Type, art: &Art, now: Instant, sign: &dyn Fn(&str) -> String) {
        let (eye, biome) = (self.eye, &BIOMES[self.plan.biome]);
        let time = self.still.age as f32;
        let span = (SCREEN.0 / eye.zoom, SCREEN.1 / eye.zoom);
        let mut v = View { canvas: c, text, art, corner: (eye.x, eye.y), span, far: (eye.x, eye.y) };
        v.canvas.in_world(false);
        backdrop(v.canvas, art, biome.key, (eye.x, eye.y.clamp(0.0, BACKDROP_FALL)), 1.0);
        v.canvas.in_world(true);
        if eye.zoom > 0.85 {
            v.air(&biome.air, time);
        }
        // The gadgets are as the first of the unicorns has left them.
        let lead = self.racers.all.first();
        let play = lead.map_or(&self.still, |r| &r.play);
        let t = lead.map_or(1.0, |r| r.play.between(now));
        let level = &self.level;
        v.canvas.fixed(self.scenery.props.clone());
        v.eyes(play, t);
        for w in &level.winds {
            v.wind(w, time);
        }
        v.goal(level, time, true, true);
        for r in &self.racers.all {
            v.passing(&r.play);
            let at = r.play.player_at(r.play.between(now));
            let first = v.canvas.quads.len();
            r.play.tail.draw(v.canvas, at);
            r.play.cushion.bend(&mut v.canvas.quads[first..], at);
        }
        v.canvas.fixed(self.scenery.tiles(eye.x, eye.x + span.0));
        let (px, py) = self.pointer();
        self.crowd.draw(v.canvas, V2::new(px * 64.0 - MIDDLE.0 as f64, py * 64.0 - MIDDLE.1 as f64), (eye.x, eye.y), span);
        v.gadgets(play, level, biome.thorns, time, t);
        v.goal(level, time, false, true);

        // Whoever is waiting at the start.
        let at = self.still.player_at(1.0);
        let area = Area::centred(at.x as f32 + MIDDLE.0, at.y as f32 + MIDDLE.1, 64.0, 64.0);
        let left_alone = self.racers.all.iter().all(|r| r.play.sim.player.body.pos.distance(at) > 90.0);
        v.canvas.sprite(&unicorn(art, Pose::Idle, 0.0), area, Colour::WHITE.fade(if self.flag.is_some() { 0.45 } else if left_alone { 1.0 } else { 0.35 }));
        for r in &self.racers.all {
            v.player(&r.play, &r.cues, r.play.between(now), &[]);
        }
        v.signs(&self.still, level, sign);

        // What a click would put down, or what is hanging from the pointer.
        if let Hand::Piece { clip, grab } = &self.hand {
            let s = self.square();
            let (x, y) = (s.0 - grab.0, s.1 - grab.1);
            let inside = super::super::view::insides(art, biome.key);
            for j in 0..clip.h {
                for i in 0..clip.w {
                    if let Some(m) = clip.tile(i, j).material() {
                        v.canvas.fill(Area::new((x + i) as f32 * 64.0, (y + j) as f32 * 64.0, 64.0, 64.0), inside[m as usize].fade(0.7));
                    }
                }
            }
            for t in &clip.things {
                sketch(&mut v, &Thing { x: t.x + x as f64, y: t.y + y as f64, ..t.clone() }, self.plan.biome, Colour::WHITE.fade(0.7));
            }
        } else if self.puts_down()
            && let Some(t) = self.in_hand()
        {
            sketch(&mut v, &t, self.plan.biome, Colour::WHITE.fade(0.55));
        }
    }

    /// Whether a click here would put a new thing down.
    fn puts_down(&self) -> bool {
        self.hand == Hand::Empty && self.over_level() && self.tool == Tool::Draw && !self.part.is_land() && self.thing_under().is_none() && !self.over_start() && !self.over_goal()
    }

    fn square_area(&self, (x, y, w, h): (i32, i32, i32, i32)) -> Area {
        let ((l, t), (r, b)) = (self.on_screen(x as f64, y as f64), self.on_screen((x + w) as f64, (y + h) as f64));
        Area::new(l, t, r - l, b - t)
    }

    fn draw_over(&self, ui: &mut Ui) {
        let (w, h) = self.plan.size();
        let all = self.square_area((0, 0, w, h));
        // Out of bounds.
        let shade = Colour(0.05, 0.04, 0.09, 0.66);
        ui.c.fill(Area::new(0.0, 0.0, SCREEN.0, all.y.max(0.0)), shade);
        ui.c.fill(Area::new(0.0, all.y + all.h, SCREEN.0, (SCREEN.1 - all.y - all.h).max(0.0)), shade);
        ui.c.fill(Area::new(0.0, all.y, all.x.max(0.0), all.h), shade);
        ui.c.fill(Area::new(all.x + all.w, all.y, (SCREEN.0 - all.x - all.w).max(0.0), all.h), shade);
        if self.grid {
            self.draw_grid(ui, all);
        }
        for (a, thick) in [(all.grow(3.0), 6.0), (all.grow(1.0), 2.0)] {
            let colour = if thick > 3.0 { INK.fade(0.5) } else { Colour::WHITE.fade(0.7) };
            for (from, to) in [((a.x, a.y), (a.x + a.w, a.y)), ((a.x, a.y + a.h), (a.x + a.w, a.y + a.h)), ((a.x, a.y), (a.x, a.y + a.h)), ((a.x + a.w, a.y), (a.x + a.w, a.y + a.h))] {
                ui.c.stroke(from, to, thick, colour);
            }
        }

        for p in &self.scout.spots {
            let (x, y) = self.on_screen(p.x / 64.0 + 0.3, p.y / 64.0 - 0.4);
            if x > 0.0 && x < SCREEN.0 && y > TOP && y < DOCK {
                ui.c.disc(x, y, 3.0, FOUND.fade(0.75));
            }
        }
        if let Some((way, _)) = &self.scout.way {
            self.draw_trail(ui, way, FOUND);
        }
        if let Some(t) = &self.racers.trail {
            self.draw_trail(ui, t, THEIRS.fade(0.8));
        }
        if let Some(t) = &self.trail {
            self.draw_trail(ui, t, MINE);
        }
        for r in self.racers.all.iter().filter(|r| r.way == Way::Trying) {
            let p = r.play.sim.player.body.pos;
            let (x, y) = self.on_screen(p.x / 64.0 + 0.3, p.y / 64.0 - 1.5);
            ui.tag((x, y - 30.0), "Trying something", MINE);
        }
        for m in &self.racers.marks {
            let (x, y) = self.on_screen(m.at.x / 64.0 + 0.3, m.at.y / 64.0 - 0.4);
            let fade = ((MARKED - m.age) / 1.0).min(1.0);
            let hop = (1.0 - m.age / 0.25).max(0.0) * 14.0;
            match m.fate {
                Fate::Home(t) => ui.tag((x, y - 50.0 - hop), &clock(t), GO.fade(fade)),
                Fate::Stuck => ui.tag((x, y - 50.0 - hop), "Which way?", GOLD.fade(fade)),
                Fate::Lost | Fate::TooFar => {
                    if m.fate == Fate::TooFar {
                        ui.tag((x, y.clamp(TOP + 20.0, DOCK - 20.0) - 34.0 - hop), "Too far", BAD.fade(fade));
                    }
                    for (a, b) in [((-1.0, -1.0), (1.0, 1.0)), ((-1.0, 1.0), (1.0, -1.0))] {
                        let (r, y) = (11.0 + hop, y.clamp(TOP + 20.0, DOCK - 20.0));
                        ui.c.stroke((x + a.0 * r, y + a.1 * r), (x + b.0 * r, y + b.1 * r), 9.0, INK.fade(fade));
                        ui.c.stroke((x + a.0 * r, y + a.1 * r), (x + b.0 * r, y + b.1 * r), 5.0, BAD.fade(fade));
                    }
                }
            }
        }

        let ((sx, sy), (gx, gy)) = (self.plan.spawn, self.plan.goal);
        let (x, y) = self.on_screen(sx as f64 + 0.45, sy as f64 - 1.0);
        let over = self.over_level() && self.over_start() || matches!(self.hand, Hand::Start { .. });
        ui.tag((x, y - 22.0), "START", if over { LIT } else { Colour::WHITE.fade(0.85) });
        if over {
            for (dy, up) in [(-46.0, -1.0), (44.0 + 64.0 * self.eye.zoom, 1.0)] {
                for side in [-9.0, 9.0] {
                    ui.c.stroke((x + side, y + dy), (x, y + dy + 9.0 * up), 5.0, LIT);
                }
            }
        }
        let (x, y) = self.on_screen(gx as f64 + 0.5, gy as f64 - 1.75);
        let over = self.over_level() && self.over_goal() || matches!(self.hand, Hand::Goal { .. });
        ui.tag((x, y - 16.0), "GOAL", if over { LIT } else { GOLD.fade(0.9) });
        if let Some((fx, fy)) = self.flag {
            let (x, y) = self.on_screen(fx as f64 + 0.5, fy as f64);
            ui.c.stroke((x, y), (x, y - 70.0), 7.0, INK);
            ui.c.stroke((x, y - 2.0), (x, y - 68.0), 3.0, Colour::WHITE);
            ui.tag((x + 34.0, y - 58.0), "TEST", MINE);
        }

        for p in &self.pops {
            let (l, t) = self.on_screen(p.at.0, p.at.1);
            let a = Area::new(l, t, p.at.2 as f32 * 64.0 * self.eye.zoom, p.at.3 as f32 * 64.0 * self.eye.zoom);
            let f = 1.0 - p.age / 0.35;
            if p.gone {
                ui.c.fill(a.grow(-a.w.min(a.h) * 0.5 * (1.0 - f)), BAD.fade(0.45 * f));
            } else {
                ui.c.fill(a, Colour::WHITE.fade(0.5 * f * f));
                ui.c.outline(a.grow(12.0 * (1.0 - f)), 4.0, 3.0, Colour::WHITE.fade(0.8 * f));
            }
        }
        self.draw_tool(ui);
        if self.sheet.is_none() {
            self.draw_notes(ui);
        }
        for e in Edge::ALL {
            let Some((x, y)) = self.edge_at(e) else { continue };
            let held = matches!(self.hand, Hand::Edge { edge, .. } if edge == e);
            let near = self.hand == Hand::Empty && self.sheet.is_none() && (x - self.mouse.0).abs() < 30.0 && (y - self.mouse.1).abs() < 30.0;
            let along = matches!(e, Edge::Left | Edge::Right);
            let a = if along { Area::centred(x, y, 22.0, 56.0) } else { Area::centred(x, y, 56.0, 22.0) };
            ui.c.fill(a.grow(2.0), INK.fade(0.8));
            ui.c.fill(a, if held || near { LIT } else { Colour::WHITE.fade(0.85) });
            for s in [-1.0f32, 1.0] {
                let (tip, side) = (7.0 * s, 3.0 * s);
                for d in [-5.0f32, 5.0] {
                    let (from, to) = if along { ((x + side, y + d), (x + tip, y)) } else { ((x + d, y + side), (x, y + tip)) };
                    ui.c.stroke(from, to, 3.0, DARK);
                }
            }
            if held || near {
                let words = format!("{w} x {h}{}", if (w, h) == MOST { ", as big as it gets" } else { "" });
                let (dx, dy) = match e {
                    Edge::Left => (76.0, 0.0),
                    Edge::Right => (-76.0, 0.0),
                    Edge::Top => (0.0, 32.0),
                    Edge::Bottom => (0.0, -32.0),
                };
                ui.tag((x + dx, y + dy), &words, LIT);
            }
        }
    }

    fn draw_grid(&self, ui: &mut Ui, all: Area) {
        let one = 64.0 * self.eye.zoom;
        let every = if one >= 20.0 { 1 } else if one >= 9.0 { 5 } else { 10 };
        let (w, h) = self.plan.size();
        let (a, b) = (self.tiles_at((0.0, TOP)), self.tiles_at((SCREEN.0, DOCK)));
        let (top, foot) = (all.y.max(0.0), (all.y + all.h).min(SCREEN.1));
        let (left, right) = (all.x.max(0.0), (all.x + all.w).min(SCREEN.0));
        let tone = |i: i32| if i % 10 == 0 { 0.20 } else if every == 1 && i % 5 != 0 { 0.07 } else { 0.12 };
        for x in (a.0.floor() as i32).max(0)..=(b.0.ceil() as i32).min(w) {
            if x % every == 0 {
                let sx = self.on_screen(x as f64, 0.0).0;
                ui.c.fill(Area::new(sx.round(), top, 1.0, (foot - top).max(0.0)), Colour::WHITE.fade(tone(x)));
            }
        }
        for y in (a.1.floor() as i32).max(0)..=(b.1.ceil() as i32).min(h) {
            if y % every == 0 {
                let sy = self.on_screen(0.0, y as f64).1;
                ui.c.fill(Area::new(left, sy.round(), (right - left).max(0.0), 1.0), Colour::WHITE.fade(tone(y)));
            }
        }
    }

    fn draw_trail(&self, ui: &mut Ui, t: &Trace, colour: Colour) {
        let spot = |x: f32, y: f32| self.on_screen((x as f64 + 19.0) / 64.0, (y as f64 - 26.0) / 64.0);
        let seen = |(x, y): (f32, f32)| x > -60.0 && x < SCREEN.0 + 60.0 && y > -60.0 && y < SCREEN.1 + 60.0;
        let mut last: Option<(f32, f32)> = None;
        for (i, p) in t.points.iter().enumerate() {
            let at = spot(p.x, p.y);
            let Some(from) = last else {
                last = Some(at);
                continue;
            };
            // Points closer than this make no odds, unless it is the end.
            if (at.0 - from.0).hypot(at.1 - from.1) < 5.0 && i + 1 < t.points.len() && !p.blinked {
                continue;
            }
            last = Some(at);
            if !seen(at) && !seen(from) {
                continue;
            }
            if p.blinked {
                ui.dashes(from, at, colour.fade(0.7));
            } else {
                ui.c.stroke(from, at, 6.0, INK.fade(0.35 * colour.3));
                ui.c.stroke(from, at, 3.0, colour);
            }
        }
    }

    /// What the tool in hand would do, or is doing.
    fn draw_tool(&self, ui: &mut Ui) {
        let square = self.square();
        let here = self.over_level();
        let boxed = |ui: &mut Ui, r: (i32, i32, i32, i32), colour: Colour, size: bool| {
            let a = self.square_area(r);
            ui.c.fill(a, colour.fade(0.22));
            ui.c.outline(a, 1.0, 3.0, colour);
            if size && (r.2 > 1 || r.3 > 1) {
                ui.tag((a.middle().0, a.y - 16.0), &format!("{} x {}", r.2, r.3), colour);
            }
        };
        match &self.hand {
            Hand::Box { from, rub } => boxed(ui, span(*from, square), if *rub { BAD } else { LIT }, true),
            Hand::Marquee { from } if *from != square => boxed(ui, span(*from, square), Colour::WHITE, true),
            Hand::Rub { .. } => boxed(ui, blot(square, self.across), BAD, false),
            Hand::Ramp { from } => boxed(ui, span(*from, square), LIT.fade(0.6), true),
            Hand::Empty if here && self.thing_under().is_none() && !self.over_start() && !self.over_goal() => match self.tool {
                Tool::Rub => boxed(ui, blot(square, self.across), BAD, false),
                Tool::Draw if matches!(self.part.stuff, Stuff::Ground(_)) => boxed(ui, blot(square, self.across), Colour::WHITE.fade(0.8), false),
                Tool::Draw if self.part.stuff == Stuff::Hills => {
                    let a = self.square_area((square.0, square.1, 1, 1));
                    ui.c.fill(a, Colour::WHITE.fade(0.15));
                    ui.c.fill(Area::new(a.x - 10.0, a.y - 3.0, a.w + 20.0, 6.0), LIT);
                }
                Tool::Draw if self.part.stuff == Stuff::Ramp => boxed(ui, (square.0, square.1, 1, 1), LIT, false),
                Tool::Box | Tool::Fill => boxed(ui, (square.0, square.1, 1, 1), LIT, false),
                _ => {}
            },
            _ => {}
        }
        if let Picked::Piece(r) = self.picked {
            let r = if let Hand::Piece { clip, grab } = &self.hand { (square.0 - grab.0, square.1 - grab.1, clip.w, clip.h) } else { r };
            boxed(ui, r, Colour::WHITE.fade(0.9), true);
        }
        // Whatever could be taken hold of lights up.
        if self.hand == Hand::Empty && here
            && let Some(i) = self.thing_under()
            && self.picked != Picked::Thing(i)
        {
            let (x, y, w, h) = self.plan.things[i].area();
            let ((l, t), z) = (self.on_screen(x, y), 64.0 * self.eye.zoom);
            ui.c.outline(Area::new(l, t, w as f32 * z, h as f32 * z).grow(3.0), 5.0, 3.0, Colour::WHITE.fade(0.8));
        }
        let picked = if let Picked::Thing(i) = self.picked { self.plan.things.get(i).cloned() } else { None };
        if let Some(t) = &picked {
            self.draw_guide(ui, t);
            let (x, y, w, h) = t.area();
            let ((l, top), z) = (self.on_screen(x, y), 64.0 * self.eye.zoom);
            ui.c.outline(Area::new(l, top, w as f32 * z, h as f32 * z).grow(4.0), 6.0, 3.0, LIT);
            for (g, (gx, gy)) in Self::grips(t) {
                let (x, y) = self.on_screen(gx, gy);
                let near = (x - self.mouse.0).hypot(y - self.mouse.1) < 17.0 || matches!(self.hand, Hand::Grip { grip, .. } if grip == g);
                ui.c.disc(x, y, if near { 14.0 } else { 11.0 }, INK);
                ui.c.disc(x, y, if near { 11.0 } else { 8.0 }, if g == Grip::Number { GOLD } else { LIT });
            }
            if matches!(self.hand, Hand::Grip { grip: Grip::Number, .. }) {
                ui.tag((self.mouse.0, self.mouse.1 - 36.0), &said(t, false), GOLD);
            }
        } else if self.puts_down()
            && let Some(t) = self.in_hand()
        {
            self.draw_guide(ui, &t);
        }
        if self.jumps != 0 && here {
            self.draw_jumps(ui);
        }
    }

    /// What a thing will do: how high it throws, or which way it fires.
    fn draw_guide(&self, ui: &mut Ui, t: &Thing) {
        let (x, y, w, h) = t.area();
        let (mx, my) = (x + w / 2.0, y + h / 2.0);
        let at = |x: f64, y: f64| self.on_screen(x, y);
        match t.kind {
            Kind::Spring => {
                ui.dashes(at(mx, t.y - 0.4), at(mx, t.y - t.n), GOLD);
                let (a, b) = (at(mx - 0.6, t.y - t.n), at(mx + 0.6, t.y - t.n));
                ui.c.stroke(a, b, 4.0, GOLD);
            }
            Kind::Balloon => ui.dashes(at(mx, my), at(mx, my - t.n), GOLD),
            Kind::Dark => {
                // Where its edge begins, from one side of the level to the other, and which way it goes.
                let (wide, high) = (self.plan.size().0 as f64, self.plan.size().1 as f64);
                let (a, b) = if t.way == UP { ((0.0, t.y), (wide, t.y)) } else { ((t.x, 0.0), (t.x, high)) };
                ui.dashes(at(a.0, a.1), at(b.0, b.1), Colour::hex(0xE05A7A));
                let (dx, dy) = [(1.0, 0.0), (-1.0, 0.0), (0.0, -1.0)][t.way as usize % 3];
                for k in 1..12 {
                    let f = k as f64 / 12.0;
                    let (px, py) = (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
                    let (tip, foot) = (at(px + dx * 1.2, py + dy * 1.2), at(px, py));
                    ui.c.stroke(foot, tip, 4.0, Colour::hex(0xE05A7A));
                    ui.c.disc(tip.0, tip.1, 6.0, Colour::hex(0xE05A7A));
                }
            }
            Kind::Shard => {
                for side in [-1.0, 1.0] {
                    ui.dashes(at(mx, my), at(mx + side * t.n, my), GOLD);
                }
            }
            Kind::Swing => {
                let ((cx, cy), r) = (at(mx, my), t.n as f32 * 64.0 * self.eye.zoom);
                for i in 0..36 {
                    // It catches from below.
                    let turn = |k: f32| (k / 36.0 * std::f32::consts::TAU).sin_cos();
                    let ((s, c), (s2, c2)) = (turn(i as f32), turn(i as f32 + 0.6));
                    let fade = if s >= 0.0 { 1.0 } else { 0.25 };
                    ui.c.stroke((cx + c * r, cy + s * r), (cx + c2 * r, cy + s2 * r), 3.0, GOLD.fade(fade));
                }
            }
            Kind::Cannon => {
                // Where a good shot goes, until it meets something.
                let v = pointing(t.n) * if t.gold { GOLD_SHOT } else { SHOT };
                let (mut p, mut v) = (V2::new(mx, my) * 64.0, v);
                let mut last = at(mx, my);
                for i in 0..160 {
                    let dt = 1.0 / 40.0;
                    v.y += GRAVITY * if v.y > 0.0 { FALL_GRAVITY } else { 1.0 } * dt;
                    p += v * dt;
                    let (tx, ty) = (p.x / 64.0, p.y / 64.0);
                    let to = at(tx, ty);
                    if i % 2 == 0 {
                        ui.c.stroke(last, to, 4.0, GOLD.fade(0.9));
                    }
                    last = to;
                    if ty > self.plan.size().1 as f64 || i > 3 && !self.plan.tile(tx.floor() as i32, ty.floor() as i32).is_air() {
                        ui.c.disc(to.0, to.1, 7.0, GOLD);
                        break;
                    }
                }
            }
            _ => {}
        }
    }

    /// From the pointer, or from the floor under it.
    fn draw_jumps(&self, ui: &mut Ui) {
        let (px, py) = self.pointer();
        let (col, row) = (px.floor() as i32, py.floor() as i32);
        let floor = (row..(row + 5).min(self.plan.size().1)).find(|y| !self.plan.tile(col, *y).is_air()).map_or(py, |y| y as f64);
        let side = self.jumps as f64;
        for (a, colour) in arcs().iter().zip([Colour::WHITE, THEIRS, Colour::hex(0xBE95FF)]) {
            let at = |p: &V2| self.on_screen(px + p.x * side, floor + p.y);
            for w in a.path.windows(2) {
                ui.c.stroke(at(&w[0]), at(&w[1]), 6.0, INK.fade(0.4));
                ui.c.stroke(at(&w[0]), at(&w[1]), 3.0, colour);
            }
            let (x, y) = self.on_screen(px + a.far * side, floor);
            ui.c.disc(x, y, 6.0, colour);
            // The first two are too close together for their names to be side by side.
            let down = if a.name == "Gallop" { 48.0 } else { 20.0 };
            ui.tag((x, y + down), &format!("{} {:.1}", a.name, a.far), colour);
        }
    }

    fn draw_notes(&self, ui: &mut Ui) {
        let mut said = None;
        for n in &self.notes {
            let (x, y) = self.on_screen(n.at.0, n.at.1);
            if x < SIDE || x > SCREEN.0 - SIDE || y < TOP + 10.0 || y > DOCK - 10.0 {
                continue;
            }
            let y = y - 14.0;
            ui.c.disc(x, y, 14.0, INK);
            ui.c.disc(x, y, 11.5, Colour::hex(0xFF9A3D));
            ui.words(Area::centred(x, y, 20.0, 22.0), "!", Align::Centre, strong(19.0, DARK));
            if (x - self.mouse.0).hypot(y - self.mouse.1) < 16.0 {
                said = Some((x, y, n.says));
            }
        }
        if let Some((x, y, says)) = said {
            ui.tag((x, y - 30.0), says, Colour::hex(0xFFC08A));
        }
    }

    // ------------------------------------------------------------ what is chosen

    /// The card beside whatever is chosen.
    fn draw_card(&self, ui: &mut Ui) {
        // Out of the way while something is being dragged.
        if self.hand != Hand::Empty {
            return;
        }
        match self.picked {
            Picked::Nothing => {}
            Picked::Piece(r) => {
                let a = self.square_area(r);
                let x = a.middle().0.clamp(SIDE + 120.0, SCREEN.0 - SIDE - 120.0);
                let y = (a.y - 84.0).clamp(TOP + 10.0, DOCK - 80.0);
                let card = Area::new(x - 102.0, y, 204.0, 58.0);
                ui.card(card);
                let cell = |i: f32| Area::new(card.x + 7.0 + i * 64.0, y + 7.0, 60.0, 44.0);
                ui.icon(cell(0.0), Icon::Copy, Tap::Twin, "Another one of these (Ctrl+D)", Look::Rest);
                ui.icon(cell(1.0), Icon::Mirror, Tap::Mirror, "The other way round (R)", Look::Rest);
                ui.icon(cell(2.0), Icon::Bin, Tap::Bin, "Take it away (Delete)", Look::Rest);
            }
            Picked::Thing(i) => {
                let Some(t) = self.plan.things.get(i) else { return };
                let nature = t.kind.nature();
                let knobs: Vec<_> = [(false, nature.n), (true, nature.m)].into_iter().filter_map(|(s, k)| Some((s, k?))).collect();
                let writes = t.kind == Kind::Hint;
                let (wide, tall) = (292.0, 48.0 + knobs.len() as f32 * 46.0 + if writes { 56.0 } else { 0.0 } + 56.0);
                let (x, y, w, h) = t.area();
                let ((l, top), (r, _)) = (self.on_screen(x, y), self.on_screen(x + w, y + h));
                let right = r + 30.0 + wide < SCREEN.0 - SIDE;
                let a = Area::new(if right { r + 30.0 } else { (l - 30.0 - wide).max(SIDE + 6.0) }, (top - 20.0).clamp(TOP + 10.0, DOCK - 46.0 - tall), wide, tall);
                ui.card(a);
                let name = if t.kind == Kind::Prop { Part { stuff: Stuff::Prop(""), name: "", says: "" }.title() + &t.words.replace('_', " ") } else { nature.name.to_string() };
                let name = if t.gold && nature.gold { format!("Gold {}", name.to_lowercase()) } else { name };
                ui.fitted(Area::new(a.x + 14.0, a.y + 8.0, wide - 28.0, 34.0), &name, Align::Left, Style::new(20.0, LIT));
                let mut y = a.y + 48.0;
                if writes {
                    let typed = self.typing.as_ref().filter(|s| s.field == Field::Sign(i)).map(|s| s.text.as_str());
                    ui.field(Area::new(a.x + 12.0, y, wide - 24.0, 44.0), &t.words.replace('\n', " / "), typed, Tap::Type(Field::Sign(i)), self.age);
                    y += 56.0;
                }
                for (second, k) in knobs {
                    ui.words(Area::new(a.x + 14.0, y, 100.0, 38.0), k.name, Align::Left, strong(18.0, PALE));
                    ui.button(Area::new(a.x + 112.0, y, 38.0, 38.0), "-", Tap::Knob(second, -1), "Less", Look::Rest);
                    ui.fitted(Area::new(a.x + 154.0, y, 82.0, 38.0), &said(t, second), Align::Centre, strong(18.0, Colour::WHITE));
                    ui.button(Area::new(a.x + 240.0, y, 38.0, 38.0), "+", Tap::Knob(second, 1), "More", Look::Rest);
                    y += 46.0;
                }
                let turns = matches!(t.kind, Kind::Wind | Kind::Arrow | Kind::Cannon | Kind::Paper | Kind::Prop | Kind::Anemone | Kind::Kicker | Kind::Wink | Kind::Wire | Kind::Dark);
                let mut x = a.x + 12.0;
                let mut cell = || {
                    x += 66.0;
                    Area::new(x - 66.0, y, 60.0, 44.0)
                };
                if turns {
                    ui.icon(cell(), Icon::Turn, Tap::Turn, "Turn it (R)", Look::Rest);
                }
                if nature.gold {
                    let look = if t.gold { Look::On } else { Look::Rest };
                    ui.button(cell(), "Gold", Tap::Gold, "Gold ones do more", look);
                }
                ui.icon(cell(), Icon::Copy, Tap::Twin, "Another one of these (Ctrl+D)", Look::Rest);
                ui.icon(cell(), Icon::Bin, Tap::Bin, "Take it away (Delete)", Look::Rest);
            }
        }
    }

    // ------------------------------------------------------------ the bars

    fn draw_bars(&self, ui: &mut Ui) {
        self.draw_top(ui);
        self.draw_tools(ui);
        self.draw_dock(ui);
        self.draw_tip(ui);
    }

    fn draw_top(&self, ui: &mut Ui) {
        ui.slab(Area::new(0.0, 0.0, SCREEN.0, TOP), BAR);
        let biome = &BIOMES[self.plan.biome];
        ui.c.fill(Area::new(0.0, TOP - 3.0, SCREEN.0, 3.0), biome.accent.fade(0.8));
        ui.icon(Area::new(12.0, 10.0, 60.0, 50.0), Icon::Menu, Tap::Open(Sheet::Menu), "Menu (Esc)", Look::Rest);
        let typed = self.typing.as_ref().filter(|t| t.field == Field::Name).map(|t| t.text.as_str());
        ui.field(Area::new(84.0, 10.0, 420.0, 50.0), self.plan.title(), typed.filter(|_| self.sheet.is_none()), Tap::Type(Field::Name), self.age);
        let a = Area::new(516.0, 10.0, 270.0, 50.0);
        window_on(ui.c, ui.art, self.plan.biome, Area::new(a.x, a.y, 88.0, a.h));
        let colour = ui.frame(Area::new(a.x + 88.0, a.y, a.w - 88.0, a.h), Tap::Open(Sheet::About), "Biome, difficulty, size and scenery", Look::Rest);
        ui.fitted(Area::new(a.x + 98.0, a.y, a.w - 108.0, a.h), biome.name, Align::Centre, strong(20.0, colour));

        let (w, h) = self.plan.size();
        let (words, colour) = match self.cleared {
            Some(t) => (format!("Finished in {}", clock(t)), GO),
            None if self.plan.finish.is_some() => ("Changed since it was finished".to_string(), GOLD),
            None => ("Not finished yet".to_string(), PALE.fade(0.75)),
        };
        ui.words(Area::new(806.0, 9.0, 400.0, 28.0), &words, Align::Left, strong(18.0, colour).even());
        let hearts = if self.plan.hearts == HEARTS { String::new() } else { format!(", {}", hearts(self.plan.hearts)) };
        ui.words(Area::new(806.0, 34.0, 400.0, 26.0), &format!("{w} x {h} tiles, {} things{hearts}", self.plan.things.len()), Align::Left, strong(16.0, PALE.fade(0.6)));

        let (undo, redo) = self.can();
        let look = |yes: bool| if yes { Look::Rest } else { Look::Off };
        ui.icon(Area::new(1290.0, 10.0, 60.0, 50.0), Icon::Undo, Tap::Undo, "Undo (Ctrl+Z)", look(undo));
        ui.icon(Area::new(1356.0, 10.0, 60.0, 50.0), Icon::Redo, Tap::Redo, "Redo (Ctrl+Y)", look(redo));
        ui.button(Area::new(1436.0, 10.0, 50.0, 50.0), "?", Tap::Open(Sheet::Help), "All the keys (F1)", Look::Rest);
        let a = Area::new(1492.0, 10.0, 170.0, 50.0);
        let colour = ui.frame(a, Tap::Open(Sheet::Share), if self.cleared.is_some() { "Pass it on, as a code or a file" } else { "Finish it yourself, and then you can pass it on" }, Look::Rest);
        icons::draw(ui.c, Icon::Share, (a.x + 32.0, a.middle().1), 28.0, colour);
        ui.words(Area::new(a.x + 60.0, a.y, 100.0, a.h), "Share", Align::Left, strong(22.0, colour));
        let a = Area::new(1674.0, 10.0, 234.0, 50.0);
        ui.frame(a, Tap::Play, if self.flag.is_some() { "Play it from the flag (Enter)" } else { "Play it yourself (Enter). Shift+Enter begins at the pointer" }, Look::Go);
        icons::draw(ui.c, Icon::Play, (a.x + 62.0, a.middle().1), 26.0, DARK);
        ui.words(Area::new(a.x + 92.0, a.y, 130.0, a.h), "PLAY", Align::Left, Style::new(26.0, DARK));
    }

    fn draw_tools(&self, ui: &mut Ui) {
        let cell = |x: f32, i: f32| Area::new(x, TOP + 14.0 + i * 64.0, 64.0, 58.0);
        let tools = [
            (Icon::Pencil, Tool::Draw, "Draw (B). The right button rubs out"),
            (Icon::Box, Tool::Box, "Box (X). Drag from corner to corner"),
            (Icon::Bucket, Tool::Fill, "Fill (F). Fills a closed space, or paints land"),
            (Icon::Rubber, Tool::Rub, "Rubber (E)"),
            (Icon::Select, Tool::Select, "Select (V). Drag a box, then move, copy or mirror it"),
        ];
        // The columns have a few words in them for what their buttons have in common.
        let sort = |ui: &mut Ui, x: f32, y: f32, words: &str| {
            ui.words(Area::new(x, y, 64.0, 18.0), words, Align::Centre, strong(14.0, PALE.fade(0.7)));
        };
        ui.slab(Area::new(0.0, TOP, SIDE - 4.0, 550.0), BAR.fade(0.85));
        for (i, (icon, tool, tip)) in tools.into_iter().enumerate() {
            ui.icon(cell(8.0, i as f32), icon, Tap::Tool(tool), tip, if self.tool == tool { Look::On } else { Look::Rest });
        }
        let a = cell(8.0, 5.2);
        ui.words(Area::new(a.x, a.y - 4.0, a.w, 18.0), "Brush", Align::Centre, strong(14.0, PALE.fade(0.7)));
        ui.words(Area::new(a.x, a.y + 12.0, a.w, 32.0), &self.across.to_string(), Align::Centre, strong(24.0, Colour::WHITE));
        ui.button(Area::new(a.x, a.y + 46.0, 31.0, 36.0), "-", Tap::Across(-1), "Thinner brush ([)", if self.across > 1 { Look::Rest } else { Look::Off });
        ui.button(Area::new(a.x + 33.0, a.y + 46.0, 31.0, 36.0), "+", Tap::Across(1), "Thicker brush (])", if self.across < 9 { Look::Rest } else { Look::Off });
        let a = Area::new(a.x, a.y + 114.0, a.w, a.h);
        let (icon, name, tip) = match self.ramps {
            true => (Icon::Ramps, "Ramps", "Rock, wood and bedrock get small ramps to their steps (R). Press for plain blocks"),
            false => (Icon::Blocks, "Blocks", "Rock, wood and bedrock are drawn in plain blocks (R). Press for small ramps to their steps"),
        };
        ui.words(Area::new(a.x, a.y - 20.0, a.w, 18.0), name, Align::Centre, strong(14.0, PALE.fade(0.7)));
        ui.icon(a, icon, Tap::Ramps, tip, if !self.in_blocks() { Look::Off } else if self.ramps { Look::On } else { Look::Rest });

        let right = SCREEN.0 - SIDE + 12.0;
        ui.slab(Area::new(SCREEN.0 - SIDE + 4.0, TOP, SIDE - 4.0, 550.0), BAR.fade(0.85));
        sort(ui, right, TOP + 10.0, "Test");
        sort(ui, right, TOP + 370.0, "View");
        // The first five are for trying the level out, and the last two for looking at it.
        let cell = |x: f32, i: f32| cell(x, i + if i < 5.0 { 0.3 } else { 0.95 });
        // The unicorn that sets off every five seconds, and how long until the next.
        let a = cell(right, 0.0);
        let on = self.racers.on;
        let tip = match self.racers.learnt() {
            _ if !on => "Send a unicorn through every five seconds while you draw. They learn as they go (T)".to_string(),
            Some((tries, best)) => format!("Stop the test unicorns (T). They have tried {tries} ways, and the best takes {}", clock(best)),
            None => "Stop the test unicorns (T)".into(),
        };
        let colour = ui.frame(a, Tap::Race, &tip, if on { Look::On } else { Look::Rest });
        let s = unicorn(ui.art, Pose::Run, if on { self.age } else { 0.0 });
        ui.c.sprite(&s, Area::centred(a.middle().0, a.middle().1 - 5.0, 48.0, 48.0), Colour::WHITE);
        let left = if on { (1.0 - self.racers.next / EVERY).clamp(0.0, 1.0) } else { 0.0 };
        ui.c.fill(Area::new(a.x + 6.0, a.y + a.h - 9.0, (a.w - 12.0) * left, 4.0), colour);
        let rest = [
            (Icon::Play, Tap::RaceNow, "Send one through now (N)", false),
            (Icon::Look, Tap::Scout, if self.scout.busy().is_some() { "Stop looking (L)" } else { "Can it be finished? Look for a way (L)" }, self.scout.busy().is_some() || self.scout.way.is_some() || !self.scout.spots.is_empty()),
            (Icon::Jump, Tap::Jumps, "Show how far a jump goes from the pointer (J). Again turns it round", self.jumps != 0),
            (Icon::Flag, Tap::Flag, "Begin tests at the pointer (H)", self.flag.is_some()),
            (Icon::Grid, Tap::Grid, "Grid (G)", self.grid),
            (Icon::Fit, Tap::Fit, "See all of it (C)", false),
        ];
        for (i, (icon, tap, tip, on)) in rest.into_iter().enumerate() {
            ui.icon(cell(right, 1.0 + i as f32), icon, tap, tip, if on { Look::On } else { Look::Rest });
        }
        if let Some(seconds) = self.scout.busy() {
            ui.tag((SCREEN.0 - SIDE - 104.0, TOP + 14.0 + 2.3 * 64.0 + 29.0), &format!("Looking, {seconds:.0} s ahead"), GOLD);
        }
    }

    fn draw_dock(&self, ui: &mut Ui) {
        ui.slab(Area::new(0.0, DOCK, SCREEN.0, SCREEN.1 - DOCK), BAR);
        for (i, name) in TABS.iter().enumerate() {
            let a = Area::new(16.0 + i as f32 * 150.0, DOCK + 8.0, 144.0, 30.0);
            let colour = ui.frame(a, Tap::Tab(i), "Page Up and Page Down, or the wheel down here", if self.tab == i { Look::On } else { Look::Rest });
            ui.words(a, name, Align::Centre, strong(18.0, colour));
        }
        let a = Area::new(16.0 + TABS.len() as f32 * 150.0 + 14.0, DOCK + 8.0, 236.0, 30.0);
        let colour = ui.frame(a, Tap::Shuffle, "Scatter the plants and rocks another way (K). New ground grows its own", Look::Rest);
        icons::draw(ui.c, Icon::Dice, (a.x + 20.0, a.middle().1), 22.0, colour);
        ui.words(Area::new(a.x + 40.0, a.y, a.w - 46.0, a.h), "Shuffle the scenery", Align::Left, strong(18.0, colour));

        let n = self.parts.len();
        let wide = (1470.0 / n as f32).min(112.0);
        for (i, p) in self.parts.iter().enumerate() {
            let a = Area::new(16.0 + i as f32 * wide, DOCK + 46.0, wide - 6.0, 122.0);
            let on = *p == self.part && self.tool != Tool::Rub && self.tool != Tool::Select;
            let colour = ui.frame(a, Tap::Part(i), &format!("{}. {}", p.title(), p.says), if on { Look::On } else { Look::Rest });
            picture(ui, p, self.plan.biome, Area::new(a.x + 8.0, a.y + 8.0, a.w - 16.0, 76.0));
            ui.fitted(Area::new(a.x + 4.0, a.y + 90.0, a.w - 8.0, 26.0), &p.title(), Align::Centre, strong(16.0, colour));
            if i < 10 && wide > 80.0 {
                ui.words(Area::new(a.x + 5.0, a.y + 3.0, 16.0, 18.0), &((i + 1) % 10).to_string(), Align::Left, strong(13.0, colour.fade(0.6)));
            }
        }

        // The whole of it, small, and which part of it is on the screen.
        let (a, (w, h)) = (self.map_area(), self.plan.size());
        ui.c.fill(a.grow(4.0), INK);
        ui.c.fill(a, Colour(0.30, 0.34, 0.46, 1.0));
        small_map(ui.c, &self.map, (w, h), a);
        ui.buttons.push(Button { area: a.grow(4.0), tap: Tap::Map, tip: "Click or drag to go there".into() });
        let at = |x: f64, y: f64| (a.x + a.w * (x / w as f64) as f32, a.y + a.h * (y / h as f64) as f32);
        let mut dot = |x: f64, y: f64, r: f32, colour: Colour| {
            let (x, y) = at(x, y);
            ui.c.disc(x, y, r + 1.5, INK);
            ui.c.disc(x, y, r, colour);
        };
        dot(self.plan.goal.0 as f64 + 0.5, self.plan.goal.1 as f64 - 1.0, 4.0, GOLD);
        dot(self.plan.spawn.0 as f64 + 0.5, self.plan.spawn.1 as f64 - 0.5, 3.5, Colour::WHITE);
        for r in &self.racers.all {
            let p = r.play.sim.player.body.pos / 64.0;
            dot(p.x.clamp(0.0, w as f64), p.y.clamp(0.0, h as f64), 3.5, THEIRS);
        }
        let (from, to) = (self.tiles_at((0.0, TOP)), self.tiles_at((SCREEN.0, DOCK)));
        let ((l, t), (r, b)) = (at(from.0.max(0.0), from.1.max(0.0)), at(to.0.min(w as f64), to.1.min(h as f64)));
        if r > l && b > t {
            ui.c.outline(Area::new(l, t, r - l, b - t), 1.0, 2.0, Colour::WHITE);
        }
    }

    /// One line over the dock that says what is under the pointer, or what is in hand.
    fn draw_tip(&self, ui: &mut Ui) {
        let tip = ui.buttons.iter().rev().find(|b| b.area.has(self.mouse.0, self.mouse.1)).map(|b| b.tip.clone());
        let words = match tip {
            Some(t) if !t.is_empty() => t,
            Some(_) => return,
            None => match self.tool {
                Tool::Draw if self.part.stuff == Stuff::Ramp => format!("{}. {} R flips it.", self.part.title(), self.part.says),
                Tool::Draw if self.in_blocks() => format!("{}. {} {}", self.part.title(), self.part.says, if self.ramps { "R leaves out the ramps." } else { "R adds small ramps to its steps." }),
                Tool::Draw => format!("{}. {}", self.part.title(), self.part.says),
                Tool::Box => "Box. Drag from corner to corner. With the right button it takes everything away.".into(),
                Tool::Fill => "Fill. Click in a closed space to fill it, or on land to change what it is made of.".into(),
                Tool::Rub => "Rubber. The right button does the same with any tool in hand.".into(),
                Tool::Select => "Select. Drag a box round something, then drag it about. R mirrors it, Ctrl+D doubles it.".into(),
            },
        };
        let style = strong(18.0, Colour::WHITE.fade(0.92));
        let wide = ui.text.width(style, &words) + 28.0;
        // To one side, for the handle on the foot of the level is in the middle.
        let a = Area::new(SIDE + 8.0, DOCK - 38.0, wide, 30.0);
        ui.c.fill(a, BAR.fade(0.88));
        ui.words(a, &words, Align::Centre, style);
        let (x, y) = self.square();
        if self.plan.has(x, y) {
            ui.words(Area::new(SCREEN.0 - 330.0, DOCK + 10.0, 304.0, 24.0), &format!("{x}, {y}    {:.0}%", self.eye.zoom * 100.0), Align::Right, strong(16.0, PALE.fade(0.6)).even());
        }
    }

    fn draw_toast(&self, ui: &mut Ui) {
        let Some((words, age)) = &self.toast else { return };
        let long = 2.0 + words.len() as f32 * 0.05;
        let fade = (age / 0.12).min((long - age) / 0.4).clamp(0.0, 1.0);
        let style = strong(23.0, Colour::WHITE.fade(fade));
        let a = Area::centred(SCREEN.0 / 2.0, TOP + 44.0 - 14.0 * (1.0 - fade), ui.text.width(style, words) + 44.0, 46.0);
        ui.c.fill(a.grow(2.0), INK.fade(0.7 * fade));
        ui.c.fill(a, CARD.fade(fade));
        ui.c.fill(Area::new(a.x, a.y + a.h - 3.0, a.w, 3.0), LIT.fade(fade));
        ui.words(a, words, Align::Centre, style);
    }

    // ------------------------------------------------------------ pages

    /// An empty page with a heading. Returns where its inside begins.
    fn page(ui: &mut Ui, wide: f32, tall: f32, title: &str) -> Area {
        let a = Area::centred(SCREEN.0 / 2.0, SCREEN.1 / 2.0, wide, tall);
        ui.card(a);
        ui.words(Area::new(a.x, a.y + 18.0, a.w, 50.0), title, Align::Centre, Style::new(32.0, Colour::WHITE));
        Area::new(a.x + 36.0, a.y + 86.0, a.w - 72.0, a.h - 122.0)
    }

    fn draw_menu(&self, ui: &mut Ui) {
        let list: [(&str, Tap); 7] = [
            ("Keep drawing", Tap::Close),
            ("Play it", Tap::Play),
            ("Biome, difficulty and size", Tap::Open(Sheet::About)),
            ("Share", Tap::Open(Sheet::Share)),
            ("Keys", Tap::Open(Sheet::Help)),
            ("Settings", Tap::Settings),
            ("Back to my levels", Tap::Leave),
        ];
        let a = Self::page(ui, 560.0, 126.0 + list.len() as f32 * 66.0 + 34.0, self.plan.title());
        for (i, (words, tap)) in list.into_iter().enumerate() {
            ui.button(Area::new(a.x, a.y + i as f32 * 66.0, a.w, 56.0), words, tap, "", if i == 1 { Look::Go } else { Look::Rest });
        }
        ui.words(Area::new(a.x, a.y + a.h - 4.0, a.w, 24.0), "It is kept by itself as you go.", Align::Centre, strong(17.0, PALE.fade(0.7)));
    }

    fn draw_about(&self, ui: &mut Ui) {
        let a = Self::page(ui, 1240.0, 906.0, "Biome, difficulty, size and scenery");
        let typed = |f: Field| self.typing.as_ref().filter(|t| t.field == f).map(|t| t.text.as_str());
        for (i, (words, value, f)) in [("Name", &self.plan.name, Field::Name), ("Made by", &self.plan.by, Field::By)].into_iter().enumerate() {
            let x = a.x + i as f32 * 594.0;
            ui.words(Area::new(x, a.y, 200.0, 24.0), words, Align::Left, strong(17.0, PALE));
            ui.field(Area::new(x, a.y + 28.0, 574.0, 48.0), value, typed(f), Tap::Type(f), self.age);
        }
        let top = a.y + 100.0;
        // Two rows, however many there are.
        let across = on_offer().len().div_ceil(2);
        let (wide, tall) = (a.w / across as f32, 144.0);
        for (b, biome) in on_offer().iter().enumerate() {
            let s = Area::new(a.x + (b % across) as f32 * wide, top + (b / across) as f32 * (tall + 10.0), wide - 10.0, tall);
            let on = b == self.plan.biome;
            ui.frame(s, Tap::Biome(b), "", if on { Look::On } else { Look::Rest });
            window_on(ui.c, ui.art, b, Area::new(s.x + 5.0, s.y + 5.0, s.w - 10.0, s.h - 40.0));
            ui.fitted(Area::new(s.x + 6.0, s.y + s.h - 33.0, s.w - 12.0, 30.0), biome.name, Align::Centre, strong(18.0, if on { DARK } else { Colour::WHITE }));
        }
        let y = top + 2.0 * (tall + 10.0) + 14.0;
        let n = self.plan.hearts;
        ui.words(Area::new(a.x, y, 200.0, 30.0), "Difficulty", Align::Left, Style::new(20.0, LIT));
        ui.words(Area::new(a.x + 200.0, y + 2.0, 960.0, 28.0), "The hearts everybody gets who plays it. After a change it has to be finished again.", Align::Left, strong(16.0, PALE.fade(0.8)));
        for (i, (name, hearts)) in DIFFICULTIES.into_iter().enumerate() {
            let look = if hearts == n { Look::On } else { Look::Rest };
            ui.button(Area::new(a.x + i as f32 * 262.0, y + 42.0, 252.0, 44.0), &format!("{name} ({hearts})"), Tap::Hearts(hearts), "", look);
        }
        let x = a.x + 3.0 * 262.0 + 30.0;
        ui.button(Area::new(x, y + 42.0, 52.0, 44.0), "-", Tap::Hearts(n - 1), "", if n > 1 { Look::Rest } else { Look::Off });
        ui.words(Area::new(x + 56.0, y + 42.0, 150.0, 44.0), &hearts(n), Align::Centre, strong(20.0, Colour::WHITE));
        ui.button(Area::new(x + 210.0, y + 42.0, 52.0, 44.0), "+", Tap::Hearts(n + 1), "", if n < MOST_HEARTS { Look::Rest } else { Look::Off });
        let y = y + 116.0;
        let (w, h) = self.plan.size();
        ui.words(Area::new(a.x, y, 560.0, 30.0), &format!("Size: {w} wide, {h} high"), Align::Left, Style::new(20.0, LIT));
        ui.words(Area::new(a.x, y + 30.0, 560.0, 24.0), "Or pull the white handles on the edges of the level.", Align::Left, strong(16.0, PALE.fade(0.8)));
        for (i, (words, e)) in [("Left", Edge::Left), ("Right", Edge::Right), ("Top", Edge::Top), ("Bottom", Edge::Bottom)].into_iter().enumerate() {
            let (x, y) = (a.x + (i % 2) as f32 * 284.0, y + 66.0 + (i / 2) as f32 * 54.0);
            ui.words(Area::new(x, y, 80.0, 44.0), words, Align::Left, strong(18.0, Colour::WHITE));
            for (k, by) in [-5, -1, 1, 5].into_iter().enumerate() {
                ui.button(Area::new(x + 76.0 + k as f32 * 48.0, y, 44.0, 44.0), &format!("{by:+}"), Tap::Grow(e, by), "", Look::Rest);
            }
        }
        let x = a.x + 620.0;
        ui.words(Area::new(x, y, 540.0, 30.0), "Scenery", Align::Left, Style::new(20.0, LIT));
        ui.words(Area::new(x, y + 30.0, 540.0, 24.0), "It scatters itself over whatever ground you draw.", Align::Left, strong(16.0, PALE.fade(0.8)));
        let lush = self.plan.scatter.lush;
        ui.button(Area::new(x, y + 66.0, 52.0, 44.0), "-", Tap::Lush(-1), "", if lush > 0.0 { Look::Rest } else { Look::Off });
        let how = match (lush * 2.0) as i32 {
            0 => "None",
            1 => "Sparse",
            2 => "As usual",
            3 => "Lush",
            4 => "Thick",
            _ => "A jungle",
        };
        ui.words(Area::new(x + 56.0, y + 66.0, 150.0, 44.0), how, Align::Centre, strong(20.0, Colour::WHITE));
        ui.button(Area::new(x + 210.0, y + 66.0, 52.0, 44.0), "+", Tap::Lush(1), "", if lush < 3.0 { Look::Rest } else { Look::Off });
        ui.button(Area::new(x + 280.0, y + 66.0, 230.0, 44.0), "Shuffle it", Tap::Shuffle, "", Look::Rest);
        ui.button(Area::new(a.x + a.w / 2.0 - 130.0, a.y + a.h - 44.0, 260.0, 52.0), "Done", Tap::Close, "", Look::Go);
    }

    fn draw_share(&self, ui: &mut Ui) {
        let a = Self::page(ui, 1080.0, 760.0, "Pass it on");
        let frame = Area::new(a.x, a.y, 460.0, 196.0);
        window_on(ui.c, ui.art, self.plan.biome, frame);
        small_map(ui.c, &self.map, self.plan.size(), frame);
        ui.c.outline(frame, 1.0, 2.0, RIM);
        let x = a.x + 490.0;
        ui.fitted(Area::new(x, a.y, a.w - 490.0, 40.0), self.plan.title(), Align::Left, Style::new(28.0, Colour::WHITE));
        ui.words(Area::new(x, a.y + 42.0, 400.0, 26.0), BIOMES[self.plan.biome].name, Align::Left, strong(19.0, BIOMES[self.plan.biome].accent));
        ui.words(Area::new(x, a.y + 82.0, 90.0, 44.0), "Made by", Align::Left, strong(18.0, PALE));
        let typed = self.typing.as_ref().filter(|t| t.field == Field::By).map(|t| t.text.as_str());
        ui.field(Area::new(x + 92.0, a.y + 82.0, a.w - 582.0, 44.0), &self.plan.by, typed, Tap::Type(Field::By), self.age);
        let foot = a.y + a.h - 44.0;
        let Some(ticks) = self.cleared else {
            let again = self.plan.finish.is_some();
            ui.words(Area::new(a.x, a.y + 250.0, a.w, 44.0), if again { "It has changed since you finished it" } else { "Finish it first" }, Align::Centre, Style::new(30.0, GOLD));
            let why = ["A level can be passed on once you have got to the goal yourself, from the start.", "Then everybody knows that it can be done, and your time is there to beat."];
            for (i, words) in why.into_iter().enumerate() {
                ui.words(Area::new(a.x, a.y + 306.0 + i as f32 * 32.0, a.w, 30.0), words, Align::Centre, strong(20.0, PALE));
            }
            let b = Area::centred(a.middle().0, a.y + 440.0, 340.0, 72.0);
            ui.frame(b, Tap::Play, "", Look::Go);
            icons::draw(ui.c, Icon::Play, (b.x + 80.0, b.middle().1), 30.0, DARK);
            ui.words(Area::new(b.x + 116.0, b.y, 200.0, b.h), "PLAY IT", Align::Left, Style::new(28.0, DARK));
            return ui.button(Area::new(a.x + a.w - 250.0, foot, 250.0, 52.0), "Not now", Tap::Close, "", Look::Rest);
        };
        ui.words(Area::new(x, a.y + 142.0, 400.0, 44.0), &format!("Finished in {}", clock(ticks)), Align::Left, strong(24.0, GO).even());

        let b = Area::new(a.x, a.y + 226.0, a.w, 150.0);
        ui.c.fill(b, REST.fade(0.7));
        ui.words(Area::new(b.x + 20.0, b.y + 14.0, 600.0, 32.0), "The level as a code", Align::Left, strong(23.0, Colour::WHITE));
        let (says, some) = match &self.code {
            Ok(code) => {
                let letters = code.len();
                let fits = if letters <= ONE_MESSAGE { "fits in one chat message" } else { "too long for some chats, so send the file" };
                (format!("Your time and your run go with it, for others to race. {letters} letters: {fits}."), format!("{}{}", &code[..letters.min(70)], if letters > 70 { "..." } else { "" }))
            }
            Err(e) => (e.clone(), String::new()),
        };
        ui.fitted(Area::new(b.x + 20.0, b.y + 50.0, b.w - 300.0, 26.0), &says, Align::Left, strong(17.0, PALE.fade(0.85)));
        ui.fitted(Area::new(b.x + 20.0, b.y + 96.0, b.w - 300.0, 28.0), &some, Align::Left, strong(17.0, Colour::WHITE.fade(0.45)));
        ui.button(Area::new(b.x + b.w - 252.0, b.y + 42.0, 232.0, 66.0), "Copy", Tap::CopyCode, "", if self.code.is_ok() { Look::Go } else { Look::Off });

        let b = Area::new(a.x, b.y + b.h + 16.0, a.w, 92.0);
        ui.c.fill(b, REST.fade(0.7));
        ui.words(Area::new(b.x + 20.0, b.y + 12.0, 420.0, 32.0), "The level as a file", Align::Left, strong(23.0, Colour::WHITE));
        ui.words(Area::new(b.x + 20.0, b.y + 48.0, 480.0, 26.0), "To play one, drop it on the window.", Align::Left, strong(17.0, PALE.fade(0.85)));
        ui.button(Area::new(b.x + b.w - 252.0, b.y + 18.0, 232.0, 56.0), "Save", Tap::Export, "", Look::Rest);
        ui.button(Area::new(b.x + b.w - 498.0, b.y + 18.0, 232.0, 56.0), "Open the folder", Tap::Folder, "", Look::Rest);
        ui.words(Area::new(a.x, b.y + b.h + 16.0, a.w, 26.0), "To play somebody else's: copy their code, then choose Paste a code on the page with your levels.", Align::Left, strong(16.0, PALE.fade(0.8)));
        ui.button(Area::new(a.x + a.w - 250.0, foot, 250.0, 52.0), "Done", Tap::Close, "", Look::Rest);
    }

    fn draw_help(&self, ui: &mut Ui) {
        const KEYS: [&[(&str, &str)]; 3] = [
            &[
                ("Left button", "Draw, or take hold of something"),
                ("Right button", "Rub out"),
                ("Wheel", "Closer and further"),
                ("Middle button", "Move the view"),
                ("W A S D", "Move the view too, faster with Shift"),
                ("1 to 0", "The parts at the bottom"),
                ("Q", "Take what is under the pointer in hand"),
                ("R", "Turn it, mirror a piece, or blocks with ramps"),
                ("[  ]", "Thinner and thicker brush"),
            ],
            &[
                ("B  X  F  E  V", "Draw, box, fill, rubber, select"),
                ("Ctrl+Z  Ctrl+Y", "Undo and redo"),
                ("Ctrl+C  X  V", "Copy, cut and paste"),
                ("Ctrl+D", "Another one of these"),
                ("Delete", "Take it away"),
                ("Shift", "Draw without ramps. The start sideways"),
                ("K", "Shuffle the scenery"),
                ("G", "Grid"),
                ("C", "See all of it, and back"),
            ],
            &[
                ("Enter", "Play it. Esc brings you back here"),
                ("Shift+Enter", "Play it from the pointer"),
                ("H", "A flag where tests begin"),
                ("T", "A unicorn sets off every five seconds"),
                ("N", "Send one through now"),
                ("L", "Look for a way to the goal"),
                ("J", "How far a jump goes. Again turns it round"),
                ("F1", "This page"),
                ("Esc", "Never mind, or the menu"),
            ],
        ];
        let a = Self::page(ui, 1560.0, 690.0, "Keys");
        for (i, (title, list)) in ["The mouse and parts", "Tools", "Trying it out"].into_iter().zip(KEYS).enumerate() {
            let x = a.x + i as f32 * 502.0;
            ui.words(Area::new(x, a.y, 480.0, 34.0), title, Align::Left, Style::new(20.0, LIT));
            for (k, (key, what)) in list.iter().enumerate() {
                let y = a.y + 48.0 + k as f32 * 46.0;
                ui.fitted(Area::new(x, y, 144.0, 36.0), key, Align::Left, strong(18.0, GOLD));
                ui.fitted(Area::new(x + 152.0, y, 330.0, 36.0), what, Align::Left, strong(18.0, Colour::WHITE));
            }
        }
        ui.button(Area::new(a.x + a.w / 2.0 - 130.0, a.y + a.h - 44.0, 260.0, 52.0), "Done", Tap::Close, "", Look::Go);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_well() {
        let of = |kind: Kind, n: f64| said(&Thing { n, ..Thing::new(kind, 0.0, 0.0) }, false);
        assert_eq!([of(Kind::Spring, 1.0), of(Kind::Spring, 5.5), of(Kind::Cannon, 45.0), of(Kind::Anemone, 60.0)], ["1 tile", "5.5 tiles", "45\u{b0}", "+1.0 s"]);
        assert_eq!(said(&Thing { way: UP, n: -0.35, ..Thing::new(Kind::Wind, 0.0, 0.0) }, false), "Lifts 35%");
    }
}
