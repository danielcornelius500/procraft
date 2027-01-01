//! Drawn lines edited by their points: a line picked on the canvas, its points dragged, added and taken off,
//! the line pulled like clay or moved whole, and laid again as it goes with the brush it was drawn with, as
//! thick as it was. What the lines are is the core's (`line_edit.rs`); this is the tool over the canvas.

use std::time::{Duration, Instant};

use egui::{Align2, Color32, CursorIcon, Id, Key, Order, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use procraft_core::line_edit::{LineInfo, LineLayer, LineLook, PLUGIN};
use procraft_core::{CanvasSession, Plugins, tr};
use procraft_engine::geom::Vec2 as Point;
use procraft_engine::line::Line;

use crate::colours::Colours;
use crate::compact_colours::{CompactColours, Picked};
use crate::draw_tool::{FILL_COLOUR, OPTIONS, REMOVE_POINT, ROOMY, View, header, move_view};
use crate::fingers::{Fingers, Press};
use crate::icons::{Icon, Part};
use crate::look::{Look, Weight, argb, pc, text, text_in};
use crate::steps;
use crate::transform::{
    Button, MENU_ARROW, MENU_GROUP, MENU_LINE, MENU_TEXT, MENU_WIDTH, Tapped, button_tip, floating_toolbar,
    menu_slider_typed, menu_title, popover_frame,
};

/// How near a point, a handle or a line a press takes it (window points).
const NEAR: f32 = 12.0;
const TURNS: f32 = 34.0;
/// A press that moves no further than this is a tap.
const TAP: f32 = 4.0;
/// How near two ends are to be one, on the window.
const MEET: f32 = 10.0;
/// The pull's size at the ends of its slider.
const PULLS: (f32, f32) = (10.0, 260.0);
/// The most lines whose middles are shown all at once.
const SHOWN: usize = 600;
const ROW: f32 = 46.0;
/// How long the plugin is waited for.
const STARTS: Duration = Duration::from_secs(20);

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

pub const LINES_ICON: Icon = Icon {
    name: "bar lines",
    width: 24.0,
    height: 24.0,
    parts: &[
        Part { d: "M5 17C7 8 17 16 19 7", stroke: 1.5, fill: false, even_odd: false },
        Part {
            d: "M2.8 15L7.2 15L7.2 19.4L2.8 19.4ZM16.8 4.6L21.2 4.6L21.2 9L16.8 9Z",
            stroke: 0.0,
            fill: true,
            even_odd: false,
        },
    ],
};
const POINTS: Icon = line_icon!("line points", "M5 17C7 8 17 16 19 7M3 15L7 15L7 19L3 19ZM17 5L21 5L21 9L17 9Z");
const PULL: Icon = line_icon!("line pull", "M3 17C8 17 8 8 12 8C16 8 16 17 21 17M12 14L12 3.5M9 6.5L12 3.5L15 6.5");
const MOVE: Icon = line_icon!(
    "line move",
    "M12 3L12 21M3 12L21 12M9.5 5.5L12 3L14.5 5.5M9.5 18.5L12 21L14.5 18.5M5.5 9.5L3 12L5.5 14.5M18.5 9.5L21 12L18.5 14.5"
);
const ADD_POINT: Icon = line_icon!("line add point", "M3 18C6 11 9 9 13 8.5M18 4L18 12M14 8L22 8");
const CORNER: Icon = line_icon!("line corner", "M4 19L12 6L20 19");
const SMOOTH: Icon = line_icon!("line smooth", "M4 19C5 2 19 2 20 19");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Points,
    Pull,
    Move,
}

const MODES: [(Mode, &str, Icon); 3] =
    [(Mode::Points, "Points", POINTS), (Mode::Pull, "Pull", PULL), (Mode::Move, "Move", MOVE)];

/// What is held, and what it was as it was taken.
enum Hold {
    Nothing,
    Pan,
    Anchor(usize),
    Control(usize, bool),
    /// The line itself between two points: which stretch, and where along it.
    Bend(usize, f32),
    /// The lines under the pull, ready to go with it.
    Pull(Vec<(u32, Line)>, f32),
    Whole,
    Size(Point),
    Turn(Point),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Popup {
    Look,
    More,
}

/// What More does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum More {
    Smooth,
    Straighten,
    Close,
    Split,
    Join,
    Brush,
    Duplicate,
    Delete,
}

/// What the tool has come to, for the app to do.
pub enum Ended {
    Closed,
    /// Closed on a new line layer, to be drawn on.
    Draw,
}

pub struct LineTool {
    pub open: bool,
    mode: Mode,
    layer: u64,
    is: Option<LineLayer>,
    /// The layer's lines, as of its `version`.
    lines: Vec<LineInfo>,
    version: usize,
    chosen: Option<(u32, Line)>,
    point: Option<usize>,
    hold: Option<Hold>,
    fingers: Fingers,
    /// Where the press began (window points, canvas pixels), and whether it has become a drag.
    from: (Pos2, Point),
    dragged: bool,
    /// The lines as the press found them.
    was: Option<Line>,
    last: Option<Pos2>,
    /// The step the drag has made, made again as it goes on; when, and how long that took.
    over: Option<u64>,
    laid: Option<(Instant, Duration)>,
    waits: bool,
    popup: Option<Popup>,
    picking: Option<CompactColours>,
    /// The look being slid: the step it is, made again as it goes on.
    sliding: Option<Option<u64>>,
    pull: f32,
    /// The canvas's last step as the tool opened.
    since: Option<u64>,
    /// What was asked of the card, waiting for the plugin to start, and since when.
    asked: Option<(u8, Instant)>,
    /// Something to be said, for the app to show.
    pub said: Option<&'static str>,
}

