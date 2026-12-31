//! A drawn line as it is edited by its points: a chain of cubics through its anchors, and what the pen
//! did along it, which stays with the stretch of the line it was done on. The line is changed by its
//! anchors alone, so that however it is bent, stretched or shortened it is as thick as it was drawn.

use crate::geom::Vec2;
use crate::input::Sample;

/// A turn sharper than this is a corner (the cosine between the ways in and out of it).
const CORNER: f32 = 0.45;
/// A line's samples are laid about this far apart (canvas pixels), and no more of them than this.
const STEP: f32 = 2.0;
const MOST: f32 = 20_000.0;
/// The places a cubic is looked at to say how long it is.
const LOOKS: usize = 24;

/// The pen at a place along the line: `at` counts stretches, and how far along one by its length.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pen {
    at: f32,
    pressure: f32,
    tilt: f32,
    azimuth: f32,
    roll: f32,
    time_ms: f64,
}

/// A line: `nodes` are its anchors with the controls between them (anchor, control, control, anchor...).
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    nodes: Vec<Vec2>,
    /// Which anchors are corners: their controls go each their own way.
    corners: Vec<bool>,
    pens: Vec<Pen>,
    weight: Weight,
}

/// Whether a line is as thick as the pen pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Weight {
    #[default]
    Pressed,
    /// Its brush is as thick however the pen presses.
    Even,
    /// It was even until it was made thinner or thicker at a point: its brush is to follow the pen.
    Given,
}

fn cubic([a, b, c, d]: [Vec2; 4], t: f32) -> Vec2 {
    let s = 1.0 - t;
    a * (s * s * s) + b * (3.0 * s * s * t) + c * (3.0 * s * t * t) + d * (t * t * t)
}

/// How far along a cubic each of [`LOOKS`] even places of its own is.
fn lengths(c: [Vec2; 4]) -> Vec<f32> {
    let (mut gone, mut last) = (0.0, c[0]);
    (0..=LOOKS)
        .map(|k| {
            let p = cubic(c, k as f32 / LOOKS as f32);
            gone += p.distance(last);
            last = p;
            gone
        })
        .collect()
}

/// The place of a cubic (0..1, its own) `share` of its length along it.
fn at_share(lengths: &[f32], share: f32) -> f32 {
    let whole = lengths.last().copied().unwrap_or(0.0);
    let want = whole * share.clamp(0.0, 1.0);
    let k = lengths.partition_point(|l| *l < want).clamp(1, LOOKS);
    let (Some(a), Some(b)) = (lengths.get(k - 1), lengths.get(k)) else { return share };
    let part = if b > a { (want - a) / (b - a) } else { 0.0 };
    ((k - 1) as f32 + part.clamp(0.0, 1.0)) / LOOKS as f32
}

/// The share of its length at a cubic's own place `t`.
fn share_at(lengths: &[f32], t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0) * LOOKS as f32;
    let k = (x as usize).min(LOOKS - 1);
    let (Some(a), Some(b), Some(whole)) = (lengths.get(k), lengths.get(k + 1), lengths.last()) else { return t };
    if *whole > 0.0 { (a + (b - a) * (x - k as f32)) / whole } else { t }
}

/// The cubic nearest `points` that begins going `out` and ends coming `back`, each point `u` along it.
fn fitted(points: &[Vec2], u: &[f32], out: Vec2, back: Vec2) -> Option<[Vec2; 4]> {
    let (&a, &d) = (points.first()?, points.last()?);
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0f64, 0.0, 0.0, 0.0, 0.0);
    for (p, &t) in points.iter().zip(u) {
        let s = 1.0 - t;
        let (b1, b2) = (3.0 * s * s * t, 3.0 * s * t * t);
        let (v1, v2) = (out * b1, back * b2);
        let rest = *p - (a * (s * s * s + b1) + d * (t * t * t + b2));
        c00 += f64::from(v1.dot(v1));
        c01 += f64::from(v1.dot(v2));
        c11 += f64::from(v2.dot(v2));
        x0 += f64::from(v1.dot(rest));
        x1 += f64::from(v2.dot(rest));
    }
    let chord = a.distance(d);
    let det = c00 * c11 - c01 * c01;
    let (mut l, mut r) = if det.abs() > 1e-9 {
        (((x0 * c11 - x1 * c01) / det) as f32, ((c00 * x1 - c01 * x0) / det) as f32)
    } else {
        (0.0, 0.0)
    };
    // (none that turns back on itself, or is thrown far out)
    let (least, most) = (chord * 0.02, chord.max(1.0) * 3.0);
    if !(l > least && l < most && r > least && r < most) {
        (l, r) = (chord / 3.0, chord / 3.0);
    }
    Some([a, a + out * l, d + back * r, d])
}

