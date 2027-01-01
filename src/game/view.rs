//! Draws a level: backdrop, scenery, gadgets, the unicorn, and the cues it carries with it.

use super::biome::{BIOMES, Decoration, decorate, of};
use super::blocks::{ROOM, lone_blocks, without};
use super::build::plan::MATERIALS;
use super::hud::{Hearts, gift_colour};
use super::joins::{BEHIND, INSIDE, Joins};
use super::lively::{Pools, Stand};
use super::play::{Passing, Play};
use super::trace::Point;
use crate::chance;
use crate::engine::art::{Art, Sprite};
use crate::engine::canvas::{Area, Canvas, Colour};
use crate::engine::gfx::{Quad, SCREEN};
use crate::engine::made::Made;
use crate::engine::text::{Align, Face, Style, Type};
use crate::sim::finish;
use crate::sim::gadgets::RING_WARN;
use crate::sim::level::{Blow, Level, Material, Wind};
use crate::sim::mods::Mods;
use crate::sim::player::{Player, Pose};
use crate::sim::{Outcome, PLAY_RATE, V2};
use std::f32::consts::TAU;
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

pub(super) const TILE: f32 = 64.0;
pub const INK: Colour = Colour::hex(0x14101C);
pub const GOLD: Colour = Colour::hex(0xFFD24A);
pub const BAR_EMPTY: Colour = Colour::hex(0x3A3148);
pub const BAR_CHARGING: Colour = Colour::hex(0x3FA9E8);
pub const SKY: Colour = Colour::hex(0x6FD6FF);
/// An art pixel of the unicorn, and the middle of its picture, from where the rules say it is.
const PX: f32 = finish::PX as f32;
pub const MIDDLE: (f32, f32) = (finish::CORNER.x as f32 + 8.0 * PX, finish::CORNER.y as f32 + 8.0 * PX);

/// The room its pictures leave to the left of a hanging spike's tile and over it, for the root in the ceiling.
const SHARD_ROOM: (f32, f32) = (8.0, 28.0);
/// What it goes to pieces in.
const SHARD_BITS: [u32; 5] = [0xE5174B, 0xFF5C7A, 0x8E1238, 0xE5174B, 0xFFFFFF];

/// What blink can do right now. Worked out in one place so every display agrees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blink {
    Ready,
    Recharging,
    /// Recharged in mid-air: blinking up stays locked until landing, blinking down works.
    DownOnly,
    /// Taken away by a story choice.
    Off,
}

impl Blink {
    pub fn of(p: &Player) -> Self {
        if !p.mods.has(crate::sim::mods::Ability::Blink) {
            Blink::Off
        } else if p.blink_cooldown_left() > 0.0 {
            Blink::Recharging
        } else if p.air_blink_used() {
            Blink::DownOnly
        } else {
            Blink::Ready
        }
    }

    /// How recharged it is, from 0 to 1.
    pub fn charge(p: &Player) -> f32 {
        let total = p.blink_cooldown_total();
        if total <= 0.0 { 1.0 } else { (1.0 - p.blink_cooldown_left() / total).clamp(0.0, 1.0) as f32 }
    }
}

/// The parts of a level that never change, uploaded once.
#[derive(Default)]
pub struct Scenery {
    pub quads: Vec<Quad>,
    pub props: Range<u32>,
    /// The same props one by one, for where those that are soft are to move. Nobody has them in a level seen from afar.
    pub stands: Vec<Stand>,
    /// Where each column of tiles starts, so only visible ones are drawn.
    columns: Vec<u32>,
    /// Gadgets, for levels seen from afar.
    pub things: Range<u32>,
    /// The tiles where two kinds of ground meet. They are only there for as long as somebody holds on to them.
    _made: Vec<Made>,
}

/// How far ground carries on past the top and bottom of a level seen from afar.
const BEYOND: f32 = 90.0 * TILE;

impl Scenery {
    pub fn new(level: &Level, art: &Art) -> Self {
        Self::build(level, art, None, false)
    }

    /// For a level that is played, where whatever moves is drawn afresh for every frame and is not in here.
    pub fn for_play(level: &Level, art: &Art) -> Self {
        Self::build(level, art, None, Pools::draws(level))
    }

    /// A level as part of a bigger world: its ground carries on past its top and bottom, and its
    /// gadgets are there but do not move. `at` is its place in that world, and `first` how many
    /// quads are uploaded before these.
    pub fn from_afar(level: &Arc<Level>, art: &Art, text: &mut Type, at: (f32, f32), first: u32) -> Self {
        let still = Play::new(level.clone(), 0, 1, Mods::default(), Instant::now());
        let mut s = Self::build(level, art, Some((&still, text)), false);
        for q in &mut s.quads {
            q.centre = [q.centre[0] + at.0, q.centre[1] + at.1];
        }
        for n in &mut s.columns {
            *n += first;
        }
        for r in [&mut s.props, &mut s.things] {
            *r = r.start + first..r.end + first;
        }
        s
    }

