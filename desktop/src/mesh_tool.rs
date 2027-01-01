//! A mesh warp, as the drawing tool (draw_tool.rs) sets it out: a grid over what is on the layer, its points
//! dragged one by one or several together, or what is between them pulled along.

use egui::{Color32, Pos2, Stroke};
use procraft_core::{CanvasSession, tr};
use procraft_engine::geom::Vec2 as Point;
use procraft_engine::mesh_warp::{MOST_CELLS, MeshWarp};

use crate::icons::{Icon, Part};
use crate::look::{argb, pc};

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

pub const SMOOTH: Icon = line_icon!("warp smooth", "M4 6C9 3 15 9 20 6M4 12C9 9 15 15 20 12M4 18C9 15 15 21 20 18");
pub const STRAIGHT: Icon = line_icon!("warp straight", "M4 7L12 4L20 7M4 13L12 10L20 13M4 19L12 16L20 19");
pub const CHOOSE: Icon = line_icon!(
    "warp choose",
    "M4 7L4 4L7 4M10 4L14 4M17 4L20 4L20 7M20 10L20 14M20 17L20 20L17 20M14 20L10 20M7 20L4 20L4 17M4 14L4 10"
);
pub const RESET: Icon = line_icon!("warp reset", "M4 4L20 4L20 20L4 20ZM4 12L20 12M12 4L12 20");

/// How near a point a press takes it (window points).
const NEAR: f32 = 15.0;
/// Room about what is painted, so that no edge of it is cut where the grid ends.
const ROOM: f32 = 2.0;

/// What a press holds.
#[derive(Clone, Debug, PartialEq)]
enum Held {
    /// The points chosen, from here, where each was.
    Points(Point, Vec<Point>),
    /// What was here, by where in the grid that is, and the grid as it was.
    Pull(Point, (f32, f32), MeshWarp),
    /// A box drawn round points, from here to here, those chosen before it staying so.
    Around(Point, Point, Vec<usize>),
}

#[derive(Default)]
pub struct MeshTool {
    pub warp: Option<MeshWarp>,
    /// The layer it is an effect of, and which one, once it is.
    on: Option<(u64, Option<u32>)>,
    shown: Option<MeshWarp>,
    chosen: Vec<usize>,
    held: Option<Held>,
    /// A drag draws a box round points, wherever it begins.
    pub choosing: bool,
}

impl MeshTool {
    /// Laid over what the current layer has, or the warp it has already (`effect`, or its topmost) taken up;
    /// false if it has nothing to bend.
    pub fn begin(&mut self, session: &CanvasSession, effect: Option<u32>) -> bool {
        *self = MeshTool::default();
        // (what takes an array of its own takes this)
        let Some(layer) = session.arrays_current() else { return false };
        if let Some((effect, warp)) = session.warp_on(layer, effect) {
            (self.on, self.shown, self.warp) = (Some((layer, Some(effect))), Some(warp.clone()), Some(warp));
            return true;
        }
        let Some((lo, hi)) = session.painted_corners(Some(layer)) else { return false };
        let room = Point::new(ROOM, ROOM);
        let warp = MeshWarp::over_box(lo - room, hi + room, 3, 3);
        (self.on, self.warp) = (Some((layer, None)), Some(warp));
        true
    }

    /// Lets go of what is set out: the layer is as it was.
    pub fn close(&mut self, session: &CanvasSession) {
        if let Some((layer, effect)) = self.on.take().filter(|_| self.shown.is_some()) {
            session.keep_warp(layer, effect, None);
        }
        *self = MeshTool::default();
    }

    /// Keeps it as the layer's effect; one that bends nothing makes none.
    pub fn keep(&mut self, session: &CanvasSession) -> bool {
        let (Some((layer, effect)), Some(warp)) = (self.on.take(), self.warp.take()) else { return true };
        self.shown = None;
        let mut still = warp.clone();
        still.reset();
        let kept = (effect.is_some() || still != warp).then_some(&warp);
        session.keep_warp(layer, effect, kept).is_some() || kept.is_none()
    }

    /// The layer shown as it is bent now.
    pub fn show(&mut self, ctx: &egui::Context, session: &CanvasSession) {
        let (Some((layer, effect)), Some(warp)) = (self.on, &self.warp) else { return };
        if self.shown.as_ref() != Some(warp) {
            session.show_warp(layer, effect, warp);
            self.shown = Some(warp.clone());
            ctx.request_repaint();
        }
    }

    /// Set back to `warp`, as a step undone has it.
    pub fn put(&mut self, warp: Option<MeshWarp>) {
        let same = |a: &MeshWarp, b: &MeshWarp| (a.columns, a.rows) == (b.columns, b.rows);
        if !self.warp.as_ref().zip(warp.as_ref()).is_some_and(|(a, b)| same(a, b)) {
            self.chosen.clear();
        }
        (self.warp, self.held) = (warp, None);
    }

    pub fn divide(&mut self, columns: usize, rows: usize) {
        if let Some(warp) = &mut self.warp {
            warp.divide(columns, rows);
            self.chosen.clear();
        }
    }

    pub fn more(&mut self, by: isize) {
        if let Some((columns, rows)) = self.warp.as_ref().map(|w| (w.columns, w.rows)) {
            self.divide(columns.saturating_add_signed(by).max(1), rows.saturating_add_signed(by).max(1));
        }
    }

    pub fn reset(&mut self) {
        self.warp.iter_mut().for_each(MeshWarp::reset);
        self.chosen.clear();
    }