/// Fits cubics to `points` within `tolerance`, onto `nodes` (which end where these begin), `cuts` saying
/// which point each ends at, counted on from `from`.
fn fit(
    points: &[Vec2],
    (out, back): (Vec2, Vec2),
    tolerance: f32,
    from: usize,
    nodes: &mut Vec<Vec2>,
    cuts: &mut Vec<usize>,
) {
    let (Some(&a), Some(&d)) = (points.first(), points.last()) else { return };
    let last = points.len() - 1;
    let straight = [a, a.lerp(d, 1.0 / 3.0), a.lerp(d, 2.0 / 3.0), d];
    let mut best = straight;
    let mut worst = (0usize, 0.0f32);
    if last > 1 {
        let mut u = Vec::with_capacity(points.len());
        let mut gone = 0.0;
        let mut before = a;
        for p in points {
            gone += p.distance(before);
            before = *p;
            u.push(gone);
        }
        u.iter_mut().for_each(|v| *v /= gone.max(1e-6));
        for _ in 0..5 {
            let Some(c) = fitted(points, &u, out, back) else { break };
            best = c;
            worst = (0, 0.0);
            for (i, (p, t)) in points.iter().zip(&mut u).enumerate() {
                // nearer to the point: one of Newton's steps
                let s = 1.0 - *t;
                let q = cubic(c, *t) - *p;
                let d1 = ((c[1] - c[0]) * (s * s) + (c[2] - c[1]) * (2.0 * s * *t) + (c[3] - c[2]) * (*t * *t)) * 3.0;
                let d2 = ((c[2] - c[1] * 2.0 + c[0]) * s + (c[3] - c[2] * 2.0 + c[1]) * *t) * 6.0;
                let slope = d1.dot(d1) + q.dot(d2);
                if q.length() > worst.1 {
                    worst = (i, q.length());
                }
                if slope.abs() > 1e-9 {
                    *t = (*t - q.dot(d1) / slope).clamp(0.0, 1.0);
                }
            }
            if worst.1 <= tolerance {
                break;
            }
        }
    }
    if worst.1 <= tolerance || last < 4 {
        nodes.extend([best[1], best[2], best[3]]);
        cuts.push(from + last);
        return;
    }
    let at = worst.0.clamp(2, last - 2);
    let near = |i: usize| points.get(i.min(last)).copied().unwrap_or(d);
    let way = (near(at + 2) - near(at - 2)).normalized_or((d - a).normalized_or(Vec2::new(1.0, 0.0)));
    fit(points.get(..=at).unwrap_or_default(), (out, way * -1.0), tolerance, from, nodes, cuts);
    fit(points.get(at..).unwrap_or_default(), (way, back), tolerance, from + at, nodes, cuts);
}

/// How far along the line each of `points` is.
fn gone(points: &[Vec2]) -> Vec<f32> {
    let (mut sum, mut last) = (0.0, points.first().copied().unwrap_or(Vec2::ZERO));
    points
        .iter()
        .map(|p| {
            sum += p.distance(last);
            last = *p;
            sum
        })
        .collect()
}

/// The corners of `points`, looking `reach` either way along them.
fn corners(points: &[Vec2], gone: &[f32], reach: f32) -> Vec<usize> {
    let near = |to: f32| points.get(gone.partition_point(|g| *g < to).min(points.len().saturating_sub(1))).copied();
    let whole = gone.last().copied().unwrap_or(0.0);
    let mut found: Vec<(usize, f32)> = Vec::new();
    for (i, (p, &g)) in points.iter().zip(gone).enumerate() {
        if g < reach || whole - g < reach {
            continue;
        }
        let (Some(a), Some(b)) = (near(g - reach), near(g + reach)) else { continue };
        let bend = (*p - a).normalized_or(Vec2::ZERO).dot((b - *p).normalized_or(Vec2::ZERO));
        if bend > CORNER {
            continue;
        }
        match found.last_mut() {
            Some((at, least)) if gone.get(*at).is_some_and(|x| g - x < reach * 2.0) => {
                if bend < *least {
                    (*at, *least) = (i, bend);
                }
            }
            _ => found.push((i, bend)),
        }
    }
    found.into_iter().map(|f| f.0).collect()
}

impl Line {
    /// The line `samples` were drawn along, as few anchors on it as keep within `tolerance` of it (canvas
    /// pixels); none for a dot.
    pub fn of(samples: &[Sample], tolerance: f32) -> Option<Line> {
        let tolerance = tolerance.max(0.1);
        let mut kept: Vec<Sample> = Vec::with_capacity(samples.len());
        for s in samples.iter().filter(|s| s.pos.is_finite()) {
            if kept.last().is_none_or(|k| k.pos.distance(s.pos) > 0.05) {
                kept.push(*s);
            }
        }
        let points: Vec<Vec2> = kept.iter().map(|s| s.pos).collect();
        let gone = gone(&points);
        if points.len() < 2 || gone.last().is_none_or(|g| *g < 1.0) {
            return None;
        }
        let corners_at = corners(&points, &gone, (tolerance * 5.0).max(5.0));
        let mut nodes = vec![*points.first()?];
        let mut cuts = vec![0usize];
        let mut sharp = vec![false];
        let mut from = 0;
        for to in corners_at.iter().copied().chain([points.len() - 1]) {
            let piece = points.get(from..=to)?;
            // the way it sets out and comes in: over a few pixels, a hand's first and last waver
            let reach = (tolerance * 3.0).max(3.0);
            let (start, end) = (*piece.first()?, *piece.last()?);
            let ahead = piece.iter().find(|p| p.distance(start) >= reach).copied().unwrap_or(end);
            let behind = piece.iter().rev().find(|p| p.distance(end) >= reach).copied().unwrap_or(start);
            let ways = ((ahead - start).normalized_or(Vec2::ZERO), (behind - end).normalized_or(Vec2::ZERO));
            fit(piece, ways, tolerance, from, &mut nodes, &mut cuts);
            sharp.resize(cuts.len(), false);
            if let Some(last) = sharp.last_mut() {
                *last = to + 1 < points.len();
            }
            from = to;
        }
        // where along its stretch each sample is
        let mut pens = Vec::with_capacity(kept.len());
        let mut k = 0;
        for (i, (s, g)) in kept.iter().zip(&gone).enumerate() {
            while cuts.get(k + 1).is_some_and(|c| *c < i) {
                k += 1;
            }
            let (a, b) = (gone.get(*cuts.get(k)?)?, gone.get(*cuts.get(k + 1)?)?);
            pens.push(Pen {
                at: k as f32 + ((g - a) / (b - a).max(1e-6)).clamp(0.0, 1.0),
                pressure: s.pressure,
                tilt: s.tilt,
                azimuth: s.azimuth,
                roll: s.roll,
                time_ms: s.time_ms,
            });
        }
        Some(Line { nodes, corners: sharp, pens, weight: Weight::Pressed })
    }