    fn build(level: &Level, art: &Art, mut far: Option<(&Play, &mut Type)>, no_pools: bool) -> Self {
        let mut c = Canvas::default();
        c.in_world(true);
        let span = (level.w as f32 * TILE, level.h as f32 * TILE);
        let biome = BIOMES[of(level)].key;
        // Lone blocks are things standing on the ground, so the ground is drawn as if they were not there.
        let blocks = lone_blocks(level);
        let ground = without(level, &blocks);
        c.quads.reserve(ground.cells().iter().flatten().count());
        let mut stands = Vec::new();
        for Decoration { name, x, y, flip } in decorate(level, art) {
            if blocks.contains_key(&(x.floor() as i32, y as i32)) {
                continue;
            }
            let Some(s) = art.find(&format!("biomes/{biome}/props/{name}")) else { continue };
            let middle = ((x as f32 * TILE).round(), y as f32 * TILE - s.h() / 2.0 + 6.0);
            let area = Area::centred(middle.0, middle.1, s.w(), s.h()).facing(flip);
            c.sprite(&s, area, Colour::WHITE);
            if far.is_none() {
                stands.push(Stand::new(level, biome, &name, s, area, (x, y)));
            }
        }
        if let Some((_, text)) = &mut far {
            View { canvas: &mut c, text, art, corner: (0.0, 0.0), span, far: (0.0, 0.0) }.goal(level, 0.0, true, true);
        }
        let props = 0..c.quads.len() as u32;
        let sheets = sheets(art, biome);
        let mut joins = Joins::new(&ground, art);
        let mut columns = vec![props.end];
        let inside = if far.is_some() { insides(art, biome) } else { [Colour::WHITE; 7] };
        for x in 0..level.w {
            if far.is_some() {
                for (row, top) in [(0, -BEYOND), (level.h - 1, span.1)] {
                    let Some(cell) = level.cell(x, row) else { continue };
                    let colour = inside[cell.material as usize];
                    c.fill(Area::new(x as f32 * TILE, top, TILE, BEYOND), colour);
                }
            }
            for gap in (0..level.h).flat_map(|y| joins.gaps(x, y)).flatten() {
                c.fill(gap, BEHIND);
            }
            for y in 0..level.h {
                let area = Area::new(x as f32 * TILE, y as f32 * TILE, TILE, TILE);
                let Some(m) = ground.cell(x, y).map(|c| c.material) else {
                    if let Some(name) = blocks.get(&(x, y)) {
                        // Before the ground under it, which hides its foot.
                        c.sprite(&art.get(&format!("biomes/{biome}/blocks/{name}")), area.grow(ROOM), Colour::WHITE);
                    }
                    continue;
                };
                if no_pools && m == Material::Pool {
                    continue;
                }
                if let Some(s) = joins.picture(x, y) {
                    c.sprite(&s, area, Colour::WHITE);
                    continue;
                }
                let of_sheet = |id: u16| tile(&sheets[m as usize], id);
                if joins.is_inside(x, y, m) {
                    c.sprite(&of_sheet(version(m, INSIDE, x, y)), area, Colour::WHITE);
                    continue;
                }
                let s = of_sheet(version(m, ground.tile_id(x, y) as u16, x, y));
                if let Some(hem) = ground.hem_id(x, y) {
                    // Half of each. One over the other would show between the points of the hem.
                    let half = |s: Sprite, down: u16| (s.part(0, down, 64, 32), Area::new(area.x, area.y + down as f32, TILE, TILE / 2.0));
                    for (s, a) in [half(s, 0), half(of_sheet(hem as u16), 32)] {
                        c.sprite(&s, a, Colour::WHITE);
                    }
                } else {
                    c.sprite(&s, area, Colour::WHITE);
                }
            }
            columns.push(c.quads.len() as u32);
        }
        let start = c.quads.len() as u32;
        if let Some((play, text)) = far {
            let mut v = View { canvas: &mut c, text, art, corner: (0.0, 0.0), span, far: (0.0, 0.0) };
            v.gadgets(play, level, BIOMES[of(level)].thorns, 0.0, 1.0);
            v.goal(level, 0.0, false, true);
        }
        Self { things: start..c.quads.len() as u32, quads: c.quads, props, stands, columns, _made: joins.made }
    }

    /// The tiles between two distances from the level's left edge.
    pub fn tiles(&self, left: f32, right: f32) -> Range<u32> {
        let last = self.columns.len().saturating_sub(1);
        let col = |x: f32| ((x / TILE).floor().max(0.0) as usize).min(last);
        self.columns[col(left - ROOM)]..self.columns[(col(right + ROOM) + 1).min(last)]
    }
}

/// Where a sheet of bedrock has other versions of the tiles there are most of, or its stones would make a pattern.
/// `tools/make/make_bedrock.py` has the same list.
const MORE_STONES: [(u16, &[u16]); 7] = [(9, &[58, 59, 60]), (1, &[61, 62]), (17, &[63, 68]), (25, &[69, 70]), (8, &[54]), (10, &[55]), (11, &[71])];

/// The place in its sheet of what is shown of a tile. Bedrock has more than one version of some, and it is always the same
/// one in the same place.
pub(super) fn version(m: Material, id: u16, x: i32, y: i32) -> u16 {
    if m != Material::Bedrock {
        return id;
    }
    let more = MORE_STONES.iter().find(|m| m.0 == id).map_or(&[][..], |m| m.1);
    let one = (chance::at(x, y, 7) * (more.len() + 1) as f32) as usize;
    one.checked_sub(1).and_then(|i| more.get(i)).copied().unwrap_or(id)
}

/// The tiles of a kind of ground in a biome, eight to a row.
pub(super) fn sheet(art: &Art, biome: &str, m: Material) -> Sprite {
    let own = |name: &str| art.get(&format!("biomes/{biome}/terrain_{name}"));
    match m {
        Material::Rock => own("rock"),
        Material::Wood => own("wood"),
        // One row of its own.
        Material::Pool => art.get("shared/pool"),
        // Only one biome has any of its own, but in the builder it can be put anywhere.
        Material::Rainbow => art.get("biomes/rainbow/terrain_rainbow"),
        Material::Rubber => art.get("shared/terrain_rubber"),
        Material::Bedrock => own("bedrock"),
        Material::Cloud => art.get("shared/terrain_cloud"),
    }
}

/// All of them, in the order of [`Material`].
pub(super) fn sheets(art: &Art, biome: &str) -> [Sprite; 7] {
    MATERIALS.map(|m| sheet(art, biome, m))
}