    /// Its sliders: each its name, where it stands (0..1), and what that says.
    pub fn sliders(&self) -> Vec<(&'static str, f32, String)> {
        let Some(w) = &self.warp else { return Vec::new() };
        let at = |n: usize| (n - 1) as f32 / (MOST_CELLS - 1) as f32;
        vec![(tr("Columns"), at(w.columns), w.columns.to_string()), (tr("Rows"), at(w.rows), w.rows.to_string())]
    }

    pub fn slid(&mut self, i: usize, v: f32) {
        let n = 1 + (v * (MOST_CELLS - 1) as f32).round() as usize;
        if let Some((columns, rows)) = self.warp.as_ref().map(|w| (w.columns, w.rows)) {
            if i == 0 { self.divide(n, rows) } else { self.divide(columns, n) }
        }
    }

    fn point_at(&self, at: Pos2, reach: f32, out: &impl Fn(Point) -> Pos2) -> Option<usize> {
        let all = self.warp.as_ref()?.points().iter().enumerate();
        let near = all.map(|(i, p)| (out(*p).distance(at), i)).filter(|(d, _)| *d < NEAR * reach);
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, i)| i)
    }

    pub fn cursor(&self, at: Pos2, p: Point, out: impl Fn(Point) -> Pos2) -> egui::CursorIcon {
        if self.point_at(at, 1.0, &out).is_some() {
            egui::CursorIcon::PointingHand
        } else if self.choosing || self.warp.as_ref().is_none_or(|w| w.locate(p).is_none()) {
            egui::CursorIcon::Crosshair
        } else {
            egui::CursorIcon::Grab
        }
    }

    /// A press at `at` on the window, `p` on the canvas; with Shift a point is chosen beside the others.
    pub fn pressed(&mut self, at: Pos2, p: Point, shift: bool, reach: f32, out: impl Fn(Point) -> Pos2) {
        let taken = self.point_at(at, reach, &out);
        let Some(warp) = &self.warp else { return };
        if let Some(i) = taken {
            let had = self.chosen.contains(&i);
            if !had && !shift {
                self.chosen.clear();
            }
            if !had {
                self.chosen.push(i);
            } else if shift {
                self.chosen.retain(|k| *k != i);
            }
            let was = self.chosen.iter().filter_map(|k| warp.points().get(*k)).copied().collect();
            self.held = Some(Held::Points(p, was));
            return;
        }
        let within = warp.locate(p).filter(|_| !self.choosing && !shift);
        self.held = Some(match within {
            Some(held) => Held::Pull(p, held, warp.clone()),
            None => Held::Around(p, p, if shift { std::mem::take(&mut self.chosen) } else { Vec::new() }),
        });
    }

    pub fn dragged(&mut self, p: Point) {
        let Some(warp) = &mut self.warp else { return };
        match &mut self.held {
            Some(Held::Points(from, was)) => {
                for (i, w) in self.chosen.iter().zip(was) {
                    warp.bring(*i, *w + (p - *from));
                }
            }
            Some(Held::Pull(from, held, was)) => {
                let mut to = was.clone();
                to.pull(*held, p - *from);
                *warp = to;
            }
            Some(Held::Around(from, to, before)) => {
                *to = p;
                let (lo, hi) =
                    (Point::new(from.x.min(p.x), from.y.min(p.y)), Point::new(from.x.max(p.x), from.y.max(p.y)));
                let within = |q: &Point| q.x >= lo.x && q.x <= hi.x && q.y >= lo.y && q.y <= hi.y;
                self.chosen.clone_from(before);
                let around = warp.points().iter().enumerate().filter(|(_, q)| within(q)).map(|(i, _)| i);
                self.chosen.extend(around.filter(|i| !before.contains(i)));
            }
            None => {}
        }
    }

    pub fn let_go(&mut self) {
        if let Some(Held::Around(from, to, _)) = &self.held
            && from == to
        {
            // (tapped beside them all)
            self.chosen.clear();
        }
        self.held = None;
    }

    /// The grid over the canvas, its points and those chosen.
    pub fn marks(&self, painter: &egui::Painter, out: impl Fn(Point) -> Pos2) {
        let Some(warp) = &self.warp else { return };
        let shade = Color32::from_black_alpha(80);
        let lines: Vec<Vec<Pos2>> = warp.lines().iter().map(|l| l.iter().map(|p| out(*p)).collect()).collect();
        for (width, ink) in [(2.6, shade), (1.2, Color32::from_white_alpha(230))] {
            for line in &lines {
                painter.add(egui::Shape::line(line.clone(), Stroke::new(width, ink)));
            }
        }
        for (i, p) in warp.points().iter().enumerate() {
            let at = out(*p);
            let chosen = self.chosen.contains(&i);
            painter.circle_filled(at, if chosen { 7.5 } else { 6.0 }, shade);
            painter.circle_filled(at, if chosen { 6.5 } else { 5.0 }, Color32::WHITE);
            painter.circle_filled(at, if chosen { 4.5 } else { 3.0 }, argb(pc::ACCENT));
        }
        if let Some(Held::Around(from, to, _)) = &self.held {
            let corners = [*from, Point::new(to.x, from.y), *to, Point::new(from.x, to.y)].map(&out);
            let blue = argb(pc::ACCENT);
            painter.add(egui::Shape::convex_polygon(
                corners.to_vec(),
                blue.gamma_multiply(0.12),
                Stroke::new(1.2, blue),
            ));
        }
    }
}
