//! What a shape's layer keeps besides its pixels, so that the shape can be changed at any time after: the
//! figures it is made of, how each goes with those before it (joined, cut out, ...), and what it is
//! painted with. Its pixels are drawn from this; once they are something else (painted on, erased), they
//! are what counts, and this no longer does ([`LayerShape::drawn_as`]).

use std::collections::HashMap;

use crate::document::LayerFilter;
use crate::figure::{Figure, Kind, band, over};
use crate::geom::{Affine, IRect, Vec2};
use crate::gradient_fill::{self, Gradient};
use crate::selection::Mask;

/// How a figure goes with what those before it make.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Combine {
    #[default]
    Join,
    CutOut,
    /// Only where both are.
    Overlap,
    /// Only where one is.
    Exclude,
}

impl Combine {
    fn with(self, before: bool, this: bool) -> bool {
        match self {
            Combine::Join => before || this,
            Combine::CutOut => before && !this,
            Combine::Overlap => before && this,
            Combine::Exclude => before != this,
        }
    }
}

const STILL: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn is_still(m: &[f32; 6]) -> bool {
    *m == STILL
}

/// One figure of a shape.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Part {
    pub kind: Kind,
    pub centre: [f32; 2],
    pub half: [f32; 2],
    pub angle: f32,
    pub corner: f32,
    pub points: u32,
    pub inner: f32,
    /// How it goes with those before it: with `opens`, all from it to where that closes do so together.
    #[serde(default)]
    pub combine: Combine,
    #[serde(default, skip_serializing_if = "is_none")]
    pub opens: u8,
    #[serde(default, skip_serializing_if = "is_none")]
    pub closes: u8,
    /// How wide a line is that isn't as wide as its shape's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    /// Where the figure as it stands above lies on the canvas, for one leaning as no turn or size of its
    /// box can say (`[a, b, c, d, e, f]`, as [`Affine`] has them).
    #[serde(default = "still", skip_serializing_if = "is_still")]
    pub lean: [f32; 6],
}

fn is_none(n: &u8) -> bool {
    *n == 0
}

fn still() -> [f32; 6] {
    STILL
}

impl Part {
    pub fn new(f: &Figure, combine: Combine) -> Part {
        Part {
            kind: f.kind,
            centre: [f.centre.x, f.centre.y],
            half: [f.half.x, f.half.y],
            angle: f.angle,
            corner: f.corner,
            points: f.points,
            inner: f.inner,
            combine,
            opens: 0,
            closes: 0,
            width: None,
            lean: STILL,
        }
    }

    /// The lean of a figure that has none.
    pub fn lean_none() -> [f32; 6] {
        STILL
    }

    pub fn figure(&self) -> Figure {
        Figure {
            kind: self.kind,
            centre: Vec2::new(self.centre[0], self.centre[1]),
            half: Vec2::new(self.half[0], self.half[1]),
            angle: self.angle,
            corner: self.corner,
            points: self.points,
            inner: self.inner,
        }
    }

    /// The same as `f` stands now, leaning as it did.
    pub fn with_figure(&self, f: &Figure) -> Part {
        let new = Part::new(f, self.combine);
        Part { opens: self.opens, closes: self.closes, width: self.width, lean: self.lean, ..new }
    }

    pub fn matrix(&self) -> Affine {
        let [a, b, c, d, e, f] = self.lean;
        Affine { a, b, c, d, e, f }
    }

    /// Carried by `m`: moved, turned and sized as its own box where that can say it.
    fn carried(&self, m: Affine) -> Part {
        let width = self.width.map(|w| w * m.scale_factor());
        let of = |a: Affine, p: Vec2| Vec2::new(a.a * p.x + a.c * p.y, a.b * p.x + a.d * p.y);
        let own = self.matrix();
        let at = |p: Vec2| m.apply(own.apply(p));
        let (sin, cos) = self.angle.sin_cos();
        let line = |p: Vec2| of(m, of(own, p));
        let u = line(Vec2::new(cos, sin) * self.half[0]);
        let v = line(Vec2::new(-sin, cos) * self.half[1]);
        let across = u.x * v.y - u.y * v.x;
        let square = (u.x * v.x + u.y * v.y).abs() <= 2e-3 * u.length() * v.length();
        // (turned over, all but a bubble look the same with their left and right changed, or, a line, with its
        // sides)
        let line_like = matches!(self.kind, Kind::Line | Kind::Arrow);
        if (square || line_like) && (across > 0.0 || self.kind != Kind::Bubble) && u.length() > 1e-4 {
            let centre = at(Vec2::new(self.centre[0], self.centre[1]));
            let way = if across < 0.0 && !line_like { u * -1.0 } else { u };
            return Part {
                centre: [centre.x, centre.y],
                half: [u.length(), if line_like { self.half[1] } else { v.length() }],
                angle: way.y.atan2(way.x),
                lean: STILL,
                width,
                ..*self
            };
        }
        let [(a, b), (c, d)] = [Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)].map(line).map(|p| (p.x, p.y));
        let zero = at(Vec2::ZERO);
        Part { lean: [a, b, c, d, zero.x, zero.y], width, ..*self }
    }

    fn kept(&self) -> bool {
        let numbers = self.centre.iter().chain(&self.half).chain(&self.lean);
        let [a, b, c, d, ..] = self.lean;
        numbers
            .chain([&self.angle, &self.corner, &self.inner])
            .chain(&self.width)
            .all(|v| v.is_finite() && v.abs() < 1e7)
            && (a * d - b * c).abs() > 1e-8
    }

    /// All it takes up on the canvas, lines `width` wide there.
    fn body(&self, width: f32) -> Vec<Vec2> {
        let m = self.matrix();
        let points = self.figure().body(self.width.unwrap_or(width) / m.scale_factor().max(1e-6));
        if is_still(&self.lean) { points } else { points.into_iter().map(|p| m.apply(p)).collect() }
    }
}