/// The tile at a place in a sheet.
pub(super) fn tile(sheet: &Sprite, id: u16) -> Sprite {
    sheet.part(id % 8 * 64, id / 8 * 64, 64, 64)
}

/// The colour of the middle of each material, in the order of [`Material`]. Bedrock is rock with stones in it.
pub fn insides(art: &Art, biome: &str) -> [Colour; 7] {
    let middle = |name: &str| art.average(&art.get(name).part(64, 64, 64, 64));
    let ground = |name: &str| middle(&format!("biomes/{biome}/terrain_{name}"));
    let pool = art.average(&art.get("shared/pool").part(0, 0, 64, 64));
    [ground("rock"), ground("wood"), pool, ground("rock"), middle("shared/terrain_rubber"), ground("rock"), middle("shared/terrain_cloud")]
}

/// A number that looks random and is always the same for the same place in line.
pub(super) fn dice(i: usize, k: u32) -> f32 {
    chance::at(i as i32, k as i32, 0)
}

/// From 0 to 1, starting and ending gently.
pub(super) fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(super) fn mix(range: (f32, f32), t: f32) -> f32 {
    range.0 + (range.1 - range.0) * t
}

/// Rises from 0 by `rise`, holds, and falls to 0 from `fall`.
fn swell(t: f32, rise: f32, fall: f32) -> f32 {
    (t / rise).min((1.0 - t) / (1.0 - fall)).clamp(0.0, 1.0)
}

pub struct View<'a> {
    pub canvas: &'a mut Canvas,
    pub text: &'a mut Type,
    pub art: &'a Art,
    /// The camera's top left corner, and how much of the world it sees.
    pub corner: (f32, f32),
    pub span: (f32, f32),
    /// The corner as far as the backdrop is concerned, which does not move with a closer look.
    pub far: (f32, f32),
}