    /// The line as it was kept: `nodes` as [`Line::nodes`] gave them, `samples` as [`Line::samples`].
    pub fn kept(nodes: Vec<Vec2>, samples: &[Sample]) -> Option<Line> {
        if nodes.len() < 4 || !(nodes.len() - 1).is_multiple_of(3) || nodes.iter().any(|p| !p.is_finite()) {
            return None;
        }
        let mut line =
            Line { corners: vec![false; (nodes.len() - 1) / 3 + 1], nodes, pens: Vec::new(), weight: Weight::Pressed };
        for i in 1..line.anchors().saturating_sub(1) {
            let (back, here, ahead) = (line.node(i * 3 - 1), line.node(i * 3), line.node(i * 3 + 1));
            let (a, b) = ((here - back).normalized_or(Vec2::ZERO), (ahead - here).normalized_or(Vec2::ZERO));
            if let Some(c) = line.corners.get_mut(i) {
                *c = a.dot(b) < 0.985;
            }
        }
        let points: Vec<Vec2> = samples.iter().map(|s| s.pos).collect();
        let gone = gone(&points);
        let whole = gone.last().copied().unwrap_or(0.0).max(1e-6);
        let each: Vec<f32> =
            (0..line.stretches()).map(|k| lengths(line.stretch(k)).last().copied().unwrap_or(0.0)).collect();
        let long: f32 = each.iter().sum();
        let (mut k, mut before) = (0usize, 0.0f32);
        for (s, g) in samples.iter().zip(&gone) {
            let way = g / whole * long;
            while k + 1 < each.len() && way > before + each.get(k).copied().unwrap_or(0.0) {
                before += each.get(k).copied().unwrap_or(0.0);
                k += 1;
            }
            let at = k as f32 + ((way - before) / each.get(k).copied().unwrap_or(1.0).max(1e-6)).clamp(0.0, 1.0);
            let (pressure, time_ms) = (s.pressure, s.time_ms);
            line.pens.push(Pen { at, pressure, tilt: s.tilt, azimuth: s.azimuth, roll: s.roll, time_ms });
        }
        Some(line)
    }

    /// Its anchors with the controls between them.
    pub fn nodes(&self) -> &[Vec2] {
        &self.nodes
    }

    pub fn anchors(&self) -> usize {
        self.corners.len()
    }

    fn stretches(&self) -> usize {
        self.anchors().saturating_sub(1)
    }

    fn node(&self, i: usize) -> Vec2 {
        self.nodes.get(i).copied().unwrap_or(Vec2::ZERO)
    }

    pub fn anchor(&self, i: usize) -> Vec2 {
        self.node(i * 3)
    }

    pub fn is_corner(&self, i: usize) -> bool {
        self.corners.get(i).copied().unwrap_or(false)
    }

    /// Anchor `i`'s controls: the one before it and the one after, where it has them.
    pub fn controls(&self, i: usize) -> [Option<Vec2>; 2] {
        let at = i * 3;
        [at.checked_sub(1).and_then(|k| self.nodes.get(k)).copied(), self.nodes.get(at + 1).copied()]
    }

    /// Whether it comes back round to where it began.
    pub fn is_closed(&self) -> bool {
        self.anchors() > 2 && self.nodes.first() == self.nodes.last()
    }

    fn stretch(&self, k: usize) -> [Vec2; 4] {
        [0, 1, 2, 3].map(|i| self.node(k * 3 + i))
    }

    /// The line as points close together, each with the stretch it is on and its place there (the
    /// cubic's own, 0..1).
    pub fn path(&self) -> Vec<(Vec2, usize, f32)> {
        let mut out = Vec::new();
        for k in 0..self.stretches() {
            let c = self.stretch(k);
            let rough = c[0].distance(c[1]) + c[1].distance(c[2]) + c[2].distance(c[3]);
            let n = ((rough / 6.0).ceil() as usize).clamp(4, 64);
            for i in usize::from(k > 0)..=n {
                let t = i as f32 / n as f32;
                out.push((cubic(c, t), k, t));
            }
        }
        out
    }

    /// The nearest place of the line to `p`: how far off, the stretch, and its place there.
    pub fn nearest(&self, p: Vec2) -> Option<(f32, usize, f32)> {
        let path = self.path();
        let mut best: Option<(f32, usize, f32)> = None;
        for w in path.windows(2) {
            let [(a, ka, ta), (b, k, t)] = w else { continue };
            let from = if ka == k { *ta } else { 0.0 };
            let along = *b - *a;
            let s = ((p - *a).dot(along) / along.dot(along).max(1e-9)).clamp(0.0, 1.0);
            let far = p.distance(*a + along * s);
            if best.is_none_or(|b| far < b.0) {
                best = Some((far, *k, from + (t - from) * s));
            }
        }
        best
    }

