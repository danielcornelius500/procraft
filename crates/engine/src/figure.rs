//! Shapes drawn as they are asked for (a rectangle, a star, an arrow), not from a stroke: each in a
//! box that may be turned, filled, outlined or both. Drawn the same small, to be seen while it is
//! changed, and whole, onto its layer.

use crate::geom::Vec2;
use crate::selection::Mask;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Rectangle,
    Ellipse,
    Triangle,
    Polygon,
    Star,
    Line,
    Arrow,
    Heart,
    Bubble,
}

/// A shape in its box: the box's middle, half its width and height, and its turn (radians, clockwise
/// on screen). A line and an arrow go along the box's width, across its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figure {
    pub kind: Kind,
    pub centre: Vec2,
    pub half: Vec2,
    pub angle: f32,
    /// How round the corners are, 0..1.
    pub corner: f32,
    /// A polygon's sides, a star's points.
    pub points: u32,
    /// How far in a star goes between its points, 0..1 of the way out; how big an arrow's head is.
    pub inner: f32,
}

/// What it is painted with (0xRRGGBB): its fill, its outline and how wide that is (canvas pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub fill: Option<u32>,
    pub outline: Option<u32>,
    pub width: f32,
    pub opacity: f32,
}

/// Points round an ellipse, along a rounded corner, and along a curve of the heart.
const ROUND: usize = 180;
const CORNER: usize = 14;
const CURVE: usize = 40;
/// An outline's corner is pointed up to this many times its half width, then cut off.
const MITRE: f32 = 6.0;

impl Figure {
    fn open(&self) -> bool {
        matches!(self.kind, Kind::Line | Kind::Arrow)
    }

    /// The shape's edge in its own box, closed back to its first point.
    fn edge(&self) -> Vec<Vec2> {
        let (a, b) = (self.half.x.abs().max(0.01), self.half.y.abs().max(0.01));
        let v = Vec2::new;
        let round = |n: usize, at: &dyn Fn(f32) -> Vec2| -> Vec<Vec2> {
            (0..n).map(|i| at(std::f32::consts::TAU * i as f32 / n as f32)).collect()
        };
        match self.kind {
            Kind::Rectangle => rounded(&[v(-a, -b), v(a, -b), v(a, b), v(-a, b)], self.corner),
            Kind::Ellipse => round(ROUND, &|t| v(a * t.cos(), b * t.sin())),
            Kind::Triangle => rounded(&[v(0.0, -b), v(a, b), v(-a, b)], self.corner),
            Kind::Polygon | Kind::Star => {
                let n = self.points.clamp(3, 60) as usize;
                let star = self.kind == Kind::Star;
                let count = if star { n * 2 } else { n };
                let inner = self.inner.clamp(0.05, 1.0);
                let corners: Vec<Vec2> = (0..count)
                    .map(|i| {
                        let t = std::f32::consts::TAU * i as f32 / count as f32 - std::f32::consts::FRAC_PI_2;
                        let k = if star && i % 2 == 1 { inner } else { 1.0 };
                        v(a * k * t.cos(), b * k * t.sin())
                    })
                    .collect();
                rounded(&corners, self.corner)
            }
            Kind::Heart => {
                let half = |side: f32| -> Vec<Vec2> {
                    let dip = v(0.0, -0.5);
                    let mut points = curve(dip, v(0.12, -1.06), v(1.0, -1.18), v(1.0, -0.38));
                    points.extend(curve(v(1.0, -0.38), v(1.0, 0.22), v(0.36, 0.55), v(0.0, 1.0)));
                    points.into_iter().map(|p| v(p.x * side * a, p.y * b)).collect()
                };
                let mut points = half(1.0);
                points.extend(half(-1.0).into_iter().rev());
                points
            }
            Kind::Bubble => {
                // the box less a fifth at its foot, where the tail goes
                let foot = b * 0.6;
                let r = (0.15 + 0.85 * self.corner.clamp(0.0, 1.0)) * a.min((b + foot) / 2.0);
                let mut points = Vec::new();
                for (cx, cy, from) in [(-a + r, -b + r, 2.0), (a - r, -b + r, 3.0), (a - r, foot - r, 0.0)] {
                    points.extend(quarter(v(cx, cy), r, from));
                }
                // the tail, near the left, clear of the corners
                let left = (-a + r).max(-a * 0.6);
                let right = (left + a * 0.35).min(a - r).max(left + 0.01);
                points.extend([v(right, foot), v(-a * 0.75, b), v(left, foot)]);
                points.extend(quarter(v(-a + r, foot - r), r, 1.0));
                points
            }
            Kind::Line | Kind::Arrow => Vec::new(),
        }
    }

