//! Transforming a layer's content: the box drawn around it, and how its handles, the toolbar's
//! actions and undo change where the content goes.
//!
//! The content's place is the quad its source rectangle's corners are carried to; the box is
//! usually that quad, but turning the box alone (the node below it) leaves the content where it is
//! and fits the box around it at the new angle. Every change to the box carries the content with
//! it through the map from the old box to the new one.
//!
//! A warp lays a 4 × 4 mesh (`warp.rs`) over the content; once there is one it places the content,
//! and the box is its corners.

use crate::geom::{Affine, Homography, Vec2};
use crate::warp::{self, Mesh};

/// How the box's handles change the content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransformMode {
    /// Corners and edges stretch the box along its own axes.
    Freeform,
    /// Corners and edges scale the box, keeping its proportions.
    Uniform,
    /// Corners move on their own; edges move both their corners.
    Distort,
    /// The content is bent through a mesh: its points, or the surface between them, are dragged.
    Warp,
}

/// What a drag holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// A corner node: 0 top left, 1 top right, 2 bottom right, 3 bottom left.
    Corner(u8),
    /// The node in the middle of an edge: 0 top, 1 right, 2 bottom, 3 left.
    Edge(u8),
    /// The node above the box: turns the content about the box's centre (the pivot, pinned).
    Rotate,
    /// The node below the box: turns the box alone, which then fits the content again.
    TurnBox,
    /// Anywhere else: moves the content (in a warp, drags the mesh's surface under the touch).
    Move,
    /// One of a warp's 16 control points, row by row.
    Mesh(u8),
    /// The pivot: the point turns, scales and flips are about while pinned. Dragged, the content
    /// stays.
    Pivot,
}

/// Four corners: top left, top right, bottom right, bottom left.
pub type Quad = [Vec2; 4];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Placement {
    content: Quad,
    frame: Quad,
    warp: Option<Mesh>,
    /// Where the pivot was put (canvas pixels): it goes with the content. None: at the box's
    /// centre, wherever that is. Turns, scales and flips are about it only while the transform is
    /// [`Transform::pinned`].
    pivot: Option<Vec2>,
}

/// An open transform.
#[derive(Clone, Debug)]
pub struct Transform {
    source: Quad,
    /// The convex hull of the content's pixels, in source coordinates.
    hull: Vec<Vec2>,
    now: Placement,
    history: Vec<Placement>,
    /// The changes taken back, to be made again.
    undone: Vec<Placement>,
    /// Turns, scales and flips are all about the pivot, wherever it is; else turns and flips are
    /// about the box's centre, and a handle scales about the one across from it.
    pinned: bool,
    /// The handle held, where the drag started and the placement then.
    drag: Option<(Handle, Vec2, Placement)>,
    /// Lines a moved box snaps onto besides the canvas's own (canvas pixels): other layers'
    /// edges and middles, across (x) and down (y).
    snap_lines: (Vec<f32>, Vec<f32>),
    /// The lines (an x and a y, canvas pixels) the box held in a move has snapped onto now.
    snapped: [Option<f32>; 2],
}

/// What a drag is pulled towards.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Guides {
    /// Moves keep to 15° directions once past `lock_after`, and turns to 15° steps.
    pub magnetics: bool,
    /// How far (canvas pixels) a move goes before its direction locks.
    pub lock_after: f32,
    /// A moved box's edges and centre this near (canvas pixels) the canvas's edges or centre go
    /// onto them; none for no snapping.
    pub snap: Option<f32>,
    /// The canvas's size.
    pub canvas: Vec2,
    /// The pivot held this near (canvas pixels) the box's centre, a corner or the middle of an
    /// edge goes onto it.
    pub pivot_reach: f32,
}

/// Smallest scale a handle can bring the box to.
const MIN_SCALE: f32 = 0.01;

/// How near a handle the pivot may be (as a part of the box's side) and still be scaled about:
/// nearer, the least drag would scale without end, so the handle, pinned there, stays along that
/// side.
const PIVOT_CLEAR: f32 = 0.02;

/// How much one pinch can scale what the box holds, from where the fingers took it: down to
/// 1/1024 and up to 1024 times.
const PINCH_SCALE: (f32, f32) = (1.0 / 1024.0, 1024.0);

/// The step magnetics keeps directions and turns to.
const MAGNETIC_STEP: f32 = std::f32::consts::PI / 12.0;

impl Transform {
    /// A transform of the content inside the rectangle (`x`, `y`, `width`, `height`, canvas
    /// pixels) whose pixels' convex hull is `hull`.
    pub fn new(x: f32, y: f32, width: f32, height: f32, hull: Vec<Vec2>) -> Transform {
        let source =
            [Vec2::new(x, y), Vec2::new(x + width, y), Vec2::new(x + width, y + height), Vec2::new(x, y + height)];
        let now = Placement { content: source, frame: source, warp: None, pivot: None };
        Transform {
            source,
            hull,
            now,
            history: Vec::new(),
            undone: Vec::new(),
            pinned: false,
            drag: None,
            snap_lines: (Vec::new(), Vec::new()),
            snapped: [None; 2],
        }
    }

    /// Other things a moved box snaps onto: their bounds (`x`, `y`, `width`, `height`, canvas
    /// pixels), by their edges and middles.
    pub fn set_snap_targets(&mut self, bounds: &[[f32; 4]]) {
        let ok = |v: &f32| v.is_finite();
        self.snap_lines = (
            bounds.iter().flat_map(|&[x, _, w, _]| [x, x + w / 2.0, x + w]).filter(ok).collect(),
            bounds.iter().flat_map(|&[_, y, _, h]| [y, y + h / 2.0, y + h]).filter(ok).collect(),
        );
    }

    /// The source rectangle's corners.
    pub fn source(&self) -> Quad {
        self.source
    }

    /// Where the source rectangle's corners are now.
    pub fn content(&self) -> Quad {
        self.now.content
    }

    /// Where the source rectangle's corners go as the content's pixels are drawn: where the
    /// content is, except that content only moved, turned by quarter turns or mirrored (its size
    /// and shape as they were, no warp) goes the nearest whole number of pixels, halves away from
    /// zero. Every pixel then lands on a pixel and is drawn as it was, whatever the filter, so
    /// moving a drawing never softens it.
    pub fn placed(&self) -> Quad {
        match self.now.warp {
            Some(_) => self.now.content,
            None => whole_pixel_move(self.source, self.now.content).unwrap_or(self.now.content),
        }
    }

    /// The box shown around the content.
    pub fn frame(&self) -> Quad {
        self.now.frame
    }

    /// Whether turns, scales and flips are about the pivot.
    pub fn pinned(&self) -> bool {
        self.pinned
    }

    /// Has turns, scales and flips be about the pivot (where it was last put, else the box's
    /// centre), or as they are without one. Nothing moves, so it is no step to take back.
    pub fn set_pinned(&mut self, pinned: bool) {
        self.pinned = pinned;
    }

    /// The point `p` turns about: the pivot while pinned, else the box's centre.
    fn turned_about(&self, p: &Placement) -> Vec2 {
        if self.pinned { pivot_of(p) } else { centre(p.frame) }
    }

    /// The pivot: where it was put, else the box's centre.
    pub fn pivot(&self) -> Vec2 {
        pivot_of(&self.now)
    }

    /// Whether the pivot was moved from the box's centre.
    pub fn pivot_moved(&self) -> bool {
        self.now.pivot.is_some()
    }

    /// Puts the pivot back at the box's centre.
    pub fn centre_pivot(&mut self) {
        self.change(|p| Some(Placement { pivot: None, ..*p }));
    }

