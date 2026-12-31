//! What is painted repeated: along a line, in a grid, round a point, each copy a step on from the
//! one before it, or scattered. Where each copy goes is worked out here, and the copies drawn.

use crate::document::LayerFilter;
use crate::geom::{Affine, IRect, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Line,
    Grid,
    Radial,
    /// Each copy moved, turned and sized from the one before it.
    Step,
    Scatter,
    /// Along a curve through points, evenly.
    Curve,
}

/// The most points a curve goes through, where it begins aside.
pub const MOST_POINTS: usize = 24;

/// A smooth curve from what is repeated through points, each kept as how far it is from there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    points: [Vec2; MOST_POINTS],
    count: usize,
}

impl Curve {
    pub fn through(points: impl IntoIterator<Item = Vec2>) -> Curve {
        let mut curve = Curve { points: [Vec2::new(0.0, 0.0); MOST_POINTS], count: 0 };
        for (to, p) in curve.points.iter_mut().zip(points.into_iter().filter(|p| p.x.is_finite() && p.y.is_finite())) {
            *to = p;
            curve.count += 1;
        }
        curve
    }

    pub fn points(&self) -> &[Vec2] {
        self.points.get(..self.count).unwrap_or_default()
    }

    /// The curve in short straight lines, from where it begins, and which stretch of it (0 to the
    /// first point) each ends.
    pub fn lines(&self) -> Vec<(Vec2, usize)> {
        const PARTS: usize = 24;
        let begin = Vec2::new(0.0, 0.0);
        let mut out = vec![(begin, 0)];
        let at = |i: i64| -> Vec2 {
            // (past an end, as far on as the stretch before it is long)
            let all = self.count as i64;
            let get = |i: i64| usize::try_from(i - 1).ok().and_then(|i| self.points().get(i)).copied().unwrap_or(begin);
            if i < 0 {
                get(0) * 2.0 - get(1)
            } else if i > all {
                get(all) * 2.0 - get(all - 1)
            } else {
                get(i)
            }
        };
        for s in 0..self.count {
            let i = s as i64;
            let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
            // centripetal: no loops nor cusps between points unevenly apart
            let gap = |p: Vec2, q: Vec2| p.distance(q).sqrt().max(1e-3);
            let (t1, t2, t3) = (gap(a, b), gap(b, c), gap(c, d));
            let m1 = ((b - a) * (1.0 / t1) - (c - a) * (1.0 / (t1 + t2)) + (c - b) * (1.0 / t2)) * t2;
            let m2 = ((c - b) * (1.0 / t2) - (d - b) * (1.0 / (t2 + t3)) + (d - c) * (1.0 / t3)) * t2;
            for k in 1..=PARTS {
                let t = k as f32 / PARTS as f32;
                let (t2, t3) = (t * t, t * t * t);
                let p = b * (2.0 * t3 - 3.0 * t2 + 1.0)
                    + m1 * (t3 - 2.0 * t2 + t)
                    + c * (3.0 * t2 - 2.0 * t3)
                    + m2 * (t3 - t2);
                out.push((p, s));
            }
        }
        out
    }

    /// `count` places evenly along it, from its beginning to its end, each with the way on there
    /// (radians).
    pub fn places(&self, count: u32) -> Vec<(Vec2, f32)> {
        let lines = self.lines();
        let long: f32 = lines.iter().zip(lines.iter().skip(1)).map(|(a, b)| a.0.distance(b.0)).sum();
        let mut out = Vec::with_capacity(count as usize);
        let (mut gone, mut at, mut way) = (0.0f32, 0usize, 0.0f32);
        for i in 0..count {
            let to = long * i as f32 / count.saturating_sub(1).max(1) as f32;
            let place = loop {
                let (Some((a, _)), Some((b, _))) = (lines.get(at), lines.get(at + 1)) else {
                    break lines.last().map_or(Vec2::new(0.0, 0.0), |l| l.0);
                };
                let part = a.distance(*b);
                if part > 1e-6 {
                    way = (b.y - a.y).atan2(b.x - a.x);
                }
                if gone + part >= to && part > 1e-6 {
                    break *a + (*b - *a) * ((to - gone) / part).clamp(0.0, 1.0);
                }
                gone += part;
                at += 1;
            };
            out.push((place, way));
        }
        out
    }
}