impl Default for LineTool {
    fn default() -> LineTool {
        LineTool {
            open: false,
            mode: Mode::Points,
            layer: 0,
            is: None,
            lines: Vec::new(),
            version: 0,
            chosen: None,
            point: None,
            hold: None,
            fingers: Fingers::default(),
            from: (Pos2::ZERO, Point::ZERO),
            dragged: false,
            was: None,
            last: None,
            over: None,
            laid: None,
            waits: false,
            popup: None,
            picking: None,
            sliding: None,
            pull: 80.0,
            since: None,
            asked: None,
            said: None,
        }
    }
}

fn to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let along = b - a;
    let t = ((p - a).dot(along) / along.length_sq().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + along * t)
}

impl LineTool {
    pub fn begin(&mut self, session: &CanvasSession, plugins: &Plugins) {
        self.close();
        self.open = true;
        self.since = session.last_step();
        self.look_at(session, plugins);
    }

    /// The layer in use taken up as it is.
    fn look_at(&mut self, session: &CanvasSession, plugins: &Plugins) {
        self.layer = session.layer_in_use();
        self.is = Some(session.line_layer(self.layer));
        if self.is == Some(LineLayer::Off) {
            // (it starts meanwhile: see `show`)
            plugins.set_on(PLUGIN.to_owned(), true);
        }
        self.let_line_go();
        self.read(session);
        if let [only] = self.lines.as_slice() {
            self.choose(session, only.id);
        }
    }

    pub fn close(&mut self) {
        let (mode, pull) = (self.mode, self.pull);
        *self = LineTool { mode, pull, ..LineTool::default() };
    }

    fn let_line_go(&mut self) {
        self.chosen = None;
        self.point = None;
        self.hold = None;
    }

    fn read(&mut self, session: &CanvasSession) {
        self.lines = session.lines(self.layer);
        self.version = session.lines_version(self.layer);
    }

    fn choose(&mut self, session: &CanvasSession, id: u32) {
        self.point = None;
        self.chosen = session.line(self.layer, id).map(|line| (id, line));
    }

    /// Whether there is a step of the tool's to undo, and one to redo.
    pub fn steps_left(&self, session: &CanvasSession) -> (bool, bool) {
        session.steps_since(self.since)
    }

    pub fn step(&mut self, session: &CanvasSession, undo: bool) {
        let (back, on) = self.steps_left(session);
        if self.hold.is_some() || !(if undo { back } else { on }) {
            return;
        }
        let layer = self.layer;
        _ = if undo { session.undo() } else { session.redo() };
        self.over = None;
        self.sliding = None;
        self.layer = session.layer_in_use();
        self.is = Some(session.line_layer(self.layer));
        self.read(session);
        // the line stays chosen where it is still there
        let chosen = self.chosen.take().map(|c| c.0).filter(|_| self.layer == layer);
        let point = self.point.take();
        if let Some(id) = chosen {
            self.choose(session, id);
            self.point = point.filter(|p| self.chosen.as_ref().is_some_and(|(_, l)| *p < l.anchors()));
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        colours: &Colours,
        plugins: &Plugins,
    ) -> Option<Ended> {
        let view = View::of(ctx, session)?;
        if self.is == Some(LineLayer::Off) {
            ctx.request_repaint_after(Duration::from_millis(50));
            if session.line_layer(self.layer) != LineLayer::Off {
                self.look_at(session, plugins);
            }
        }
        // changed under the tool (a plugin, another window)
        if self.hold.is_none() && self.sliding.is_none() && session.lines_version(self.layer) != self.version {
            let id = self.chosen.as_ref().map(|c| c.0);
            self.read(session);
            if let Some(id) = id {
                self.choose(session, id);
            }
        }
        let edits = self.is == Some(LineLayer::Lines) && !self.lines.is_empty();
        if let Some(undo) = self.fingers.read(ctx) {
            self.take_back(session);
            self.step(session, undo);
        }
        self.canvas(ctx, session, &view, edits);
        if edits {
            self.marks(ctx, &view);
        }
        let said = match (edits, self.mode, &self.chosen) {
            (false, ..) => "",
            (_, Mode::Pull, _) => tr("Drag to pull the lines under the circle. They keep their thickness."),
            (_, _, None) => tr("Tap a line to edit it."),
            (_, Mode::Points, _) => tr("Drag a point or the line itself. Tap the line to add a point."),
            (_, Mode::Move, _) => tr("Drag to move, a corner to size, outside a corner to turn."),
        };
        let mut done = header(ctx, look, tr("Edit Lines"), said);
        self.keys(ctx, session, &mut done);
        if edits {
            self.toolbar(ctx, look, session);
            self.popover(ctx, session, &view);
            self.pick(ctx, look, session, colours);
            if steps::settled(ctx) {
                self.sliding = None;
            }
        } else if let Some(ended) = self.card(ctx, session, plugins) {
            self.close();
            return Some(ended);
        }
        match done? {
            true => {}
            false => {
                // what it did is taken back, a step at a time
                self.hold = None;
                for _ in 0..500 {
                    if !session.steps_since(self.since).0 {
                        break;
                    }
                    _ = session.undo();
                }
            }
        }
        self.close();
        Some(Ended::Closed)
    }

    fn keys(&mut self, ctx: &egui::Context, session: &CanvasSession, done: &mut Option<bool>) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (enter, escape, delete) = ctx.input_mut(|i| {
            (
                i.key_pressed(Key::Enter),
                i.consume_key(egui::Modifiers::NONE, Key::Escape),
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
            )
        });
        if escape {
            if self.popup.take().is_none() && self.picking.take().is_none() {
                if self.chosen.is_some() && self.lines.len() > 1 {
                    self.let_line_go();
                } else {
                    *done = Some(false);
                }
            }
        } else if enter {
            *done = Some(true);
        } else if delete && self.hold.is_none() {
            if self.point.is_some() {
                self.remove_point(session);
            } else {
                self.more(session, More::Delete, 0.0);
            }
        }
    }