    fn pen_at(&self, at: f32, from: &mut usize) -> Option<Pen> {
        while self.pens.get(*from + 1).is_some_and(|p| p.at < at) {
            *from += 1;
        }
        let a = *self.pens.get(*from)?;
        let Some(b) = self.pens.get(*from + 1) else { return Some(a) };
        let k = ((at - a.at) / (b.at - a.at).max(1e-9)).clamp(0.0, 1.0);
        let mix = |x: f32, y: f32| x + (y - x) * k;
        // (an angle goes the short way round)
        let turn = |x: f32, y: f32| {
            let full = std::f32::consts::TAU;
            x + ((y - x + full * 1.5).rem_euclid(full) - full / 2.0) * k
        };
        Some(Pen {
            at,
            pressure: mix(a.pressure, b.pressure),
            tilt: mix(a.tilt, b.tilt),
            azimuth: turn(a.azimuth, b.azimuth),
            roll: turn(a.roll, b.roll),
            time_ms: a.time_ms + (b.time_ms - a.time_ms) * f64::from(k),
        })
    }

    /// What it is laid along: samples close together, each with what the pen did there.
    pub fn samples(&self) -> Vec<Sample> {
        let all: Vec<Vec<f32>> = (0..self.stretches()).map(|k| lengths(self.stretch(k))).collect();
        let whole: f32 = all.iter().filter_map(|l| l.last()).sum();
        let step = STEP.max(whole / MOST);
        let mut out = Vec::new();
        let mut from = 0;
        for (k, lengths) in all.iter().enumerate() {
            let long = lengths.last().copied().unwrap_or(0.0);
            let n = ((long / step).ceil() as usize).max(1);
            for i in usize::from(k > 0)..=n {
                let share = i as f32 / n as f32;
                let Some(pen) = self.pen_at(k as f32 + share, &mut from) else { continue };
                out.push(Sample {
                    pos: cubic(self.stretch(k), at_share(lengths, share)),
                    pressure: pen.pressure.clamp(0.0, 1.0),
                    tilt: pen.tilt,
                    azimuth: pen.azimuth,
                    roll: pen.roll,
                    time_ms: pen.time_ms,
                });
            }
        }
        out
    }

    fn put(&mut self, i: usize, to: Vec2) {
        if let Some(p) = self.nodes.get_mut(i).filter(|_| to.is_finite()) {
            *p = to;
        }
    }

    /// Anchor `i` brought to `to`, its controls with it (and a closed line's other end).
    pub fn move_anchor(&mut self, i: usize, to: Vec2) {
        let by = to - self.anchor(i);
        let last = self.anchors().saturating_sub(1);
        let ends = self.is_closed() && (i == 0 || i == last);
        for i in if ends { vec![0, last] } else { vec![i] } {
            for k in [(i * 3).checked_sub(1), Some(i * 3), Some(i * 3 + 1)].into_iter().flatten() {
                self.put(k, self.node(k) + by);
            }
        }
    }

    /// The control after (`ahead`) or before anchor `i` brought to `to`; the other turned to stay in line
    /// with it, as long as it was, but at a corner.
    pub fn move_control(&mut self, i: usize, ahead: bool, to: Vec2) {
        let at = i * 3;
        let (Some(one), other) = (
            if ahead { Some(at + 1) } else { at.checked_sub(1) },
            if ahead { at.checked_sub(1) } else { Some(at + 1) },
        ) else {
            return;
        };
        if one >= self.nodes.len() {
            return;
        }
        self.put(one, to);
        self.straighten_through(i, one, other);
    }

    /// The control `other` of anchor `i` in line with `one` through it, where it is no corner.
    fn straighten_through(&mut self, i: usize, one: usize, other: Option<usize>) {
        let Some(other) = other.filter(|o| *o < self.nodes.len() && !self.is_corner(i)) else { return };
        let here = self.anchor(i);
        let way = (here - self.node(one)).normalized_or(Vec2::ZERO);
        if way != Vec2::ZERO {
            self.put(other, here + way * self.node(other).distance(here));
        }
    }

    /// Stretch `k` pushed by `by` where it was `t` along: it bends, its anchors staying.
    pub fn bend(&mut self, k: usize, t: f32, by: Vec2) {
        let t = t.clamp(0.12, 0.88);
        let s = 1.0 - t;
        let (a, b) = (k * 3 + 1, k * 3 + 2);
        self.put(a, self.node(a) + by * (s / (3.0 * s * s * t)));
        self.put(b, self.node(b) + by * (t / (3.0 * s * t * t)));
        self.straighten_through(k, a, a.checked_sub(2));
        self.straighten_through(k + 1, b, Some(b + 2));
    }

    /// An anchor more, on stretch `k` at `t` along it, the line as it was; which it is.
    pub fn add_anchor(&mut self, k: usize, t: f32) -> Option<usize> {
        if k >= self.stretches() {
            return None;
        }
        let t = t.clamp(0.02, 0.98);
        let c = self.stretch(k);
        let share = share_at(&lengths(c), t).clamp(1e-3, 1.0 - 1e-3);
        let [ab, bc, cd] = [c[0].lerp(c[1], t), c[1].lerp(c[2], t), c[2].lerp(c[3], t)];
        let (abc, bcd) = (ab.lerp(bc, t), bc.lerp(cd, t));
        self.nodes.splice(k * 3 + 1..k * 3 + 3, [ab, abc, abc.lerp(bcd, t), bcd, cd]);
        self.corners.insert(k + 1, false);
        let from = k as f32;
        for p in &mut self.pens {
            if p.at >= from + 1.0 {
                p.at += 1.0;
            } else if p.at > from {
                let f = p.at - from;
                p.at = if f < share { from + f / share } else { from + 1.0 + (f - share) / (1.0 - share) };
            }
        }
        Some(k + 1)
    }