/// A gradient that fits its shape whatever becomes of it, or lies where it was laid.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ShapeGradient {
    /// As a layer's gradient effect keeps one.
    pub filter: LayerFilter,
    /// How far round it is from upright (radians), while it fits the shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fits: Option<f32>,
}

/// A shape's layer's shape. (Colours 0xRRGGBB.)
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LayerShape {
    /// Never none.
    pub parts: Vec<Part>,
    pub fill: Option<u32>,
    pub outline: Option<u32>,
    pub width: f32,
    pub opacity: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<ShapeGradient>,
}

/// The most figures one shape is made of.
pub const MOST_PARTS: usize = 32;

/// A pixel this far off what the shape draws there was painted by something else; one at an edge may have
/// been drawn a little differently.
const OFF: u8 = 14;
const OFF_AT_EDGE: u8 = 110;

impl LayerShape {
    /// Its numbers in range; none if it is no shape.
    pub fn sanitized(mut self) -> Option<LayerShape> {
        self.parts.retain(Part::kept);
        self.parts.truncate(MOST_PARTS);
        self.width = if self.width.is_finite() { self.width.clamp(0.0, 20_000.0) } else { 1.0 };
        self.opacity = if self.opacity.is_finite() { self.opacity.clamp(0.0, 1.0) } else { 1.0 };
        (!self.parts.is_empty()).then_some(self)
    }

    /// As the layer's pixels are moved by `m`.
    pub fn transformed(&self, m: Affine) -> Option<LayerShape> {
        let mut to = self.clone();
        to.parts.iter_mut().for_each(|p| *p = p.carried(m));
        to.width *= m.scale_factor();
        if let Some(g) = &mut to.gradient {
            g.filter.carried(m);
        }
        to.refit();
        to.sanitized()
    }

    /// A line or lines alone: painted in the outline's colour, with no outline round it.
    pub fn lines(&self) -> bool {
        self.parts.iter().all(|p| p.figure().open())
    }

    /// The gradient, laid where it is now.
    pub fn gradient(&self) -> Option<Gradient> {
        self.gradient.as_ref().and_then(|g| Gradient::kept(&g.filter)).map(|(g, _)| g)
    }

    /// Fills it with `gradient`, laid where it says, or (`fits`) fitted to the shape, turned so far.
    pub fn fill_with(&mut self, gradient: &Gradient, fits: Option<f32>) {
        let mut filter = LayerFilter::new(gradient_fill::EFFECT, []);
        gradient.keep(true, &mut filter);
        self.gradient = Some(ShapeGradient { filter, fits });
        self.refit();
    }

    /// A gradient that fits laid over the shape as it is now.
    pub fn refit(&mut self) {
        let Some((mut g, turn)) = self.gradient().zip(self.gradient.as_ref().and_then(|g| g.fits)) else { return };
        let Some(first) = self.parts.first() else { return };
        (g.from, g.to) = if self.parts.len() == 1 && is_still(&first.lean) {
            first.figure().gradient_line(g.kind, turn)
        } else {
            // (all of it in a box turned as the first is)
            let (sin, cos) = first.angle.sin_cos();
            let (mut lo, mut hi) = (Vec2::new(f32::MAX, f32::MAX), Vec2::new(f32::MIN, f32::MIN));
            for p in self.edges().iter().flatten() {
                let q = Vec2::new(p.x * cos + p.y * sin, p.y * cos - p.x * sin);
                lo = Vec2::new(lo.x.min(q.x), lo.y.min(q.y));
                hi = Vec2::new(hi.x.max(q.x), hi.y.max(q.y));
            }
            if lo.x > hi.x {
                return;
            }
            let c = (lo + hi) * 0.5;
            let centre = Vec2::new(c.x * cos - c.y * sin, c.x * sin + c.y * cos);
            Figure { kind: Kind::Rectangle, centre, half: (hi - lo) * 0.5, ..first.figure() }
                .gradient_line(g.kind, turn)
        };
        if let Some(kept) = &mut self.gradient {
            g.keep(true, &mut kept.filter);
        }
    }