impl View<'_> {
    pub(super) fn sees(&self, a: Area) -> bool {
        a.x < self.corner.0 + self.span.0 && a.x + a.w > self.corner.0 && a.y < self.corner.1 + self.span.1 && a.y + a.h > self.corner.1
    }

    pub(super) fn put(&mut self, s: &Sprite, a: Area, c: Colour) {
        if self.sees(a) {
            self.canvas.sprite(s, a, c);
        }
    }

    pub(super) fn centred(&mut self, s: &Sprite, x: f32, y: f32, scale: f32, c: Colour) {
        self.put(s, Area::centred(x, y, s.w() * scale, s.h() * scale), c);
    }

    /// `t` is how far the frame is between the last two ticks.
    pub fn world(&mut self, play: &Play, scenery: &Scenery, t: f64, sign: &dyn Fn(&str) -> String) {
        let level = play.level().clone();
        let biome = &BIOMES[of(&level)];
        let time = play.age as f32;
        self.canvas.in_world(false);
        self.canvas.graded(true);
        // In a tall level what is behind moves slower, so that the foot of it comes by at the foot of the level.
        let fall = level.size_px().y as f32 - SCREEN.1;
        backdrop(self.canvas, self.art, biome.key, (self.far.0, self.far.1 * (BACKDROP_FALL / fall.max(1.0)).min(1.0)), 1.0);
        self.canvas.in_world(true);
        self.air(&biome.air, time);
        play.lively.plants.draw(self, &scenery.stands, t);
        self.eyes(play, t);
        for w in &level.winds {
            self.wind(w, time);
        }
        self.signs(play, &level, sign);
        let open = play.sim.gadgets.lit();
        self.goal(&level, time, true, open);
        self.passing(play);
        play.waters.behind(self);
        self.canvas.vivid(true);
        let first = self.canvas.quads.len();
        play.tail.draw(self.canvas, play.player_at(t));
        play.cushion.bend(&mut self.canvas.quads[first..], play.player_at(t));
        self.canvas.vivid(false);
        self.canvas.fixed(scenery.tiles(self.corner.0, self.corner.0 + self.span.0));
        if let Some(p) = &play.lively.pools {
            p.draw(self);
        }
        play.crowd.draw(self.canvas, play.player_at(t), self.corner, self.span);
        // Under everything that has to be seen.
        play.lively.ground.draw(self, biome.key, t);
        self.gadgets(play, &level, biome.thorns, time, t);
        self.canvas.vivid(true);
        self.goal(&level, time, false, open);
        self.canvas.vivid(false);
        self.count_fireflies(play, time);
    }

    pub(super) fn air(&mut self, air: &super::biome::Air, time: f32) {
        const BOX: (f32, f32) = (2200.0, 1200.0);
        let s = self.art.get(air.picture);
        // A box of specks around the camera. Leaving one side is coming in at the other.
        let from = (self.corner.0 + SCREEN.0 * 0.5 - BOX.0 * 0.5, self.corner.1 + SCREEN.1 * 0.5 - BOX.1 * 0.5);
        let heading = air.dir.1.atan2(air.dir.0);
        for i in 0..air.amount {
            let turns = time / air.life + dice(i, 1);
            let (round, t) = (turns.floor() as u32, turns.fract());
            let r = |k: u32| dice(i, 7 + k + round * 16);
            let angle = heading + (r(0) * 2.0 - 1.0) * air.spread.to_radians();
            let far = mix(air.speed, r(1)) * t * air.life;
            let x = from.0 + (r(2) * BOX.0 + angle.cos() * far - from.0).rem_euclid(BOX.0);
            let y = from.1 + (r(3) * BOX.1 + angle.sin() * far - from.1).rem_euclid(BOX.1);
            self.centred(&s, x, y, mix(air.scale, r(4)), air.colour.fade(swell(t, 0.2, 0.8)));
        }
    }

    pub(super) fn wind(&mut self, w: &Wind, time: f32) {
        let area = Area::new(w.x as f32 * TILE, w.y as f32 * TILE, w.w as f32 * TILE, w.h as f32 * TILE);
        if !self.sees(area.grow(200.0)) {
            return;
        }
        let up = w.blow == Blow::Up;
        let speed = if up { 420.0 } else { 620.0 };
        let life = (if up { area.h } else { area.w } / speed).clamp(0.35, 1.4);
        let half = if up { (area.w * 0.5, area.h * 0.35) } else { (area.w * 0.35, area.h * 0.5) };
        let dir = match w.blow {
            Blow::Up => (0.0f32, -1.0f32),
            Blow::Right => (1.0, 0.0),
            Blow::Left => (-1.0, 0.0),
        };
        let s = self.art.get("shared/wind_streak");
        let (mx, my) = area.middle();
        for i in 0..(w.w * w.h / 2).clamp(8, 90) as usize {
            let id = i + (w.x * 131 + w.y * 17) as usize;
            let turns = time / life + dice(id, 1);
            let (round, t) = (turns.floor() as u32, turns.fract());
            let r = |k: u32| dice(id, 7 + k + round * 16);
            let far = speed * mix((0.7, 1.1), r(0)) * t * life;
            let (x, y) = (mx + (r(1) * 2.0 - 1.0) * half.0 + dir.0 * far, my + (r(2) * 2.0 - 1.0) * half.1 + dir.1 * far);
            if self.sees(Area::centred(x, y, 30.0, 30.0)) {
                self.canvas.turned(&s, x, y, 1.0, dir, Colour(1.0, 0.97, 0.88, 0.75).fade(swell(t, 0.25, 0.7)));
            }
        }
    }

    pub(super) fn eyes(&mut self, play: &Play, t: f64) {
        let level = play.level().clone();
        if level.eyes.is_empty() {
            return;
        }
        let (lids, pupil) = (self.art.get("biomes/deep/eye_lids"), self.art.get("biomes/deep/eye_pupil"));
        let at = play.player_at(t);
        for ((x, y, scale), open) in level.eyes.iter().zip(&play.eyes) {
            let (home, scale) = (V2::new(*x, *y) * 64.0, *scale as f32);
            let frame = ((open * 3.99) as u16).min(3);
            self.centred(&lids.frame(frame, 4), home.x as f32, home.y as f32, scale, Colour::WHITE);
            if frame >= 2 {
                let look = (at - home).clamp_length_max(14.0) * scale as f64;
                self.centred(&pupil, (home.x + look.x) as f32, (home.y + look.y) as f32, scale, Colour::WHITE);
            }
        }
    }

    pub(super) fn signs(&mut self, play: &Play, level: &Level, sign: &dyn Fn(&str) -> String) {
        for (x, y, way) in &level.arrows {
            let s = self.art.get(&format!("shared/sign_{way}"));
            self.centred(&s, *x as f32 * TILE + 32.0, *y as f32 * TILE - 26.0, 1.0, Colour::WHITE);
        }
        let (post, panel) = (self.art.get("shared/sign"), self.art.get("ui/kenney/panel"));
        for ((x, y, words), open) in level.hints.iter().zip(&play.hints) {
            let (x, y) = (*x as f32 * TILE + 32.0, *y as f32 * TILE);
            self.put(&post, Area::new(x - 24.0, y - 54.0, post.w(), post.h()), Colour::WHITE);
            if *open <= 0.0 {
                continue;
            }
            let words = sign(words);
            let style = Style::new(26.0, Colour::WHITE.fade(*open)).face(Face::Strong);
            let wide = words.split('\n').map(|l| self.text.width(style, l)).fold(0.0, f32::max);
            let step = self.text.line_height(style.face, style.size) + crate::engine::text::LINE_GAP;
            let high = step * words.split('\n').count() as f32 - crate::engine::text::LINE_GAP;
            let tall = (high + 24.0).max(74.0);
            let a = Area::new(x - wide * 0.5 - 24.0, y - 76.0 - tall, wide + 48.0, tall);
            self.canvas.panel(&panel, a, 18.0, Colour(0.72, 0.78, 0.86, *open));
            self.text.lines(self.canvas, &words, x, a.y + (tall - high) * 0.5, Align::Centre, style);
        }
    }

    /// The goal, or the shaft of light over it. The goal keeps perfectly still: its edge is the
    /// finishing line.
    pub(super) fn goal(&mut self, level: &Level, time: f32, light: bool, open: bool) {
        if light && !open {
            return;
        }
        let (x, y) = (level.goal.0 as f32 * TILE + 32.0, level.goal.1 as f32 * TILE - 64.0);
        if light {
            let wave = (time / 2.4 * TAU).sin();
            let s = self.art.get("shared/light_shaft");
            self.centred(&s, x, y - 118.0, 1.0, Colour::WHITE.fade(1.0 - 0.35 * (0.5 + 0.5 * wave)));
        } else {
            let s = self.art.get("shared/goal");
            let goal = finish::goal(level);
            // While it is shut it is only the shape of a goal.
            let colour = if open { Colour::WHITE } else { Colour(0.34, 0.34, 0.50, 1.0) };
            self.put(&s, Area::new(goal.min.x as f32, goal.min.y as f32, finish::GOAL.x as f32, finish::GOAL.y as f32), colour);
        }
    }

    pub(super) fn passing(&mut self, play: &Play) {
        for e in &play.effects {
            match &e.what {
                Passing::Splat(at) => {
                    let s = self.art.get("splat");
                    let fade = 0.8 * (1.0 - ((e.age - 0.15) / 0.9).clamp(0.0, 1.0));
                    self.centred(&s, at.x as f32, at.y as f32, 1.0, Colour::WHITE.fade(fade));
                }
                Passing::Trail { from, to, pose, facing } => {
                    let s = unicorn(self.art, *pose, 0.0);
                    let c = Colour::WHITE.fade(0.55 * (1.0 - e.age / 0.2).clamp(0.0, 1.0));
                    for i in 1..=6 {
                        let p = from.lerp(*to, i as f64 / 7.0);
                        let a = Area::centred(p.x as f32 + MIDDLE.0, p.y as f32 + MIDDLE.1, 64.0, 64.0);
                        self.canvas.sprite(&s, a.facing(*facing < 0.0), c);
                    }
                }
                Passing::Ring(at) => {
                    let (far, fade) = (40.0 + 420.0 * e.age, (1.0 - e.age / 0.9).max(0.0));
                    let a = Area::centred(at.x as f32, at.y as f32, far * 2.0, far * 2.0);
                    self.canvas.outline(a, far, 3.0, Colour::hex(0xFFE2A0).fade(0.5 * fade * fade));
                }
                // Drawn in front, with the gadgets.
                Passing::Shards(_) | Passing::Burst(_) | Passing::Scraps(..) | Passing::Smoke(..) | Passing::Boing(..) | Passing::Glint(_) => {}
            }
        }
    }

    pub(super) fn gadgets(&mut self, play: &Play, level: &Level, thorns: &[&str], time: f32, t: f64) {
        let g = &play.sim.gadgets;
        // By the level's own clock, so that every attempt looks the same: 0.28 s each.
        let flicker = (play.sim.ticks / 67 % 2) as u16;
        let variants: Vec<Sprite> = thorns.iter().map(|n| self.art.get(n)).collect();
        for (x, y, n) in &level.brambles {
            for i in 0..*n {
                let s = variants[i as usize % variants.len()].frame(flicker, 2);
                self.put(&s, Area::new((x + i) as f32 * TILE, *y as f32 * TILE - 60.0, 64.0, 64.0), Colour::WHITE);
            }
        }
        let s = self.art.get("shared/anemone");
        for a in &g.anemones {
            for i in 0..a.tiles {
                let at = Area::new(a.at.x as f32 + i as f32 * TILE, a.at.y as f32 - 60.0, 64.0, 64.0);
                self.put(&s.frame(a.frame as u16, 4), at, Colour::WHITE);
            }
        }
        for i in 0..g.shards.len() {
            self.shard(play, i, t);
        }
        if let Some(s) = &play.lively.springs {
            for (i, spring) in g.springs.iter().enumerate() {
                s.spring(self, i, spring.at, t);
            }
        }
        let s = self.art.get("shared/crumble");
        for (k, c) in g.crumbles.iter().enumerate().filter(|(_, c)| c.alpha > 0.0) {
            let at = c.at + play.crumble_at(k, t);
            for i in 0..c.tiles {
                let a = Area::new(at.x as f32 + i as f32 * TILE, at.y as f32, 64.0, 64.0);
                let colour = Colour::WHITE.fade(c.alpha as f32);
                if !self.sees(a) {
                    continue;
                }
                self.canvas.sprite(&s, a.facing(i % 2 == 1), colour);
            }
        }
        let s = self.art.get("shared/chime");
        let going = g.ringing() < RING_WARN && (g.ringing() / 5.0) as i32 % 2 == 0;
        for k in &g.chimes {
            let frame = if !k.there { 1 } else if going { 2 } else { 0 };
            for i in 0..k.tiles {
                self.put(&s.frame(frame, 3), Area::new(k.at.x as f32 + i as f32 * TILE, k.at.y as f32, 64.0, 64.0), Colour::WHITE);
            }
        }
        let s = self.art.get("shared/bell");
        for b in &g.bells {
            let swing = b.since as f32 / PLAY_RATE.hz() as f32;
            let frame = if swing < 1.3 { [1, 2, 3, 2][(swing / 0.09) as usize % 4] } else { 0 };
            self.put(&s.frame(frame, 4), Area::new(b.at.x as f32, b.at.y as f32, 64.0, 64.0), Colour::WHITE);
        }
        let s = self.art.get("sparkles");
        for k in g.sparkles.iter().filter(|k| k.there()) {
            self.centred(&s, k.at.x as f32, k.at.y as f32, 1.0, Colour::WHITE);
        }
        let s = self.art.get("ui/hud/speed");
        for b in g.boosts.iter().filter(|b| !b.taken) {
            self.centred(&s, b.at.x as f32, b.at.y as f32, 1.0, Colour::WHITE);
        }
        for e in &play.effects {
            let Passing::Shards(at) = &e.what else { continue };
            for i in 0..14 {
                let angle = (-90.0 + (dice(i, 1) * 2.0 - 1.0) * 70.0f32).to_radians();
                let speed = mix((120.0, 340.0), dice(i, 2));
                let x = at.x as f32 + angle.cos() * speed * e.age;
                let y = at.y as f32 + angle.sin() * speed * e.age + 450.0 * e.age * e.age;
                let size = mix((3.0, 7.0), dice(i, 3));
                self.canvas.fill(Area::centred(x, y, size, size), Colour::hex(SHARD_BITS[i % SHARD_BITS.len()]));
            }
        }
        self.carnival(play, time, t);
        self.aloft(play, time, t);
        self.litter(play);
        self.glints(play);
    }

    /// A spike hanging from the ceiling, or the stump of it and the spike on its way down.
    fn shard(&mut self, play: &Play, i: usize, t: f64) {
        let shard = &play.sim.gadgets.shards[i];
        let (x, y) = (shard.at.x as f32, shard.at.y as f32);
        let s = self.art.get("shared/shard");
        let [hanging, loose, stump] = [0, 1, 2].map(|n| s.frame(n, 3));
        let root = Area::new(x - SHARD_ROOM.0, y - SHARD_ROOM.1, s.w() / 3.0, s.h());
        // From the moment it is loose it is off to one side or the other.
        if shard.shake == 0.0 {
            return self.put(&hanging, root, Colour::WHITE);
        }
        self.put(&stump, root, Colour::WHITE);
        if shard.broken {
            return;
        }
        let fallen = play.shard_at(i, t) as f32;
        // What hurts is in the middle, so that is where it falls.
        if fallen > 0.0 {
            return self.put(&loose, Area { y: root.y + fallen, ..root }, Colour::WHITE);
        }
        self.put(&loose, Area { x: root.x + shard.shake as f32, ..root }, Colour::WHITE);
        // Grit out of the crack, for as long as it shakes.
        for k in 0..2 {
            let far = ((play.sim.ticks + k * 36) % 72) as f32 / 72.0;
            let grit = Area::new(x + 8.0 + k as f32 * 44.0, y + 10.0 + 60.0 * far * far, 4.0, 4.0);
            self.canvas.fill(grit, Colour::hex(0x594D4D));
        }
    }

    /// The unicorn, and what the player needs to know drawn on it, so they never look away.
    pub fn player(&mut self, play: &Play, cues: &Cues, t: f64, gifts: &[usize]) {
        let p = play.player_at(t);
        let (x, y) = (p.x as f32, p.y as f32);
        let player = &play.sim.player;
        let s = self.art.get("sprites/unicorn_sprites").frame(player.picture() as u16, 8);
        let a = Area::centred(x + MIDDLE.0, y + MIDDLE.1, 64.0, 64.0).facing(player.facing < 0.0);
        self.canvas.vivid(true);
        let first = self.canvas.quads.len();
        if player.loaded().is_some() {
            // Only the cannon shows.
        } else if cues.hurt_flash > 0.0 {
            self.canvas.shape(&s, a, Colour::WHITE);
        } else {
            self.canvas.sprite(&s, a, Colour::WHITE);
            self.mane(player.picture(), player.facing < 0.0, (x, y), gifts);
        }
        play.cushion.bend(&mut self.canvas.quads[first..], p);
        self.canvas.vivid(false);
        if let Some(p) = &play.lively.pools {
            p.cling(self);
        }
        if play.sim.outcome != Outcome::Finished {
            cues.draw(self, play, x + MIDDLE.0, y);
        }
    }

    /// The unicorn with whatever water is in front of it, which belongs to its picture.
    pub fn lead(&mut self, play: &Play, cues: &Cues, t: f64, gifts: &[usize]) {
        self.player(play, cues, t, gifts);
        play.waters.in_front(self);
        if play.waters.is_washing() {
            // The great wave has just caught it, and is still on its way out. Somebody who is off again at once has to see
            // where they are.
            self.canvas.vivid(true);
            play.tail.draw(self.canvas, play.player_at(t));
            self.canvas.vivid(false);
            self.player(play, cues, t, gifts);
        }
    }

    /// A stripe down the unicorn's back for each gift it carries, in the order they were given.
    fn mane(&mut self, picture: usize, left: bool, at: (f32, f32), gifts: &[usize]) {
        let rows = &finish::PIXELS[picture];
        let first = [5, 4, 5, 5, 6, 6, 6, 6][picture];
        for (i, gift) in gifts.iter().enumerate() {
            let y = first + i;
            let edge = rows[y].leading_zeros() as f32;
            let x = if left { 15.0 - edge - 1.0 } else { edge };
            let corner = (at.0 + finish::CORNER.x as f32, at.1 + finish::CORNER.y as f32);
            self.canvas.fill(Area::new(corner.0 + x * PX, corner.1 + y as f32 * PX, 2.0 * PX, PX), gift_colour(i, *gift));
        }
    }

    fn stance(&self, p: &Point) -> (Sprite, Area) {
        let s = self.art.get("sprites/unicorn_sprites").frame(p.picture as u16, 8);
        (s, Area::centred(p.x + MIDDLE.0, p.y + MIDDLE.1, 64.0, 64.0).facing(p.left))
    }

    /// Somebody else, as solid as the unicorn itself.
    pub fn unicorn(&mut self, p: &Point) {
        let (s, a) = self.stance(p);
        self.canvas.sprite(&s, a, Colour::WHITE);
    }

    /// Someone else's run, seen through.
    pub fn ghost(&mut self, p: &Point, colour: Colour) {
        let (s, a) = self.stance(p);
        self.canvas.shape(&s, a, colour);
    }
}

