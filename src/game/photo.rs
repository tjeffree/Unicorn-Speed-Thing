//! The photo finish. The moment the unicorn touches the goal the world turns into an old photograph,
//! with a line down the edge that was touched and everybody you were racing standing where they were
//! at that very tick. A gap in time becomes a gap you can see.

use super::save::clock;
use super::trace::{Point, Trace};
use super::view::{GOLD, INK, MIDDLE, View};
use crate::engine::canvas::{Area, Canvas, Colour};
use crate::engine::gfx::{Camera, SCREEN};
use crate::engine::text::{Align, Style, Type};
use crate::sim::{Sim, finish};

/// Seconds the world takes to change. One change and no more: nothing here may flash.
const TURN: f32 = 0.09;
/// How long a story run stops to look, if nobody presses anything.
const LOOK: f32 = 1.15;

#[derive(Debug, Clone, Copy)]
enum Line {
    Upright(f32),
    Flat(f32),
}

struct Rival {
    who: String,
    /// Ticks behind you; less than zero if they were home already.
    gap: i64,
    place: Point,
}

pub struct Photo {
    age: f32,
    line: Line,
    you: (f32, f32),
    ticks: u32,
    rivals: Vec<Rival>,
}

impl Photo {
    pub fn new(sim: &Sim) -> Self {
        let goal = finish::goal(&sim.level);
        let p = sim.player.body.pos;
        // Which edge was touched: the one the unicorn has only just reached.
        let edges = [
            (Line::Upright(goal.min.x as f32), (p.x + 37.0 - goal.min.x).abs()),
            (Line::Upright(goal.max.x as f32), (p.x + 1.0 - goal.max.x).abs()),
            (Line::Flat(goal.min.y as f32), (p.y - goal.min.y).abs()),
        ];
        let line = edges.into_iter().min_by(|a, b| a.1.total_cmp(&b.1)).map_or(Line::Upright(goal.min.x as f32), |e| e.0);
        Self { age: 0.0, line, you: (p.x as f32, p.y as f32), ticks: sim.ticks, rivals: Vec::new() }
    }

    /// Someone who set off `late` ticks after you, or with you.
    pub fn race(&mut self, who: &str, trace: &Trace, late: i64) {
        let now = self.ticks as i64 - late;
        if let Some(place) = trace.at(now.max(0) as f64) {
            self.rivals.push(Rival { who: who.into(), gap: trace.ticks() as i64 - now, place });
        }
    }

    pub fn animate(&mut self, dt: f32) {
        self.age += dt;
    }

    /// How brown everything is.
    pub fn sepia(&self) -> f32 {
        (self.age / TURN).min(1.0)
    }

    /// Whether a story run has looked long enough.
    pub fn seen(&self) -> bool {
        self.age > LOOK
    }

    /// Whether a press means "go on", and is not just the end of the run itself.
    pub fn may_skip(&self) -> bool {
        self.age > 0.2
    }

    pub fn draw(&self, v: &mut View) {
        for r in &self.rivals {
            v.ghost(&r.place, Colour(1.0, 0.95, 0.82, 0.8 * self.sepia()));
        }
        v.canvas.vivid(true);
        let ((x, y), (w, h)) = (v.corner, v.span);
        let c = Colour::WHITE.fade(0.95 * self.sepia());
        match self.line {
            Line::Upright(at) => v.canvas.fill(Area::new(at - 1.5, y, 3.0, h), c),
            Line::Flat(at) => v.canvas.fill(Area::new(x, at - 1.5, w, 3.0), c),
        }
        v.canvas.vivid(false);
    }

    /// Names and gaps, over the picture.
    pub fn label(&self, c: &mut Canvas, text: &mut Type, camera: &Camera) {
        let fade = (self.age / 0.18).min(1.0);
        let at = |x: f32, y: f32| ((x + MIDDLE.0 - camera.x) * camera.zoom, (y - 62.0 - camera.y) * camera.zoom);
        let mut tag = |x: f32, foot: f32, row: usize, who: &str, gap: &str| {
            let (name, time) = (Style::new(20.0, Colour::WHITE.fade(fade)), Style::new(20.0, GOLD.fade(fade)).even());
            let wide = text.width(name, who).max(text.width(time, gap)) + 24.0;
            // Someone far behind is named at the edge of the picture.
            let left = (x - wide * 0.5).clamp(16.0, SCREEN.0 - wide - 16.0);
            let top = 196.0 + row as f32 * 78.0;
            if (left..left + wide).contains(&x) && foot > top + 66.0 {
                c.fill(Area::new(x - 1.0, top + 66.0, 2.0, foot - top - 66.0), Colour::WHITE.fade(0.45 * fade));
            }
            c.fill(Area::new(left, top, wide, 66.0), INK.fade(0.86 * fade));
            text.line(c, who, left + 12.0, top + 7.0, Align::Left, name);
            text.line(c, gap, left + 12.0, top + 35.0, Align::Left, time);
        };
        let (x, y) = at(self.you.0, self.you.1);
        tag(x, y, 0, "You", &clock(self.ticks));
        for (i, r) in self.rivals.iter().enumerate() {
            let (x, y) = at(r.place.x, r.place.y);
            let gap = clock(r.gap.unsigned_abs() as u32);
            let words = match r.gap {
                0 => "Dead heat!".to_string(),
                1.. => format!("+{gap}"),
                _ => format!("-{gap}, waiting"),
            };
            tag(x, y, i + 1, &r.who, &words);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::assets;
    use crate::game::outro::rehearse;
    use crate::sim::PLAY_RATE;
    use crate::sim::level::{Level, id_of};
    use crate::sim::mods::Mods;
    use std::sync::Arc;

    #[test]
    fn everyone_stands_where_they_were() {
        let name = "levels/08_dune_surfing.lvl";
        let level = Arc::new(Level::parse(id_of(name), &assets::text(name)).unwrap());
        let take = &rehearse(std::slice::from_ref(&level), 0..1)[0];
        let sim = take.run.tape.play(&level, 1, &Mods::default(), |_| ());
        let mut photo = Photo::new(&sim);
        photo.race("Same", &take.run.trace, 0);
        photo.race("Late", &take.run.trace, 24);
        photo.race("Early", &take.run.trace, -240);
        let gaps: Vec<i64> = photo.rivals.iter().map(|r| r.gap).collect();
        assert_eq!(gaps, [0, 24, -240]);
        // A tenth of a second behind at launch speed is about 100 pixels.
        let behind = photo.you.0 - photo.rivals[1].place.x;
        let speed = sim.player.body.vel.x as f32;
        assert!((behind - speed * 24.0 / PLAY_RATE.hz() as f32).abs() < 40.0, "{behind} px at {speed}");
        assert!(matches!(photo.line, Line::Upright(x) if x == finish::goal(&level).min.x as f32), "touched from the left");
    }
}