    /// Anchor `i` taken off: the line goes on from the one before it to the one after as near where it went
    /// as one stretch can, or ends there. False where it has only two.
    pub fn remove_anchor(&mut self, i: usize) -> bool {
        let n = self.anchors();
        if n <= 2 || i >= n {
            return false;
        }
        if i == 0 || i + 1 == n {
            // an end: the line is shorter
            let (nodes, keeps) = if i == 0 {
                (0..3, 1.0..f32::MAX)
            } else {
                (self.nodes.len() - 3..self.nodes.len(), 0.0..n as f32 - 2.0)
            };
            self.nodes.drain(nodes);
            self.corners.remove(i);
            self.pens.retain(|p| keeps.contains(&p.at));
            if i == 0 {
                self.pens.iter_mut().for_each(|p| p.at -= 1.0);
            }
            return true;
        }
        let (a, b) = (self.stretch(i - 1), self.stretch(i));
        let (la, lb) = (lengths(a), lengths(b));
        let (x, y) = (la.last().copied().unwrap_or(0.0), lb.last().copied().unwrap_or(0.0));
        let part = x / (x + y).max(1e-6);
        let looks = (0..=LOOKS).map(|k| k as f32 / LOOKS as f32);
        let points: Vec<Vec2> =
            looks.clone().map(|t| cubic(a, t)).chain(looks.clone().skip(1).map(|t| cubic(b, t))).collect();
        let u: Vec<f32> =
            la.iter().copied().chain(lb.iter().skip(1).map(|l| l + x)).map(|l| l / (x + y).max(1e-6)).collect();
        let out = (a[1] - a[0]).normalized_or((b[3] - a[0]).normalized_or(Vec2::ZERO));
        let back = (b[2] - b[3]).normalized_or((a[0] - b[3]).normalized_or(Vec2::ZERO));
        let Some(c) = fitted(&points, &u, out, back) else { return false };
        self.nodes.splice(i * 3 - 2..i * 3 + 3, [c[1], c[2]]);
        self.corners.remove(i);
        let from = i as f32 - 1.0;
        for p in &mut self.pens {
            if p.at >= from + 2.0 {
                p.at -= 1.0;
            } else if p.at > from + 1.0 {
                p.at = from + part + (p.at - from - 1.0) * (1.0 - part);
            } else if p.at > from {
                p.at = from + (p.at - from) * part;
            }
        }
        true
    }

    /// Anchor `i` a corner (its controls along the straight ways to those beside it), or smooth again.
    pub fn set_corner(&mut self, i: usize, corner: bool) {
        if i == 0 || i + 1 >= self.anchors() {
            return;
        }
        let (before, here, after) = (self.anchor(i - 1), self.anchor(i), self.anchor(i + 1));
        let (back, ahead) = if corner {
            (here.lerp(before, 1.0 / 3.0), here.lerp(after, 1.0 / 3.0))
        } else {
            let way = (after - before).normalized_or(Vec2::ZERO);
            (here - way * (here.distance(before) / 3.0), here + way * (here.distance(after) / 3.0))
        };
        self.put(i * 3 - 1, back);
        self.put(i * 3 + 1, ahead);
        if let Some(c) = self.corners.get_mut(i) {
            *c = corner;
        }
    }

    /// Stretch `k` straight between its anchors.
    pub fn straighten(&mut self, k: usize) {
        let [a, .., d] = self.stretch(k);
        self.put(k * 3 + 1, a.lerp(d, 1.0 / 3.0));
        self.put(k * 3 + 2, a.lerp(d, 2.0 / 3.0));
        for i in [k, k + 1] {
            if i > 0
                && i + 1 < self.anchors()
                && let Some(c) = self.corners.get_mut(i)
            {
                *c = true;
            }
        }
    }

    /// Anchors enough within `radius` of `at` for the line to be pulled there: none of its stretches there
    /// longer than half of that.
    pub fn ready_to_pull(&mut self, at: Vec2, radius: f32) {
        let most = (radius * 0.45).max(4.0);
        let mut k = 0;
        while k < self.stretches() && self.anchors() < 600 {
            let c = self.stretch(k);
            let long = lengths(c).last().copied().unwrap_or(0.0);
            let near = (0..=LOOKS).any(|i| cubic(c, i as f32 / LOOKS as f32).distance(at) < radius);
            if near && long > most {
                _ = self.add_anchor(k, at_share(&lengths(c), 0.5));
            } else {
                k += 1;
            }
        }
    }

    /// The line with what is within `radius` of `at` pulled by `by`: all the way at `at`, less and less out
    /// from it.
    pub fn pulled(&self, at: Vec2, radius: f32, by: Vec2) -> Line {
        let moved = |p: Vec2| {
            let far = (p.distance(at) / radius.max(1e-3)).min(1.0);
            let k = 1.0 - far * far;
            p + by * (k * k)
        };
        let mut line = self.clone();
        line.nodes.iter_mut().for_each(|p| *p = moved(*p));
        // (what was smooth stays so)
        for i in 1..line.anchors().saturating_sub(1) {
            line.straighten_through(i, i * 3 + 1, Some(i * 3 - 1));
        }
        line
    }