/// The unicorn striking a pose; `time` moves its legs.
pub fn unicorn(art: &Art, pose: Pose, time: f32) -> Sprite {
    art.get("sprites/unicorn_sprites").frame(pose.picture((time * 5.0) as usize) as u16, 8)
}

/// What is behind a level: its pictures, and how much slower than the level each moves across and down. They repeat
/// sideways.
const LAYERS: [(&str, f32, f32); 3] = [("far", 0.12, 0.05), ("mid", 0.28, 0.09), ("near", 0.5, 0.13)];
const LAYER_HEIGHT: f32 = 1600.0;
/// How far down a level goes before the nearest layer runs out.
pub(super) const BACKDROP_FALL: f32 = (LAYER_HEIGHT - SCREEN.1) / LAYERS[2].2;

/// Lights in the sky, behind all of those, where there are any. The last number is how much of each can be seen.
const LIGHTS: [(&str, f32, f32, f32); 4] = [("glow_a", 0.03, 0.02, 0.55), ("glow_b", 0.035, 0.023, 0.55), ("glow_c", 0.05, 0.028, 0.55), ("stars", 0.02, 0.015, 1.0)];

/// The sky and the layers in front of it. `corner` may not be further down than [`BACKDROP_FALL`].
pub fn backdrop(canvas: &mut Canvas, art: &Art, biome: &str, corner: (f32, f32), fade: f32) {
    let tint = Colour::WHITE.fade(fade);
    let sky = art.get(&format!("biomes/{biome}/sky"));
    canvas.sprite(&sky, Area::new(0.0, 0.0, SCREEN.0, SCREEN.1), tint);
    let mut layer = |s: Sprite, across: f32, down: f32, tint: Colour| {
        let x = -(corner.0 * across).rem_euclid(s.w());
        let y = -corner.1 * down;
        canvas.sprite(&s, Area::new(x, y, s.w(), s.h()), tint);
        canvas.sprite(&s, Area::new(x + s.w(), y, s.w(), s.h()), tint);
    };
    for (name, across, down, seen) in LIGHTS {
        if let Some(s) = art.find(&format!("biomes/{biome}/bg_{name}")) {
            layer(s, across, down, tint.fade(seen));
        }
    }
    for (name, across, down) in LAYERS {
        layer(art.get(&format!("biomes/{biome}/bg_{name}")), across, down, tint);
    }
}

