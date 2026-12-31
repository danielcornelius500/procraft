//! Arrays, as the drawing tool (draw_tool.rs) sets them out: what is on the layer repeated, seen as it
//! will be before it is painted, its one handle dragged from anywhere on the canvas.

use egui::{Color32, Pos2, pos2};
use procraft_core::{ArrayOf, CanvasSession, tr};
use procraft_engine::array::{Array, Curve, Kind, MOST, MOST_POINTS};
use procraft_engine::geom::{Affine, Vec2 as Point};

use crate::icons::{Icon, Part};

macro_rules! line_icon {
    ($name:literal, $d:literal) => {
        Icon {
            name: $name,
            width: 24.0,
            height: 24.0,
            parts: &[Part { d: $d, stroke: 1.5, fill: false, even_odd: false }],
        }
    };
}

pub const ARRAY_ICON: Icon = line_icon!(
    "bar array",
    "M4 4L9.5 4L9.5 9.5L4 9.5ZM14.5 4L20 4L20 9.5L14.5 9.5ZM4 14.5L9.5 14.5L9.5 20L4 20ZM14.5 14.5L20 14.5L20 20L14.5 20Z"
);
pub const KINDS: [(Kind, &str, Icon); 6] = [
    (
        Kind::Line,
        "Line",
        line_icon!(
            "array line",
            "M3 9.5L7.5 9.5L7.5 14L3 14ZM9.8 9.5L14.2 9.5L14.2 14L9.8 14ZM16.5 9.5L21 9.5L21 14L16.5 14Z"
        ),
    ),
    (
        Kind::Grid,
        "Grid",
        line_icon!(
            "array grid",
            "M4 4L9.5 4L9.5 9.5L4 9.5ZM14.5 4L20 4L20 9.5L14.5 9.5ZM4 14.5L9.5 14.5L9.5 20L4 20ZM14.5 14.5L20 14.5L20 20L14.5 20Z"
        ),
    ),
    (
        Kind::Radial,
        "Radial",
        line_icon!(
            "array radial",
            "M10.2 3.5L13.8 3.5L13.8 7L10.2 7ZM10.2 17L13.8 17L13.8 20.5L10.2 20.5ZM3.5 10.2L7 10.2L7 13.8L3.5 13.8ZM17 10.2L20.5 10.2L20.5 13.8L17 13.8Z"
        ),
    ),
    (
        Kind::Step,
        "Object",
        line_icon!(
            "array object",
            "M3 13L10 13L10 20L3 20ZM11.5 8.5L16.5 8.5L16.5 13.5L11.5 13.5ZM18 4.5L21 4.5L21 7.5L18 7.5Z"
        ),
    ),
    (
        Kind::Curve,
        "Curve",
        line_icon!(
            "array curve",
            "M2.5 15L6.5 15L6.5 19L2.5 19ZM6.6 9L10.6 9L10.6 13L6.6 13ZM12.5 5.5L16.5 5.5L16.5 9.5L12.5 9.5ZM17.5 10.5L21.5 10.5L21.5 14.5L17.5 14.5Z"
        ),
    ),
    (
        Kind::Scatter,
        "Scatter",
        line_icon!(
            "array scatter",
            "M4 5L8 4L9 8L5 9ZM14 3.5L18 5.5L16 9L12.5 7.5ZM5 14.5L9 13L10.5 17L6.5 18.5ZM15 13L20 14.5L18.5 19.5L13.5 18Z"
        ),
    ),
];

/// The longest side what is repeated is seen at (pixels).
const SEEN_SIDE: usize = 900;

pub struct ArrayTool {
    pub array: Array,
    pub own_layers: bool,
    of: Option<ArrayOf>,
    /// The middle of what is repeated.
    middle: Point,
    /// The layer it is an effect of, and which of its effects it is, once it is one: shown there as it
    /// is set out, the artwork changed only when it is kept.
    on: Option<(u64, Option<u32>)>,
    shown: Option<Array>,
    /// The point of a curve chosen, to be taken off it.
    pub point: Option<usize>,
    seen: Option<egui::TextureHandle>,
}

impl Default for ArrayTool {
    fn default() -> ArrayTool {
        ArrayTool {
            array: Array::plain(),
            own_layers: false,
            of: None,
            middle: Point::new(0.0, 0.0),
            on: None,
            shown: None,
            point: None,
            seen: None,
        }
    }
}

