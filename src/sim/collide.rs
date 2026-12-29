//! Collision: an upright box against convex shapes, and rays along the axes.
//!
//! [`Space::test_motion`] follows Godot 4.5's 2D physics (MIT licence, see `docs/CREDITS.md`),
//! because the levels were built around exactly how it behaves. It differs in two ways. The moment
//! of contact is solved for rather than searched for, so there is no rounding noise. And tiles are
//! looked up directly and know their neighbours, so it is cheap and there are no seams to catch on.

use super::V2;
use super::level::{Level, TILE};

const EPS: f64 = 0.00001;
/// How square-on a face has to be before it counts as touching along its whole edge.
const FACE_ON: f64 = 0.99998;
/// The gap kept between the body and whatever it rests against.
pub const MARGIN: f64 = 0.08;
const MIN_DEPTH: f64 = MARGIN * 0.05;
/// Whatever the body only just touches is not in the way of a blink.
const GRAZE: f64 = 0.01;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub min: V2,
    pub max: V2,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { min: V2::new(x, y), max: V2::new(x + w, y + h) }
    }

    /// Touching edges do not count.
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.min.x < o.max.x && self.max.x > o.min.x && self.min.y < o.max.y && self.max.y > o.min.y
    }

    pub fn grow(&self, by: f64) -> Self {
        Self { min: self.min - by, max: self.max + by }
    }

    pub fn shift(&self, by: V2) -> Self {
        Self { min: self.min + by, max: self.max + by }
    }

    pub fn join(&self, o: &Rect) -> Self {
        Self { min: self.min.min(o.min), max: self.max.max(o.max) }
    }

    pub fn centre(&self) -> V2 {
        (self.min + self.max) * 0.5
    }

    pub fn contains(&self, p: V2) -> bool {
        p.x >= self.min.x && p.x < self.max.x && p.y >= self.min.y && p.y < self.max.y
    }

    fn half(&self) -> V2 {
        (self.max - self.min) * 0.5
    }

    fn poly(&self) -> Poly {
        let (a, b) = (self.min, self.max);
        Poly::new(&[a, V2::new(b.x, a.y), b, V2::new(a.x, b.y)])
    }
}

/// A convex shape of three or four corners, clockwise on screen.
#[derive(Debug, Clone, Copy)]
pub struct Poly {
    pts: [V2; 4],
    normals: [V2; 4],
    n: usize,
}

impl Poly {
    pub fn new(points: &[V2]) -> Self {
        let mut p = Poly { pts: [V2::ZERO; 4], normals: [V2::ZERO; 4], n: points.len() };
        p.pts[..p.n].copy_from_slice(points);
        for i in 0..p.n {
            let e = p.pts[(i + 1) % p.n] - p.pts[i];
            p.normals[i] = V2::new(e.y, -e.x).normalize_or_zero();
        }
        p
    }

    /// A box, clockwise from its upper left: which way its sides face needs no working out.
    pub fn upright(pts: [V2; 4]) -> Self {
        Poly { pts, normals: [V2::new(0.0, -1.0), V2::new(1.0, -0.0), V2::new(0.0, 1.0), V2::new(-1.0, -0.0)], n: 4 }
    }

    fn range(&self, axis: V2) -> (f64, f64) {
        let mut r = (f64::MAX, f64::MIN);
        for p in &self.pts[..self.n] {
            let d = axis.dot(*p);
            r = (if d < r.0 { d } else { r.0 }, if d > r.1 { d } else { r.1 });
        }
        r
    }

    fn contains(&self, p: V2) -> bool {
        (0..self.n).all(|i| self.normals[i].dot(p - self.pts[i]) <= 0.0)
    }

    /// The corner or edge furthest along `dir`.
    fn support(&self, dir: V2) -> Feature {
        let mut best = (f64::MIN, self.pts[0]);
        for i in 0..self.n {
            let d = dir.dot(self.pts[i]);
            if d > best.0 {
                best = (d, self.pts[i]);
            }
            if self.normals[i].dot(dir) > FACE_ON {
                return Feature::Edge(self.pts[i], self.pts[(i + 1) % self.n]);
            }
        }
        Feature::Point(best.1)
    }
}

#[derive(Debug, Clone, Copy)]
enum Feature {
    Point(V2),
    Edge(V2, V2),
}

impl Feature {
    fn shift(self, by: V2) -> Self {
        match self {
            Feature::Point(p) => Feature::Point(p + by),
            Feature::Edge(a, b) => Feature::Edge(a + by, b + by),
        }
    }
}

/// Where the box (`a`) and a shape (`b`) reach into each other.
#[derive(Debug, Clone, Copy)]
struct Contact {
    a: V2,
    b: V2,
}