    /// Its edges, each closed back to its first point: what is inside goes round the other way in a hole.
    pub fn edges(&self) -> Vec<Vec<Vec2>> {
        let bodies: Vec<Vec<Vec2>> = self.parts.iter().map(|p| p.body(self.width)).collect();
        if let [one] = &bodies[..] {
            return vec![one.clone()];
        }
        combined(&bodies, &self.parts)
    }

    /// `other` over it, all of it going `way` with this: painted as this is.
    pub fn combine(&mut self, other: &LayerShape, way: Combine) -> bool {
        if self.parts.len() + other.parts.len() > MOST_PARTS {
            return false;
        }
        if self.lines() && !other.lines() {
            (self.fill, self.outline) = (self.outline.or(self.fill), None);
        }
        let mut more = other.parts.clone();
        for (parts, width) in [(&mut self.parts, self.width), (&mut more, other.width)] {
            for p in parts.iter_mut().filter(|p| p.figure().open()) {
                p.width.get_or_insert(width);
            }
        }
        let plain = more.iter().all(|p| p.opens == 0 && p.combine == Combine::Join);
        let n = more.len();
        if let Some(first) = more.first_mut() {
            first.combine = way;
            first.opens += u8::from(n > 1 && !(plain && way == Combine::Join));
        }
        if let Some(last) = more.last_mut() {
            last.closes += u8::from(n > 1 && !(plain && way == Combine::Join));
        }
        self.parts.extend(more);
        self.refit();
        true
    }

    /// Figure `i` taken out of it; one always stays.
    pub fn remove(&mut self, i: usize) -> bool {
        if self.parts.len() < 2 || i >= self.parts.len() {
            return false;
        }
        let gone = self.parts.remove(i);
        let alone = gone.opens.min(gone.closes);
        let (opens, closes) = (gone.opens - alone, gone.closes - alone);
        if opens > 0
            && let Some(next) = self.parts.get_mut(i)
        {
            (next.combine, next.opens) = (gone.combine, next.opens.saturating_add(opens));
        }
        if let Some(before) = i.checked_sub(1).and_then(|i| self.parts.get_mut(i)) {
            before.closes = before.closes.saturating_add(closes);
        }
        self.refit();
        true
    }

    /// Each of its figures a shape of its own, painted as it is.
    pub fn apart(&self) -> Vec<LayerShape> {
        let one = |p: &Part| {
            let mut s =
                LayerShape { parts: vec![Part { combine: Combine::Join, opens: 0, closes: 0, ..*p }], ..self.clone() };
            if s.lines() {
                s.outline = s.fill.or(s.outline);
                s.fill = None;
            }
            s.refit();
            s
        };
        self.parts.iter().map(one).collect()
    }

    /// What its line takes up, the outline round it.
    fn lined(&self, edges: &[Vec<Vec2>]) -> Vec<Vec<Vec2>> {
        if self.outline.is_none() || self.width <= 0.0 || self.lines() {
            return Vec::new();
        }
        edges.iter().flat_map(|e| band(e, self.width / 2.0)).collect()
    }

    /// The pixels it may paint on; empty for none.
    pub fn reach(&self) -> IRect {
        let edges = self.edges();
        let around = self.lined(&edges);
        let mut all = edges.iter().chain(&around).flatten();
        let Some(first) = all.next() else { return IRect::EMPTY };
        let (lo, hi) = all.fold((*first, *first), |(lo, hi), p| {
            (Vec2::new(lo.x.min(p.x), lo.y.min(p.y)), Vec2::new(hi.x.max(p.x), hi.y.max(p.y)))
        });
        IRect::new(lo.x.floor() as i32 - 1, lo.y.floor() as i32 - 1, hi.x.ceil() as i32 + 1, hi.y.ceil() as i32 + 1)
    }

    /// Whether `p` is on it, or within `slack` of its line.
    pub fn takes(&self, p: Vec2, slack: f32) -> bool {
        let edges = self.edges();
        let inside = winding(&edges, p) != 0;
        let near = slack + if self.outline.is_some() { self.width / 2.0 } else { 0.0 };
        inside && (self.fill.is_some() || self.gradient.is_some() || self.lines())
            || edges.iter().any(|e| {
                e.iter().zip(e.iter().cycle().skip(1)).any(|(a, b)| {
                    let d = *b - *a;
                    let t = (((p - *a).x * d.x + (p - *a).y * d.y) / d.dot(d).max(1e-9)).clamp(0.0, 1.0);
                    p.distance(*a + d * t) <= near
                })
            })
    }