impl ArrayTool {
    /// Takes what the current layer has, on a canvas of `size`; false if that is nothing.
    /// An array the layer has already (`effect`, or its topmost) is taken up as it is.
    pub fn begin(&mut self, ctx: &egui::Context, session: &CanvasSession, size: Point, effect: Option<u32>) -> bool {
        self.of = session.array_of();
        (self.shown, self.point, self.own_layers) = (None, None, false);
        let Some(of) = &self.of else { return false };
        self.middle = Point::new((of.rect.x0 + of.rect.x1) as f32 / 2.0, (of.rect.y0 + of.rect.y1) as f32 / 2.0);
        self.on = session.arrays_current().map(|layer| (layer, None));
        let had = self.on.and_then(|(layer, _)| session.array_on(layer, effect));
        let (w, h) = (of.rect.width() as usize, of.rect.height() as usize);
        // seen smaller where it is big: the mean of as many pixels a side
        let k = w.max(h).div_ceil(SEEN_SIDE).max(1);
        let (sw, sh) = (w.div_ceil(k), h.div_ceil(k));
        let mut small = Vec::with_capacity(sw * sh * 4);
        for y in 0..sh {
            for x in 0..sw {
                let (mut sum, mut n) = ([0u32; 4], 0u32);
                for row in of.pixels.chunks(w.max(1)).skip(y * k).take(k) {
                    for px in row.iter().skip(x * k).take(k) {
                        n += 1;
                        for (s, c) in sum.iter_mut().zip(px) {
                            *s += u32::from(*c);
                        }
                    }
                }
                small.extend(sum.map(|s| (s / n.max(1)) as u8));
            }
        }
        let image = egui::ColorImage::from_rgba_premultiplied([sw, sh], &small);
        self.seen = Some(ctx.load_texture("arrayed", image, egui::TextureOptions::LINEAR));
        match had {
            Some((effect, array, middle)) => {
                (self.array, self.middle) = (array, middle);
                self.on = self.on.map(|(layer, _)| (layer, Some(effect)));
            }
            None => self.lay(size),
        }
        true
    }

    /// Lets go of what is set out: a layer it was shown on is as it was.
    pub fn close(&mut self, session: &CanvasSession) {
        if let Some((layer, effect)) = self.on.take().filter(|_| self.shown.is_some()) {
            session.keep_array(layer, effect, None);
        }
        self.shown = None;
        self.of = None;
        self.seen = None;
    }

    fn middle(&self) -> Point {
        self.middle
    }

    /// Whether it is an effect of its layer: not where it is of what is selected, or each copy goes on
    /// a layer of its own.
    fn is_effect(&self) -> bool {
        self.on.is_some() && !self.own_layers
    }

    /// Sets the copies out about the canvas, as each kind begins.
    fn lay(&mut self, size: Point) {
        let Some(of) = &self.of else { return };
        let (w, h) = (of.rect.width() as f32, of.rect.height() as f32);
        let m = self.middle();
        let a = &mut self.array;
        // towards the side with the more room, side by side, closer where they wouldn't all fit
        let towards = |at: f32, long: f32, all: f32, n: u32| {
            let (way, room) = if all - at >= at { (1.0, all - at) } else { (-1.0, at) };
            let n = n.saturating_sub(1).max(1) as f32;
            way * (long * 1.1).min(((room - long / 2.0) / n).max(long * 0.15)).max(1.0)
        };
        let step = match a.kind {
            Kind::Grid => Point::new(towards(m.x, w, size.x, a.columns), towards(m.y, h, size.y, a.rows)),
            Kind::Step => Point::new(towards(m.x, w, size.x, a.count) * 0.8, 0.0),
            _ => Point::new(towards(m.x, w, size.x, a.count), 0.0),
        };
        a.step = step;
        a.spread = size * 0.4;
        a.centre = size * 0.5;
        if a.centre.distance(m) < w.max(h) * 0.6 {
            // (on the canvas, over or under it, whichever has the more room)
            let far = (h * 1.2).min(size.y * 0.35);
            a.centre = m + Point::new(0.0, if m.y > size.y / 2.0 { -far } else { far });
        }
        if a.kind == Kind::Curve {
            // a gentle wave towards the side with the more room
            let across = Point::new(if size.x - m.x >= m.x { size.x - m.x } else { -m.x }, 0.0) * 0.8;
            let up = Point::new(0.0, if m.y > size.y / 2.0 { -1.0 } else { 1.0 } * size.y * 0.18);
            a.curve = Curve::through([across * 0.33 + up, across * 0.66 - up * 0.3, across + up * 0.5]);
        }
        if a.kind == Kind::Step && a.turn == 0.0 && a.size == 1.0 {
            (a.turn, a.size) = (std::f32::consts::PI / 12.0, 0.9);
        }
    }