/// Up to two contacts; the count says how many are filled in.
type Contacts = ([Contact; 2], usize);

fn box_support(r: &Rect, dir: V2) -> Feature {
    let (c, h) = (r.centre(), r.half());
    if dir.x.abs() > FACE_ON {
        let x = c.x + h.x * dir.x.signum();
        return Feature::Edge(V2::new(x, c.y + h.y), V2::new(x, c.y - h.y));
    }
    if dir.y.abs() > FACE_ON {
        let y = c.y + h.y * dir.y.signum();
        return Feature::Edge(V2::new(c.x + h.x, y), V2::new(c.x - h.x, y));
    }
    let side = |d: f64| if d < 0.0 { -1.0 } else { 1.0 };
    Feature::Point(c + V2::new(h.x * side(dir.x), h.y * side(dir.y)))
}

/// When the box, moving by `motion`, first reaches a shape: 0 at the start, 1 at the end, negative
/// if it is already inside. `None` if it never does.
fn reaches(r: &Rect, motion: V2, p: &Poly) -> Option<f64> {
    let (c, h) = (r.centre(), r.half());
    let (mut enter, mut leave) = (f64::MIN, f64::MAX);
    for axis in [V2::X, V2::Y].iter().chain(&p.normals[..p.n]) {
        let (mid, reach) = (c.dot(*axis), h.x * axis.x.abs() + h.y * axis.y.abs());
        let (lo, hi) = p.range(*axis);
        let (near, far) = (lo - (mid + reach), hi - (mid - reach));
        let speed = motion.dot(*axis);
        if speed.abs() < 1e-12 {
            if near >= 0.0 || far <= 0.0 {
                return None;
            }
            continue;
        }
        let (a, b) = (near / speed, far / speed);
        (enter, leave) = (enter.max(a.min(b)), leave.min(a.max(b)));
    }
    (enter < leave && enter < 1.0 && leave > 0.0).then_some(enter)
}

/// Contacts between the box, grown by [`MARGIN`] with round corners, and a shape.
fn contacts(r: &Rect, p: &Poly) -> Option<Contacts> {
    let (c, h) = (r.centre(), r.half());
    let (mut depth, mut best) = (f64::MAX, V2::ZERO);
    let mut test = |axis: V2| {
        let axis = if axis.x.abs() < EPS && axis.y.abs() < EPS { V2::Y } else { axis };
        let reach = h.x * axis.x.abs() + h.y * axis.y.abs() + MARGIN;
        let mid = c.dot(axis);
        let (lo, hi) = p.range(axis);
        let (dmin, dmax) = (lo - reach - mid, hi + reach - mid);
        if dmin > 0.0 || dmax < 0.0 {
            return false;
        }
        let dmin = dmin.abs();
        if dmax < dmin {
            if dmax < depth {
                (depth, best) = (dmax, axis);
            }
        } else if dmin < depth {
            (depth, best) = (dmin, -axis);
        }
        true
    };
    if !test(V2::X) || !test(V2::Y) {
        return None;
    }
    for i in 0..p.n {
        // Straight along x or y has been tried already.
        let n = p.normals[i];
        if n.x.abs() != 1.0 && n.y.abs() != 1.0 && !test(n) {
            return None;
        }
        let d = p.pts[i] - c;
        let corner = c + V2::new(if d.x < 0.0 { -h.x } else { h.x }, if d.y < 0.0 { -h.y } else { h.y });
        if !test((corner - p.pts[i]).normalize_or_zero()) {
            return None;
        }
    }

    let on_box = box_support(r, -best).shift(-best * MARGIN);
    let on_shape = p.support(best);
    let mut out = ([Contact { a: V2::ZERO, b: V2::ZERO }; 2], 0);
    let mut add = |a: V2, b: V2| {
        out.0[out.1] = Contact { a, b };
        out.1 += 1;
    };
    let nearest = |q: V2, a: V2, b: V2| {
        let n = b - a;
        a + n * ((q - a).dot(n) / n.length_squared())
    };
    match (on_box, on_shape) {
        (Feature::Point(a), Feature::Point(b)) => add(a, b),
        (Feature::Point(a), Feature::Edge(s, e)) => add(a, nearest(a, s, e)),
        (Feature::Edge(s, e), Feature::Point(b)) => add(nearest(b, s, e), b),
        (Feature::Edge(a0, a1), Feature::Edge(b0, b1)) => {
            let t = V2::new(best.y, -best.x);
            let (da, db) = (best.dot(a0), best.dot(b0));
            let mut ends = [(t.dot(a0), true, a0), (t.dot(a1), true, a1), (t.dot(b0), false, b0), (t.dot(b1), false, b1)];
            ends.sort_by(|x, y| x.0.total_cmp(&y.0));
            for (_, on_a, q) in &ends[1..3] {
                let (a, b) =
                    if *on_a { (*q, *q - best * (best.dot(*q) - db)) } else { (*q - best * (best.dot(*q) - da), *q) };
                if best.dot(a) <= best.dot(b) - EPS {
                    add(a, b);
                }
            }
        }
    }
    (out.1 > 0).then_some(out)
}