    /// The warp's mesh, once there is one.
    pub fn warp(&self) -> Option<Mesh> {
        self.now.warp
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    /// Lays a warp's mesh evenly over the content, unless there is one already (not a step of its
    /// own: nothing moves). A warp has no pivot: one moved before goes back to the centre.
    pub fn start_warp(&mut self) {
        self.now.pivot = None;
        if self.now.warp.is_none() {
            self.now.warp = Some(warp::over_quad(self.now.content));
            self.now.frame = self.now.content;
        }
    }

    /// A drag of `handle` starts at canvas point `at`.
    pub fn grab(&mut self, handle: Handle, at: Vec2) {
        self.drag = Some((handle, at, self.now));
    }

    /// The drag reached canvas point `to`, in `mode`, pulled by `guides`. Returns whether
    /// anything moved.
    pub fn drag(&mut self, mode: TransformMode, to: Vec2, guides: &Guides) -> bool {
        let Some((handle, from, start)) = self.drag else { return false };
        if !to.is_finite() {
            return false;
        }
        let next = self.dragged(handle, mode, from, to, start, guides).unwrap_or(start);
        let moved = next != self.now;
        self.now = next;
        // a moved box sitting on a line it snaps to shows that line while held
        self.snapped = match (handle, guides.snap) {
            (Handle::Move, Some(_)) => lines_under(next.frame, guides.canvas, &self.snap_lines),
            _ => [None; 2],
        };
        moved
    }

    /// Two fingers held the content from `from` and have reached `to` (canvas points, each pair
    /// the same two fingers): it goes with them, moved, turned and scaled as a whole from where
    /// [`Transform::grab`] took it, the box with it (a box stays the shape it is, whatever the
    /// mode). Returns whether anything moved.
    pub fn pinch(&mut self, from: [Vec2; 2], to: [Vec2; 2]) -> bool {
        let Some((_, _, start)) = self.drag else { return false };
        let (was, now) = (from[1] - from[0], to[1] - to[0]);
        if !(from.iter().chain(&to).all(|p| p.is_finite()) && was.length() > 1e-3 && now.length() > 1e-3) {
            return false;
        }
        let (middle_was, middle) = (from[0].lerp(from[1], 0.5), to[0].lerp(to[1], 0.5));
        let spread = now.length() / was.length();
        let scale = if spread.is_nan() { PINCH_SCALE.0 } else { spread.clamp(PINCH_SCALE.0, PINCH_SCALE.1) };
        let m = Affine::translate(Vec2::ZERO - middle_was)
            .then(Affine::scale(scale))
            .then(Affine::rotate(angle(now) - angle(was)))
            .then(Affine::translate(middle));
        let next = map_placement(&start, m);
        // pinched again and again, the content could go past what can be drawn (to a point, or out
        // past any number): it stays where the last step that could be drawn left it
        if !self.drawable(&next) {
            return false;
        }
        let moved = next != self.now;
        self.now = next;
        moved
    }

    /// Whether content placed as in `p` can be drawn: every point a number, the box's sides too,
    /// and its pixels found again from where they go (the map from the source to its place
    /// undoes).
    fn drawable(&self, p: &Placement) -> bool {
        let finite =
            p.content.iter().chain(&p.frame).chain(p.warp.iter().flatten()).chain(&p.pivot).all(|v| v.is_finite());
        let [a, b, _, d] = p.frame;
        finite
            && a.distance(b).is_finite()
            && a.distance(d).is_finite()
            && Homography::quad_to_quad(p.content, self.source).is_some()
    }

    /// The lines (x across, y down, canvas pixels) the box held in a move has snapped onto: shown
    /// as guides until it is let go.
    pub fn snapped(&self) -> [Option<f32>; 2] {
        self.snapped
    }

    /// The drag ends; a change is kept as an undo step.
    pub fn release(&mut self) {
        self.snapped = [None; 2];
        if let Some((_, _, start)) = self.drag.take()
            && start != self.now
        {
            self.history.push(start);
            self.undone.clear();
        }
    }

    /// The drag is abandoned (a second finger came down): the box goes back.
    pub fn cancel_drag(&mut self) {
        self.snapped = [None; 2];
        if let Some((_, _, start)) = self.drag.take() {
            self.now = start;
        }
    }

    /// Mirrors the content across the box's upright axis; pinned, across the pivot, which takes the
    /// box to its other side.
    pub fn flip_horizontal(&mut self) {
        let [a, b, c, d] = self.now.frame;
        let pinned = self.pinned;
        self.change(|p| {
            let content = carry(p, [b, a, d, c])?;
            // a mesh mirrors by taking its columns in the other order
            let warp =
                p.warp.map(|m| std::array::from_fn(|k| m.get(k / 4 * 4 + 3 - k % 4).copied().unwrap_or_default()));
            Some(flipped_about_pivot(&Placement { content, warp, ..*p }, pinned, true))
        });
    }

    /// Mirrors the content across the box's level axis, or across the pivot, pinned.
    pub fn flip_vertical(&mut self) {
        let [a, b, c, d] = self.now.frame;
        let pinned = self.pinned;
        self.change(|p| {
            let content = carry(p, [d, c, b, a])?;
            let warp =
                p.warp.map(|m| std::array::from_fn(|k| m.get((3 - k / 4) * 4 + k % 4).copied().unwrap_or_default()));
            Some(flipped_about_pivot(&Placement { content, warp, ..*p }, pinned, false))
        });
    }

    /// Turns the box and content by `radians` (clockwise on screen) about its centre, or the pivot,
    /// pinned.
    pub fn rotate(&mut self, radians: f32) {
        let c = self.turned_about(&self.now);
        let m = Affine::translate(Vec2::ZERO - c).then(Affine::rotate(radians)).then(Affine::translate(c));
        self.change(|p| Some(map_placement(p, m)));
    }

    /// The box's width and height (canvas pixels), along its top and left edges.
    pub fn size(&self) -> (f32, f32) {
        let [a, b, _, d] = self.now.frame;
        (a.distance(b), a.distance(d))
    }

    /// How far the box is turned from upright (radians, clockwise on screen).
    pub fn angle(&self) -> f32 {
        let [a, b, ..] = self.now.frame;
        angle(b - a)
    }

    /// Makes the box `width` × `height` (canvas pixels) about its centre (the pivot, pinned), turned
    /// as it is: a size typed in. A negative size mirrors the content that way.
    pub fn set_size(&mut self, width: f32, height: f32) {
        let (w, h) = self.size();
        if !(width.is_finite() && height.is_finite()) || width.abs() < 1.0 || height.abs() < 1.0 || w <= 0.0 || h <= 0.0
        {
            return;
        }
        let c = self.turned_about(&self.now);
        let turn = self.angle();
        let stretch = Affine { a: width.abs() / w, d: height.abs() / h, ..Affine::IDENTITY };
        let m = Affine::translate(Vec2::ZERO - c)
            .then(Affine::rotate(-turn))
            .then(stretch)
            .then(Affine::rotate(turn))
            .then(Affine::translate(c));
        self.change(|p| Some(map_placement(p, m)));
        if width < 0.0 {
            self.flip_horizontal();
        }
        if height < 0.0 {
            self.flip_vertical();
        }
    }

    /// Turns the box to `radians` from upright (clockwise on screen) as [`Transform::rotate`] does: an
    /// angle typed in.
    pub fn set_angle(&mut self, radians: f32) {
        if radians.is_finite() {
            self.rotate(radians - self.angle());
        }
    }

    /// Scales the box and content alike, keeping their proportions, their turn and any flip, so
    /// that the box as it is turned (the upright rectangle around it, a warp's mesh too) just fits
    /// a `width` × `height` canvas, centred on it.
    pub fn fit(&mut self, width: f32, height: f32) {
        let mesh = self.now.warp.map(|m| m.to_vec()).unwrap_or_default();
        let (mut low, mut high) = (Vec2::new(f32::MAX, f32::MAX), Vec2::new(f32::MIN, f32::MIN));
        for p in self.now.frame.iter().chain(&mesh) {
            low = Vec2::new(low.x.min(p.x), low.y.min(p.y));
            high = Vec2::new(high.x.max(p.x), high.y.max(p.y));
        }
        let (w, h) = (high.x - low.x, high.y - low.y);
        if !(w > 0.0 && h > 0.0) {
            return;
        }
        let k = (width / w).min(height / h);
        let middle = Vec2::new((low.x + high.x) / 2.0, (low.y + high.y) / 2.0);
        let m = Affine::translate(Vec2::ZERO - middle)
            .then(Affine { a: k, d: k, ..Affine::IDENTITY })
            .then(Affine::translate(Vec2::new(width / 2.0, height / 2.0)));
        self.change(|p| Some(map_placement(p, m)));
    }

    /// Moves the content one canvas pixel towards `toward`, along whichever axis it is further
    /// along from the box's centre.
    pub fn nudge(&mut self, toward: Vec2) {
        let d = toward - centre(self.now.frame);
        if !d.is_finite() || d == Vec2::ZERO {
            return;
        }
        let step = if d.x.abs() >= d.y.abs() { Vec2::new(d.x.signum(), 0.0) } else { Vec2::new(0.0, d.y.signum()) };
        self.change(|p| Some(map_placement(p, Affine::translate(step))));
    }

    /// Puts the content back where it started.
    pub fn reset(&mut self) {
        let source = self.source;
        self.change(|_| Some(Placement { content: source, frame: source, warp: None, pivot: None }));
    }

    /// Takes back the last change. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        self.drag = None;
        match self.history.pop() {
            Some(p) => {
                self.undone.push(std::mem::replace(&mut self.now, p));
                true
            }
            None => false,
        }
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Makes the last change taken back again. Returns whether there was one.
    pub fn redo(&mut self) -> bool {
        self.drag = None;
        let Some(p) = self.undone.pop() else { return false };
        self.history.push(std::mem::replace(&mut self.now, p));
        true
    }

    /// Applies `f` to the placement, kept as an undo step when it changes anything.
    fn change(&mut self, f: impl FnOnce(&Placement) -> Option<Placement>) {
        self.drag = None;
        let finite = |n: &Placement| {
            n.content.iter().chain(&n.frame).chain(n.warp.iter().flatten()).chain(&n.pivot).all(|v| v.is_finite())
        };
        if let Some(next) = f(&self.now).filter(finite)
            && next != self.now
        {
            self.history.push(self.now);
            self.undone.clear();
            self.now = next;
        }
    }

    fn dragged(
        &self,
        handle: Handle,
        mode: TransformMode,
        from: Vec2,
        to: Vec2,
        start: Placement,
        guides: &Guides,
    ) -> Option<Placement> {
        let f = start.frame;
        let delta = to - from;
        // what a handle scales about in place of the one across from it
        let pin = self.pinned.then(|| pivot_of(&start));
        if mode == TransformMode::Warp
            && let Some(mesh) = start.warp
        {
            return Some(if handle == Handle::Pivot { start } else { warped(mesh, handle, from, delta) });
        }
        let distort = mode == TransformMode::Distort;
        let next = match handle {
            Handle::Move => {
                let mut delta = delta;
                if guides.magnetics && delta.length() > guides.lock_after {
                    // the direction keeps to the 15° step at or below it
                    let step = (angle(delta) / MAGNETIC_STEP).floor() * MAGNETIC_STEP;
                    let (sin, cos) = step.sin_cos();
                    let along = delta.x * cos + delta.y * sin;
                    delta = Vec2::new(cos, sin) * along;
                }
                if let Some(reach) = guides.snap {
                    delta = delta + snap_offset(f.map(|p| p + delta), guides.canvas, &self.snap_lines, reach);
                }
                map_placement(&start, Affine::translate(delta))
            }
            Handle::Rotate => {
                let c = self.turned_about(&start);
                let mut turn = angle(to - c) - angle(from - c);
                if guides.magnetics {
                    let [a, b, ..] = f;
                    let was = angle(b - a);
                    turn = ((was + turn) / MAGNETIC_STEP).round() * MAGNETIC_STEP - was;
                }
                map_placement(
                    &start,
                    Affine::translate(Vec2::ZERO - c).then(Affine::rotate(turn)).then(Affine::translate(c)),
                )
            }
            Handle::TurnBox => {
                let c = centre(f);
                let turn = angle(to - c) - angle(from - c);
                let [a, b, ..] = f;
                let frame = self.fit_box(&start, angle(b - a) + turn)?;
                Placement { frame, ..start }
            }
            Handle::Mesh(_) => start,
            Handle::Pivot => {
                let pivot = snapped_pivot(f, pivot_of(&start) + delta, guides.pivot_reach);
                Placement { pivot, ..start }
            }
            Handle::Corner(i) => {
                let i = usize::from(i % 4);
                let (corner, anchor) = (at(f, i), at(f, i + 2));
                if distort {
                    let mut frame = f;
                    set(&mut frame, i, corner + delta);
                    return carry_all(&start, frame);
                }
                let target = corner + delta;
                let anchor = pin.unwrap_or(anchor);
                let m = if mode == TransformMode::Uniform {
                    if pin.is_some_and(|p| !clear_of(f, p, corner)) {
                        return Some(start);
                    }
                    scale_about(anchor, projected_scale(target, corner, anchor))
                } else {
                    // the target in the box's own axes, against the corner's
                    let basis = basis(f)?.inverse()?;
                    let (t, c) = (basis.apply(target - anchor), basis.apply(corner - anchor));
                    // (along a side the pin is on the corner's own line, it stays)
                    let least = if pin.is_some() { PIVOT_CLEAR } else { 1e-6 };
                    let sx = if c.x.abs() > least { (t.x / c.x).max(MIN_SCALE) } else { 1.0 };
                    let sy = if c.y.abs() > least { (t.y / c.y).max(MIN_SCALE) } else { 1.0 };
                    axes_scale_about(f, anchor, sx, sy)?
                };
                map_placement(&start, m)
            }
            Handle::Edge(k) => {
                let k = usize::from(k % 4);
                if distort {
                    let mut frame = f;
                    set(&mut frame, k, at(f, k) + delta);
                    set(&mut frame, k + 1, at(f, k + 1) + delta);
                    return carry_all(&start, frame);
                }
                let mid = at(f, k).lerp(at(f, k + 1), 0.5);
                let anchor = at(f, k + 2).lerp(at(f, k + 3), 0.5);
                // about the pin; one on the edge's own line holds the edge there
                if let Some(p) = pin {
                    let inverse = basis(f)?.inverse()?;
                    let across = |v: Vec2| {
                        let v = inverse.apply(v);
                        if k % 2 == 0 { v.y } else { v.x }
                    };
                    let reach = across(mid - p);
                    if reach.abs() <= PIVOT_CLEAR {
                        return Some(start);
                    }
                    let s = (across(mid + delta - p) / reach).max(MIN_SCALE);
                    let m = match (mode == TransformMode::Uniform, k % 2 == 0) {
                        (true, _) => scale_about(p, s),
                        (false, true) => axes_scale_about(f, p, 1.0, s)?,
                        (false, false) => axes_scale_about(f, p, s, 1.0)?,
                    };
                    return Some(map_placement(&start, m));
                }
                let s = projected_scale(mid + delta, mid, anchor);
                let m = if mode == TransformMode::Uniform {
                    scale_about(anchor, s)
                } else if k % 2 == 0 {
                    axes_scale_about(f, anchor, 1.0, s)?
                } else {
                    axes_scale_about(f, anchor, s, 1.0)?
                };
                map_placement(&start, m)
            }
        };
        Some(next)
    }

    /// The box at `radians` that just holds the content placed as in `p`.
    fn fit_box(&self, p: &Placement, radians: f32) -> Option<Quad> {
        let to_content = Homography::quad_to_quad(self.source, p.content)?;
        let [s0, s1, _, s3] = self.source;
        let (w, h) = (s1.x - s0.x, s3.y - s0.y);
        let place = |q: Vec2| match p.warp {
            Some(m) if w > 0.0 && h > 0.0 => Some(warp::point(&m, (q.x - s0.x) / w, (q.y - s0.y) / h)),
            _ => to_content.apply(q),
        };
        let points: Vec<Vec2> = if self.hull.is_empty() {
            p.warp.map_or(p.content.to_vec(), |m| m.to_vec())
        } else {
            self.hull.iter().filter_map(|&q| place(q)).collect()
        };
        let (sin, cos) = radians.sin_cos();
        let (u, v) = (Vec2::new(cos, sin), Vec2::new(-sin, cos));
        let dot = |a: Vec2, b: Vec2| a.x * b.x + a.y * b.y;
        let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for q in &points {
            let (pu, pv) = (dot(*q, u), dot(*q, v));
            u0 = u0.min(pu);
            u1 = u1.max(pu);
            v0 = v0.min(pv);
            v1 = v1.max(pv);
        }
        (u0 <= u1 && v0 <= v1).then(|| [u * u0 + v * v0, u * u1 + v * v0, u * u1 + v * v1, u * u0 + v * v1])
    }
}

/// The convex hull of `points`, without repeats.
pub fn convex_hull(points: &[Vec2]) -> Vec<Vec2> {
    let mut pts: Vec<Vec2> = points.iter().copied().filter(|p| p.is_finite()).collect();
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let mut lower = half_hull(pts.iter());
    let mut upper = half_hull(pts.iter().rev());
    // each half ends where the other starts
    lower.pop();
    upper.pop();
    lower.append(&mut upper);
    lower
}

/// One side of the hull of points sorted along x (monotone chain).
fn half_hull<'a>(points: impl Iterator<Item = &'a Vec2>) -> Vec<Vec2> {
    let cross = |o: Vec2, a: Vec2, b: Vec2| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let mut chain: Vec<Vec2> = Vec::new();
    for &p in points {
        while let [.., a, b] = *chain.as_slice() {
            if cross(a, b, p) > 0.0 {
                break;
            }
            chain.pop();
        }
        chain.push(p);
    }
    chain
}