    /// The line turned by `turn` (radians) and `size` times as big about `about`, then moved by `by`: as
    /// thick as it was.
    pub fn placed(&self, about: Vec2, size: f32, turn: f32, by: Vec2) -> Line {
        let (sin, cos) = turn.sin_cos();
        let mut line = self.clone();
        for p in &mut line.nodes {
            let d = (*p - about) * size;
            *p = about + Vec2::new(d.x * cos - d.y * sin, d.x * sin + d.y * cos) + by;
        }
        line.pens.iter_mut().for_each(|p| p.azimuth += turn);
        line
    }

    /// The line drawn with fewer anchors and less waver: within `tolerance` of where it was.
    pub fn smoothed(&self, tolerance: f32) -> Option<Line> {
        // each point the mean of those about it, more of them the smoother it is to be
        let samples = self.samples();
        let reach = ((tolerance * 7.0 / STEP) as usize).clamp(1, 200);
        let sharp: Vec<Vec2> = (0..self.anchors()).filter(|i| self.is_corner(*i)).map(|i| self.anchor(i)).collect();
        let last = samples.len().saturating_sub(1);
        let mean = |i: usize| {
            // (as many either side: the ends, and corners, stay where they are)
            let here = samples.get(i).map_or(Vec2::ZERO, |s| s.pos);
            let room = sharp.iter().map(|c| (c.distance(here) / STEP) as usize).min().unwrap_or(usize::MAX);
            let r = reach.min(i).min(last - i).min(room);
            let of = samples.get(i - r..=i + r).unwrap_or_default();
            of.iter().fold(Vec2::ZERO, |sum, s| sum + s.pos) * (1.0 / of.len().max(1) as f32)
        };
        let even: Vec<Sample> = samples.iter().enumerate().map(|(i, s)| Sample { pos: mean(i), ..*s }).collect();
        Some(Line { weight: self.weight, ..Line::of(&even, tolerance)? })
    }

    /// The line in two at anchor `i`; none at an end.
    pub fn split(&self, i: usize) -> Option<(Line, Line)> {
        if i == 0 || i + 1 >= self.anchors() {
            return None;
        }
        let at = i as f32;
        let here = self.pen_at(at, &mut 0)?;
        let mut first: Vec<Pen> = self.pens.iter().filter(|p| p.at < at).copied().collect();
        first.push(here);
        let mut second = vec![Pen { at: 0.0, ..here }];
        second.extend(self.pens.iter().filter(|p| p.at > at).map(|p| Pen { at: p.at - at, ..*p }));
        let nodes = (self.nodes.get(..=i * 3)?.to_vec(), self.nodes.get(i * 3..)?.to_vec());
        let corners = (self.corners.get(..=i)?.to_vec(), self.corners.get(i..)?.to_vec());
        let mut lines = (
            Line { nodes: nodes.0, corners: corners.0, pens: first, weight: self.weight },
            Line { nodes: nodes.1, corners: corners.1, pens: second, weight: self.weight },
        );
        for c in [lines.0.corners.last_mut(), lines.1.corners.first_mut()].into_iter().flatten() {
            *c = false;
        }
        Some(lines)
    }

    /// Its brush doesn't follow how hard the pen presses.
    pub fn set_even(&mut self) {
        self.weight = Weight::Even;
    }

    /// The pen pressed all the way, all along it: a pointer that reports none.
    pub fn press_fully(&mut self) {
        self.pens.iter_mut().for_each(|p| p.pressure = 1.0);
    }

    pub fn weight(&self) -> Weight {
        self.weight
    }

    /// How hard the pen pressed at anchor `i`, 0..1.
    pub fn pressure(&self, i: usize) -> f32 {
        if self.weight == Weight::Even {
            return 1.0;
        }
        self.pen_at(i as f32, &mut 0).map_or(1.0, |p| p.pressure)
    }

    /// The pen as hard as `pressure` at anchor `i`, and in between towards the anchors beside it.
    pub fn set_pressure(&mut self, i: usize, pressure: f32) {
        if self.weight == Weight::Even {
            self.press_fully();
            self.weight = Weight::Given;
        }
        let at = i as f32;
        let by = pressure.clamp(0.0, 1.0) - self.pressure(i);
        // (pens enough about it to hold the change, however few it was drawn with)
        let mut more = Vec::new();
        for k in -8..=8 {
            let place = at + k as f32 / 8.0;
            if (0.0..=self.stretches() as f32).contains(&place) {
                more.extend(self.pen_at(place, &mut 0));
            }
        }
        self.pens.extend(more);
        self.pens.sort_by(|a, b| a.at.total_cmp(&b.at));
        self.pens.dedup_by(|a, b| (a.at - b.at).abs() < 1e-5);
        for p in &mut self.pens {
            let k = (1.0 - (p.at - at).abs()).max(0.0);
            let k = k * k * (3.0 - 2.0 * k);
            p.pressure = (p.pressure + by * k).clamp(0.0, 1.0);
        }
    }

    /// The line back round to where it began: by its last anchor on its first where they are as near as
    /// `near`, by a stretch between them where they aren't.
    pub fn close(&mut self, near: f32) {
        let last = self.anchors().saturating_sub(1);
        let (start, end) = (self.anchor(0), self.anchor(last));
        if last < 2 || start == end {
            return;
        }
        if start.distance(end) <= near {
            self.move_anchor(last, start);
        } else {
            self.reach_to(start);
        }
        let end = self.nodes.len().saturating_sub(1);
        self.put(end, start);
    }