    pub fn choose(&mut self, kind: Kind, size: Point) {
        self.array.kind = kind;
        self.array.count = match kind {
            Kind::Line => 5,
            Kind::Radial | Kind::Step => 8,
            Kind::Curve => 10,
            _ => 20,
        };
        self.lay(size);
    }

    pub fn copies(&self) -> Vec<(Affine, f32)> {
        self.array.copies(self.middle())
    }

    /// Paints it; how many layers it added, or none with no room for them.
    pub fn keep(&mut self, session: &CanvasSession) -> bool {
        let Some(of) = self.of.take() else { return true };
        if self.is_effect() {
            let Some((layer, effect)) = self.on.take() else { return true };
            self.shown = None;
            return session.keep_array(layer, effect, Some((&self.array, self.middle))).is_some();
        }
        if !self.own_layers && session.paints_current() {
            return session.array_selected(&of, &self.array, self.middle);
        }
        let copies = self.array.copies(self.middle);
        self.close(session);
        session.draw_array(&of, &copies, self.own_layers).is_some()
    }

    /// What its handle moves: where it is now (canvas pixels), and where the line to it begins.
    pub fn handle(&self) -> Option<(Point, Point)> {
        let (a, m) = (&self.array, self.middle());
        self.of.as_ref()?;
        Some(match a.kind {
            Kind::Line => (m, m + a.step * a.count.saturating_sub(1).max(1) as f32),
            Kind::Grid => {
                let (x, y) = (a.columns.saturating_sub(1).max(1) as f32, a.rows.saturating_sub(1).max(1) as f32);
                (m, m + Point::new(a.step.x * x, a.step.y * y))
            }
            Kind::Radial => (m, a.centre),
            Kind::Step => (m, m + a.step),
            Kind::Scatter => (m, m + a.spread),
            Kind::Curve => return None,
        })
    }

    /// Its handle brought to `to`.
    pub fn bring(&mut self, to: Point) {
        let m = self.middle();
        let a = &mut self.array;
        let d = to - m;
        match a.kind {
            Kind::Line => a.step = d * (1.0 / a.count.saturating_sub(1).max(1) as f32),
            Kind::Grid => {
                let (x, y) = (a.columns.saturating_sub(1).max(1) as f32, a.rows.saturating_sub(1).max(1) as f32);
                a.step = Point::new(d.x / x, d.y / y);
            }
            Kind::Radial => a.centre = to,
            Kind::Step => a.step = d,
            Kind::Scatter => a.spread = Point::new(d.x.abs(), d.y.abs()),
            Kind::Curve => {}
        }
    }

    /// The points a curve goes through, on the canvas; none for another kind.
    pub fn points(&self) -> Vec<Point> {
        let curve = (self.array.kind == Kind::Curve).then_some(&self.array.curve);
        curve.map(|c| c.points().iter().map(|p| self.middle + *p).collect()).unwrap_or_default()
    }

    /// The curve itself, on the canvas, each place on it with the stretch it is of.
    pub fn line(&self) -> Vec<(Point, usize)> {
        if self.array.kind != Kind::Curve {
            return Vec::new();
        }
        self.array.curve.lines().into_iter().map(|(p, i)| (self.middle + p, i)).collect()
    }

    /// Point `i` of a curve brought to `to`.
    pub fn bring_point(&mut self, i: usize, to: Point) {
        let mut points = self.points();
        if let Some(p) = points.get_mut(i) {
            *p = to;
            self.set_points(&points);
        }
    }

    /// A point more at `to`, as the `i`th; which it is, unless there are as many as a curve has.
    pub fn add_point(&mut self, i: usize, to: Point) -> Option<usize> {
        let mut points = self.points();
        if points.len() >= MOST_POINTS {
            return None;
        }
        let i = i.min(points.len());
        points.insert(i, to);
        self.set_points(&points);
        self.point = Some(i);
        self.point
    }