    /// The part of it from `from` (canvas pixels), `width` by `height` pixels at `scale` pixels a canvas
    /// pixel, premultiplied RGBA8.
    pub fn draw(&self, from: Vec2, scale: f32, width: u32, height: u32) -> Vec<u8> {
        let mask = |mut paths: Vec<Vec<Vec2>>| -> Option<Mask> {
            paths.iter_mut().flatten().for_each(|p| *p = (*p - from) * scale);
            (!paths.is_empty()).then(|| Mask::paths(width, height, &paths))
        };
        let mut out = vec![0u8; width as usize * height as usize * 4];
        let edges = self.edges();
        let around = self.lined(&edges);
        // what a gradient takes: the fill, or an outline without one
        let gradient = self.gradient();
        let on_line = self.fill.is_none() && !self.lines();
        let flat = if self.lines() { self.outline.or(self.fill) } else { self.fill };
        let blend = |out: &mut Vec<u8>, mask: &Mask, g: &Gradient| {
            let mut px = vec![[0u8; 4]; width as usize * height as usize];
            g.draw(from, scale, width, &mut px);
            for (px, &m) in px.iter_mut().zip(&mask.data) {
                *px = px.map(|c| ((u32::from(c) * u32::from(m) + 127) / 255) as u8);
            }
            *out = px.into_flattened();
        };
        if (flat.is_some() || gradient.is_some() && !on_line)
            && let Some(mask) = mask(edges)
        {
            match (&gradient, flat) {
                (Some(g), _) => blend(&mut out, &mask, g),
                (None, Some(colour)) => over(&mut out, &mask, colour),
                (None, None) => {}
            }
        }
        if let (Some(colour), Some(mask)) = (self.outline, mask(around)) {
            match &gradient {
                Some(g) if on_line => blend(&mut out, &mask, g),
                _ => over(&mut out, &mask, colour),
            }
        }
        if self.opacity < 1.0 {
            out.iter_mut().for_each(|c| *c = (f32::from(*c) * self.opacity).round() as u8);
        }
        out
    }

    /// The shape that `painted`, the layer's pixels within `rect` (none of its others painted), is: this one,
    /// or this in other colours (one was filled anew); none if it has been painted on otherwise.
    pub fn drawn_as(&self, rect: IRect, painted: &[u8]) -> Option<LayerShape> {
        let (w, h) = (rect.width(), rect.height());
        let draw = |s: &LayerShape| s.draw(Vec2::new(rect.x0 as f32, rect.y0 as f32), 1.0, w, h);
        let drawn = draw(self);
        if like(&drawn, painted, w as usize) {
            return Some(self.clone());
        }
        // each of its colours as it is now where nothing else shows
        let mut to = self.clone();
        let find = |colour: u32| {
            let [_, r, g, b] = colour.to_be_bytes();
            let k = (255.0 * self.opacity).round() as u8;
            let own = [r, g, b, 255].map(|c| (f32::from(c) * self.opacity).round() as u8);
            let at = inner(&drawn, w as usize).find(|&i| pixel(&drawn, i) == Some(own))?;
            let [r, g, b, a] = pixel(painted, at)?;
            (a > 0 && a.abs_diff(k) < 3).then(|| {
                let whole = |c: u8| ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
                u32::from_be_bytes([0, whole(r), whole(g), whole(b)])
            })
        };
        if self.gradient.is_some() {
            return None;
        }
        to.fill = self.fill.map(|c| find(c).unwrap_or(c));
        to.outline = self.outline.map(|c| find(c).unwrap_or(c));
        (to != *self && like(&draw(&to), painted, w as usize)).then_some(to)
    }
}

fn pixel(px: &[u8], i: usize) -> Option<[u8; 4]> {
    px.as_chunks::<4>().0.get(i).copied()
}

/// The pixels of a picture `w` wide that are as those about them.
fn inner(px: &[u8], w: usize) -> impl Iterator<Item = usize> {
    let all = px.as_chunks::<4>().0;
    let near = [1, w.max(1), w + 1, w.saturating_sub(1).max(1)];
    (0..all.len()).filter(move |&i| {
        let own = all.get(i);
        near.iter().all(|n| {
            [i.checked_add(*n), i.checked_sub(*n)]
                .into_iter()
                .flatten()
                .all(|k| all.get(k).is_none_or(|p| Some(p) == own))
        })
    })
}

/// Whether two pictures are of the same shape: alike all over, but for how edges were smoothed.
fn like(drawn: &[u8], painted: &[u8], w: usize) -> bool {
    if drawn.len() != painted.len() {
        return false;
    }
    let off = |i: usize| match (pixel(drawn, i), pixel(painted, i)) {
        (Some(a), Some(b)) => a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0),
        _ => u8::MAX,
    };
    let count = drawn.len() / 4;
    let far: Vec<usize> = (0..count).filter(|&i| off(i) > OFF).collect();
    if far.is_empty() {
        return true;
    }
    if far.len() > count / 8 || far.iter().any(|&i| off(i) > OFF_AT_EDGE) {
        return false;
    }
    // (few enough to look at one by one: is each at an edge?)
    let all = drawn.as_chunks::<4>().0;
    far.iter().all(|&i| {
        let own = all.get(i);
        [1, w.max(1), w + 1, w.saturating_sub(1).max(1)].iter().any(|n| {
            [i.checked_add(*n), i.checked_sub(*n)]
                .into_iter()
                .flatten()
                .any(|k| all.get(k).is_some_and(|p| Some(p) != own))
        })
    })
}