    /// A stretch more from its end to `to`, going on the way it went; its new anchor.
    pub fn reach_to(&mut self, to: Vec2) -> usize {
        let last = self.anchors().saturating_sub(1);
        let end = self.anchor(last);
        let far = end.distance(to) / 3.0;
        let way = (end - self.node(last * 3 - 1)).normalized_or((to - end).normalized_or(Vec2::ZERO));
        self.nodes.extend([end + way * far, to + (end - to).normalized_or(Vec2::ZERO) * far, to]);
        self.corners.push(false);
        if let Some(pen) = self.pens.last().copied() {
            self.pens.push(Pen { at: last as f32 + 1.0, time_ms: pen.time_ms + f64::from(far), ..pen });
        }
        last + 1
    }

    /// The line the other way along.
    pub fn reversed(&self) -> Line {
        let whole = self.stretches() as f32;
        let end = self.pens.last().map_or(0.0, |p| p.time_ms);
        let start = self.pens.first().map_or(0.0, |p| p.time_ms);
        Line {
            nodes: self.nodes.iter().rev().copied().collect(),
            corners: self.corners.iter().rev().copied().collect(),
            pens: self
                .pens
                .iter()
                .rev()
                .map(|p| Pen { at: whole - p.at, time_ms: start + end - p.time_ms, ..*p })
                .collect(),
            weight: self.weight,
        }
    }

    /// The two lines as one, by the ends of theirs nearest each other: a stretch between them, or none
    /// where they are as near as `near`.
    pub fn joined(&self, other: &Line, near: f32) -> Line {
        let ends = |l: &Line| [l.anchor(0), l.anchor(l.anchors().saturating_sub(1))];
        let ([a0, a1], [b0, b1]) = (ends(self), ends(other));
        let gaps = [a1.distance(b0), a1.distance(b1), a0.distance(b0), a0.distance(b1)];
        let least = gaps.iter().copied().fold(f32::MAX, f32::min);
        let which = gaps.iter().position(|g| *g == least).unwrap_or(0);
        let mut line = if which < 2 { self.clone() } else { self.reversed() };
        let mut rest = if which.is_multiple_of(2) { other.clone() } else { other.reversed() };
        if least <= near {
            rest.move_anchor(0, line.anchor(line.anchors() - 1));
        } else {
            line.reach_to(rest.anchor(0));
        }
        let by = line.stretches() as f32;
        let from = line.pens.last().map_or(0.0, |p| p.time_ms) - rest.pens.first().map_or(0.0, |p| p.time_ms);
        if let Some(c) = line.corners.last_mut() {
            *c = true;
        }
        line.nodes.extend(rest.nodes.iter().skip(1));
        line.corners.extend(rest.corners.iter().skip(1));
        // (two pens at one place would jump: the second's go on from just after)
        line.pens.extend(rest.pens.iter().map(|p| Pen { at: p.at.max(1e-3) + by, time_ms: p.time_ms + from, ..*p }));
        line
    }