    /// A line's or an arrow's body for an outline `width` wide.
    fn along(&self, width: f32) -> Vec<Vec2> {
        let (a, h) = (self.half.x.abs().max(0.01), width.max(0.1) / 2.0);
        let v = Vec2::new;
        if self.kind == Kind::Line {
            return vec![v(-a, -h), v(a, -h), v(a, h), v(-a, h)];
        }
        let head = (width * (2.0 + 4.0 * self.inner.clamp(0.0, 1.0))).min(a * 2.0);
        let (neck, wide) = (a - head, (head * 0.55).max(h));
        vec![v(-a, -h), v(neck, -h), v(neck, -wide), v(a, 0.0), v(neck, wide), v(neck, h), v(-a, h)]
    }

    fn placed(&self, points: Vec<Vec2>) -> Vec<Vec2> {
        let (sin, cos) = self.angle.sin_cos();
        points.into_iter().map(|p| self.centre + Vec2::new(p.x * cos - p.y * sin, p.x * sin + p.y * cos)).collect()
    }

    /// What it reaches painted with `paint`: the least and most x and y.
    pub fn bounds(&self, paint: &Paint) -> (Vec2, Vec2) {
        let points = self.filled(paint).into_iter().chain(self.outlined(paint)).flatten();
        let (mut lo, mut hi) = (self.centre, self.centre);
        for p in points {
            lo = Vec2::new(lo.x.min(p.x), lo.y.min(p.y));
            hi = Vec2::new(hi.x.max(p.x), hi.y.max(p.y));
        }
        (lo, hi)
    }

    fn filled(&self, paint: &Paint) -> Vec<Vec<Vec2>> {
        if self.open() || paint.fill.is_none() { Vec::new() } else { vec![self.placed(self.edge())] }
    }

    fn outlined(&self, paint: &Paint) -> Vec<Vec<Vec2>> {
        match paint.outline {
            _ if self.open() => vec![self.placed(self.along(paint.width))],
            Some(_) if paint.width > 0.0 => band(&self.placed(self.edge()), paint.width / 2.0),
            _ => Vec::new(),
        }
    }

    /// The part of it from `from` (canvas pixels), `width` by `height` pixels at `scale` pixels a
    /// canvas pixel, premultiplied RGBA8.
    pub fn draw(&self, paint: &Paint, from: Vec2, scale: f32, width: u32, height: u32) -> Vec<u8> {
        let mask = |mut paths: Vec<Vec<Vec2>>| -> Option<Mask> {
            paths.iter_mut().flatten().for_each(|p| *p = (*p - from) * scale);
            (!paths.is_empty()).then(|| Mask::paths(width, height, &paths))
        };
        let mut out = vec![0u8; width as usize * height as usize * 4];
        // a line with no outline chosen is drawn in the fill's colour
        let outline = paint.outline.or(paint.fill.filter(|_| self.open()));
        let parts = [(paint.fill, mask(self.filled(paint))), (outline, mask(self.outlined(paint)))];
        for (colour, mask) in parts {
            let (Some(colour), Some(mask)) = (colour, mask) else { continue };
            over(&mut out, &mask, colour);
        }
        let opacity = paint.opacity.clamp(0.0, 1.0);
        if opacity < 1.0 {
            for c in &mut out {
                *c = (f32::from(*c) * opacity).round() as u8;
            }
        }
        out
    }
}