/// Something solid that is not terrain.
#[derive(Debug, Clone, Copy)]
pub struct Solid {
    pub rect: Rect,
    pub on: bool,
    /// Hurts to touch.
    pub hazard: bool,
    /// The horn can catch on it.
    pub sticky: bool,
    /// Gives way to anybody fast enough.
    pub paper: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Collider {
    Tile(i32, i32),
    Solid(usize),
}

#[derive(Debug, Clone, Copy)]
pub struct Hit {
    pub normal: V2,
    pub point: V2,
    pub depth: f64,
    pub collider: Collider,
}

#[derive(Debug, Clone, Copy)]
pub struct Motion {
    pub travel: V2,
    pub remainder: V2,
    /// The last part of the motion known to be free, and the first known to be blocked.
    pub safe: f64,
    pub blocked: f64,
    pub hit: Option<Hit>,
}

#[derive(Debug, Clone, Copy)]
pub struct RayHit {
    pub point: V2,
    pub normal: V2,
    pub collider: Collider,
}

/// Everything solid, for one tick.
#[derive(Clone, Copy)]
pub struct Space<'a> {
    pub level: &'a Level,
    pub solids: &'a [Solid],
}

impl Space<'_> {
    fn each(&self, area: &Rect, mut f: impl FnMut(Collider, &Poly)) {
        let tile = |v: f64| (v / TILE).floor() as i32;
        for y in tile(area.min.y)..=tile(area.max.y).min(self.level.h - 1) {
            for x in tile(area.min.x).max(0)..=tile(area.max.x).min(self.level.w - 1) {
                if let Some(p) = self.level.poly(x, y) {
                    f(Collider::Tile(x, y), &p);
                }
            }
        }
        for (i, s) in self.solids.iter().enumerate() {
            if s.on && s.rect.grow(EPS).overlaps(area) {
                f(Collider::Solid(i), &s.rect.poly());
            }
        }
    }

    /// Whether this face of a tile is covered by the tile next to it. Touching a covered face is an
    /// artefact of the world being made of tiles, and must not be felt.
    fn covered(&self, on: Collider, normal: V2, at: V2) -> bool {
        let Collider::Tile(x, y) = on else { return false };
        if normal.x.abs() > 0.9 {
            let side = if normal.x > 0.0 { 1 } else { -1 };
            let Some(p) = self.level.profile(x + side, y) else { return false };
            let top = if side > 0 { p.left } else { p.right };
            let rel = at.y - y as f64 * TILE;
            rel >= top - EPS && rel <= p.bottom + EPS
        } else if normal.y < -0.9 {
            self.level.profile(x, y - 1).is_some_and(|p| p.bottom >= TILE) && self.level.profile(x, y).is_some_and(|p| p.left == 0.0 && p.right == 0.0)
        } else if normal.y > 0.9 {
            self.level.profile(x, y + 1).is_some_and(|p| p.left == 0.0 && p.right == 0.0)
        } else {
            false
        }
    }

    fn each_contact(&self, body: &Rect, mut f: impl FnMut(Collider, V2, f64, Contact)) {
        self.each(&body.grow(MARGIN), |on, p| {
            let Some((list, n)) = contacts(body, p) else { return };
            for c in &list[..n] {
                let rel = c.b - c.a;
                let len = rel.length();
                if len > 0.0 && !self.covered(on, rel / len, c.b) {
                    f(on, rel / len, len, *c);
                }
            }
        });
    }

    pub fn blocked(&self, body: &Rect) -> bool {
        let mut hit = false;
        self.each(body, |_, p| hit |= reaches(body, V2::ZERO, p).is_some());
        hit
    }

    /// Whether bedrock is in the way of a blink from one place to another, the body being in the first and then in the
    /// second.
    ///
    /// The two are a little to the side of each other. What is between them has to be clear over the whole width of both,
    /// from the head of the lower one to the feet of the upper one, so there is no slipping past the end of a ceiling.
    /// Beside the body itself, at either end, only the straight way there counts: a slope may rise in front of whoever
    /// stands on it, or fall away in front of whoever lands on it.
    pub fn bars(&self, from: &Rect, to: &Rect) -> bool {
        let both = from.join(to);
        let between = Rect { min: V2::new(both.min.x, from.max.y.min(to.max.y)), max: V2::new(both.max.x, from.min.y.max(to.min.y)) };
        let (body, between) = (from.grow(-GRAZE), between.grow(-GRAZE));
        let apart = between.min.y < between.max.y;
        let mut met = false;
        self.each(&both, |on, p| {
            if matches!(on, Collider::Tile(x, y) if self.level.is_bedrock(x, y)) {
                met |= reaches(&body, to.min - from.min, p).is_some() || apart && reaches(&between, V2::ZERO, p).is_some();
            }
        });
        met
    }

    /// Tries to move `body` by `motion`: frees it if it is stuck, moves until something is in the
    /// way, then says what it touched.
    pub fn test_motion(&self, body: &Rect, motion: V2) -> Motion {
        let mut at = *body;

        // Free the body if it is inside something, or closer to it than the margin.
        let mut recovered = false;
        for _ in 0..4 {
            let mut push = V2::ZERO;
            let mut any = false;
            self.each_contact(&at, |_, _, _, c| {
                any = true;
                let n = (c.a - c.b).normalize_or_zero();
                let depth = n.dot(c.a + push) - n.dot(c.b);
                if depth > MIN_DEPTH + EPS {
                    push -= n * (depth - MIN_DEPTH) * 0.4;
                }
            });
            recovered |= any;
            if push == V2::ZERO {
                break;
            }
            at = at.shift(push);
        }

        // Move until blocked.
        let mut first: f64 = 1.0;
        let near = at.grow(MARGIN);
        self.each(&near.join(&near.shift(motion)), |_, p| {
            if let Some(t) = reaches(&at, motion, p) {
                first = first.min(t);
            }
        });
        let (safe, blocked) = if first < 0.0 {
            (0.0, 0.0)
        } else if first < 1.0 {
            // A hair either side of the moment of contact.
            let hair = 1e-4 / motion.length();
            ((first - hair).max(0.0), (first + hair).min(1.0))
        } else {
            (1.0, 1.0)
        };

        // What is touched there: whatever reaches in the deepest.
        let mut hit: Option<Hit> = None;
        if recovered || safe < 1.0 {
            let least = motion.length().min(MIN_DEPTH);
            self.each_contact(&at.shift(motion * blocked), |on, normal, len, c| {
                if len >= least && hit.is_none_or(|h| len > h.depth) {
                    hit = Some(Hit { normal, point: c.b, depth: len, collider: on });
                }
            });
        }
        let freed = at.min - body.min;
        match hit {
            Some(_) => Motion { travel: motion * safe + freed, remainder: motion * (1.0 - safe), safe, blocked, hit },
            None => Motion { travel: motion + freed, remainder: V2::ZERO, safe, blocked, hit },
        }
    }

    /// The first surface along a straight line. A line that starts inside something ignores it,
    /// unless `from_inside`, which makes that a hit at the start.
    pub fn ray(&self, from: V2, to: V2, from_inside: bool) -> Option<RayHit> {
        self.ray_where(from, to, from_inside, |_| true)
    }

    /// Like [`Self::ray`], but only sees things that hurt.
    pub fn hazard_ray(&self, from: V2, to: V2) -> Option<RayHit> {
        self.ray_where(from, to, false, |c| matches!(c, Collider::Solid(i) if self.solids[i].hazard))
    }

    fn ray_where(&self, from: V2, to: V2, from_inside: bool, wanted: impl Fn(Collider) -> bool) -> Option<RayHit> {
        let line = to - from;
        let mut best: Option<(f64, RayHit)> = None;
        self.each(&Rect { min: from.min(to), max: from.max(to) }.grow(EPS), |on, p| {
            if !wanted(on) {
                return;
            }
            if p.contains(from) {
                if from_inside {
                    best = Some((-1.0, RayHit { point: from, normal: V2::ZERO, collider: on }));
                }
                return;
            }
            for i in 0..p.n {
                let (n, a, b) = (p.normals[i], p.pts[i], p.pts[(i + 1) % p.n]);
                let toward = n.dot(line);
                if toward >= 0.0 {
                    continue;
                }
                let t = n.dot(a - from) / toward;
                let point = from + line * t;
                let along = (point - a).dot(b - a);
                let on_edge = along >= 0.0 && along <= (b - a).length_squared();
                if (0.0..=1.0).contains(&t) && on_edge && best.is_none_or(|b| t < b.0) && !self.covered(on, n, point) {
                    best = Some((t, RayHit { point, normal: n, collider: on }));
                }
            }
        });
        best.map(|b| b.1)
    }
}