    /// Its box: least and most corners.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        let path = self.path();
        let first = path.first().map_or(Vec2::ZERO, |p| p.0);
        path.iter().fold((first, first), |(lo, hi), (p, ..)| {
            (Vec2::new(lo.x.min(p.x), lo.y.min(p.y)), Vec2::new(hi.x.max(p.x), hi.y.max(p.y)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(points: impl Iterator<Item = (f32, f32)>) -> Vec<Sample> {
        let mut out = Vec::new();
        for (i, (x, y)) in points.enumerate() {
            let pressure = 0.2 + 0.6 * ((i % 100) as f32 / 100.0);
            let s =
                Sample { pos: Vec2::new(x, y), pressure, tilt: 0.0, azimuth: 0.0, roll: 0.0, time_ms: i as f64 * 4.0 };
            out.push(s);
        }
        out
    }

    fn wave() -> Vec<Sample> {
        drawn((0..200).map(|i| (50.0 + i as f32 * 3.0, 200.0 + 60.0 * (i as f32 * 0.05).sin())))
    }

    fn off(line: &Line, samples: &[Sample]) -> f32 {
        samples.iter().map(|s| line.nearest(s.pos).unwrap().0).fold(0.0, f32::max)
    }

    #[test]
    fn a_drawn_line_is_a_few_anchors_close_to_it_with_its_pen_as_it_was() {
        let samples = wave();
        let line = Line::of(&samples, 1.0).unwrap();
        assert!(line.anchors() < 14 && off(&line, &samples) < 1.6, "{} {}", line.anchors(), off(&line, &samples));
        let laid = line.samples();
        for (i, s) in samples.iter().enumerate().skip(2).step_by(17) {
            let near = laid.iter().min_by(|a, b| a.pos.distance(s.pos).total_cmp(&b.pos.distance(s.pos))).unwrap();
            assert!((near.pressure - s.pressure).abs() < 0.08, "{i}: {} {}", near.pressure, s.pressure);
        }
        // kept and read back, it is the same line
        let back = Line::kept(line.nodes().to_vec(), &laid).unwrap();
        assert_eq!(back.nodes(), line.nodes());
        for (a, b) in back.samples().iter().zip(&laid) {
            assert!(a.pos.distance(b.pos) < 0.01 && (a.pressure - b.pressure).abs() < 0.03);
        }
        assert!(Line::of(&drawn([(5.0, 5.0), (5.1, 5.1)].into_iter()), 1.0).is_none(), "a dot");
    }

    #[test]
    fn a_corner_is_an_anchor_there_and_stays_sharp() {
        let samples =
            drawn((0..60).map(|i| if i < 30 { (i as f32 * 5.0, 0.0) } else { (150.0, (i - 30) as f32 * 5.0) }));
        let line = Line::of(&samples, 1.0).unwrap();
        assert_eq!(line.anchors(), 3);
        assert!(line.is_corner(1) && line.anchor(1).distance(Vec2::new(150.0, 0.0)) < 6.0);
        assert!(Line::kept(line.nodes().to_vec(), &line.samples()).unwrap().is_corner(1));
    }

    #[test]
    fn anchors_are_added_and_taken_off_without_the_line_moving_or_thinning() {
        let line = Line::of(&wave(), 1.0).unwrap();
        let mut more = line.clone();
        let at = more.add_anchor(1, 0.4).unwrap();
        assert_eq!((at, more.anchors()), (2, line.anchors() + 1));
        let (a, b) = (line.samples(), more.samples());
        for s in b.iter().step_by(9) {
            let near = a.iter().min_by(|x, y| x.pos.distance(s.pos).total_cmp(&y.pos.distance(s.pos))).unwrap();
            assert!(near.pos.distance(s.pos) < 1.2 && (near.pressure - s.pressure).abs() < 0.05);
        }
        assert!(more.remove_anchor(at));
        assert!(more.path().iter().all(|(p, ..)| line.nearest(*p).unwrap().0 < 0.8));
        // an end taken off, it is shorter; two always stay
        while more.remove_anchor(more.anchors() - 1) {}
        assert_eq!((more.anchors(), more.anchor(0)), (2, line.anchor(0)));
        assert!(more.samples().last().unwrap().pressure > 0.2);
    }

    #[test]
    fn a_line_stretched_or_bent_presses_as_it_did() {
        let line = Line::of(&wave(), 1.0).unwrap();
        let mut long = line.clone();
        let last = long.anchors() - 1;
        long.move_anchor(last, long.anchor(last) + Vec2::new(300.0, 0.0));
        let most = |l: &Line| l.samples().iter().map(|s| s.pressure).fold(0.0, f32::max);
        assert!((most(&long) - most(&line)).abs() < 0.02);
        let gaps: Vec<f32> = long.samples().windows(2).map(|w| w[0].pos.distance(w[1].pos)).collect();
        assert!(gaps.iter().all(|g| *g < 2.5), "no gaps where it is longer");
        // pushed at a place, that place goes there, its anchors staying
        let mut bent = line.clone();
        let was = cubic(bent.stretch(1), 0.5);
        bent.bend(1, 0.5, Vec2::new(0.0, 25.0));
        assert!(cubic(bent.stretch(1), 0.5).distance(was + Vec2::new(0.0, 25.0)) < 0.1);
        assert_eq!((bent.anchor(1), bent.anchor(2)), (line.anchor(1), line.anchor(2)));
        // and pulled, only what is near goes
        let mut ready = line.clone();
        ready.ready_to_pull(line.anchor(2), 60.0);
        let pulled = ready.pulled(line.anchor(2), 60.0, Vec2::new(0.0, 30.0));
        assert!(pulled.nearest(line.anchor(2) + Vec2::new(0.0, 30.0)).unwrap().0 < 3.0);
        assert_eq!(pulled.anchor(0), line.anchor(0));
    }

    #[test]
    fn two_lines_are_joined_by_their_near_ends_and_one_is_closed() {
        let line = Line::of(&wave(), 1.0).unwrap();
        let (a, b) = line.split(3).unwrap();
        for (a, b) in
            [(a.clone(), b.clone()), (a.reversed(), b.clone()), (b.clone(), a.clone()), (a.reversed(), b.reversed())]
        {
            let one = a.joined(&b, 1.0);
            assert_eq!(one.anchors(), line.anchors());
            assert!(one.path().iter().all(|(p, ..)| line.nearest(*p).unwrap().0 < 0.1));
            let pens: Vec<f64> = one.samples().iter().map(|s| s.time_ms).collect();
            assert!(pens.is_sorted(), "its pen goes on in time");
        }
        let apart = a.joined(&b.placed(Vec2::ZERO, 1.0, 0.0, Vec2::new(40.0, 0.0)), 1.0);
        assert_eq!(apart.anchors(), line.anchors() + 1);
        let mut round = line.clone();
        round.close(1.0);
        assert!(round.is_closed() && round.anchors() == line.anchors() + 1);
        round.move_anchor(0, Vec2::new(9.0, 9.0));
        assert!(round.is_closed());
    }

    #[test]
    fn a_line_is_split_pressed_and_smoothed() {
        let line = Line::of(&wave(), 1.0).unwrap();
        let (a, b) = line.split(2).unwrap();
        assert_eq!((a.anchors(), b.anchors(), a.anchor(2)), (3, line.anchors() - 2, b.anchor(0)));
        assert!((a.samples().last().unwrap().pressure - b.samples()[0].pressure).abs() < 0.03);
        let mut pressed = line.clone();
        pressed.set_pressure(2, 1.0);
        assert!((pressed.pressure(2) - 1.0).abs() < 1e-3 && (pressed.pressure(0) - line.pressure(0)).abs() < 1e-3);
        let shaky = drawn((0..300).map(|i| (i as f32 * 2.0, 100.0 + if i % 2 == 0 { 1.5 } else { -1.5 })));
        let even = Line::of(&shaky, 0.5).unwrap().smoothed(2.0).unwrap();
        assert!(even.anchors() < 5, "{}", even.anchors());
        assert!(even.path().iter().all(|(p, ..)| (p.y - 100.0).abs() < 1.6));
        let turned = line.placed(Vec2::ZERO, 2.0, 0.0, Vec2::new(5.0, 0.0));
        assert_eq!(turned.anchor(0), line.anchor(0) * 2.0 + Vec2::new(5.0, 0.0));
    }
}