/// `colour` laid over `out` (premultiplied RGBA8) as far as `mask` takes it.
fn over(out: &mut [u8], mask: &Mask, colour: u32) {
    let [_, r, g, b] = colour.to_be_bytes();
    for (px, &m) in out.as_chunks_mut::<4>().0.iter_mut().zip(&mask.data) {
        if m == 0 {
            continue;
        }
        let k = u32::from(m);
        for (c, new) in px.iter_mut().zip([r, g, b, 255]) {
            *c = ((u32::from(new) * k + u32::from(*c) * (255 - k) + 127) / 255) as u8;
        }
    }
}

/// A quarter of a circle about `c`, clockwise on screen from quarter `from` (0 at the right).
fn quarter(c: Vec2, r: f32, from: f32) -> impl Iterator<Item = Vec2> {
    (0..=CORNER).map(move |i| {
        let t = (from + i as f32 / CORNER as f32) * std::f32::consts::FRAC_PI_2;
        c + Vec2::new(t.cos(), t.sin()) * r
    })
}

fn curve(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Vec<Vec2> {
    (0..CURVE)
        .map(|i| {
            let t = i as f32 / CURVE as f32;
            let u = 1.0 - t;
            a * (u * u * u) + b * (3.0 * u * u * t) + c * (3.0 * u * t * t) + d * (t * t * t)
        })
        .collect()
}

/// The polygon with its corners rounded by `round` (0..1 of as much as the sides beside them have
/// room for), each the arc of a circle.
fn rounded(corners: &[Vec2], round: f32) -> Vec<Vec2> {
    let round = round.clamp(0.0, 1.0);
    let n = corners.len();
    if round <= 0.0 || n < 3 {
        return corners.to_vec();
    }
    let mut out = Vec::with_capacity(n * (CORNER + 1));
    for (i, &p) in corners.iter().enumerate() {
        let (Some(&before), Some(&after)) = (corners.get((i + n - 1) % n), corners.get((i + 1) % n)) else { continue };
        let (to, from) = (before - p, after - p);
        let (la, lb) = (to.length(), from.length());
        if la < 1e-3 || lb < 1e-3 {
            out.push(p);
            continue;
        }
        let (u, v) = (to * (1.0 / la), from * (1.0 / lb));
        let reach = la.min(lb) / 2.0 * round;
        let (a, b) = (p + u * reach, p + v * reach);
        // half the corner's angle: the weight that makes the curve a circle's arc
        let weight = ((1.0 - (u.x * v.x + u.y * v.y)) / 2.0).max(0.0).sqrt();
        for k in 0..=CORNER {
            let t = k as f32 / CORNER as f32;
            let (wa, wp, wb) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t) * weight, t * t);
            out.push((a * wa + p * wp + b * wb) * (1.0 / (wa + wp + wb)));
        }
    }
    out
}