    /// The point chosen (or the last) taken off a curve, which keeps one at least.
    pub fn remove_point(&mut self) {
        let mut points = self.points();
        if points.len() > 1 {
            points.remove(self.point.take().unwrap_or(usize::MAX).min(points.len() - 1));
            self.set_points(&points);
        }
    }

    fn set_points(&mut self, points: &[Point]) {
        let m = self.middle;
        self.array.curve = Curve::through(points.iter().map(|p| *p - m));
    }

    /// One more copy, or one fewer: a grid's columns and rows. The handle stays where it is.
    pub fn more(&mut self, by: i32) {
        let held = self.handle();
        let to = |n: u32, least: u32, most: u32| n.saturating_add_signed(by).clamp(least, most);
        let a = &mut self.array;
        if a.kind == Kind::Grid {
            (a.columns, a.rows) = (to(a.columns, 1, 20), to(a.rows, 1, 20));
        } else {
            a.count = to(a.count, 2, 100.min(MOST));
        }
        if let (Some((_, at)), Kind::Line | Kind::Grid) = (held, self.array.kind) {
            self.bring(at);
        }
    }

    /// The copies over the canvas, each point of it on the window as `out` says; the first is there.
    /// An effect's are drawn by the canvas, as they will be.
    pub fn see(&mut self, ctx: &egui::Context, session: &CanvasSession, out: impl Fn(Point) -> Pos2) {
        if let Some((layer, effect)) = self.on {
            if self.is_effect() {
                if self.shown != Some(self.array) {
                    session.show_array(layer, effect, &self.array, self.middle);
                    self.shown = Some(self.array);
                    ctx.request_repaint();
                }
                return;
            }
            if self.shown.take().is_some() {
                session.keep_array(layer, effect, None);
            }
        }
        let (Some(of), Some(seen)) = (&self.of, &self.seen) else { return };
        let r = of.rect;
        let mut mesh = egui::Mesh::with_texture(seen.id());
        for (m, shows) in self.copies().iter().skip(1) {
            let first = mesh.vertices.len() as u32;
            let sides =
                [(r.x0, r.y0, 0.0, 0.0), (r.x1, r.y0, 1.0, 0.0), (r.x1, r.y1, 1.0, 1.0), (r.x0, r.y1, 0.0, 1.0)];
            for (x, y, u, v) in sides {
                let pos = out(m.apply(Point::new(x as f32, y as f32)));
                let color = Color32::WHITE.gamma_multiply(*shows);
                mesh.vertices.push(egui::epaint::Vertex { pos, uv: pos2(u, v), color });
            }
            mesh.add_triangle(first, first + 1, first + 2);
            mesh.add_triangle(first, first + 2, first + 3);
        }
        ctx.layer_painter(egui::LayerId::background()).add(egui::Shape::mesh(mesh));
    }

    /// Its sliders: each its name, where it stands (0..1) and what that says.
    pub fn sliders(&self) -> Vec<(&'static str, f32, String)> {
        let a = &self.array;
        let percent = |v: f32| format!("{}%", (v * 100.0).round() as i32);
        let count = |v: u32, most: f32| ((v.saturating_sub(1)) as f32 / (most - 1.0)).sqrt();
        let mut out = Vec::new();
        if a.kind == Kind::Grid {
            out.push((tr("Columns"), count(a.columns, 20.0), a.columns.to_string()));
            out.push((tr("Rows"), count(a.rows, 20.0), a.rows.to_string()));
        } else {
            out.push((tr("Copies"), count(a.count, 100.0), a.count.to_string()));
        }
        match a.kind {
            Kind::Radial => out.push((tr("Sweep"), a.sweep, format!("{}°", (a.sweep * 360.0).round() as i32))),
            Kind::Step => {
                let degrees = a.turn.to_degrees();
                out.push((tr("Turn each"), degrees / 360.0 + 0.5, format!("{}°", degrees.round() as i32)));
                out.push((tr("Size each"), (a.size - 0.5).clamp(0.0, 1.0), percent(a.size)));
            }
            Kind::Scatter => {
                out.push((tr("Variety"), a.unalike, percent(a.unalike)));
                out.push((tr("Shuffle"), (a.seed % 100) as f32 / 99.0, (a.seed % 100).to_string()));
            }
            _ => {}
        }
        out.push((tr("Fade"), a.fade, percent(a.fade)));
        out
    }

