//! Small maps of levels with routes drawn over them, for the tools.

use crate::engine::gfx::save_png;
use crate::sim::V2;
use crate::sim::body::BODY;
use crate::sim::level::{Level, Material, TILE};
use crate::sim::player::pointing;

/// A small map of a level with routes drawn over it, and spots under them.
pub fn draw(level: &Level, spots: &[V2], routes: &[(&[V2], [u8; 3])], path: &std::path::Path) -> Result<(), String> {
    const PX: i32 = 7;
    let (w, h) = (level.w * PX, (level.h + 4) * PX);
    let mut rgba = vec![255u8; (w * h * 4) as usize];
    let mut dot = |x: i32, y: i32, c: [u8; 3]| {
        if x >= 0 && y >= 0 && x < w && y < h {
            rgba[((y * w + x) * 4) as usize..][..3].copy_from_slice(&c);
        }
    };
    let mut fill = |x: f64, y: f64, ww: f64, hh: f64, c: [u8; 3]| {
        for j in (y * PX as f64) as i32..((y + hh) * PX as f64).ceil() as i32 {
            for i in (x * PX as f64) as i32..((x + ww) * PX as f64).ceil() as i32 {
                dot(i, j, c);
            }
        }
    };
    fill(0.0, 0.0, level.w as f64, level.h as f64 + 4.0, [214, 222, 230]);
    for y in 0..level.h {
        for x in 0..level.w {
            if let Some(c) = level.cell(x, y) {
                let colour = match c.material {
                    Material::Rock => [58, 52, 70],
                    Material::Wood => [98, 78, 64],
                    Material::Pool => [200, 40, 70],
                    Material::Rainbow => [90, 120, 220],
                    Material::Rubber => [255, 120, 190],
                    Material::Bedrock => [20, 110, 120],
                    Material::Cloud => [168, 140, 236],
                };
                fill(x as f64, y as f64, 1.0, 1.0, colour);
            }
        }
    }
    for (x, y, n) in level.brambles.iter().copied().chain(level.anemones.iter().map(|a| (a.0, a.1, a.2))) {
        fill(x as f64, y as f64 - 0.6, n as f64, 0.6, [230, 60, 90]);
    }
    for (x, y, n) in &level.crumbles {
        fill(*x as f64, *y as f64, *n as f64, 0.6, [150, 140, 140]);
    }
    for (x, y, n) in &level.chimes {
        fill(*x as f64, *y as f64, *n as f64, 0.4, [120, 170, 230]);
    }
    for (x, y) in &level.bells {
        fill(*x as f64, *y as f64, 1.0, 1.0, [220, 150, 40]);
    }
    for (x, y, _) in &level.springs {
        fill(*x as f64, *y as f64 - 0.5, 1.0, 0.5, [40, 200, 200]);
    }
    for p in &level.papers {
        let r = level.paper_rect(p);
        let (at, size) = (r.min / TILE, (r.max - r.min) / TILE);
        fill(at.x, at.y, size.x, size.y, if p.is_gold() { [230, 180, 40] } else { [250, 250, 250] });
    }
    for (x, y, ring) in level.swings.iter().map(|s| (&s.x, &s.y, &s.rope)) {
        fill(*x + 0.25, *y + 0.25, 0.5, 0.5, [250, 160, 30]);
        for k in 0..72 {
            let (s, c) = (k as f64 * std::f64::consts::TAU / 72.0).sin_cos();
            fill(x + 0.5 + s * ring, y + 0.5 + c * ring, 0.12, 0.12, [250, 160, 30]);
        }
    }
    for (x, y, _) in &level.balloons {
        fill(*x + 0.1, *y, 0.8, 1.0, [120, 90, 230]);
    }
    for c in &level.cannons {
        fill(c.x as f64, c.y as f64, 1.0, 1.0, [40, 40, 50]);
        let way = pointing(c.angle);
        (2..12).for_each(|i| fill(c.x as f64 + 0.4 + way.x * i as f64 * 0.2, c.y as f64 + 0.4 + way.y * i as f64 * 0.2, 0.2, 0.2, [40, 40, 50]));
    }
    for k in &level.kickers {
        fill(k.x as f64 + if k.left { 0.55 } else { 0.0 }, k.y as f64, 0.45, k.h as f64, [40, 200, 200]);
    }
    for w in &level.winks {
        let c = if w.night { [120, 100, 200] } else { [240, 200, 110] };
        for (x, y) in (0..w.w * 4).flat_map(|x| (0..w.h * 4).map(move |y| (x, y))) {
            if (x + y) % 2 == 0 || x == 0 || y == 0 || x == w.w * 4 - 1 || y == w.h * 4 - 1 {
                fill(w.x as f64 + x as f64 * 0.25, w.y as f64 + y as f64 * 0.25, 0.25, 0.25, c);
            }
        }
    }
    for w in &level.wires {
        let ((x, y), (dx, dy)) = (w.from, (w.to.0 - w.from.0, w.to.1 - w.from.1));
        let n = (dx.hypot(dy) * PX as f64) as i32;
        for k in 0..=n {
            let t = k as f64 / n as f64;
            fill(x + 0.5 + dx * t, y + 0.5 + dy * t, 0.2, 0.2, if w.gold { [230, 170, 30] } else { [90, 90, 110] });
        }
    }
    for (x, y) in &level.fireflies {
        fill(*x + 0.1, *y + 0.1, 0.8, 0.8, [60, 200, 90]);
    }
    fill(level.goal.0 as f64 - 0.5, level.goal.1 as f64 - 1.8, 2.0, 1.6, [250, 200, 40]);
    for s in spots {
        fill(s.x / 64.0 + 0.3, s.y / 64.0 - 0.4, 0.15, 0.15, [130, 170, 150]);
    }
    for (route, colour) in routes {
        for pair in route.windows(2) {
            let [a, b] = [pair[0], pair[1]].map(|p| (p + BODY.centre()) / TILE);
            let n = ((b - a).length() * PX as f64).ceil().max(1.0) as i32;
            for k in 0..=n {
                let p = a.lerp(b, k as f64 / n as f64);
                fill(p.x, p.y, 0.2, 0.2, *colour);
            }
        }
    }
    save_png(path, (w as u32, h as u32), &rgba)
}