    // what is under the pointer

    fn line_at(&self, view: &View, at: Pos2) -> Option<u32> {
        let mut best: Option<(f32, u32)> = None;
        for line in &self.lines {
            let half = line.width * view.scale() / view.pixels_per_point() / 2.0;
            for path in &line.paths {
                // (points nearer together than the window shows are passed over)
                let mut last: Option<Pos2> = None;
                for p in path {
                    let p = view.out(*p);
                    let Some(a) = last else {
                        last = Some(p);
                        continue;
                    };
                    if a.distance(p) < 2.0 {
                        continue;
                    }
                    last = Some(p);
                    let far = (to_segment(at, a, p) - half).max(0.0);
                    if far < view.near(NEAR) && best.is_none_or(|b| far <= b.0) {
                        best = Some((far, line.id));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    fn point_at(&self, view: &View, at: Pos2) -> Option<Hold> {
        let (_, line) = self.chosen.as_ref()?;
        if let Some(i) = self.point {
            for (k, c) in line.controls(i).into_iter().enumerate() {
                let Some(c) = c.map(|c| view.out(c)) else { continue };
                // (one lying on its point is taken by the point)
                if c.distance(at) < view.near(NEAR) && c.distance(view.out(line.anchor(i))) > NEAR * 0.8 {
                    return Some(Hold::Control(i, k == 1));
                }
            }
        }
        (0..line.anchors())
            .map(|i| (view.out(line.anchor(i)).distance(at), i))
            .filter(|(far, _)| *far < view.near(NEAR))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, i)| Hold::Anchor(i))
    }

    fn on_chosen(&self, view: &View, at: Pos2) -> Option<(usize, f32)> {
        let (id, line) = self.chosen.as_ref()?;
        let (far, k, t) = line.nearest(view.back(at))?;
        let width = self.lines.iter().find(|l| l.id == *id).map_or(0.0, |l| l.width);
        let to_points = view.scale() / view.pixels_per_point();
        ((far - width / 2.0) * to_points < view.near(NEAR)).then_some((k, t))
    }

    /// The box round the chosen line, its corners on the window.
    fn frame(&self, view: &View) -> Option<([Point; 4], [Pos2; 4])> {
        let (lo, hi) = self.chosen.as_ref()?.1.bounds();
        let by = 14.0 * view.pixels_per_point() / view.scale();
        let (lo, hi) = (lo - Point::new(by, by), hi + Point::new(by, by));
        let corners = [lo, Point::new(hi.x, lo.y), hi, Point::new(lo.x, hi.y)];
        Some((corners, corners.map(|c| view.out(c))))
    }

    fn pressed(&mut self, session: &CanvasSession, view: &View, at: Pos2) -> Hold {
        if self.mode == Mode::Pull {
            let (p, radius) = (view.back(at), self.pull_radius(view));
            let near = |l: &LineInfo| l.paths.iter().flatten().any(|q| q.distance(p) < radius);
            let mut ids: Vec<u32> = self.lines.iter().filter(|l| near(l)).map(|l| l.id).collect();
            if let Some((id, _)) = self.chosen {
                ids.retain(|i| *i == id);
            }
            let ready = |id: u32| {
                let mut line = session.line(self.layer, id)?;
                line.ready_to_pull(p, radius);
                Some((id, line))
            };
            return Hold::Pull(ids.into_iter().filter_map(ready).collect(), radius);
        }
        if self.mode == Mode::Points
            && let Some(hold) = self.point_at(view, at)
        {
            if let Hold::Anchor(i) = hold {
                self.point = Some(i);
            }
            return hold;
        }
        if self.mode == Mode::Move
            && let Some((places, corners)) = self.frame(view)
        {
            let near = corners.iter().enumerate().map(|(i, c)| (c.distance(at), i));
            let near = near.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((f32::MAX, 0));
            let across = places.get((near.1 + 2) % 4).copied().unwrap_or(Point::ZERO);
            let middle = places.iter().fold(Point::ZERO, |m, p| m + *p * 0.25);
            let inside = Rect::from_points(&corners).contains(at);
            if near.0 < view.near(NEAR) {
                return Hold::Size(across);
            }
            if near.0 < view.near(TURNS) && !inside {
                return Hold::Turn(middle);
            }
            if self.on_chosen(view, at).is_some() {
                return Hold::Whole;
            }
            // another line under the pointer is picked, but inside the box this one goes
            if self.line_at(view, at).is_none() && inside {
                return Hold::Whole;
            }
        } else if let Some((k, t)) = self.on_chosen(view, at) {
            return Hold::Bend(k, t);
        }
        match self.line_at(view, at) {
            Some(id) => {
                self.choose(session, id);
                if self.mode == Mode::Move { Hold::Whole } else { Hold::Nothing }
            }
            None => {
                self.let_line_go();
                Hold::Nothing
            }
        }
    }

    fn pull_radius(&self, view: &View) -> f32 {
        self.pull * view.pixels_per_point() / view.scale()
    }

    /// The line held, as the pointer at `p` has it.
    fn drag(&mut self, session: &CanvasSession, p: Point, shift: bool) {
        let by = p - self.from.1;
        if let Some(Hold::Pull(ready, radius)) = &self.hold {
            let pulled: Vec<(u32, Line)> =
                ready.iter().map(|(id, l)| (*id, l.pulled(self.from.1, *radius, by))).collect();
            if let Some((id, line)) = &mut self.chosen
                && let Some((_, new)) = pulled.iter().find(|(i, _)| i == id)
            {
                *line = new.clone();
            }
            self.lay(session, &pulled);
            return;
        }
        let (Some((id, line)), Some(was)) = (&mut self.chosen, &self.was) else { return };
        let mut new = was.clone();
        match &self.hold {
            Some(Hold::Anchor(i)) => {
                let by = match shift {
                    true if by.x.abs() > by.y.abs() => Point::new(by.x, 0.0),
                    true => Point::new(0.0, by.y),
                    false => by,
                };
                new.move_anchor(*i, was.anchor(*i) + by);
            }
            Some(Hold::Control(i, ahead)) => {
                let [before, after] = was.controls(*i);
                let Some(at) = (if *ahead { after } else { before }) else { return };
                new.move_control(*i, *ahead, at + by);
            }
            Some(Hold::Bend(k, t)) => new.bend(*k, *t, by),
            Some(Hold::Whole) => new = was.placed(Point::ZERO, 1.0, 0.0, by),
            Some(Hold::Size(about)) => {
                let (a, b) = (self.from.1 - *about, p - *about);
                let size = (b.dot(a) / a.dot(a).max(1e-6)).max(0.02);
                new = was.placed(*about, size, 0.0, Point::ZERO);
            }
            Some(Hold::Turn(about)) => {
                let (a, b) = (self.from.1 - *about, p - *about);
                let mut turn = a.cross(b).atan2(a.dot(b));
                if shift {
                    let step = std::f32::consts::PI / 12.0;
                    turn = (turn / step).round() * step;
                }
                new = was.placed(*about, 1.0, turn, Point::ZERO);
            }
            _ => return,
        }
        *line = new.clone();
        let laid = [(*id, new)];
        self.lay(session, &laid);
    }

    /// `lines` laid as they are now, in place of what this drag laid before: as often as there is time for,
    /// the last once it is let go.
    fn lay(&mut self, session: &CanvasSession, lines: &[(u32, Line)]) {
        if lines.is_empty() {
            return;
        }
        let soon = self.laid.is_some_and(|(at, took)| at.elapsed() < took * 2);
        if soon && self.hold.is_some() && self.dragged {
            self.waits = true;
            return;
        }
        let began = Instant::now();
        if let Some(step) = session.put_lines(self.layer, lines, self.over) {
            self.over = Some(step);
        }
        self.waits = false;
        self.laid = Some((Instant::now(), began.elapsed()));
    }

    fn let_go(&mut self, session: &CanvasSession, view: &View, at: Pos2) {
        let hold = self.hold.take();
        if self.dragged {
            if self.waits {
                // where it was let go
                self.laid = None;
                self.hold = hold;
                self.drag(session, view.back(at), false);
                self.hold = None;
            }
        } else if let (Some(Hold::Bend(k, t)), Some((id, line))) = (hold, &mut self.chosen) {
            // a tap on the line: a point there
            self.point = line.add_anchor(k, t);
            let laid = [(*id, line.clone())];
            self.lay(session, &laid);
        }
        self.over = None;
        self.dragged = false;
        self.was = None;
        self.read(session);
    }

    fn canvas(&mut self, ctx: &egui::Context, session: &CanvasSession, view: &View, edits: bool) {
        let screen = ctx.content_rect();
        egui::Area::new(Id::unique("line tool canvas")).fixed_pos(screen.min).order(Order::Middle).show(ctx, |ui| {
            let response = ui.allocate_rect(screen, Sense::click_and_drag());
            move_view(ui, session, &response);
            let (shift, space, primary, middle) = ui.input(|i| {
                let p = &i.pointer;
                (i.modifiers.shift, i.key_down(Key::Space), p.primary_down(), p.middle_down() || p.secondary_down())
            });
            // (a pen lifted takes its pointer with it, in the same frame)
            let at = ui
                .input(|i| i.pointer.latest_pos())
                .or(self.last.filter(|_| self.hold.is_some() || self.fingers.waiting()));
            self.last = at;
            let Some(at) = at else { return };
            if self.mode == Mode::Pull && edits && response.contains_pointer() {
                let ring = |r: f32, c: Color32| ui.painter().circle_stroke(at, self.pull + r, Stroke::new(1.0, c));
                ring(1.0, Color32::from_black_alpha(120));
                ring(0.0, Color32::WHITE);
            }
            let on = response.is_pointer_button_down_on() && (primary || middle);
            let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
            let view = &view.reaching(self.fingers.reach());
            let press = self.fingers.press(ui.ctx(), on.then_some(from), self.hold.is_some());
            match press {
                Press::Waits => return,
                Press::Aside => {
                    self.take_back(session);
                    return;
                }
                Press::Goes | Press::Tapped(_) => {}
            }
            if self.hold.is_none() {
                if response.contains_pointer() && !primary && !middle {
                    ui.ctx().set_cursor_icon(if space { CursorIcon::Grab } else { self.cursor(view, at, edits) });
                }
                let from = if let Press::Tapped(from) = press { from } else { from };
                if on || press != Press::Goes {
                    self.from = (from, view.back(from));
                    self.dragged = false;
                    self.over = None;
                    let closes = self.popup.take().is_some() | self.picking.take().is_some();
                    let hold = if middle || space {
                        Hold::Pan
                    } else if closes || !edits {
                        Hold::Nothing
                    } else {
                        self.pressed(session, view, from)
                    };
                    self.hold = Some(hold);
                    self.was = self.chosen.as_ref().map(|c| c.1.clone());
                }
                if press != Press::Goes {
                    self.let_go(session, view, from);
                }
                return;
            }
            if primary || middle {
                if let Some(Hold::Pan) = self.hold {
                    let by = ui.input(|i| i.pointer.delta()) * ui.ctx().pixels_per_point();
                    session.view_gesture(at.x, at.y, by.x, by.y, 1.0, 0.0);
                    self.from.1 = view.back(self.from.0);
                } else if self.dragged || at.distance(self.from.0) > TAP {
                    self.dragged = true;
                    self.drag(session, view.back(at), shift);
                }
                ui.ctx().request_repaint();
            } else {
                self.let_go(session, view, at);
            }
        });
    }

    /// What a finger moved before a second landed beside it is as it was: the step it made is undone.
    fn take_back(&mut self, session: &CanvasSession) {
        if self.hold.take().is_none() {
            return;
        }
        if self.over.take().is_some() {
            session.undo();
        }
        (self.dragged, self.waits, self.was) = (false, false, None);
        let id = self.chosen.as_ref().map(|c| c.0);
        self.read(session);
        if let Some(id) = id {
            self.choose(session, id);
        }
    }

    fn cursor(&self, view: &View, at: Pos2, edits: bool) -> CursorIcon {
        if !edits {
            return CursorIcon::Default;
        }
        match self.mode {
            Mode::Pull => CursorIcon::None,
            Mode::Points if self.point_at(view, at).is_some() => CursorIcon::Move,
            Mode::Points if self.on_chosen(view, at).is_some() => CursorIcon::Copy,
            Mode::Move if self.chosen.is_some() => match self.frame(view) {
                Some((_, corners)) => {
                    let near = corners.iter().map(|c| c.distance(at)).fold(f32::MAX, f32::min);
                    let inside = Rect::from_points(&corners).contains(at);
                    match near {
                        n if n < NEAR => CursorIcon::ResizeNwSe,
                        n if n < TURNS && !inside => CursorIcon::Alias,
                        _ if inside => CursorIcon::Move,
                        _ => CursorIcon::Default,
                    }
                }
                None => CursorIcon::Default,
            },
            _ if self.line_at(view, at).is_some() => CursorIcon::PointingHand,
            _ => CursorIcon::Default,
        }
    }

    fn marks(&self, ctx: &egui::Context, view: &View) {
        let painter = ctx.layer_painter(egui::LayerId::background());
        let blue = argb(pc::ACCENT);
        let shade = Color32::from_black_alpha(90);
        let id = self.chosen.as_ref().map(|c| c.0);
        let over = match (self.hold.is_none(), self.last) {
            (true, Some(at)) if self.mode != Mode::Pull => self.line_at(view, at),
            _ => None,
        };
        // where the others are, so that they can be found
        for line in self.lines.iter().rev().take(SHOWN).filter(|l| Some(l.id) != id && self.hold.is_none()) {
            let hovered = over == Some(line.id);
            for path in &line.paths {
                let mut out: Vec<Pos2> = Vec::new();
                for p in path.iter().map(|p| view.out(*p)) {
                    if out.last().is_none_or(|l| l.distance(p) > 4.0) {
                        out.push(p);
                    }
                }
                let ink = if hovered { blue } else { blue.gamma_multiply(0.35) };
                painter.add(Shape::line(out, Stroke::new(if hovered { 2.0 } else { 1.0 }, ink)));
            }
        }
        let Some((_, line)) = &self.chosen else { return };
        let out: Vec<Pos2> = line.path().iter().map(|(p, ..)| view.out(*p)).collect();
        painter.add(Shape::line(out.clone(), Stroke::new(3.5, Color32::from_white_alpha(150))));
        painter.add(Shape::line(out, Stroke::new(1.5, blue)));
        match self.mode {
            Mode::Pull => return,
            Mode::Move => {
                if let Some((_, corners)) = self.frame(view) {
                    for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
                        painter.line_segment([*a, *b], Stroke::new(3.0, shade));
                        painter.line_segment([*a, *b], Stroke::new(1.5, Color32::WHITE));
                    }
                    for c in corners {
                        painter.circle_filled(c, 7.5, shade);
                        painter.circle_filled(c, 6.5, Color32::WHITE);
                        painter.circle_filled(c, 4.5, blue);
                    }
                }
                return;
            }
            Mode::Points => {}
        }
        if let Some(i) = self.point {
            let here = view.out(line.anchor(i));
            for c in line.controls(i).into_iter().flatten().map(|c| view.out(c)) {
                if c.distance(here) > NEAR * 0.8 {
                    painter.line_segment([here, c], Stroke::new(2.5, shade));
                    painter.line_segment([here, c], Stroke::new(1.0, Color32::WHITE));
                    painter.circle_filled(c, 5.5, shade);
                    painter.circle_filled(c, 4.5, Color32::WHITE);
                }
            }
        }
        for i in 0..line.anchors() {
            let at = view.out(line.anchor(i));
            let chosen = self.point == Some(i);
            let r = if chosen { 6.5 } else { 5.0 };
            let (edge, fill) = if chosen { (Color32::WHITE, blue) } else { (blue, Color32::WHITE) };
            // (a corner square, a smooth point round)
            if line.is_corner(i) {
                let at = Rect::from_center_size(at, vec2(r, r) * 2.0);
                painter.rect_filled(at.expand(1.0), 1.0, shade);
                painter.rect_filled(at, 1.0, edge);
                painter.rect_filled(at.shrink(1.5), 1.0, fill);
            } else {
                painter.circle_filled(at, r + 1.0, shade);
                painter.circle_filled(at, r, edge);
                painter.circle_filled(at, r - 1.5, fill);
            }
        }
    }

    // the chosen line's points and look

    /// The chosen line changed by `work`, as a step.
    fn change(&mut self, session: &CanvasSession, work: impl FnOnce(&mut Line, Option<usize>) -> Option<usize>) {
        let Some((id, line)) = &mut self.chosen else { return };
        let was = line.clone();
        self.point = work(line, self.point);
        if *line != was {
            session.put_line(self.layer, *id, line, None);
            self.read(session);
        }
    }

    fn remove_point(&mut self, session: &CanvasSession) {
        self.change(session, |line, at| {
            let i = at?;
            if line.remove_anchor(i) { Some(i.min(line.anchors() - 1)) } else { Some(i) }
        });
    }

    /// A point more: after the one chosen, or where the line goes longest without one.
    fn add_point(&mut self, session: &CanvasSession) {
        self.change(session, |line, at| {
            let last = line.anchors().checked_sub(2)?;
            let far = |k: usize| line.anchor(k).distance(line.anchor(k + 1));
            let longest = (0..=last).max_by(|a, b| far(*a).total_cmp(&far(*b)));
            line.add_anchor(at.map(|i| i.min(last)).or(longest)?, 0.5)
        });
    }

    fn more(&mut self, session: &CanvasSession, what: More, near: f32) {
        let Some((id, line)) = self.chosen.clone() else { return };
        let layer = self.layer;
        match what {
            More::Smooth => {
                let by = (near * 0.12).max(1.0);
                self.change(session, |line, _| {
                    if let Some(even) = line.smoothed(by) {
                        *line = even;
                    }
                    None
                });
            }
            More::Straighten => self.change(session, |line, at| {
                // the stretches beside the point chosen, or the whole line from end to end
                match at {
                    Some(i) => {
                        for k in [i.checked_sub(1), (i + 1 < line.anchors()).then_some(i)].into_iter().flatten() {
                            line.straighten(k);
                        }
                        Some(i)
                    }
                    None => {
                        while line.anchors() > 2 && line.remove_anchor(1) {}
                        line.straighten(0);
                        None
                    }
                }
            }),
            More::Close => self.change(session, |line, _| {
                line.close(near);
                None
            }),
            More::Split => {
                let Some((a, b)) = self.point.and_then(|i| line.split(i)) else { return };
                session.lines_from(layer, id, &[a, b], None, "Split line");
                self.read(session);
                self.choose(session, id);
            }
            More::Join => {
                let ends = [line.anchor(0), line.anchor(line.anchors() - 1)];
                let far = |l: &LineInfo| {
                    let path = l.paths.first()?;
                    let theirs = [*path.first()?, *path.last()?];
                    let gaps = ends.iter().flat_map(|a| theirs.iter().map(|b| a.distance(*b)));
                    Some(gaps.fold(f32::MAX, f32::min))
                };
                let others = self.lines.iter().filter(|l| l.id != id).filter_map(|l| Some((far(l)?, l.id)));
                let Some((_, other)) = others.min_by(|a, b| a.0.total_cmp(&b.0)) else { return };
                session.join_lines(layer, id, other);
                self.read(session);
                self.choose(session, id);
            }
            More::Brush => {
                session.style_line(layer, id, &LineLook { brush: true, ..LineLook::default() }, None);
                self.read(session);
                self.choose(session, id);
            }
            More::Duplicate => {
                let by = Point::new(near, near) * 2.0;
                let new = session.copy_line(layer, id, &line.placed(Point::ZERO, 1.0, 0.0, by));
                self.read(session);
                if let Some(new) = new {
                    self.choose(session, new);
                }
            }
            More::Delete => {
                session.delete_line(layer, id);
                self.let_line_go();
                self.read(session);
            }
        }
    }

    /// The chosen line's look changed, one step for as long as it is slid.
    fn restyle(&mut self, session: &CanvasSession, look: &LineLook) {
        let Some((id, _)) = self.chosen else { return };
        let over = self.sliding.flatten();
        self.sliding = Some(session.style_line(self.layer, id, look, over));
        self.read(session);
    }

    fn toolbar(&mut self, ctx: &egui::Context, look: &mut Look, session: &CanvasSession) {
        let segments: Vec<(&Icon, &str, bool)> =
            MODES.iter().map(|(mode, name, icon)| (icon, tr(name), self.mode == *mode)).collect();
        let line = self.chosen.as_ref().map(|c| &c.1);
        let points = line.map_or(0, Line::anchors);
        let inner = self.point.filter(|i| *i > 0 && *i + 1 < points);
        let corner = inner.zip(line).is_some_and(|(i, l)| l.is_corner(i));
        let (turns, turned) = if corner { (&SMOOTH, tr("Smooth point")) } else { (&CORNER, tr("Corner point")) };
        let edits = self.mode == Mode::Points;
        let buttons = [
            Button::new(&ADD_POINT, tr("Add point"), 34.0).enabled(edits && points > 0),
            Button::new(&REMOVE_POINT, tr("Remove point"), 34.0).enabled(edits && self.point.is_some() && points > 2),
            Button::new(turns, turned, 34.0).enabled(edits && inner.is_some()),
            Button::new(&FILL_COLOUR, tr("Color"), 34.0).active(self.picking.is_some()).enabled(points > 0),
            Button::new(&OPTIONS, tr("Options"), 34.0).active(self.popup == Some(Popup::Look)),
            Button::new(&crate::icons::MORE, tr("More"), 34.0)
                .active(self.popup == Some(Popup::More))
                .enabled(points > 0),
        ];
        let tapped = floating_toolbar(ctx, look, "line toolbar", ROOMY, &segments, &buttons, 24.0);
        let toggle = |now: Option<Popup>, to: Popup| if now == Some(to) { None } else { Some(to) };
        match tapped {
            Some(Tapped::Segment(i)) => {
                if let Some(mode) = MODES.get(i) {
                    self.mode = mode.0;
                    self.popup = None;
                }
            }
            Some(Tapped::Button(0)) => self.add_point(session),
            Some(Tapped::Button(1)) => self.remove_point(session),
            Some(Tapped::Button(2)) => self.change(session, |line, at| {
                line.set_corner(at?, !corner);
                at
            }),
            Some(Tapped::Button(3)) => {
                self.popup = None;
                let id = self.chosen.as_ref().map(|c| c.0);
                let now = self.lines.iter().find(|l| Some(l.id) == id).map_or([0.0; 3], |l| l.colour);
                let rgb = now.iter().fold(0, |rgb, c| rgb << 8 | (c * 255.0).round() as u32);
                self.picking = if self.picking.is_some() { None } else { Some(CompactColours::new(rgb, 0.0)) };
            }
            Some(Tapped::Button(4)) => {
                self.picking = None;
                self.popup = toggle(self.popup, Popup::Look);
            }
            Some(Tapped::Button(5)) => {
                self.picking = None;
                self.popup = toggle(self.popup, Popup::More);
            }
            _ => {}
        }
    }

    fn pick(&mut self, ctx: &egui::Context, look: &mut Look, session: &CanvasSession, colours: &Colours) {
        if self.chosen.is_none() {
            self.picking = None;
        }
        let Some(picker) = &mut self.picking else { return };
        let (tip_x, tip_y) = button_tip(ctx, ROOMY, 3, 6);
        let screen = ctx.content_rect();
        let size = picker.size();
        let left = crate::panel::within(tip_x - size.x / 2.0, screen.left(), screen.right() - size.x);
        let rect = Rect::from_min_size(pos2(left, tip_y - size.y), size);
        let p3 = procraft_core::colours_in_p3(session.profile());
        match picker.show(ctx, look, rect, tip_x, &colours.palettes, colours.harmony, p3) {
            Some(Picked::Colour(rgb)) => {
                let [_, r, g, b] = rgb.to_be_bytes();
                let colour = Some([r, g, b].map(|v| f32::from(v) / 255.0));
                self.restyle(session, &LineLook { colour, ..LineLook::default() });
            }
            Some(Picked::Closed) => self.picking = None,
            None => {}
        }
    }

    /// More's rows: what each does, and whether it can now.
    fn rows(&self) -> [(More, &'static str, bool); 8] {
        let line = self.chosen.as_ref().map(|c| &c.1);
        let points = line.map_or(0, Line::anchors);
        let inner = self.point.is_some_and(|i| i > 0 && i + 1 < points);
        [
            (More::Smooth, tr("Smooth line"), points > 0),
            (
                More::Straighten,
                if self.point.is_some() { tr("Straighten beside point") } else { tr("Straighten line") },
                points > 0,
            ),
            (More::Close, tr("Close line"), points > 2 && line.is_some_and(|l| !l.is_closed())),
            (More::Split, tr("Split at point"), inner),
            (More::Join, tr("Join nearest line"), self.lines.len() > 1),
            (More::Brush, tr("Use current brush"), points > 0),
            (More::Duplicate, tr("Duplicate line"), points > 0),
            (More::Delete, tr("Delete line"), points > 0),
        ]
    }

    fn popover(&mut self, ctx: &egui::Context, session: &CanvasSession, view: &View) {
        let Some(popup) = self.popup else { return };
        let pulls = self.mode == Mode::Pull;
        let chosen = self.chosen.is_some();
        let sliders = usize::from(pulls) + if chosen { 2 + usize::from(self.point.is_some()) } else { 0 };
        let height = 64.0
            + match popup {
                Popup::Look => 59.0 * sliders.max(1) as f32 + 12.0,
                Popup::More => ROW * self.rows().len() as f32,
            };
        let (tip_x, tip_y) = button_tip(ctx, ROOMY, if popup == Popup::Look { 4 } else { 5 }, 6);
        let screen = ctx.content_rect();
        let left = crate::panel::within(tip_x - MENU_WIDTH / 2.0, screen.left(), screen.right() - MENU_WIDTH);
        let rect = Rect::from_min_size(pos2(left, tip_y - MENU_ARROW - height), vec2(MENU_WIDTH, height));
        egui::Area::new(Id::unique("line popover")).fixed_pos(rect.min).order(Order::Tooltip).show(ctx, |ui| {
            popover_frame(ui, rect, tip_x, tip_y);
            let inner = rect.shrink(10.0);
            menu_title(ui, inner, if popup == Popup::Look { tr("Options") } else { tr("More") });
            let group = Rect::from_min_max(inner.min + vec2(0.0, 44.0), inner.max);
            ui.painter().rect_filled(group, 13, argb(MENU_GROUP));
            match popup {
                Popup::Look => self.look_rows(ui, session, group),
                Popup::More => self.more_rows(ui, session, view, group),
            }
        });
    }

    fn more_rows(&mut self, ui: &Ui, session: &CanvasSession, view: &View, group: Rect) {
        for (i, (what, name, can)) in self.rows().into_iter().enumerate() {
            let row = Rect::from_min_size(group.min + vec2(0.0, ROW * i as f32), vec2(group.width(), ROW));
            if i > 0 {
                ui.painter().line_segment([row.left_top(), row.right_top()], Stroke::new(1.0, argb(MENU_LINE)));
            }
            let ink = argb(MENU_TEXT).gamma_multiply(if can { 1.0 } else { 0.35 });
            let at = pos2(row.left() + 14.0, row.center().y);
            text_in(ui.painter(), at, Align2::LEFT_CENTER, name, 16.0, Weight::Regular, ink, row.width() - 28.0);
            if ui.interact(row, ui.scope_id().with(("more", i)), Sense::click()).clicked() && can {
                // (smoothing goes on a tap at a time)
                if what != More::Smooth {
                    self.popup = None;
                }
                self.more(session, what, MEET * view.pixels_per_point() / view.scale());
            }
        }
    }

    fn look_rows(&mut self, ui: &Ui, session: &CanvasSession, group: Rect) {
        let row =
            |i: usize| Rect::from_min_size(group.min + vec2(0.0, 6.0 + 59.0 * i as f32), vec2(group.width(), 59.0));
        let mut i = 0;
        if self.mode == Mode::Pull {
            let (least, most) = PULLS;
            let at = (self.pull - least) / (most - least);
            let slid = menu_slider_typed(ui, row(i), tr("Pull size"), at, &format!("{}", self.pull.round() as i32));
            if let Some(v) = slid.typed.or(slid.at.map(|v| least + v * (most - least))) {
                self.pull = v.clamp(least, most);
            }
            i += 1;
        }
        let Some((id, line)) = &self.chosen else {
            if i == 0 {
                let at = pos2(group.left() + 14.0, group.center().y);
                let faint = argb(MENU_TEXT).gamma_multiply(0.6);
                let said = tr("Tap a line to edit it.");
                text_in(
                    ui.painter(),
                    at,
                    Align2::LEFT_CENTER,
                    said,
                    16.0,
                    Weight::Regular,
                    faint,
                    group.width() - 28.0,
                );
            }
            return;
        };
        let Some(info) = self.lines.iter().find(|l| l.id == *id) else { return };
        let (width, opacity) = (info.width, info.opacity);
        // (finer where it is thin: the slider's square is how thick)
        const MOST: f32 = 300.0;
        let reads = if width < 10.0 { format!("{width:.1} px") } else { format!("{} px", width.round() as i32) };
        let thick = menu_slider_typed(ui, row(i), tr("Thickness"), (width / MOST).sqrt(), &reads);
        let clear = menu_slider_typed(
            ui,
            row(i + 1),
            tr("Opacity"),
            opacity,
            &format!("{}%", (opacity * 100.0).round() as i32),
        );
        let here = self.point.map(|p| {
            let now = line.pressure(p);
            let shown = format!("{}%", (now * 100.0).round() as i32);
            (p, menu_slider_typed(ui, row(i + 2), tr("Thickness at this point"), now, &shown))
        });
        if let Some(width) = thick.typed.or(thick.at.map(|v| (v * v * MOST).max(0.5))) {
            self.restyle(session, &LineLook { width: Some(width.clamp(0.5, 4.0 * MOST)), ..LineLook::default() });
        }
        if let Some(opacity) = clear.typed.map(|v| v / 100.0).or(clear.at) {
            self.restyle(session, &LineLook { opacity: Some(opacity.clamp(0.0, 1.0)), ..LineLook::default() });
        }
        if let Some((p, slid)) = here
            && let Some(v) = slid.typed.map(|v| v / 100.0).or(slid.at)
            && let Some((id, line)) = &mut self.chosen
        {
            line.set_pressure(p, v);
            self.sliding = Some(session.put_line(self.layer, *id, line, self.sliding.flatten()));
            self.read(session);
        }
    }

    /// What is shown where there are no lines to edit: what can be done about it.
    fn card(&mut self, ctx: &egui::Context, session: &CanvasSession, plugins: &Plugins) -> Option<Ended> {
        let painted = self.is == Some(LineLayer::Painted);
        let bare = self.is == Some(LineLayer::Lines);
        let (title, said) = if painted {
            (
                tr("This layer is painted"),
                tr(
                    "Its lines can be found and made into lines you can edit, on a new vector layer. This layer is kept, hidden. It works best on clean line art.",
                ),
            )
        } else if bare {
            (tr("No lines yet"), tr("Draw on this layer with any brush, then come back here to edit the lines."))
        } else {
            (
                tr("Lines are kept on a vector layer"),
                tr("Add one and draw on it with any brush. Every line you draw there stays editable."),
            )
        };
        let mut buttons: Vec<(u8, &str)> = Vec::new();
        if painted {
            buttons.push((0, tr("Make lines editable")));
        }
        buttons.push(if bare { (2, tr("Draw")) } else { (1, tr("New vector layer")) });
        let screen = ctx.content_rect();
        let size = vec2(420.0, 170.0 + 54.0 * buttons.len() as f32);
        let rect = Rect::from_center_size(screen.center(), size);
        let mut tapped = None;
        egui::Area::new(Id::unique("line card")).fixed_pos(rect.min).order(Order::Foreground).show(ctx, |ui| {
            ui.allocate_rect(rect, Sense::click());
            ui.painter().rect_filled(rect, 16.0, argb(crate::transform::MENU_FILL));
            let ink = argb(MENU_TEXT);
            let at = pos2(rect.center().x, rect.top() + 34.0);
            text(ui.painter(), at, Align2::CENTER_CENTER, title, 20.0, Weight::Bold, ink);
            let words = crate::look::wrapped(ui.painter(), said, 15.0, Weight::Regular, ink, rect.width() - 56.0);
            let left = rect.left() + 28.0;
            crate::look::draw_layout(ui.painter(), pos2(left, rect.top() + 62.0), words, ink);
            for (k, (what, name)) in buttons.iter().enumerate() {
                let top = rect.bottom() - 20.0 - 54.0 * (buttons.len() - k) as f32 + 8.0;
                let at = Rect::from_min_size(pos2(left, top), vec2(rect.width() - 56.0, 44.0));
                let fill = if k == 0 { argb(pc::ACCENT) } else { argb(MENU_GROUP) };
                ui.painter().rect_filled(at, 12.0, fill);
                let ink = if k == 0 { Color32::WHITE } else { ink };
                text(ui.painter(), at.center(), Align2::CENTER_CENTER, name, 16.0, Weight::Medium, ink);
                if ui.interact(at, ui.scope_id().with(("card", k)), Sense::click()).clicked() {
                    tapped = Some(*what);
                }
            }
        });
        if let Some(what) = tapped.filter(|_| self.asked.is_none()) {
            if what == 2 {
                return Some(Ended::Draw);
            }
            plugins.set_on(PLUGIN.to_owned(), true);
            self.asked = Some((what, Instant::now()));
        }
        // done once the plugin that keeps the lines has started
        let (what, since) = self.asked?;
        if !session.takes_line_layers() {
            if since.elapsed() > STARTS {
                self.asked = None;
                self.said = Some(tr("The Vector Layers plugin could not start."));
            }
            ctx.request_repaint_after(Duration::from_millis(50));
            return None;
        }
        self.asked = None;
        if what == 0 {
            if session.lines_from_paint(self.layer).is_none() {
                self.said = Some(tr("No lines were found on this layer."));
            }
            self.look_at(session, plugins);
            return None;
        }
        if session.new_line_layer() == 0 {
            crate::files::no_room(session);
            return None;
        }
        Some(Ended::Draw)
    }
}