/// The most copies there are of anything, itself with them.
pub const MOST: u32 = 400;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Array {
    pub kind: Kind,
    /// How many there are, the first with them; a grid's columns and rows.
    pub count: u32,
    pub columns: u32,
    pub rows: u32,
    /// From one to the next (canvas pixels): a grid's across and down.
    pub step: Vec2,
    /// What a radial array goes round, and how much of the way (1 all of it).
    pub centre: Vec2,
    pub sweep: f32,
    /// Copies turned as they go round.
    pub turns: bool,
    /// Each turned from the one before it (radians), and how big it is beside it.
    pub turn: f32,
    pub size: f32,
    /// How much of the last copy's paint has faded away, 0..1.
    pub fade: f32,
    /// How far copies are scattered either way, how unalike their turns and sizes are (0..1), and
    /// which scattering it is.
    pub spread: Vec2,
    pub unalike: f32,
    pub seed: u32,
    /// What copies along a curve lie along (turned along it, with `turns`).
    pub curve: Curve,
}

/// The effect that shows a layer's paint repeated, by the name layers keep it under.
pub const EFFECT: &str = "effect.array";

impl Array {
    /// The array `filter` keeps, and the middle of what it repeats; none if it is no array.
    pub fn kept(filter: &LayerFilter) -> Option<(Array, Vec2)> {
        if filter.filter != EFFECT {
            return None;
        }
        let v = |key: &str, none: f32| filter.value(key).filter(|v| v.is_finite()).unwrap_or(none);
        let whole = |key: &str, none: f32| v(key, none).round().clamp(0.0, 1.0e6) as u32;
        let kind = match whole("kind", 0.0) {
            1 => Kind::Grid,
            2 => Kind::Radial,
            3 => Kind::Step,
            4 => Kind::Scatter,
            5 => Kind::Curve,
            _ => Kind::Line,
        };
        let array = Array {
            kind,
            count: whole("count", 1.0),
            columns: whole("columns", 1.0),
            rows: whole("rows", 1.0),
            step: Vec2::new(v("step_x", 0.0), v("step_y", 0.0)),
            centre: Vec2::new(v("centre_x", 0.0), v("centre_y", 0.0)),
            sweep: v("sweep", 1.0),
            turns: v("turns", 1.0) >= 0.5,
            turn: v("turn", 0.0),
            size: v("each", 1.0),
            fade: v("fade", 0.0),
            spread: Vec2::new(v("spread_x", 0.0), v("spread_y", 0.0)),
            unalike: v("unalike", 0.0),
            seed: whole("seed", 1.0),
            curve: Curve::through(
                filter.table("curve").unwrap_or_default().as_chunks::<2>().0.iter().map(|&[x, y]| Vec2::new(x, y)),
            ),
        };
        Some((array, Vec2::new(v("at_x", 0.0), v("at_y", 0.0))))
    }

    /// Five in a line, their step to be set.
    pub fn plain() -> Array {
        let none = Vec2::new(0.0, 0.0);
        Array {
            kind: Kind::Line,
            count: 5,
            columns: 3,
            rows: 3,
            step: none,
            centre: none,
            sweep: 1.0,
            turns: true,
            turn: 0.0,
            size: 1.0,
            fade: 0.0,
            spread: none,
            unalike: 0.5,
            seed: 1,
            curve: Curve::through([]),
        }
    }

    /// Keeps it in `filter`, for what has its middle at `middle`.
    pub fn keep(&self, middle: Vec2, filter: &mut LayerFilter) {
        let kind = match self.kind {
            Kind::Line => 0.0,
            Kind::Grid => 1.0,
            Kind::Radial => 2.0,
            Kind::Step => 3.0,
            Kind::Scatter => 4.0,
            Kind::Curve => 5.0,
        };
        let curve: Vec<f32> = self.curve.points().iter().flat_map(|p| [p.x, p.y]).collect();
        filter.set_table("curve", &curve);
        for (key, value) in [
            ("kind", kind),
            ("count", self.count as f32),
            ("columns", self.columns as f32),
            ("rows", self.rows as f32),
            ("step_x", self.step.x),
            ("step_y", self.step.y),
            ("centre_x", self.centre.x),
            ("centre_y", self.centre.y),
            ("sweep", self.sweep),
            ("turns", if self.turns { 1.0 } else { 0.0 }),
            ("turn", self.turn),
            ("each", self.size),
            ("fade", self.fade),
            ("spread_x", self.spread.x),
            ("spread_y", self.spread.y),
            ("unalike", self.unalike),
            ("seed", self.seed as f32),
            ("at_x", middle.x),
            ("at_y", middle.y),
        ] {
            filter.set(key, value);
        }
    }