/// How many times `edges` go round `p`.
fn winding(edges: &[Vec<Vec2>], p: Vec2) -> i32 {
    let mut n = 0;
    for e in edges {
        for (a, b) in e.iter().zip(e.iter().cycle().skip(1)) {
            if (a.y <= p.y) != (b.y <= p.y) && a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) > p.x {
                n += if b.y > a.y { 1 } else { -1 };
            }
        }
    }
    n
}

type Point = [f64; 2];

/// A figure's edge, and the box about it.
struct Body {
    points: Vec<Point>,
    lo: Point,
    hi: Point,
}

impl Body {
    fn of(points: &[Vec2]) -> Body {
        let mut kept: Vec<Point> = Vec::with_capacity(points.len());
        for p in points {
            let p = [f64::from(p.x), f64::from(p.y)];
            if kept.last().is_none_or(|q| apart(*q, p) > WITHIN) {
                kept.push(p);
            }
        }
        while kept.len() > 1 && kept.first().zip(kept.last()).is_some_and(|(a, b)| apart(*a, *b) <= WITHIN) {
            kept.pop();
        }
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for [x, y] in &kept {
            lo = [lo[0].min(*x), lo[1].min(*y)];
            hi = [hi[0].max(*x), hi[1].max(*y)];
        }
        Body { points: kept, lo, hi }
    }

    fn sides(&self) -> impl Iterator<Item = (Point, Point)> {
        self.points.iter().copied().zip(self.points.iter().copied().cycle().skip(1))
    }

    fn holds(&self, [x, y]: Point) -> bool {
        if x < self.lo[0] || x > self.hi[0] || y < self.lo[1] || y > self.hi[1] {
            return false;
        }
        let mut n = 0;
        for (a, b) in self.sides() {
            if (a[1] <= y) != (b[1] <= y) && a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) > x {
                n += if b[1] > a[1] { 1 } else { -1 };
            }
        }
        n != 0
    }
}

/// Two points this near are one (canvas pixels), and how far beside a side it is looked what is there.
const WITHIN: f64 = 1e-3;
const BESIDE: f64 = 4e-3;