/// What the band `half` either side of the closed `edge` is made of: a strip along each side and a
/// piece in each corner, all going round the same way, to be filled together.
fn band(edge: &[Vec2], half: f32) -> Vec<Vec<Vec2>> {
    let mut points: Vec<Vec2> = Vec::with_capacity(edge.len());
    for &p in edge {
        if points.last().is_none_or(|&q| (p - q).length() > 1e-3) {
            points.push(p);
        }
    }
    while points.len() > 1 && points.first().zip(points.last()).is_some_and(|(a, b)| (*a - *b).length() <= 1e-3) {
        points.pop();
    }
    let n = points.len();
    if n < 3 {
        return Vec::new();
    }
    let normal = |a: Vec2, b: Vec2| {
        let d = b - a;
        Vec2::new(d.y, -d.x) * (half / d.length().max(1e-6))
    };
    let mut out = Vec::with_capacity(n * 2);
    for (i, &p) in points.iter().enumerate() {
        let (Some(&before), Some(&after)) = (points.get((i + n - 1) % n), points.get((i + 1) % n)) else { continue };
        let (m, k) = (normal(before, p), normal(p, after));
        out.push(vec![p + k, p - k, after - k, after + k]);
        // the corner's outer side
        let turn = m.x * k.y - m.y * k.x;
        let (m, k) = if turn > 0.0 { (m, k) } else { (k * -1.0, m * -1.0) };
        let sum = m + k;
        let long = sum.length() / (2.0 * half);
        let mut corner = vec![p, p + k];
        if long >= 1.0 / MITRE {
            corner.push(p + sum * (1.0 / (2.0 * long * long)));
        }
        corner.push(p + m);
        out.push(corner);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [Kind; 9] = [
        Kind::Rectangle,
        Kind::Ellipse,
        Kind::Triangle,
        Kind::Polygon,
        Kind::Star,
        Kind::Line,
        Kind::Arrow,
        Kind::Heart,
        Kind::Bubble,
    ];

    fn figure(kind: Kind) -> Figure {
        let centre = Vec2::new(100.0, 80.0);
        Figure { kind, centre, half: Vec2::new(60.0, 40.0), angle: 0.0, corner: 0.0, points: 5, inner: 0.45 }
    }

    fn alpha(px: &[u8], x: usize, y: usize) -> u8 {
        px.get((y * 200 + x) * 4 + 3).copied().unwrap()
    }

    #[test]
    fn a_rectangle_fills_its_box_exactly_and_its_outline_lies_on_its_edge() {
        let paint = Paint { fill: Some(0xFF0000), outline: None, width: 0.0, opacity: 1.0 };
        let px = figure(Kind::Rectangle).draw(&paint, Vec2::new(0.0, 0.0), 1.0, 200, 160);
        let total: u32 = px.as_chunks::<4>().0.iter().map(|p| u32::from(p[3] == 255)).sum();
        assert_eq!(total, 120 * 80);
        assert_eq!(&px[(80 * 200 + 100) * 4..][..4], &[255, 0, 0, 255]);
        let paint = Paint { fill: None, outline: Some(0x0000FF), width: 10.0, opacity: 1.0 };
        let px = figure(Kind::Rectangle).draw(&paint, Vec2::new(0.0, 0.0), 1.0, 200, 160);
        assert_eq!(alpha(&px, 100, 80), 0, "hollow");
        for (x, y) in [(36, 36), (164, 36), (164, 124), (36, 124), (100, 36), (44, 80)] {
            assert_eq!(alpha(&px, x, y), 255, "{x}, {y}: its corners pointed");
        }
        assert_eq!((alpha(&px, 34, 80), alpha(&px, 46, 80)), (0, 0));
    }

    /// Every shape stays in its box, turned or not, and is the same seen small as painted whole.
    #[test]
    fn every_shape_keeps_to_its_box_and_scales() {
        for kind in KINDS {
            for (angle, corner) in [(0.0, 0.0), (0.7, 0.6)] {
                let f = Figure { angle, corner, ..figure(kind) };
                let paint = Paint { fill: Some(0xFFFFFF), outline: Some(0), width: 6.0, opacity: 0.5 };
                let (lo, hi) = f.bounds(&paint);
                let reach = f.half.length() + 6.0 * MITRE;
                assert!((lo - f.centre).length() <= reach && (hi - f.centre).length() <= reach, "{kind:?}");
                let whole = f.draw(&paint, Vec2::new(0.0, 0.0), 1.0, 200, 160);
                let sum = |px: &[u8]| px.as_chunks::<4>().0.iter().map(|p| f32::from(p[3])).sum::<f32>();
                assert!(sum(&whole) > 1000.0, "{kind:?} draws");
                assert!(whole.as_chunks::<4>().0.iter().all(|p| p[3] <= 128), "{kind:?}");
                let small = f.draw(&paint, Vec2::new(0.0, 0.0), 0.5, 100, 80);
                assert!((sum(&small) * 4.0 / sum(&whole) - 1.0).abs() < 0.02, "{kind:?}");
            }
        }
    }

    #[test]
    fn a_thick_outline_leaves_no_holes() {
        for kind in [Kind::Star, Kind::Triangle, Kind::Heart, Kind::Rectangle] {
            let paint = Paint { fill: None, outline: Some(0xFFFFFF), width: 90.0, opacity: 1.0 };
            let px = figure(kind).draw(&paint, Vec2::new(0.0, 0.0), 1.0, 200, 160);
            assert_eq!(alpha(&px, 100, 78), 255, "{kind:?}");
        }
    }
}