    /// Set out as it is once the whole canvas is carried by `m`.
    pub fn carried(self, m: Affine) -> Array {
        let along = |v: Vec2| m.apply(v) - m.apply(Vec2::new(0.0, 0.0));
        let spread = |v: Vec2| Vec2::new(m.a.abs() * v.x + m.c.abs() * v.y, m.b.abs() * v.x + m.d.abs() * v.y);
        let mirrored = m.a * m.d - m.b * m.c < 0.0;
        // (a grid runs across and down whichever way the canvas is turned)
        let turned = m.a.abs() + m.d.abs() < m.b.abs() + m.c.abs();
        let (step, columns, rows) = match self.kind {
            Kind::Grid if turned => (along(self.step), self.rows, self.columns),
            _ => (along(self.step), self.columns, self.rows),
        };
        let (sweep, turn) = if mirrored { (-self.sweep, -self.turn) } else { (self.sweep, self.turn) };
        let curve = Curve::through(self.curve.points().iter().map(|p| along(*p)));
        Array {
            curve,
            step,
            columns,
            rows,
            sweep,
            turn,
            centre: m.apply(self.centre),
            spread: spread(self.spread),
            ..self
        }
    }
}

/// 0..1, the same each time for the same numbers.
fn chance(seed: u32, n: u32) -> f32 {
    let mut v = seed.wrapping_mul(0x9E37_79B9) ^ n.wrapping_mul(0x85EB_CA6B).wrapping_add(0x27D4_EB2F);
    v ^= v >> 15;
    v = v.wrapping_mul(0x2C1B_3C6D);
    v ^= v >> 12;
    v = v.wrapping_mul(0x297A_2D39);
    v ^= v >> 15;
    (v >> 8) as f32 / 16_777_216.0
}

impl Array {
    /// Where each copy of what is about `middle` goes, and how much of its paint shows; the first
    /// where it is.
    pub fn copies(&self, middle: Vec2) -> Vec<(Affine, f32)> {
        let count = match self.kind {
            Kind::Grid => self.columns.clamp(1, 60).saturating_mul(self.rows.clamp(1, 60)),
            _ => self.count,
        }
        .clamp(1, MOST);
        let about = |turn: f32, size: f32, to: Vec2| {
            Affine::translate(middle * -1.0)
                .then(Affine::scale(size.clamp(0.01, 100.0)))
                .then(Affine::rotate(turn))
                .then(Affine::translate(to))
        };
        let faded = |i: u32| 1.0 - self.fade.clamp(0.0, 1.0) * i as f32 / count.saturating_sub(1).max(1) as f32;
        let mut out = Vec::with_capacity(count as usize);
        let (mut at, mut turn, mut size) = (middle, 0.0f32, 1.0f32);
        let along = if self.kind == Kind::Curve { self.curve.places(count) } else { Vec::new() };
        let first = along.first().map_or(0.0, |p| p.1);
        for i in 0..count {
            let place = match self.kind {
                _ if i == 0 => Affine::IDENTITY,
                Kind::Curve => {
                    let (to, way) = along.get(i as usize).copied().unwrap_or_default();
                    about(if self.turns { way - first } else { 0.0 }, 1.0, middle + to)
                }
                Kind::Line => Affine::translate(self.step * i as f32),
                Kind::Grid => {
                    let columns = self.columns.clamp(1, 60);
                    let (x, y) = ((i % columns) as f32, (i / columns) as f32);
                    Affine::translate(Vec2::new(self.step.x * x, self.step.y * y))
                }
                Kind::Radial => {
                    // all the way round, the last stops one short of the first
                    let whole = self.sweep.abs() >= 0.999;
                    let parts = if whole { count } else { count - 1 }.max(1);
                    let round = std::f32::consts::TAU * self.sweep.clamp(-1.0, 1.0) * i as f32 / parts as f32;
                    let way = middle - self.centre;
                    let (sin, cos) = round.sin_cos();
                    let to = self.centre + Vec2::new(way.x * cos - way.y * sin, way.x * sin + way.y * cos);
                    about(if self.turns { round } else { 0.0 }, 1.0, to)
                }
                Kind::Step => {
                    // the way on turns and shrinks with the copies: a spiral
                    let (sin, cos) = turn.sin_cos();
                    let on = Vec2::new(self.step.x * cos - self.step.y * sin, self.step.x * sin + self.step.y * cos);
                    at = at + on * size;
                    turn += self.turn;
                    size *= self.size.clamp(0.1, 10.0);
                    about(turn, size, at)
                }
                Kind::Scatter => {
                    let c = |k: u32| chance(self.seed, i * 4 + k) * 2.0 - 1.0;
                    let unalike = self.unalike.clamp(0.0, 1.0);
                    let to = middle + Vec2::new(self.spread.x * c(0), self.spread.y * c(1));
                    about(c(2) * std::f32::consts::PI * unalike, 1.0 + c(3) * 0.7 * unalike, to)
                }
            };
            out.push((place, faded(i)));
        }
        out
    }
}