/// How far to shift `frame` so that the nearest of its left, middle and right (and top, middle and
/// bottom) lands on a line, the canvas's edges and middle or one of `others` (across, down),
/// when one is within `reach`.
fn snap_offset(frame: Quad, canvas: Vec2, others: &(Vec<f32>, Vec<f32>), reach: f32) -> Vec2 {
    let axis = |values: [f32; 4], size: f32, others: &[f32]| {
        let (lo, hi) = values.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        let features = [lo, (lo + hi) / 2.0, hi];
        let lines = [0.0, size / 2.0, size];
        let mut best: Option<f32> = None;
        for f in features {
            for &l in lines.iter().chain(others) {
                let d = l - f;
                if d.abs() <= reach && best.is_none_or(|b| d.abs() < b.abs()) {
                    best = Some(d);
                }
            }
        }
        best.unwrap_or(0.0)
    };
    Vec2::new(axis(frame.map(|p| p.x), canvas.x, &others.0), axis(frame.map(|p| p.y), canvas.y, &others.1))
}

/// The snapping lines (the canvas's edges and middle, then `others`) a box's edges or centre lie
/// on, across (x) and down (y).
fn lines_under(frame: Quad, canvas: Vec2, others: &(Vec<f32>, Vec<f32>)) -> [Option<f32>; 2] {
    let axis = |values: [f32; 4], size: f32, others: &[f32]| {
        let (lo, hi) = values.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        let lines = [0.0, size / 2.0, size];
        lines.iter().chain(others).copied().find(|&l| [lo, (lo + hi) / 2.0, hi].iter().any(|f| (l - f).abs() < 0.01))
    };
    [axis(frame.map(|p| p.x), canvas.x, &others.0), axis(frame.map(|p| p.y), canvas.y, &others.1)]
}

fn at(q: Quad, i: usize) -> Vec2 {
    q.get(i % 4).copied().unwrap_or_default()
}

fn set(q: &mut Quad, i: usize, v: Vec2) {
    if let Some(p) = q.get_mut(i % 4) {
        *p = v;
    }
}

fn centre(q: Quad) -> Vec2 {
    let [a, b, c, d] = q;
    (a + b + c + d) * 0.25
}

fn pivot_of(p: &Placement) -> Vec2 {
    p.pivot.unwrap_or_else(|| centre(p.frame))
}