const READY_FLASH: f32 = 0.12;
const HURT_FLASH: f32 = 0.1;
/// Never more than three flashes a second.
const FLASH_GAP: f32 = 0.35;
const HEARTS_TIME: f32 = 1.0;

/// Blink above the horn, hearts for a moment after a hit, and the last heart for as long as it is
/// the last.
pub struct Cues {
    blink: Blink,
    ready_flash: f32,
    hurt_flash: f32,
    since_flash: f32,
    hearts_left: f32,
    beat: f32,
    hearts: Hearts,
}

impl Cues {
    pub fn new(play: &Play) -> Self {
        let mut hearts = Hearts::new(if play.start_hp > 5 { 2.0 } else { 3.0 }, 1.0);
        hearts.set(play.sim.hp, play.start_hp);
        Self {
            blink: Blink::of(&play.sim.player),
            ready_flash: 0.0,
            hurt_flash: 0.0,
            since_flash: FLASH_GAP,
            hearts_left: 0.0,
            beat: 0.0,
            hearts,
        }
    }

    /// Returns true when blink has just come back, which has a sound.
    pub fn update(&mut self, play: &Play, dt: f32) -> bool {
        self.hurt_flash -= dt;
        self.ready_flash -= dt;
        self.since_flash += dt;
        self.hearts_left -= dt;
        self.beat = (self.beat + dt) % 1.0;
        self.hearts.age(dt);
        if play.was_hurt && play.sim.hp > 0 {
            self.hearts.set(play.sim.hp, play.start_hp);
            self.hearts_left = HEARTS_TIME;
            self.beat = 0.0;
            if self.since_flash >= FLASH_GAP {
                (self.hurt_flash, self.since_flash) = (HURT_FLASH, 0.0);
            }
        }
        let was = self.blink;
        self.blink = if play.sim.outcome == Outcome::Finished { Blink::Off } else { Blink::of(&play.sim.player) };
        let back = was == Blink::Recharging && matches!(self.blink, Blink::Ready | Blink::DownOnly);
        if back {
            self.ready_flash = READY_FLASH;
        }
        back
    }