fn corners(rect: IRect, m: Affine) -> [Vec2; 4] {
    let (x0, y0, x1, y1) = (rect.x0 as f32, rect.y0 as f32, rect.x1 as f32, rect.y1 as f32);
    [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| m.apply(Vec2::new(x, y)))
}

/// What `copies` of what lies in `rect` reach, within `most`.
pub fn reach(rect: IRect, copies: &[(Affine, f32)], most: IRect) -> IRect {
    let n = |v: f32| if v.is_finite() { v.clamp(-1e9, 1e9) as i32 } else { 0 };
    let mut all = IRect::EMPTY;
    for (m, _) in copies {
        let c = corners(rect, *m);
        let (lo, hi) = c.iter().fold((c[0], c[0]), |(lo, hi), p| {
            (Vec2::new(lo.x.min(p.x), lo.y.min(p.y)), Vec2::new(hi.x.max(p.x), hi.y.max(p.y)))
        });
        let there = IRect::new(n(lo.x.floor()), n(lo.y.floor()), n(hi.x.ceil()), n(hi.y.ceil())).intersect(most);
        if !there.is_empty() {
            all = if all.is_empty() { there } else { all.union(there) };
        }
    }
    all
}

/// `copies` of `pixels` (what lies in `rect`, premultiplied RGBA8), each over the ones before it, on
/// `out` (what lies in `region`), on every core. One only moved by whole pixels is its very pixels.
pub fn draw(out: &mut [[u8; 4]], region: IRect, pixels: &[[u8; 4]], rect: IRect, copies: &[(Affine, f32)]) {
    let (w, h) = (rect.width() as i32, rect.height() as i32);
    let across = region.width() as usize;
    let placed: Vec<(Affine, Affine, f32, IRect)> = copies
        .iter()
        .filter_map(|(m, shows)| {
            let there = reach(rect, &[(*m, 1.0)], region);
            let small = |v: f32| (v - v.round()).abs() < 0.02;
            let moved = (m.a - 1.0).abs() + m.b.abs() + m.c.abs() + (m.d - 1.0).abs() < 1e-6;
            let m =
                if moved && small(m.e) && small(m.f) { Affine { e: m.e.round(), f: m.f.round(), ..*m } } else { *m };
            Some((m, m.inverse()?, shows.clamp(0.0, 1.0), there)).filter(|p| !p.3.is_empty())
        })
        .collect();
    let read = |x: i32, y: i32| -> [f32; 4] {
        if x < 0 || y < 0 || x >= w || y >= h {
            return [0.0; 4];
        }
        pixels.get(y as usize * w as usize + x as usize).map_or([0.0; 4], |p| p.map(f32::from))
    };
    crate::selection::by_bands(out, across, |first, rows| {
        for (_, back, shows, there) in &placed {
            // looked at in two by two where it is made much smaller
            let looks: &[(f32, f32)] = if back.a.hypot(back.b) > 1.6 {
                &[(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)]
            } else {
                &[(0.5, 0.5)]
            };
            for (k, row) in rows.chunks_mut(across.max(1)).enumerate() {
                let y = region.y0 + (first + k) as i32;
                if y < there.y0 || y >= there.y1 {
                    continue;
                }
                for x in there.x0..there.x1 {
                    let mut sum = [0.0f32; 4];
                    for (lx, ly) in looks {
                        let p = back.apply(Vec2::new(x as f32 + lx, y as f32 + ly));
                        let (px, py) = (p.x - rect.x0 as f32 - 0.5, p.y - rect.y0 as f32 - 0.5);
                        if px <= -1.0 || py <= -1.0 || px >= w as f32 || py >= h as f32 {
                            continue;
                        }
                        let (ix, iy) = (px.floor(), py.floor());
                        let (fx, fy) = (px - ix, py - iy);
                        let (ix, iy) = (ix as i32, iy as i32);
                        for (dx, dy, share) in [
                            (0, 0, (1.0 - fx) * (1.0 - fy)),
                            (1, 0, fx * (1.0 - fy)),
                            (0, 1, (1.0 - fx) * fy),
                            (1, 1, fx * fy),
                        ] {
                            if share > 0.0 {
                                for (s, v) in sum.iter_mut().zip(read(ix + dx, iy + dy)) {
                                    *s += v * share;
                                }
                            }
                        }
                    }
                    let k = shows / looks.len() as f32;
                    let over = sum.map(|v| v * k);
                    if over[3] <= 0.0 {
                        continue;
                    }
                    let Some(px) = row.get_mut((x - region.x0) as usize) else { continue };
                    let left = 1.0 - over[3] / 255.0;
                    for (c, v) in px.iter_mut().zip(over) {
                        *c = (v + f32::from(*c) * left).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    });
}

/// `out` (what lies in `region` of a canvas `whole`) made what `pixels` (what lies in `rect`) are
/// carried there by `m`: wherever `m` carries some part of the canvas, clear or not.
pub fn replace(out: &mut [[u8; 4]], region: IRect, pixels: &[[u8; 4]], rect: IRect, m: Affine, whole: IRect) {
    let Some(back) = m.inverse() else { return };
    let mut new = vec![[0u8; 4]; out.len()];
    draw(&mut new, region, pixels, rect, &[(m, 1.0)]);
    let across = region.width().max(1) as usize;
    for (k, (px, new)) in out.iter_mut().zip(new).enumerate() {
        let (x, y) = (region.x0 as f32 + (k % across) as f32 + 0.5, region.y0 as f32 + (k / across) as f32 + 0.5);
        let p = back.apply(Vec2::new(x, y));
        if p.x > whole.x0 as f32 && p.y > whole.y0 as f32 && p.x < whole.x1 as f32 && p.y < whole.y1 as f32 {
            *px = new;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn array(kind: Kind) -> Array {
        Array {
            kind,
            count: 4,
            columns: 3,
            rows: 2,
            step: Vec2::new(10.0, 6.0),
            centre: Vec2::new(50.0, 50.0),
            sweep: 1.0,
            turns: true,
            turn: 0.0,
            size: 1.0,
            fade: 0.0,
            spread: Vec2::new(30.0, 20.0),
            unalike: 0.5,
            seed: 1,
            curve: Curve::through([Vec2::new(40.0, 30.0), Vec2::new(90.0, 0.0), Vec2::new(120.0, 60.0)]),
        }
    }

    #[test]
    fn copies_along_a_curve_are_evenly_apart_from_what_they_are_of_to_its_end() {
        let middle = Vec2::new(50.0, 20.0);
        let a = Array { count: 9, ..array(Kind::Curve) };
        let copies = a.copies(middle);
        let at: Vec<Vec2> = copies.iter().map(|(m, _)| m.apply(middle)).collect();
        assert!(at[0].distance(middle) < 0.01 && at[8].distance(Vec2::new(170.0, 80.0)) < 0.01, "{at:?}");
        let gaps: Vec<f32> = at.windows(2).map(|w| w[0].distance(w[1])).collect();
        assert!(gaps.iter().all(|g| (g - gaps[0]).abs() < gaps[0] * 0.2), "{gaps:?}");
        // through its points, and turned along it
        let near = |p: Vec2| a.curve.lines().iter().any(|(l, _)| l.distance(p) < 0.01);
        assert!(a.curve.points().iter().all(|p| near(*p)));
        assert!(copies[4].0.b.abs() > 0.1 && copies[0].0 == Affine::IDENTITY);
        let straight = Array { turns: false, ..a };
        assert!(straight.copies(middle).iter().all(|(m, _)| m.b == 0.0));
        // with no points yet it stays where it is
        let none = Array { curve: Curve::through([]), ..a };
        assert!(none.copies(middle).iter().all(|(m, _)| m.apply(middle).distance(middle) < 0.01));
    }

    /// Kept with a layer and read back, an array is the same; on a canvas flipped, turned or sized, its
    /// copies are where what was painted of them would be.
    #[test]
    fn an_array_is_kept_and_carried_with_its_canvas() {
        let middle = Vec2::new(50.0, 20.0);
        for kind in [Kind::Line, Kind::Grid, Kind::Radial, Kind::Step, Kind::Scatter, Kind::Curve] {
            let a = Array { turn: 0.3, size: 0.9, sweep: 0.6, ..array(kind) };
            let mut filter = LayerFilter::new(EFFECT, []);
            a.keep(middle, &mut filter);
            assert_eq!(Array::kept(&filter), Some((a, middle)), "{kind:?}");
            let flip = Affine { a: -1.0, b: 0.0, c: 0.0, d: 1.0, e: 200.0, f: 0.0 };
            let turn = Affine { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 200.0, f: 0.0 };
            for m in [flip, turn, Affine::scale(2.0)] {
                let mut there: Vec<Vec2> =
                    a.carried(m).copies(m.apply(middle)).iter().map(|(c, _)| c.apply(m.apply(middle))).collect();
                for (c, _) in a.copies(middle) {
                    let to = m.apply(c.apply(middle));
                    // (a scattering turned is another one: it is only as wide)
                    if kind != Kind::Scatter {
                        let near = there.iter().position(|p| p.distance(to) < 0.05);
                        there.remove(near.unwrap_or_else(|| panic!("{kind:?} {m:?}: none at {to:?} of {there:?}")));
                    }
                }
            }
        }
    }

    #[test]
    fn each_kind_puts_its_copies_where_it_should() {
        let middle = Vec2::new(50.0, 20.0);
        let at = |a: &Array| -> Vec<Vec2> { a.copies(middle).iter().map(|(m, _)| m.apply(middle)).collect() };
        let near = |a: Vec2, x: f32, y: f32| assert!(a.distance(Vec2::new(x, y)) < 0.01, "{a:?} {x} {y}");
        let line = at(&array(Kind::Line));
        near(line[3], 80.0, 38.0);
        let grid = at(&array(Kind::Grid));
        assert_eq!(grid.len(), 6);
        near(grid[2], 70.0, 20.0);
        near(grid[5], 70.0, 26.0);
        let round = at(&array(Kind::Radial));
        near(round[1], 80.0, 50.0);
        near(round[2], 50.0, 80.0);
        let half = at(&Array { sweep: 0.5, ..array(Kind::Radial) });
        near(half[3], 50.0, 80.0);
        // a step with a quarter turn comes round to where it began
        let spiral =
            Array { count: 5, turn: std::f32::consts::FRAC_PI_2, step: Vec2::new(10.0, 0.0), ..array(Kind::Step) };
        near(at(&spiral)[4], 50.0, 20.0);
        let scatter = at(&array(Kind::Scatter));
        assert!(scatter.iter().all(|p| (p.x - 50.0).abs() <= 30.0 && (p.y - 20.0).abs() <= 20.0));
        assert_eq!(scatter, at(&array(Kind::Scatter)), "the same each time");
        for kind in [Kind::Line, Kind::Grid, Kind::Radial, Kind::Step, Kind::Scatter] {
            near(at(&array(kind))[0], 50.0, 20.0);
        }
    }

    #[test]
    fn a_copy_moved_by_whole_pixels_is_the_same_pixels_and_a_turned_one_keeps_its_paint() {
        let rect = IRect::new(4, 4, 12, 12);
        let pixels: Vec<[u8; 4]> = (0..64u8).map(|i| [i, 0, 0, 255]).collect();
        let region = IRect::new(0, 0, 64, 64);
        let mut out = vec![[0u8; 4]; 64 * 64];
        let step = Array { step: Vec2::new(20.0, 0.0), count: 3, ..array(Kind::Line) };
        draw(&mut out, region, &pixels, rect, &step.copies(Vec2::new(8.0, 8.0)));
        for i in 0..3 {
            assert_eq!(out[5 * 64 + 5 + 20 * i], pixels[9]);
        }
        assert_eq!(out[5 * 64 + 13], [0; 4]);
        let mut out = vec![[0u8; 4]; 64 * 64];
        let turned = Affine::translate(Vec2::new(-8.0, -8.0))
            .then(Affine::rotate(0.5))
            .then(Affine::translate(Vec2::new(32.0, 32.0)));
        draw(&mut out, region, &pixels, rect, &[(turned, 0.5)]);
        let paint: f32 = out.iter().map(|p| f32::from(p[3])).sum::<f32>() / 255.0;
        assert!((paint - 32.0).abs() < 1.0, "{paint}");
    }
}