fn apart(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Points, each given a number of its own, those as good as one the same.
#[derive(Default)]
struct Points {
    all: Vec<Point>,
    near: HashMap<(i64, i64), usize>,
}

impl Points {
    fn number(&mut self, p: Point) -> usize {
        let cell = |v: f64| (v / (WITHIN * 2.0)).round() as i64;
        let (x, y) = (cell(p[0]), cell(p[1]));
        for dy in -1..=1 {
            for dx in -1..=1 {
                if let Some(&i) = self.near.get(&(x + dx, y + dy))
                    && self.all.get(i).is_some_and(|q| apart(*q, p) <= WITHIN * 2.0)
                {
                    return i;
                }
            }
        }
        self.all.push(p);
        self.near.insert((x, y), self.all.len() - 1);
        self.all.len() - 1
    }
}

/// Where along the side from `a` to `b` (0..1) the side from `c` to `d` meets it, or, along it, begins and ends.
fn meets(a: Point, b: Point, c: Point, d: Point, at: &mut Vec<f64>) {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let long = r[0] * r[0] + r[1] * r[1];
    let across = r[0] * s[1] - r[1] * s[0];
    let to = [c[0] - a[0], c[1] - a[1]];
    let size = (long * (s[0] * s[0] + s[1] * s[1])).sqrt();
    if across.abs() > size * 1e-9 {
        let t = (to[0] * s[1] - to[1] * s[0]) / across;
        let u = (to[0] * r[1] - to[1] * r[0]) / across;
        let slack = WITHIN / (s[0].hypot(s[1])).max(WITHIN);
        if u >= -slack && u <= 1.0 + slack {
            at.push(t);
        }
    }
    // (ends of it lying on this side, where the two all but run together too)
    for p in [c, d] {
        let to = [p[0] - a[0], p[1] - a[1]];
        if (r[0] * to[1] - r[1] * to[0]).abs() <= WITHIN * long.sqrt() {
            at.push((to[0] * r[0] + to[1] * r[1]) / long);
        }
    }
}

/// Whether what is made of `parts` is where each of them is or isn't, as `at` says.
fn made(parts: &[Part], mut at: impl FnMut(usize) -> bool) -> bool {
    let mut open: Vec<(Option<bool>, Combine)> = Vec::new();
    let mut so_far: Option<bool> = None;
    for (i, part) in parts.iter().enumerate() {
        for _ in 0..part.opens {
            open.push((so_far.take(), part.combine));
        }
        let this = at(i);
        so_far = Some(so_far.map_or(this, |b| part.combine.with(b, this)));
        for _ in 0..part.closes {
            let Some((before, way)) = open.pop() else { break };
            so_far = so_far.map(|this| before.map_or(this, |b| way.with(b, this)));
        }
    }
    while let Some((before, way)) = open.pop() {
        so_far = so_far.map(|this| before.map_or(this, |b| way.with(b, this)));
    }
    so_far.unwrap_or(false)
}

/// The edges of what `parts` make, `bodies` being what each takes up.
fn combined(bodies: &[Vec<Vec2>], parts: &[Part]) -> Vec<Vec<Vec2>> {
    let bodies: Vec<Body> = bodies.iter().map(|b| Body::of(b)).collect();
    let within = |p: Point| made(parts, |i| bodies.get(i).is_some_and(|b| b.holds(p)));
    // each side in pieces that nothing crosses: those with the shape on one side of them alone are its edge
    let mut points = Points::default();
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    let mut had = std::collections::HashSet::new();
    let mut at = Vec::new();
    for body in &bodies {
        for (a, b) in body.sides() {
            at.clear();
            at.extend([0.0, 1.0]);
            let (lo, hi) = ([a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])]);
            let clear = |l: Point, h: Point| {
                (0..2).any(|k| match (l.get(k), h.get(k), lo.get(k), hi.get(k)) {
                    (Some(l), Some(h), Some(lo), Some(hi)) => *l > hi + WITHIN || *h < lo - WITHIN,
                    _ => true,
                })
            };
            for other in bodies.iter().filter(|o| !clear(o.lo, o.hi)) {
                for (c, d) in other.sides() {
                    if !clear([c[0].min(d[0]), c[1].min(d[1])], [c[0].max(d[0]), c[1].max(d[1])]) {
                        meets(a, b, c, d, &mut at);
                    }
                }
            }
            at.retain(|t| (0.0..=1.0).contains(t));
            at.sort_by(f64::total_cmp);
            let long = apart(a, b);
            let place = |t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let beside = [-(b[1] - a[1]) / long * BESIDE, (b[0] - a[0]) / long * BESIDE];
            for pair in at.windows(2) {
                let &[from, to] = pair else { continue };
                if (to - from) * long <= WITHIN {
                    continue;
                }
                let m = place((from + to) / 2.0);
                let left = within([m[0] + beside[0], m[1] + beside[1]]);
                let right = within([m[0] - beside[0], m[1] - beside[1]]);
                if left == right {
                    continue;
                }
                let (from, to) = (points.number(place(from)), points.number(place(to)));
                let piece = if left { (from, to) } else { (to, from) };
                if from != to && had.insert(piece) {
                    pieces.push(piece);
                }
            }
        }
    }
    // the pieces end to end
    let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
    for (from, to) in &pieces {
        next.entry(*from).or_default().push(*to);
    }
    let point = |i: usize| points.all.get(i).copied().unwrap_or_default();
    let mut out = Vec::new();
    for (start, _) in &pieces {
        let mut here = *start;
        let mut way: Option<Point> = None;
        let mut loop_of = Vec::new();
        while let Some(to) = next.get_mut(&here).filter(|n| !n.is_empty()) {
            // (where edges touch, on along the one that turns the most to the shape's side: two loops, not one)
            let at = point(here);
            let turn = |to: usize| {
                let p = point(to);
                let d = [p[0] - at[0], p[1] - at[1]];
                way.map_or(0.0, |w| (w[0] * d[1] - w[1] * d[0]).atan2(w[0] * d[0] + w[1] * d[1]))
            };
            let k = (0..to.len()).max_by(|a, b| {
                let of = |i: &usize| to.get(*i).map_or(0.0, |p| turn(*p));
                of(a).total_cmp(&of(b))
            });
            let Some(k) = k else { break };
            let then = to.swap_remove(k);
            loop_of.push(Vec2::new(at[0] as f32, at[1] as f32));
            let p = point(then);
            way = Some([p[0] - at[0], p[1] - at[1]]);
            here = then;
            if here == *start {
                break;
            }
        }
        if loop_of.len() > 2 {
            out.push(loop_of);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Part {
        let f = Figure {
            kind: Kind::Rectangle,
            centre: Vec2::new((x0 + x1) / 2.0, (y0 + y1) / 2.0),
            half: Vec2::new((x1 - x0) / 2.0, (y1 - y0) / 2.0),
            angle: 0.0,
            corner: 0.0,
            points: 5,
            inner: 0.45,
        };
        Part::new(&f, Combine::Join)
    }

    fn shape(parts: Vec<Part>) -> LayerShape {
        LayerShape { parts, fill: Some(0xFF_0000), outline: None, width: 4.0, opacity: 1.0, gradient: None }
    }

    fn area(edges: &[Vec<Vec2>]) -> f32 {
        let twice =
            |e: &Vec<Vec2>| e.iter().zip(e.iter().cycle().skip(1)).map(|(a, b)| a.x * b.y - a.y * b.x).sum::<f32>();
        edges.iter().map(twice).sum::<f32>() / 2.0
    }

    #[test]
    fn two_squares_join_cut_overlap_and_exclude() {
        let (a, b) = (rect(10.0, 10.0, 30.0, 30.0), rect(20.0, 20.0, 40.0, 40.0));
        for (way, wants, loops) in [
            (Combine::Join, 700.0, 1),
            (Combine::CutOut, 300.0, 1),
            (Combine::Overlap, 100.0, 1),
            (Combine::Exclude, 600.0, 2),
        ] {
            let edges = shape(vec![a, Part { combine: way, ..b }]).edges();
            assert!((area(&edges).abs() - wants).abs() < 0.1, "{way:?}: {}", area(&edges));
            assert_eq!(edges.len(), loops, "{way:?}: {edges:?}");
        }
        // one inside the other: a hole; and sides that lie along each other: no seam between them
        let hole = shape(vec![rect(0.0, 0.0, 40.0, 40.0), Part { combine: Combine::CutOut, ..a }]);
        assert!((area(&hole.edges()).abs() - 1200.0).abs() < 0.1 && hole.edges().len() == 2);
        assert!(!hole.takes(Vec2::new(20.0, 20.0), 0.0) && hole.takes(Vec2::new(5.0, 5.0), 0.0));
        let beside = shape(vec![a, rect(30.0, 10.0, 50.0, 30.0)]);
        assert!((area(&beside.edges()).abs() - 800.0).abs() < 0.1 && beside.edges().len() == 1);
        let px = beside.draw(Vec2::ZERO, 1.0, 60, 40);
        assert_eq!(pixel(&px, 20 * 60 + 30), Some([255, 0, 0, 255]));
        // the same one twice, and all of it cut away
        assert!((area(&shape(vec![a, a]).edges()).abs() - 400.0).abs() < 0.1);
        assert!(shape(vec![a, Part { combine: Combine::CutOut, ..a }]).edges().is_empty());
    }

    #[test]
    fn a_shape_of_several_goes_as_one_with_another_and_comes_apart() {
        let far = |x: f32| rect(x, 0.0, x + 20.0, 20.0);
        let mut two = shape(vec![far(0.0), far(60.0)]);
        // where a wide one and both of those are: both, not the last alone
        let mut wide = shape(vec![rect(10.0, 0.0, 70.0, 20.0)]);
        assert!(wide.combine(&two, Combine::Overlap));
        assert!((area(&wide.edges()).abs() - 400.0).abs() < 0.1, "{:?}", wide.edges());
        assert!(two.combine(&wide, Combine::CutOut));
        assert!((area(&two.edges()).abs() - 400.0).abs() < 0.1);
        // taken out one by one, what is left goes on as it went
        let mut left = wide.clone();
        assert!(left.remove(1));
        assert!((area(&left.edges()).abs() - 200.0).abs() < 0.1, "{left:?}");
        assert!(left.remove(1) && !left.remove(0));
        assert!((area(&left.edges()).abs() - 1200.0).abs() < 0.1);
        assert_eq!(
            wide.apart().iter().map(|s| area(&s.edges()).abs().round()).collect::<Vec<_>>(),
            [1200.0, 400.0, 400.0]
        );
        // a line in it keeps its width, and is painted as the rest
        let mut line = shape(vec![far(0.0)]);
        (line.parts[0].kind, line.fill, line.outline, line.width) = (Kind::Line, None, Some(0x00_00FF), 6.0);
        assert!(line.combine(&two, Combine::Join));
        assert_eq!((line.fill, line.outline, line.parts[0].width), (Some(0x00_00FF), None, Some(6.0)));
    }

    /// Figures of every kind, anyhow turned and combined, cover what each pixel's place says they do.
    #[test]
    fn whatever_is_combined_is_what_each_place_says() {
        let kinds = [
            Kind::Rectangle,
            Kind::Ellipse,
            Kind::Triangle,
            Kind::Polygon,
            Kind::Star,
            Kind::Arrow,
            Kind::Heart,
            Kind::Bubble,
        ];
        let ways = [Combine::Join, Combine::CutOut, Combine::Overlap, Combine::Exclude];
        let mut seed = 7u32;
        let mut next = |most: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 12) % most
        };
        for round in 0..60 {
            let parts: Vec<Part> = (0..2 + round % 4)
                .map(|_| {
                    let f = Figure {
                        kind: kinds[next(8) as usize],
                        centre: Vec2::new(40.0 + next(80) as f32, 40.0 + next(80) as f32),
                        half: Vec2::new(12.0 + next(40) as f32, 12.0 + next(40) as f32),
                        // (some square on, their sides along each other)
                        angle: if next(2) == 0 { 0.0 } else { next(628) as f32 / 100.0 },
                        corner: next(3) as f32 / 2.0,
                        points: 3 + next(6),
                        inner: 0.4,
                    };
                    Part::new(&f, ways[next(4) as usize])
                })
                .collect();
            let s = shape(parts);
            let px = s.draw(Vec2::ZERO, 1.0, 160, 160);
            let bodies: Vec<Body> = s.parts.iter().map(|p| Body::of(&p.body(s.width))).collect();
            let mut wrong = 0;
            for y in 1..159 {
                for x in 1..159 {
                    let says = |dx: f64, dy: f64| {
                        let p = [f64::from(x) + dx, f64::from(y) + dy];
                        made(&s.parts, |i| bodies[i].holds(p))
                    };
                    let all = [(0.1, 0.1), (0.9, 0.1), (0.1, 0.9), (0.9, 0.9), (0.5, 0.5)].map(|(dx, dy)| says(dx, dy));
                    let a = pixel(&px, (y * 160 + x) as usize).unwrap()[3];
                    // (only where the whole pixel is one or the other)
                    wrong += usize::from(all == [true; 5] && a < 60 || all == [false; 5] && a > 195);
                }
            }
            assert!(wrong < 4, "round {round}: {wrong} wrong of {:?}", s.parts);
        }
    }

    #[test]
    fn a_shape_moves_turns_and_leans_with_its_layer() {
        let mut star = rect(20.0, 20.0, 60.0, 50.0);
        (star.kind, star.angle) = (Kind::Star, 0.4);
        let mut bubble = rect(50.0, 40.0, 110.0, 80.0);
        bubble.kind = Kind::Bubble;
        let s = shape(vec![star, bubble]);
        let at = |a: f32, b: f32, c: f32, d: f32| Affine { a, b, c, d, e: 5.0, f: 7.0 };
        for (m, leans) in [
            (at(1.0, 0.0, 0.0, 1.0), false),
            (at(0.6, 0.8, -0.8, 0.6), false),
            (at(-1.0, 0.0, 0.0, 1.0), true),
            (at(1.0, 0.0, 0.6, 1.0), true),
            (at(2.0, 0.0, 0.0, 2.0), false),
        ] {
            let to = s.transformed(m).unwrap();
            assert_eq!(!is_still(&to.parts[1].lean), leans, "{m:?}");
            for (was, now) in s.parts.iter().zip(&to.parts) {
                let (was, now) = (was.body(4.0), now.body(4.0));
                let far = |p: Vec2| now.iter().map(|q| q.distance(p)).fold(f32::MAX, f32::min);
                assert!(was.iter().all(|p| far(m.apply(*p)) < 0.05), "{m:?}");
            }
            assert!((to.width - 4.0 * m.scale_factor()).abs() < 1e-3);
        }
    }

    #[test]
    fn what_was_painted_over_a_shape_is_told_from_it() {
        let mut s =
            shape(vec![rect(5.0, 5.0, 35.0, 35.0), Part { combine: Combine::CutOut, ..rect(20.0, 20.0, 40.0, 40.0) }]);
        s.outline = Some(0x00_FF00);
        let whole = IRect::from_size(48, 48);
        let mut px = s.draw(Vec2::ZERO, 1.0, 48, 48);
        assert_eq!(s.drawn_as(whole, &px), Some(s.clone()));
        // filled anew: the same shape, in that colour
        for p in px.as_chunks_mut::<4>().0 {
            if *p == [255, 0, 0, 255] {
                *p = [0, 0, 255, 255];
            }
        }
        assert_eq!(s.drawn_as(whole, &px).map(|s| (s.fill, s.outline)), Some((Some(0x00_00FF), Some(0x00_FF00))));
        let px = s.draw(Vec2::ZERO, 1.0, 48, 48);
        for (x, y, c) in [(12, 12, [9, 9, 9, 255]), (44, 44, [255, 0, 0, 255]), (12, 12, [0; 4])] {
            let mut px = px.clone();
            px.as_chunks_mut::<4>().0[y * 48 + x] = c;
            assert_eq!(s.drawn_as(whole, &px), None, "{x} {y}");
        }
    }

    #[test]
    fn a_gradient_that_fits_goes_on_fitting() {
        use crate::gradient_fill::{Ends, Kind as Way};
        let mut s = shape(vec![rect(10.0, 20.0, 50.0, 60.0)]);
        let v = Vec2::new;
        let g = Gradient {
            kind: Way::Linear,
            from: v(0.0, 0.0),
            to: v(1.0, 0.0),
            stops: Vec::new(),
            ends: Ends::Hold,
            reversed: false,
            vivid: false,
            opacity: 1.0,
        };
        s.fill_with(&g, Some(0.0));
        let line = |s: &LayerShape| s.gradient().map(|g| [g.from.y, g.to.y]).unwrap();
        assert_eq!(line(&s), [20.0, 60.0]);
        s.parts.push(rect(20.0, 50.0, 30.0, 100.0));
        s.refit();
        assert!((line(&s)[1] - 100.0).abs() < 0.01);
        s.fill_with(&g, None);
        assert_eq!(s.gradient(), Some(g));
        let back: LayerShape = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
    }
}