    pub fn slid(&mut self, name: &str, v: f32) {
        let held = self.handle();
        let count = |most: f32| (1.0 + v * v * (most - 1.0)).round() as u32;
        let a = &mut self.array;
        if name == tr("Columns") {
            a.columns = count(20.0);
        } else if name == tr("Rows") {
            a.rows = count(20.0);
        } else if name == tr("Copies") {
            a.count = count(100.0).max(2);
        } else if name == tr("Sweep") {
            a.sweep = v;
        } else if name == tr("Turn each") {
            a.turn = ((v - 0.5) * 360.0).round().to_radians();
        } else if name == tr("Size each") {
            a.size = ((v + 0.5) * 100.0).round() / 100.0;
        } else if name == tr("Variety") {
            a.unalike = v;
        } else if name == tr("Shuffle") {
            a.seed = (v * 99.0).round() as u32;
        } else {
            a.fade = v;
        }
        if let (Some((_, at)), Kind::Line | Kind::Grid) = (held, self.array.kind) {
            self.bring(at);
        }
    }

    /// Its switches: their names, and whether each is on.
    pub fn switches(&self) -> Vec<(&'static str, bool)> {
        let mut out = vec![(tr("Each on its own layer"), self.own_layers)];
        match self.array.kind {
            Kind::Radial => out.push((tr("Turn the copies"), self.array.turns)),
            Kind::Curve => out.push((tr("Follow the curve"), self.array.turns)),
            _ => {}
        }
        out
    }

    pub fn switched(&mut self, i: usize) {
        if i == 0 { self.own_layers = !self.own_layers } else { self.array.turns = !self.array.turns }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(kind: Kind) -> ArrayTool {
        let rect = procraft_engine::geom::IRect::new(10, 10, 30, 30);
        let mut t = ArrayTool {
            of: Some(ArrayOf { rect, pixels: vec![[255; 4]; 400] }),
            middle: Point::new(20.0, 20.0),
            ..ArrayTool::default()
        };
        t.choose(kind, Point::new(400.0, 300.0));
        t
    }

    #[test]
    fn the_handle_goes_where_it_is_brought_and_stays_as_copies_are_added() {
        for kind in [Kind::Line, Kind::Grid, Kind::Radial, Kind::Step, Kind::Scatter] {
            let mut t = tool(kind);
            let to = Point::new(210.0, 150.0);
            t.bring(to);
            assert!(t.handle().unwrap().1.distance(to) < 0.01, "{kind:?}");
            t.more(1);
            assert!(t.handle().unwrap().1.distance(to) < 0.01, "{kind:?}");
        }
        let mut t = tool(Kind::Line);
        t.bring(Point::new(220.0, 20.0));
        let last = t.copies().last().unwrap().0.apply(Point::new(20.0, 20.0));
        assert!(last.distance(Point::new(220.0, 20.0)) < 0.01);
    }

    #[test]
    fn a_curve_s_points_are_added_brought_and_taken_off() {
        let mut t = tool(Kind::Curve);
        assert_eq!((t.points().len(), t.handle()), (3, None));
        let to = Point::new(150.0, 250.0);
        assert_eq!(t.add_point(1, to), Some(1));
        assert!(t.points()[1].distance(to) < 0.01 && t.line().iter().any(|(p, _)| p.distance(to) < 0.01));
        t.bring_point(1, Point::new(160.0, 240.0));
        assert!(t.points()[1].distance(Point::new(160.0, 240.0)) < 0.01);
        t.remove_point();
        assert_eq!(t.points().len(), 3);
        (0..9).for_each(|_| t.remove_point());
        assert_eq!(t.points().len(), 1);
        while t.add_point(99, to).is_some() {}
        assert_eq!(t.points().len(), MOST_POINTS);
    }

    #[test]
    fn it_begins_on_the_canvas() {
        for kind in [Kind::Line, Kind::Grid, Kind::Curve] {
            for (m, _) in tool(kind).copies() {
                let p = m.apply(Point::new(20.0, 20.0));
                assert!((0.0..400.0).contains(&p.x) && (0.0..300.0).contains(&p.y), "{kind:?} {p:?}");
            }
        }
    }
}