/// The pivot put at `to`: onto the nearest of the box's corners and its edges' middles within
/// `reach`; none at the box's centre, which it then keeps to however the box changes.
fn snapped_pivot(f: Quad, to: Vec2, reach: f32) -> Option<Vec2> {
    let middle = |i: usize| at(f, i).lerp(at(f, i + 1), 0.5);
    let nodes = (0..4).map(|i| at(f, i)).chain((0..4).map(middle));
    let near = std::iter::once((None, centre(f)))
        .chain(nodes.map(|n| (Some(n), n)))
        .map(|(put, n)| (put, n.distance(to)))
        .filter(|&(_, d)| d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    near.map_or(Some(to), |(put, _)| put)
}

/// How far `corner` is from pivot `p` along the box's two sides, each as a part of that side.
fn off_pivot(f: Quad, p: Vec2, corner: Vec2) -> Option<Vec2> {
    Some(basis(f)?.inverse()?.apply(corner - p))
}

/// Whether pivot `p` is clear enough of `corner` for the corner to scale about it.
fn clear_of(f: Quad, p: Vec2, corner: Vec2) -> bool {
    off_pivot(f, p, corner).is_some_and(|c| c.x.abs().max(c.y.abs()) > PIVOT_CLEAR)
}

/// `p`, just mirrored within its box (`across`: left and right swapped), as it is mirrored about
/// its pivot when `pinned`: one put off the centre has the box go to its other side, as far from it.
fn flipped_about_pivot(p: &Placement, pinned: bool, across: bool) -> Placement {
    let shift = p.pivot.filter(|_| pinned).and_then(|pivot| {
        let [a, b, _, d] = p.frame;
        let at = off_pivot(p.frame, a, pivot)?;
        Some(if across { (b - a) * (2.0 * at.x - 1.0) } else { (d - a) * (2.0 * at.y - 1.0) })
    });
    match shift {
        Some(shift) => Placement { pivot: p.pivot, ..map_placement(p, Affine::translate(shift)) },
        None => *p,
    }
}

fn angle(v: Vec2) -> f32 {
    v.y.atan2(v.x)
}

/// The scale about `anchor` that brings `point` nearest `target` along the line through them.
fn projected_scale(target: Vec2, point: Vec2, anchor: Vec2) -> f32 {
    let (t, p) = (target - anchor, point - anchor);
    let len2 = p.x * p.x + p.y * p.y;
    if len2 <= 1e-12 {
        return 1.0;
    }
    ((t.x * p.x + t.y * p.y) / len2).max(MIN_SCALE)
}

fn scale_about(anchor: Vec2, s: f32) -> Affine {
    Affine::translate(Vec2::ZERO - anchor).then(Affine::scale(s)).then(Affine::translate(anchor))
}

/// The box's own axes (its top and left edges) as a linear map from unit axes.
fn basis(f: Quad) -> Option<Affine> {
    let [a, b, _, d] = f;
    let (e1, e2) = (b - a, d - a);
    let m = Affine { a: e1.x, b: e1.y, c: e2.x, d: e2.y, e: 0.0, f: 0.0 };
    (m.determinant().abs() > 1e-9).then_some(m)
}

/// Scaling by `sx` along the box's top edge and `sy` along its left edge, about `anchor`.
fn axes_scale_about(f: Quad, anchor: Vec2, sx: f32, sy: f32) -> Option<Affine> {
    let b = basis(f)?;
    let s = Affine { a: sx, d: sy, ..Affine::IDENTITY };
    Some(Affine::translate(Vec2::ZERO - anchor).then(b.inverse()?).then(s).then(b).then(Affine::translate(anchor)))
}

fn map_placement(p: &Placement, m: Affine) -> Placement {
    Placement {
        content: p.content.map(|v| m.apply(v)),
        frame: p.frame.map(|v| m.apply(v)),
        warp: p.warp.map(|w| w.map(|v| m.apply(v))),
        pivot: p.pivot.map(|v| m.apply(v)),
    }
}

/// Everything carried along as the box goes from where it is to `frame`.
fn carry_all(p: &Placement, frame: Quad) -> Option<Placement> {
    let h = Homography::quad_to_quad(p.frame, frame)?;
    let content = carry(p, frame)?;
    let warp = match p.warp {
        Some(m) => {
            let mut out = m;
            for v in &mut out {
                *v = h.apply(*v)?;
            }
            Some(out)
        }
        None => None,
    };
    let pivot = p.pivot.map(|v| h.apply(v).unwrap_or(v));
    Some(Placement { content, frame, warp, pivot })
}

/// A drag in a warp: a control point (a corner node is its control point), or the surface under the
/// touch; off the mesh, the whole mesh moves. The box follows the mesh's corners.
fn warped(mesh: Mesh, handle: Handle, from: Vec2, delta: Vec2) -> Placement {
    let point = match handle {
        Handle::Mesh(k) => Some(usize::from(k % 16)),
        Handle::Corner(i) => [0, 3, 15, 12].get(usize::from(i % 4)).copied(),
        _ => None,
    };
    let next = match point {
        Some(k) => {
            let mut m = mesh;
            if let Some(p) = m.get_mut(k) {
                *p = *p + delta;
            }
            m
        }
        None => match warp::locate(&mesh, from) {
            Some((u, v)) => warp::drag_surface(&mesh, u, v, delta),
            None => mesh.map(|p| p + delta),
        },
    };
    let corners = [next[0], next[3], next[15], next[12]];
    Placement { content: corners, frame: corners, warp: Some(next), pivot: None }
}

/// How far (canvas pixels) each corner may be from an exact move, quarter turn or mirror and still
/// count as one: more than the rounding of corners kept as `f32` on the biggest canvas, less than
/// any change a hand or a typed number makes.
const WHOLE_PIXEL_REACH: f32 = 0.01;

/// `to` as the upright rectangle `from` moved the nearest whole number of pixels: when `to` is
/// `from` moved, turned by quarter turns or mirrored, to within [`WHOLE_PIXEL_REACH`] at each
/// corner; none otherwise.
fn whole_pixel_move(from: Quad, to: Quad) -> Option<Quad> {
    let [a, b, _, d] = from;
    let (width, height) = (b.x - a.x, d.y - a.y);
    if !(width > 0.0 && height > 0.0 && b.y == a.y && d.x == a.x) {
        return None;
    }
    // where the rectangle's own axes went, each to the nearest of the four ways along the canvas's
    let [p, q, _, s] = to;
    let axis = |v: Vec2, length: f32| Vec2::new((v.x / length).round(), (v.y / length).round());
    let (across, down) = (axis(q - p, width), axis(s - p, height));
    let unit = |v: Vec2| v.x.abs() + v.y.abs() == 1.0;
    if !(unit(across) && unit(down) && across.dot(down) == 0.0) {
        return None;
    }
    let turned = |v: Vec2| across * v.x + down * v.y;
    // the move: what the corners say on average, which each must say to within the reach
    let offset = from.iter().zip(&to).fold(Vec2::ZERO, |sum, (f, t)| sum + (*t - turned(*f))) * 0.25;
    if !offset.is_finite() || from.iter().zip(&to).any(|(f, t)| t.distance(turned(*f) + offset) > WHOLE_PIXEL_REACH) {
        return None;
    }
    let whole = Vec2::new(offset.x.round(), offset.y.round());
    Some(from.map(|f| turned(f) + whole))
}

/// The content carried along as the box goes from where it is to `frame`.
fn carry(p: &Placement, frame: Quad) -> Option<Quad> {
    let h = Homography::quad_to_quad(p.frame, frame)?;
    let [a, b, c, d] = p.content;
    Some([h.apply(a)?, h.apply(b)?, h.apply(c)?, h.apply(d)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec2, b: Vec2) -> bool {
        a.distance(b) < 1e-3
    }

    fn quad_close(a: Quad, b: Quad) -> bool {
        a.iter().zip(&b).all(|(p, q)| close(*p, *q))
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Quad {
        [Vec2::new(x, y), Vec2::new(x + w, y), Vec2::new(x + w, y + h), Vec2::new(x, y + h)]
    }

    const NONE: Guides = Guides { magnetics: false, lock_after: 0.0, snap: None, canvas: Vec2::ZERO, pivot_reach: 0.0 };

    fn box_100x200() -> Transform {
        Transform::new(100.0, 100.0, 100.0, 200.0, Vec::new())
    }

    #[test]
    fn moving_carries_box_and_content_and_undoes() {
        let mut t = box_100x200();
        t.grab(Handle::Move, Vec2::new(150.0, 150.0));
        assert!(t.drag(TransformMode::Uniform, Vec2::new(160.0, 130.0), &NONE));
        t.release();
        assert!(quad_close(t.content(), rect(110.0, 80.0, 100.0, 200.0)));
        assert!(quad_close(t.frame(), t.content()));
        assert!(t.can_undo());
        assert!(t.undo());
        assert!(quad_close(t.content(), rect(100.0, 100.0, 100.0, 200.0)));
        assert!(!t.undo());
    }

    #[test]
    fn uniform_corners_scale_about_the_opposite_corner() {
        let mut t = box_100x200();
        t.grab(Handle::Corner(2), Vec2::new(200.0, 300.0));
        // along the diagonal: twice the size
        t.drag(TransformMode::Uniform, Vec2::new(300.0, 500.0), &NONE);
        assert!(quad_close(t.content(), rect(100.0, 100.0, 200.0, 400.0)));
        // off the diagonal: the nearest point on it
        t.drag(TransformMode::Uniform, Vec2::new(300.0, 300.0), &NONE);
        let s = (200.0 * 100.0 + 200.0 * 200.0) / (100.0 * 100.0 + 200.0 * 200.0);
        assert!(quad_close(t.content(), rect(100.0, 100.0, 100.0 * s, 200.0 * s)));
    }

    #[test]
    fn uniform_edges_scale_about_the_opposite_edge() {
        let mut t = box_100x200();
        t.grab(Handle::Edge(1), Vec2::new(200.0, 200.0));
        t.drag(TransformMode::Uniform, Vec2::new(250.0, 260.0), &NONE);
        // the left edge's middle (100, 200) stays
        assert!(quad_close(t.content(), rect(100.0, 50.0, 150.0, 300.0)));
    }

    #[test]
    fn freeform_stretches_along_the_box() {
        let mut t = box_100x200();
        t.grab(Handle::Corner(2), Vec2::new(200.0, 300.0));
        t.drag(TransformMode::Freeform, Vec2::new(300.0, 320.0), &NONE);
        assert!(quad_close(t.content(), rect(100.0, 100.0, 200.0, 220.0)));
        t.release();
        t.grab(Handle::Edge(0), Vec2::new(200.0, 100.0));
        t.drag(TransformMode::Freeform, Vec2::new(500.0, 210.0), &NONE);
        assert!(quad_close(t.content(), rect(100.0, 210.0, 200.0, 110.0)));
        // and along a turned box's own axes
        let mut t = box_100x200();
        t.rotate(std::f32::consts::FRAC_PI_2);
        let [_, _, br, _] = t.frame();
        t.grab(Handle::Corner(2), br);
        t.drag(TransformMode::Freeform, br + Vec2::new(-50.0, 0.0), &NONE);
        let [a, b, _, d] = t.frame();
        assert!((a.distance(b) - 100.0).abs() < 1e-3 && (a.distance(d) - 250.0).abs() < 1e-3);
    }

    #[test]
    fn distort_moves_corners_and_edges_on_their_own() {
        let mut t = box_100x200();
        t.grab(Handle::Corner(1), Vec2::new(200.0, 100.0));
        t.drag(TransformMode::Distort, Vec2::new(230.0, 80.0), &NONE);
        let [a, b, c, d] = t.content();
        assert!(close(a, Vec2::new(100.0, 100.0)) && close(b, Vec2::new(230.0, 80.0)));
        assert!(close(c, Vec2::new(200.0, 300.0)) && close(d, Vec2::new(100.0, 300.0)));
        t.release();
        t.grab(Handle::Edge(3), Vec2::new(100.0, 200.0));
        t.drag(TransformMode::Distort, Vec2::new(90.0, 200.0), &NONE);
        let [a, _, _, d] = t.content();
        assert!(close(a, Vec2::new(90.0, 100.0)) && close(d, Vec2::new(90.0, 300.0)));
    }

    #[test]
    fn rotating_turns_about_the_centre_and_a_cancelled_drag_goes_back() {
        let mut t = box_100x200();
        t.grab(Handle::Rotate, Vec2::new(150.0, 50.0));
        // from straight above the centre (150, 200) to straight right of it: a quarter turn
        t.drag(TransformMode::Uniform, Vec2::new(400.0, 200.0), &NONE);
        let [a, ..] = t.content();
        assert!(close(a, Vec2::new(250.0, 150.0)), "{a:?}");
        t.cancel_drag();
        assert!(quad_close(t.content(), rect(100.0, 100.0, 100.0, 200.0)));
        assert!(!t.can_undo());
    }

    #[test]
    fn two_fingers_move_turn_and_scale_the_content_about_them_as_one_step() {
        let mut t = box_100x200();
        let (a, b) = (Vec2::new(100.0, 100.0), Vec2::new(200.0, 100.0));
        t.grab(Handle::Move, a);
        // spread to twice as far apart, a quarter turn clockwise, about the first finger
        assert!(t.pinch([a, b], [a, Vec2::new(100.0, 300.0)]));
        // the box's top left corner was under the first finger, and stays there
        let [tl, tr, ..] = t.frame();
        assert!(close(tl, a) && close(tr, Vec2::new(100.0, 300.0)), "{tl:?} {tr:?}");
        assert!(quad_close(t.content(), t.frame()));
        // measured from where they took it, not step by step
        assert!(t.pinch([a, b], [a, b]));
        assert!(quad_close(t.frame(), rect(100.0, 100.0, 100.0, 200.0)));
        assert!(t.pinch([a, b], [a + Vec2::new(10.0, 0.0), b + Vec2::new(10.0, 0.0)]));
        t.release();
        assert!(t.can_undo());
        t.undo();
        assert!(!t.can_undo());
        assert!(quad_close(t.frame(), rect(100.0, 100.0, 100.0, 200.0)));
    }

    #[test]
    fn a_pinch_needs_the_content_taken_and_two_fingers_apart() {
        let mut t = box_100x200();
        let (a, b) = (Vec2::new(100.0, 100.0), Vec2::new(200.0, 100.0));
        assert!(!t.pinch([a, b], [a, a + Vec2::new(0.0, 50.0)]));
        t.grab(Handle::Move, a);
        assert!(!t.pinch([a, a], [a, b]));
        assert!(!t.pinch([a, b], [a, a]));
        assert!(!t.pinch([a, b], [a, Vec2::new(f32::NAN, 0.0)]));
        // fingers brought together leave the box small, never turned inside out
        assert!(t.pinch([a, b], [a, a + Vec2::new(0.01, 0.0)]));
        let [tl, tr, ..] = t.frame();
        assert!(tr.x > tl.x);
        t.cancel_drag();
        assert!(quad_close(t.frame(), rect(100.0, 100.0, 100.0, 200.0)));
    }

    /// The width of the box, and whether what it holds can be drawn where it is.
    fn width_drawable(t: &Transform) -> (f32, bool) {
        let content = t.content();
        let drawable = content.iter().chain(&t.frame()).all(|p| p.is_finite())
            && Homography::quad_to_quad(content, t.source()).is_some();
        (t.size().0, drawable)
    }

    #[test]
    fn one_pinch_scales_1024_times_at_most_and_pinches_again_and_again_leave_it_drawable() {
        let mut t = box_100x200();
        let (a, b) = (Vec2::new(150.0, 200.0), Vec2::new(250.0, 200.0));
        // fingers 100 apart brought to a hair: a 1024th of the size, no less
        t.grab(Handle::Move, a);
        assert!(t.pinch([a, b], [Vec2::new(199.9994, 200.0), Vec2::new(200.0006, 200.0)]));
        t.release();
        assert!((t.size().0 - 100.0 / 1024.0).abs() < 1e-4, "{:?}", t.size());
        // a hair apart spread wide: 1024 times, no more
        let mut wide = box_100x200();
        wide.grab(Handle::Move, a);
        assert!(wide.pinch([Vec2::new(199.9994, 200.0), Vec2::new(200.0006, 200.0)], [a, b]));
        assert!((wide.size().0 - 100.0 * 1024.0).abs() < 1.0, "{:?}", wide.size());
        // pinched in quickly again and again, about wherever the fingers are: it gets as small as
        // can still be drawn, and stays drawable
        for k in 0..40 {
            let (a, b) = (Vec2::new(100.0 + k as f32, 300.0), Vec2::new(300.0 + k as f32, 300.0));
            t.grab(Handle::Move, a);
            t.pinch([a, b], [Vec2::new(199.9994, 300.0), Vec2::new(200.0006, 300.0)]);
            t.release();
            let (width, drawable) = width_drawable(&t);
            assert!(drawable && width > 0.0, "pinch {k}: {:?}", t.frame());
        }
        // and spread out again and again, it stays a number
        for k in 0..40 {
            let (a, b) = (Vec2::new(199.9994, 300.0), Vec2::new(200.0006, 300.0));
            wide.grab(Handle::Move, a);
            wide.pinch([a, b], [Vec2::new(100.0 - k as f32, 300.0), Vec2::new(300.0 + k as f32, 300.0)]);
            wide.release();
            let (width, drawable) = width_drawable(&wide);
            assert!(drawable && width.is_finite(), "pinch {k}: {:?}", wide.frame());
        }
        // every step back undoes, to where it started
        while t.undo() {}
        assert!(quad_close(t.frame(), rect(100.0, 100.0, 100.0, 200.0)));
    }

    #[test]
    fn turning_the_box_refits_it_and_leaves_the_content() {
        let hull = vec![Vec2::new(100.0, 100.0), Vec2::new(200.0, 100.0), Vec2::new(100.0, 300.0)];
        let mut t = Transform::new(100.0, 100.0, 100.0, 200.0, hull);
        // the node below the box, a quarter turn clockwise about the centre
        t.grab(Handle::TurnBox, Vec2::new(150.0, 350.0));
        t.drag(TransformMode::Uniform, Vec2::new(0.0, 200.0), &NONE);
        assert!(quad_close(t.content(), rect(100.0, 100.0, 100.0, 200.0)));
        let [a, b, c, d] = t.frame();
        // a quarter turn: the box's top runs down the screen; it still just holds the triangle
        assert!(close(a, Vec2::new(200.0, 100.0)) && close(b, Vec2::new(200.0, 300.0)), "{a:?} {b:?}");
        assert!(close(c, Vec2::new(100.0, 300.0)) && close(d, Vec2::new(100.0, 100.0)), "{c:?} {d:?}");
    }

    #[test]
    fn flips_rotation_fit_and_reset() {
        let mut t = box_100x200();
        t.flip_horizontal();
        let [a, b, ..] = t.content();
        assert!(close(a, Vec2::new(200.0, 100.0)) && close(b, Vec2::new(100.0, 100.0)));
        assert!(quad_close(t.frame(), rect(100.0, 100.0, 100.0, 200.0)));
        t.flip_horizontal();
        t.flip_vertical();
        let [a, .., d] = t.content();
        assert!(close(a, Vec2::new(100.0, 300.0)) && close(d, Vec2::new(100.0, 100.0)));
        t.reset();
        t.rotate(std::f32::consts::FRAC_PI_4);
        assert!(close(centre(t.frame()), Vec2::new(150.0, 200.0)));
        let [a, b, ..] = t.frame();
        assert!((angle(b - a) - std::f32::consts::FRAC_PI_4).abs() < 1e-4);
        // fitted turned as it is: the turned box's upright bounds fill the canvas's side
        t.fit(1000.0, 1000.0);
        let [a, b, ..] = t.frame();
        assert!((angle(b - a) - std::f32::consts::FRAC_PI_4).abs() < 1e-4);
        assert!(close(centre(t.frame()), Vec2::new(500.0, 500.0)));
        let (w, h) = t.size();
        let k = 1000.0 / (300.0 / std::f32::consts::SQRT_2);
        assert!((w - 100.0 * k).abs() < 1e-2 && (h - 200.0 * k).abs() < 1e-2, "{w} {h}");
        let xs = t.frame().map(|p| p.x);
        assert!(xs.iter().any(|x| x.abs() < 1e-2) && xs.iter().any(|x| (x - 1000.0).abs() < 1e-2), "{xs:?}");
        t.reset();
        assert!(quad_close(t.content(), rect(100.0, 100.0, 100.0, 200.0)));
        // every action was a step
        let mut steps = 0;
        while t.undo() {
            steps += 1;
        }
        assert_eq!(steps, 7);
        // a reset with nothing changed is not a step
        t.reset();
        assert!(!t.can_undo());
    }

    #[test]
    fn fit_to_canvas_keeps_flips_and_turns() {
        // flipped across: fitted, the content's left edge is still on the box's right
        let mut t = box_100x200();
        t.flip_horizontal();
        t.fit(1000.0, 1000.0);
        assert!(quad_close(t.frame(), rect(250.0, 0.0, 500.0, 1000.0)));
        let [a, b, c, d] = t.content();
        assert!(close(a, Vec2::new(750.0, 0.0)) && close(b, Vec2::new(250.0, 0.0)), "{a:?} {b:?}");
        assert!(close(c, Vec2::new(250.0, 1000.0)) && close(d, Vec2::new(750.0, 1000.0)), "{c:?} {d:?}");
        // flipped up and down: its top is at the bottom
        let mut t = box_100x200();
        t.flip_vertical();
        t.fit(1000.0, 1000.0);
        let [a, b, ..] = t.content();
        assert!(close(a, Vec2::new(250.0, 1000.0)) && close(b, Vec2::new(750.0, 1000.0)), "{a:?} {b:?}");
        // a quarter turn: the turned box is 200 across and 100 down, so it fits the width
        let mut t = box_100x200();
        t.rotate(std::f32::consts::FRAC_PI_2);
        t.fit(1000.0, 1000.0);
        let [a, b, c, d] = t.frame();
        assert!(close(a, Vec2::new(1000.0, 250.0)) && close(b, Vec2::new(1000.0, 750.0)), "{a:?} {b:?}");
        assert!(close(c, Vec2::new(0.0, 750.0)) && close(d, Vec2::new(0.0, 250.0)), "{c:?} {d:?}");
        assert!(quad_close(t.content(), t.frame()));
        // turned and flipped: both kept
        let mut t = box_100x200();
        t.flip_horizontal();
        t.rotate(std::f32::consts::FRAC_PI_2);
        t.fit(1000.0, 1000.0);
        let [fa, fb, fc, fd] = t.frame();
        assert!(quad_close(t.content(), [fb, fa, fd, fc]));
        assert!(close(fa, Vec2::new(1000.0, 250.0)));
        // undone in one step, flipped as before
        let before = t.content();
        t.fit(500.0, 300.0);
        assert!(t.undo());
        assert!(quad_close(t.content(), before));
    }

    #[test]
    fn magnetics_keep_moves_and_turns_to_15_degree_steps() {
        let magnetic = Guides { magnetics: true, lock_after: 4.0, ..NONE };
        let mut t = box_100x200();
        t.grab(Handle::Move, Vec2::new(150.0, 200.0));
        // a short wobble is free
        t.drag(TransformMode::Uniform, Vec2::new(152.0, 201.0), &magnetic);
        assert!(close(t.content()[0], Vec2::new(102.0, 101.0)));
        // 10° below level keeps to level (the step at or below it)
        let d = Vec2::new(100.0 * 10f32.to_radians().cos(), 100.0 * 10f32.to_radians().sin());
        t.drag(TransformMode::Uniform, Vec2::new(150.0, 200.0) + d, &magnetic);
        let [a, ..] = t.content();
        assert!((a.y - 100.0).abs() < 1e-3 && (a.x - (100.0 + d.x)).abs() < 1e-3, "{a:?}");
        t.cancel_drag();
        // a turn of 40° keeps to 45°
        let c = Vec2::new(150.0, 200.0);
        t.grab(Handle::Rotate, c + Vec2::new(0.0, -100.0));
        let turned = (-90f32 + 40.0).to_radians();
        t.drag(TransformMode::Uniform, c + Vec2::new(turned.cos(), turned.sin()) * 100.0, &magnetic);
        let [a, b, ..] = t.frame();
        assert!((angle(b - a).to_degrees() - 45.0).abs() < 1e-3);
    }

    #[test]
    fn snapping_pulls_a_moved_box_onto_the_canvas_lines() {
        let snap = Guides { snap: Some(10.0), canvas: Vec2::new(1000.0, 1000.0), ..NONE };
        let mut t = box_100x200();
        t.grab(Handle::Move, Vec2::new(150.0, 200.0));
        // the left edge 6 from the canvas's edge, the middle 4 from the canvas's middle: the nearer wins
        t.drag(TransformMode::Uniform, Vec2::new(56.0, 504.0), &snap);
        let [a, ..] = t.content();
        assert!(close(a, Vec2::new(0.0, 400.0)), "{a:?}");
        // the lines it snapped onto show while it is held: the canvas's left edge and its middle
        // (the box's middle, 400 + 100, on it)
        assert_eq!(t.snapped(), [Some(0.0), Some(500.0)]);
        // out of reach: free, no lines
        t.drag(TransformMode::Uniform, Vec2::new(80.0, 470.0), &snap);
        assert!(close(t.content()[0], Vec2::new(30.0, 370.0)));
        assert_eq!(t.snapped(), [None, None]);
        // another layer's right edge at 333 takes the box's left edge, 3 off
        t.set_snap_targets(&[[233.0, 700.0, 100.0, 100.0]]);
        t.drag(TransformMode::Uniform, Vec2::new(380.0, 470.0), &snap);
        assert!(close(t.content()[0], Vec2::new(333.0, 370.0)), "{:?}", t.content()[0]);
        assert_eq!(t.snapped(), [Some(333.0), None]);
        // let go, the lines go
        t.release();
        assert_eq!(t.snapped(), [None, None]);
    }

    #[test]
    fn a_nudge_moves_one_pixel_towards_the_tap() {
        let mut t = box_100x200();
        t.nudge(Vec2::new(500.0, 210.0));
        assert!(close(t.content()[0], Vec2::new(101.0, 100.0)));
        t.nudge(Vec2::new(151.0, 0.0));
        assert!(close(t.content()[0], Vec2::new(101.0, 99.0)));
        t.nudge(centre(t.frame()));
        assert!(t.undo() && t.undo() && !t.undo());
    }

    #[test]
    fn a_warp_bends_through_its_mesh_and_flips_and_resets() {
        let mut t = box_100x200();
        t.start_warp();
        let m = t.warp().unwrap();
        assert!(close(m[5], Vec2::new(100.0 + 100.0 / 3.0, 100.0 + 200.0 / 3.0)));
        // a corner node is its control point
        t.grab(Handle::Corner(2), Vec2::new(200.0, 300.0));
        t.drag(TransformMode::Warp, Vec2::new(230.0, 310.0), &NONE);
        t.release();
        assert!(close(t.warp().unwrap()[15], Vec2::new(230.0, 310.0)));
        assert!(close(t.frame()[2], Vec2::new(230.0, 310.0)));
        // the surface under the touch follows it
        let before = t.warp().unwrap();
        let at = warp::point(&before, 0.5, 0.5);
        t.grab(Handle::Move, at);
        t.drag(TransformMode::Warp, at + Vec2::new(20.0, 0.0), &NONE);
        assert!(close(warp::point(&t.warp().unwrap(), 0.5, 0.5), at + Vec2::new(20.0, 0.0)));
        // off the mesh: all of it moves
        t.grab(Handle::Move, Vec2::new(0.0, 0.0));
        t.drag(TransformMode::Warp, Vec2::new(5.0, 0.0), &NONE);
        assert!(close(t.warp().unwrap()[0], before[0] + Vec2::new(5.0, 0.0)));
        t.release();
        t.flip_horizontal();
        let flipped = t.warp().unwrap();
        assert!(close(flipped[0], before[3] + Vec2::new(5.0, 0.0)));
        t.rotate(std::f32::consts::FRAC_PI_2);
        t.reset();
        assert_eq!(t.warp(), None);
        assert!(t.undo() && t.warp().is_some());
    }

    #[test]
    fn hull_of_a_square_with_inner_points() {
        let pts = [
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(2.0, 2.0),
            Vec2::new(0.0, 2.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 0.0),
        ];
        let hull = convex_hull(&pts);
        assert_eq!(hull.len(), 4, "{hull:?}");
        for corner in [Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(2.0, 2.0), Vec2::new(0.0, 2.0)] {
            assert!(hull.contains(&corner));
        }
        assert_eq!(convex_hull(&[Vec2::new(1.0, 1.0)]).len(), 1);
    }

    #[test]
    fn a_size_and_an_angle_typed_in() {
        let mut t = box_100x200();
        let c = centre(t.frame());
        t.set_size(50.0, 400.0);
        let (w, h) = t.size();
        assert!((w - 50.0).abs() < 1e-3 && (h - 400.0).abs() < 1e-3, "{w} {h}");
        assert!(close(centre(t.frame()), c));
        t.set_angle(30f32.to_radians());
        assert!((t.angle().to_degrees() - 30.0).abs() < 1e-3);
        // turned, a size keeps the turn
        t.set_size(100.0, 100.0);
        assert!((t.angle().to_degrees() - 30.0).abs() < 1e-3);
        let (w, h) = t.size();
        assert!((w - 100.0).abs() < 1e-2 && (h - 100.0).abs() < 1e-2);
        // nothing for sizes under a pixel or not numbers
        t.set_size(0.5, 10.0);
        t.set_size(f32::NAN, 10.0);
        assert!((t.size().0 - 100.0).abs() < 1e-2);
        assert!(t.undo() && t.undo() && t.undo() && !t.undo());
    }

    #[test]
    fn content_moved_lands_on_whole_pixels_halves_away_from_zero() {
        let mut t = box_100x200();
        assert_eq!(t.placed(), t.source());
        t.grab(Handle::Move, Vec2::new(150.0, 150.0));
        t.drag(TransformMode::Uniform, Vec2::new(150.5, 149.5), &NONE);
        // the box where it was dragged; the pixels half a pixel on, away from zero
        assert!(quad_close(t.content(), rect(100.5, 99.5, 100.0, 200.0)));
        assert_eq!(t.placed(), rect(101.0, 99.0, 100.0, 200.0));
        t.drag(TransformMode::Uniform, Vec2::new(153.3, 147.8), &NONE);
        assert_eq!(t.placed(), rect(103.0, 98.0, 100.0, 200.0));
        t.drag(TransformMode::Uniform, Vec2::new(149.6, 150.4), &NONE);
        assert_eq!(t.placed(), rect(100.0, 100.0, 100.0, 200.0));
        // far out on a big canvas, where corners kept as f32 are rounded: still a move
        let mut far = Transform::new(15000.0, 9000.0, 3.0, 2.0, Vec::new());
        far.grab(Handle::Move, Vec2::new(15001.0, 9001.0));
        far.drag(TransformMode::Uniform, Vec2::new(15001.3, 9000.6), &NONE);
        assert_eq!(far.placed(), rect(15000.0, 9000.0, 3.0, 2.0));
    }

    #[test]
    fn content_turned_by_quarters_or_mirrored_lands_on_whole_pixels() {
        let mut t = box_100x200();
        t.grab(Handle::Move, Vec2::new(150.0, 150.0));
        t.drag(TransformMode::Uniform, Vec2::new(150.3, 150.6), &NONE);
        t.release();
        let whole = |q: Quad| q.iter().all(|p| p.x.fract() == 0.0 && p.y.fract() == 0.0);
        // a quarter turn about the box's middle, (150.3, 200.6): the corners come within half a
        // pixel of where it puts them, each on a whole pixel
        t.rotate(std::f32::consts::FRAC_PI_2);
        let (placed, content) = (t.placed(), t.content());
        assert!(whole(placed), "{placed:?}");
        assert!(placed.iter().zip(&content).all(|(p, c)| p.distance(*c) <= 0.71), "{placed:?} {content:?}");
        // the source's top left corner went to the top right, its top edge down the right side
        assert_eq!(placed[1] - placed[0], Vec2::new(0.0, 100.0));
        assert_eq!(placed[3] - placed[0], Vec2::new(-200.0, 0.0));
        // two eighths of a turn make a quarter as well
        t.undo();
        t.rotate(std::f32::consts::FRAC_PI_4);
        t.rotate(std::f32::consts::FRAC_PI_4);
        assert!(whole(t.placed()), "{:?}", t.placed());
        t.flip_horizontal();
        t.flip_vertical();
        assert!(whole(t.placed()), "{:?}", t.placed());
    }

    #[test]
    fn content_scaled_turned_distorted_or_warped_lands_where_it_is() {
        let mut t = box_100x200();
        t.rotate(std::f32::consts::FRAC_PI_4);
        assert_eq!(t.placed(), t.content());
        t.reset();
        t.rotate(0.3);
        assert_eq!(t.placed(), t.content());
        // a turn too small to see goes on whole pixels
        t.reset();
        t.rotate(1e-6);
        assert_eq!(t.placed(), t.source());
        t.reset();
        t.set_size(100.4, 200.0);
        assert_eq!(t.placed(), t.content());
        t.reset();
        t.grab(Handle::Corner(2), Vec2::new(200.0, 300.0));
        t.drag(TransformMode::Distort, Vec2::new(203.0, 301.0), &NONE);
        t.release();
        assert_eq!(t.placed(), t.content());
        // a warp's mesh, moved as a whole by a fraction, is drawn through the mesh
        t.reset();
        t.start_warp();
        t.grab(Handle::Move, Vec2::new(-50.0, -50.0));
        t.drag(TransformMode::Warp, Vec2::new(-49.5, -50.0), &NONE);
        assert!(quad_close(t.content(), rect(100.5, 100.0, 100.0, 200.0)), "{:?}", t.content());
        assert_eq!(t.placed(), t.content());
    }

    /// [`box_100x200`], pinned, with its pivot dragged from the centre to `to`.
    fn pivoted(to: Vec2) -> Transform {
        let mut t = box_100x200();
        t.set_pinned(true);
        t.grab(Handle::Pivot, Vec2::new(150.0, 200.0));
        t.drag(TransformMode::Freeform, to, &NONE);
        t.release();
        t
    }

    fn dragged(t: &mut Transform, mode: TransformMode, handle: Handle, from: Vec2, to: Vec2) {
        t.grab(handle, from);
        t.drag(mode, to, &NONE);
        t.release();
    }

    #[test]
    fn the_pivot_moves_alone_and_undoes() {
        let mut t = box_100x200();
        assert!(!t.pivot_moved() && close(t.pivot(), Vec2::new(150.0, 200.0)));
        // well outside the box, held a little off its middle: it goes as far as the touch did
        t.grab(Handle::Pivot, Vec2::new(153.0, 201.0));
        assert!(t.drag(TransformMode::Freeform, Vec2::new(403.0, 51.0), &NONE));
        t.release();
        assert!(t.pivot_moved() && close(t.pivot(), Vec2::new(400.0, 50.0)));
        assert!(quad_close(t.content(), rect(100.0, 100.0, 100.0, 200.0)));
        assert_eq!(t.placed(), t.source());
        t.centre_pivot();
        assert!(!t.pivot_moved());
        assert!(t.undo() && t.pivot_moved());
        assert!(t.undo() && !t.pivot_moved() && !t.undo());
    }

    #[test]
    fn the_pivot_snaps_onto_the_box_s_nodes_and_centre() {
        let near = Guides { pivot_reach: 8.0, ..NONE };
        let mut t = box_100x200();
        t.grab(Handle::Pivot, Vec2::new(150.0, 200.0));
        t.drag(TransformMode::Freeform, Vec2::new(195.0, 104.0), &near);
        assert_eq!(t.pivot(), Vec2::new(200.0, 100.0));
        t.drag(TransformMode::Freeform, Vec2::new(103.0, 198.0), &near);
        assert_eq!(t.pivot(), Vec2::new(100.0, 200.0));
        t.drag(TransformMode::Freeform, Vec2::new(120.0, 150.0), &near);
        assert_eq!(t.pivot(), Vec2::new(120.0, 150.0));
        // brought back to the centre it is as it began
        t.drag(TransformMode::Freeform, Vec2::new(152.0, 203.0), &near);
        assert!(!t.pivot_moved());
        t.release();
        assert!(!t.can_undo());
    }

    #[test]
    fn turns_are_about_the_pivot() {
        let p = Vec2::new(100.0, 100.0);
        let quarter = [p, Vec2::new(100.0, 200.0), Vec2::new(-100.0, 200.0), Vec2::new(-100.0, 100.0)];
        let mut t = pivoted(p);
        dragged(&mut t, TransformMode::Uniform, Handle::Rotate, Vec2::new(150.0, 100.0), Vec2::new(100.0, 150.0));
        assert!(quad_close(t.content(), quarter), "{:?}", t.content());
        assert!(close(t.pivot(), p));
        // the toolbar's turn and an angle typed in too
        let mut t = pivoted(p);
        t.rotate(std::f32::consts::FRAC_PI_2);
        assert!(quad_close(t.content(), quarter));
        let mut t = pivoted(p);
        t.set_angle(std::f32::consts::FRAC_PI_2);
        assert!(quad_close(t.content(), quarter));
    }

    #[test]
    fn handles_scale_about_the_pivot_and_leave_it_where_it_is() {
        use TransformMode::{Freeform, Uniform};
        let centre = Vec2::new(150.0, 200.0);
        let corner = (Handle::Corner(2), Vec2::new(200.0, 300.0));
        for mode in [Uniform, Freeform] {
            // left where it began: at the very centre
            let mut t = box_100x200();
            t.set_pinned(true);
            dragged(&mut t, mode, corner.0, corner.1, Vec2::new(250.0, 400.0));
            let [a, _, c, _] = t.content();
            assert!(
                a.distance(Vec2::new(50.0, 0.0)) < 0.01 && c.distance(Vec2::new(250.0, 400.0)) < 0.01,
                "{a:?} {c:?}"
            );
            assert!(t.pivot().distance(centre) < 0.01);
        }
        // the right edge about a pivot a quarter across: 75 from it to 150, twice as wide
        let p = Vec2::new(125.0, 120.0);
        let (from, to) = (Vec2::new(200.0, 200.0), Vec2::new(275.0, 200.0));
        let mut t = pivoted(p);
        dragged(&mut t, Freeform, Handle::Edge(1), from, to);
        assert!(quad_close(t.content(), rect(75.0, 100.0, 200.0, 200.0)), "{:?}", t.content());
        let mut t = pivoted(p);
        dragged(&mut t, Uniform, Handle::Edge(1), from, to);
        assert!(quad_close(t.content(), rect(75.0, 80.0, 200.0, 400.0)), "{:?}", t.content());
        assert!(close(t.pivot(), p));
        // outside the box, past the edge dragged: the edge still follows the touch
        let mut t = pivoted(Vec2::new(300.0, 200.0));
        dragged(&mut t, Freeform, Handle::Edge(1), from, Vec2::new(250.0, 200.0));
        assert!(quad_close(t.content(), rect(200.0, 100.0, 50.0, 200.0)), "{:?}", t.content());
        // a size typed in
        let mut t = pivoted(Vec2::new(100.0, 100.0));
        t.set_size(50.0, 400.0);
        assert!(quad_close(t.content(), rect(100.0, 100.0, 50.0, 400.0)), "{:?}", t.content());
    }

    #[test]
    fn a_turned_box_scales_about_its_pivot_along_its_own_sides() {
        let mut t = pivoted(Vec2::new(120.0, 260.0));
        t.rotate(0.5);
        let (p, before, (w, h)) = (t.pivot(), t.frame(), t.size());
        let corner = before[2];
        let to = corner + (before[1] - before[0]) * 0.8;
        dragged(&mut t, TransformMode::Freeform, Handle::Corner(2), corner, to);
        assert!(close(t.pivot(), p) && close(t.frame()[2], to), "{:?}", t.frame());
        assert!((t.angle() - 0.5).abs() < 1e-4);
        // the corner is 0.8 of the width from the pivot, and went as far again: twice as wide
        assert!((t.size().0 - 2.0 * w).abs() < 1e-2 && (t.size().1 - h).abs() < 1e-2, "{:?}", t.size());
    }

    #[test]
    fn a_handle_the_pivot_is_on_stays_there() {
        let corner = Vec2::new(200.0, 300.0);
        let as_it_was = rect(100.0, 100.0, 100.0, 200.0);
        for mode in [TransformMode::Uniform, TransformMode::Freeform] {
            let mut t = pivoted(corner);
            dragged(&mut t, mode, Handle::Corner(2), corner, Vec2::new(250.0, 400.0));
            assert!(quad_close(t.content(), as_it_was), "{:?}", t.content());
            // the edge it is on too
            let mut t = pivoted(corner);
            dragged(&mut t, mode, Handle::Edge(1), Vec2::new(200.0, 200.0), Vec2::new(250.0, 200.0));
            assert!(quad_close(t.content(), as_it_was), "{:?}", t.content());
            // the corner across from it goes with the touch
            let mut t = pivoted(corner);
            dragged(&mut t, mode, Handle::Corner(0), Vec2::new(100.0, 100.0), Vec2::new(50.0, 0.0));
            assert!(quad_close(t.content(), rect(50.0, 0.0, 150.0, 300.0)), "{:?}", t.content());
        }
        // on the corner's side only: up and down about the pivot, across not at all
        let mut t = pivoted(Vec2::new(200.0, 200.0));
        dragged(&mut t, TransformMode::Freeform, Handle::Corner(2), corner, Vec2::new(250.0, 400.0));
        assert!(quad_close(t.content(), rect(100.0, 0.0, 100.0, 400.0)), "{:?}", t.content());
    }

    #[test]
    fn unpinned_the_pivot_is_kept_and_does_nothing() {
        use TransformMode::{Freeform, Uniform};
        let p = Vec2::new(400.0, 50.0);
        type Change = fn(&mut Transform);
        let changes: [Change; 8] = [
            |t| t.rotate(0.7),
            |t| t.set_angle(1.0),
            |t| t.set_size(50.0, -400.0),
            Transform::flip_horizontal,
            Transform::flip_vertical,
            |t| dragged(t, Freeform, Handle::Corner(2), Vec2::new(200.0, 300.0), Vec2::new(250.0, 400.0)),
            |t| dragged(t, Uniform, Handle::Edge(1), Vec2::new(200.0, 200.0), Vec2::new(250.0, 210.0)),
            |t| dragged(t, Freeform, Handle::Rotate, Vec2::new(150.0, 60.0), Vec2::new(220.0, 100.0)),
        ];
        for (i, change) in changes.iter().enumerate() {
            let (mut plain, mut off, mut on) = (box_100x200(), pivoted(p), pivoted(p));
            off.set_pinned(false);
            for t in [&mut plain, &mut off, &mut on] {
                change(t);
            }
            assert_eq!((off.content(), off.frame()), (plain.content(), plain.frame()), "change {i}");
            assert!(!quad_close(on.content(), plain.content()), "change {i} is about the pin while it is on");
        }
        let mut t = pivoted(p);
        t.set_pinned(false);
        assert!(t.can_undo(), "only the pivot's drag");
        t.set_pinned(true);
        assert!(close(t.pivot(), p), "where it was left");
    }

    #[test]
    fn pinned_at_the_centre_every_handle_scales_about_it() {
        let c = Vec2::new(150.0, 200.0);
        let nodes = [
            (Handle::Corner(0), Vec2::new(100.0, 100.0)),
            (Handle::Corner(1), Vec2::new(200.0, 100.0)),
            (Handle::Corner(3), Vec2::new(100.0, 300.0)),
            (Handle::Edge(0), Vec2::new(150.0, 100.0)),
            (Handle::Edge(1), Vec2::new(200.0, 200.0)),
            (Handle::Edge(3), Vec2::new(100.0, 200.0)),
        ];
        for mode in [TransformMode::Uniform, TransformMode::Freeform] {
            for (handle, at) in nodes {
                let mut t = box_100x200();
                t.set_pinned(true);
                dragged(&mut t, mode, handle, at, at + (at - c));
                let now = centre(t.content());
                assert!(close(now, c), "{handle:?} in {mode:?}: the middle went to {now:?}");
                assert!(t.size() != (100.0, 200.0), "{handle:?} in {mode:?}");
                assert!(!t.pivot_moved());
            }
        }
    }

    #[test]
    fn flips_are_across_the_pivot() {
        let mut t = pivoted(Vec2::new(200.0, 250.0));
        t.flip_horizontal();
        let [a, b, ..] = t.content();
        assert!(close(a, Vec2::new(300.0, 100.0)) && close(b, Vec2::new(200.0, 100.0)), "{a:?} {b:?}");
        assert!(quad_close(t.frame(), rect(200.0, 100.0, 100.0, 200.0)));
        assert!(close(t.pivot(), Vec2::new(200.0, 250.0)));
        t.flip_horizontal();
        assert!(quad_close(t.content(), rect(100.0, 100.0, 100.0, 200.0)));
        t.flip_vertical();
        assert!(quad_close(t.frame(), rect(100.0, 200.0, 100.0, 200.0)));
        assert!(close(t.content()[0], Vec2::new(100.0, 400.0)));
    }

    #[test]
    fn the_pivot_goes_with_the_content_and_a_reset_or_a_warp_centres_it() {
        let mut t = pivoted(Vec2::new(100.0, 100.0));
        dragged(&mut t, TransformMode::Freeform, Handle::Move, Vec2::new(150.0, 150.0), Vec2::new(180.0, 140.0));
        assert!(close(t.pivot(), Vec2::new(130.0, 90.0)));
        // a corner distorted takes a pivot on it along
        dragged(&mut t, TransformMode::Distort, Handle::Corner(0), Vec2::new(130.0, 90.0), Vec2::new(110.0, 80.0));
        assert!(close(t.pivot(), Vec2::new(110.0, 80.0)));
        t.reset();
        assert!(!t.pivot_moved() && close(t.pivot(), Vec2::new(150.0, 200.0)));
        let mut t = pivoted(Vec2::new(100.0, 100.0));
        t.start_warp();
        assert!(!t.pivot_moved());
    }
}