    fn draw(&self, v: &mut View, play: &Play, x: f32, y: f32) {
        // In the hardest mode one heart is all there ever is, so it means nothing special.
        let last_heart = play.sim.hp == 1 && play.start_hp > 1;
        if self.hearts_left > 0.0 || last_heart {
            let beating = last_heart && self.hearts_left <= 0.0 && self.beat < 0.2;
            let swell = if beating { 1.0 + 0.3 * (self.beat / 0.2 * TAU * 0.5).sin() } else { 1.0 };
            self.hearts.draw_centred(v.canvas, v.art, x, y - 110.0, swell);
        }
        let y = y - 76.0;
        match self.blink {
            Blink::Recharging => {
                let bar = Area::centred(x, y, 68.0, 16.0);
                v.canvas.fill(bar, INK);
                let bar = bar.grow(-4.0);
                v.canvas.fill(bar, BAR_EMPTY);
                v.canvas.fill(Area { w: bar.w * Blink::charge(&play.sim.player), ..bar }, BAR_CHARGING);
            }
            Blink::Ready | Blink::DownOnly => {
                let flash = self.ready_flash > 0.0;
                if flash {
                    v.canvas.disc(x, y, 34.0, SKY.fade(0.35));
                    v.canvas.disc(x, y, 24.0, Colour::WHITE.fade(0.45));
                }
                let s = v.art.get(if self.blink == Blink::Ready { "ui/hud/blink_ready" } else { "ui/hud/blink_down" });
                let px = if flash { 4.0 } else { 2.0 };
                v.canvas.sprite(&s, Area::centred(x, y, s.w() * px, s.h() * px), Colour::WHITE);
            }
            Blink::Off => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::assets;

    /// Every plant and rock is where the original put it.
    #[test]
    fn scenery_matches_the_original() {
        let art = Art::load();
        let reference = std::fs::read_to_string("tests/godot_decor.txt").unwrap();
        let mut n = 0;
        for line in reference.lines() {
            let mut words = line.split(' ');
            let id = words.next().unwrap();
            let mut files = std::fs::read_dir("tests/godot_levels").unwrap().map(|f| f.unwrap().path());
            let file = files.find(|f| f.file_name().unwrap().to_str().unwrap().starts_with(id)).unwrap();
            let level = Level::parse(id, &std::fs::read_to_string(file).unwrap()).unwrap();
            let key = BIOMES[of(&level)].key;
            let ours = decorate(&level, &art).into_iter().map(|d| {
                let s = art.get(&format!("biomes/{key}/props/{}", d.name));
                let y = d.y as f32 * TILE - s.h() / 2.0 + 6.0;
                format!("{},{},{},{}", d.name, (d.x * 64.0).round_ties_even(), y, d.flip as i32)
            });
            let theirs: Vec<&str> = words.collect();
            let ours: Vec<String> = ours.collect();
            assert_eq!(ours, theirs, "level {id}");
            n += ours.len();
        }
        assert!(n > 2500, "only {n} decorations");
    }

    /// The land is drawn exactly as it would be without the block, and the block is one picture more.
    #[test]
    fn a_lone_block_stands_on_ordinary_ground() {
        let art = Art::load();
        let tiles = |block: &str| {
            let text = format!("name x\nbiome dunes\nsize 40 20\nrock 0 10 40 10\n{block}");
            let s = Scenery::new(&Level::parse("01", &text).unwrap(), &art);
            s.quads[s.tiles(0.0, 1e9).start as usize..].iter().map(|q| (q.centre, q.uv)).collect::<Vec<_>>()
        };
        let (bare, mut with) = (tiles(""), tiles("rock 5 9 1 1"));
        let at = with.iter().zip(&bare).position(|(a, b)| a != b).unwrap();
        assert_eq!(with.remove(at).0, [5.5 * TILE, 9.5 * TILE]);
        assert_eq!(with, bare);
    }

    /// Bedrock is the biome's own rock, so that they go together, but every tile of it can be told from one of rock.
    #[test]
    fn every_biome_has_bedrock_that_is_its_rock_with_stones_in_it() {
        let art = Art::load();
        // Floors one tile thick are deeper than those of rock.
        let thin = [6, 24, 25, 26];
        for biome in &BIOMES {
            let [rock, bedrock] = ["rock", "bedrock"].map(|m| art.get(&format!("biomes/{}/terrain_{m}", biome.key)));
            assert_eq!((bedrock.w(), bedrock.h()), (512.0, 640.0), "{}", biome.key);
            // With air on any of the four sides or none, and every version of those there is.
            let plain = [9, 1, 10, 2, 17, 25, 18, 26, 8, 0, 11, 3, 16, 24, 19, 6];
            let more = MORE_STONES.iter().flat_map(|m| m.1.iter().map(|to| (m.0, *to)));
            for (id, to) in plain.map(|id| (id, id)).into_iter().chain(more) {
                let (a, b) = (tile(&rock, id), tile(&bedrock, to));
                let light = |s: &Sprite, x: u16, y: u16| {
                    let c = art.average(&s.part(x, y, 2, 2));
                    c.0 + c.1 + c.2
                };
                let mut other = 0;
                for (x, y) in (0..64).step_by(2).flat_map(|x| (0..64).step_by(2).map(move |y| (x, y))) {
                    let [was, is] = [&a, &b].map(|s| art.alpha(s, x as u32, y as u32));
                    assert!(was == is || thin.contains(&id), "{}, tile {to}: another outline", biome.key);
                    other += (was != is || (light(&b, x, y) - light(&a, x, y)).abs() > 0.12) as i32;
                }
                assert!(other >= 12, "{}, tile {to}: {other} other pixels are not enough to see", biome.key);
            }
        }
    }

    /// Wherever a spike hangs, no daylight shows between it and the rock, nor through the crack as it shakes. And
    /// what falls is no bigger than the picture always was.
    #[test]
    fn spikes_grow_out_of_the_ceiling() {
        let art = Art::load();
        let [hanging, loose, stump] = [0, 1, 2].map(|n| art.get("shared/shard").frame(n, 3));
        // From the corner of the spike's tile.
        let there = |s: &Sprite, x: i32, y: i32| {
            let (x, y) = (x + SHARD_ROOM.0 as i32, y + SHARD_ROOM.1 as i32);
            (0..s.w() as i32).contains(&x) && (0..s.h() as i32).contains(&y) && art.alpha(s, x as u32, y as u32) == 255
        };
        let mut n = 0;
        for level in crate::game::levels().unwrap() {
            let rock = art.get(&format!("biomes/{}/terrain_rock", BIOMES[of(&level)].key));
            for (x, y, _) in &level.shards {
                assert_eq!(level.cell(*x, y - 1).unwrap().material, Material::Rock, "level {}", level.id);
                let id = level.tile_id(*x, y - 1) as u16;
                let over = tile(&rock, id);
                let ceiling = |x: i32, y: i32| y < 0 && art.alpha(&over, x as u32, (y + 64) as u32) == 255;
                // From the rock down to the lowest of it in each column.
                let foot = |s: &Sprite, x: i32| (-28..92).rev().find(|y| there(s, x, *y)).unwrap_or(-28);
                for x in 0..64 {
                    let gap = (-40..foot(&hanging, x)).find(|y| !ceiling(x, *y) && !there(&hanging, x, *y));
                    assert_eq!(gap, None, "level {}: a gap at {x}", level.id);
                    for aside in [-2, 2] {
                        let covered = |y: i32| ceiling(x, y) || there(&stump, x, y) || there(&loose, x - aside, y);
                        let gap = (-40..foot(&loose, x - aside)).find(|y| !covered(*y));
                        assert_eq!(gap, None, "level {}: daylight at {x}", level.id);
                    }
                }
                n += 1;
            }
        }
        assert!(n >= 15, "only {n} spikes");
        for (x, y) in (-8..72).flat_map(|x| (-28..92).map(move |y| (x, y))).filter(|(x, y)| there(&loose, *x, *y)) {
            assert!((16..48).contains(&x) && (4..90).contains(&y), "it reaches {x}, {y}");
        }
    }

    #[test]
    fn only_visible_columns_are_drawn() {
        let art = Art::load();
        let level = Level::parse("01", &assets::text("levels/01_first_gallop.lvl")).unwrap();
        let s = Scenery::new(&level, &art);
        let whole = s.tiles(0.0, 1e9);
        assert_eq!((whole.start, whole.end), (s.props.end, s.quads.len() as u32));
        assert!(s.things.is_empty(), "in play, gadgets are drawn as they move");
        assert!(s.tiles(3200.0, 5120.0).len() * 4 < whole.len());
        assert!(!s.tiles(-500.0, 100.0).is_empty());
    }
}
