//! Shapes and gradients, set out by dragging on the canvas: a shape in its box, moved, sized and
//! turned by its handles, or a gradient's line with its colours along it. What is set out is shown
//! over the canvas as it will be painted, and painted once it is done. The canvas alone shows, under
//! a header and over the tool's own bar, as the drawing guide's editor has it.

use egui::{Align2, Color32, CursorIcon, Id, Key, Order, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use procraft_core::layer_effects::GradientOn;
use procraft_core::{CanvasSession, DrawnReach, GradientInfo, Gradients, ShapeDraw, tr};
use procraft_engine::array::{Array, Kind};
use procraft_engine::figure::{Figure, Kind as Shape};
use procraft_engine::geom::{Affine, Vec2 as Point};
use procraft_engine::gradient_fill::{Ends, Gradient, Kind as Way, Stop};
use procraft_engine::mesh_warp::MeshWarp;
use procraft_engine::shape::{Combine, LayerShape, MOST_PARTS, Part as Piece};

use crate::array_tool::{ArrayTool, KINDS};
use crate::colours::Colours;
use crate::compact_colours::{CompactColours, Picked};
use crate::fingers::{Fingers, Press};
use crate::icons::{self, Icon, Part};
use crate::look::{Look, Themed, Weight, argb, pc, text};
use crate::mesh_tool::{self, MeshTool};
use crate::steps::{self, Steps};
use crate::transform::{
    Button, MENU_ARROW, MENU_GROUP, MENU_LINE, MENU_TEXT, MENU_WIDTH, Tapped, button_tip, floating_toolbar,
    menu_slider, menu_slider_typed, menu_title, popover_frame, switch,
};
use crate::type_number::{along, number};

const TOP: Themed = Themed(0xFF1F1F1F, 0xFFE1E1E3);
const TOP_BUTTON: Themed = Themed(0xFF1C1C1C, 0xFFF5F8F9);
const TOP_EDGE: Themed = Themed(0xFF383838, 0xFFDCDEDF);
const TITLE: Themed = Themed(0xFFD8D8D8, 0xFF3A3A3A);
const TILE: Themed = Themed(0xFF3A3A3A, 0xFFFFFFFF);
const DONE: u32 = 0xFF0190FF;
const BAND: f32 = 82.0;
pub(crate) const ROOMY: f32 = 96.0;
/// How near a handle a press takes it, and how far past a corner one turns the shape (points).
const NEAR: f32 = 13.0;
const TURNS: f32 = 34.0;
/// How far beside its line a gradient's colours stand, and how far off they are dragged to go.
const BESIDE: f32 = 24.0;
const OFF: f32 = 70.0;
/// The most pixels of what is set out that are drawn to be seen.
const SEEN: f32 = 1_200_000.0;
/// The sides of the canvas as a gradient is seen on it, and as what is selected is.
const GRADIENT_SIDE: f32 = 800.0;
const REACH_SIDE: u32 = 1024;
/// How many buttons the gradient's bar has.
const GRADIENT_BUTTONS: usize = 6;
const STEP: f32 = std::f32::consts::PI / 12.0;

macro_rules! line_icon {
    ($name:literal, $d:literal) => {
        Icon {
            name: $name,
            width: 24.0,
            height: 24.0,
            parts: &[Part { d: $d, stroke: 1.5, fill: false, even_odd: false }],
        }
    };
    ($name:literal, $d:literal, solid) => {
        Icon {
            name: $name,
            width: 24.0,
            height: 24.0,
            parts: &[Part { d: $d, stroke: 0.0, fill: true, even_odd: true }],
        }
    };
}

const SHAPES: [(Shape, &str, Icon); 9] = [
    (Shape::Rectangle, "Rectangle", line_icon!("shape rectangle", "M4 6.5L20 6.5L20 17.5L4 17.5Z")),
    (
        Shape::Ellipse,
        "Ellipse",
        line_icon!(
            "shape ellipse",
            "M12 4.5C16.14 4.5 19.5 7.86 19.5 12C19.5 16.14 16.14 19.5 12 19.5C7.86 19.5 4.5 16.14 4.5 12C4.5 7.86 7.86 4.5 12 4.5Z"
        ),
    ),
    (Shape::Triangle, "Triangle", line_icon!("shape triangle", "M12 5L20 18.5L4 18.5Z")),
    (Shape::Polygon, "Polygon", line_icon!("shape polygon", "M12 4L19.6 9.5L16.7 18.5L7.3 18.5L4.4 9.5Z")),
    (
        Shape::Star,
        "Star",
        line_icon!(
            "shape star",
            "M12 3.8L14.4 9.2L20.2 9.8L15.9 13.7L17.1 19.4L12 16.5L6.9 19.4L8.1 13.7L3.8 9.8L9.6 9.2Z"
        ),
    ),
    (Shape::Line, "Line", line_icon!("shape line", "M5 19L19 5")),
    (Shape::Arrow, "Arrow", line_icon!("shape arrow", "M5 19L19 5M10.5 5L19 5L19 13.5")),
    (
        Shape::Heart,
        "Heart",
        line_icon!(
            "shape heart",
            "M12 8C13 4.6 19.8 3.9 19.8 9.2C19.8 13.7 15 15.7 12 19.6C9 15.7 4.2 13.7 4.2 9.2C4.2 3.9 11 4.6 12 8Z"
        ),
    ),
    (
        Shape::Bubble,
        "Speech bubble",
        line_icon!(
            "shape bubble",
            "M7 5L17 5C18.7 5 20 6.3 20 8L20 13C20 14.7 18.7 16 17 16L11.5 16L6.5 19.8L7.5 16L7 16C5.3 16 4 14.7 4 13L4 8C4 6.3 5.3 5 7 5Z"
        ),
    ),
];
const PAINTS: [(&str, Icon); 3] = [
    ("Fill", line_icon!("paint fill", "M5 5L19 5L19 19L5 19Z", solid)),
    ("Outline", line_icon!("paint outline", "M5.5 5.5L18.5 5.5L18.5 18.5L5.5 18.5Z")),
    (
        "Both",
        line_icon!(
            "paint both",
            "M4 4L20 4L20 20L4 20ZM5.5 5.5L5.5 18.5L18.5 18.5L18.5 5.5ZM8 8L16 8L16 16L8 16Z",
            solid
        ),
    ),
];
/// How the next shape goes with the one set out: on a layer of its own, or as part of it.
const JOINS: [(Option<Combine>, &str, Icon); 5] = [
    (None, "New layer", line_icon!("join none", "M3.5 9L12.5 9L12.5 18L3.5 18ZM15 5L20.5 5L20.5 10.5L15 10.5Z")),
    (Some(Combine::Join), "Join", JOIN),
    (Some(Combine::CutOut), "Cut out", CUT_OUT),
    (Some(Combine::Overlap), "Overlap", OVERLAP),
    (Some(Combine::Exclude), "Exclude", EXCLUDE),
];
pub(crate) const JOIN: Icon = line_icon!("join", "M4 4L15 4L15 9L20 9L20 20L9 20L9 15L4 15Z", solid);
pub(crate) const CUT_OUT: Icon = line_icon!(
    "cut out",
    "M4 4L15 4L15 9L9 9L9 15L4 15ZM10.5 10.5L20 10.5L20 20L10.5 20ZM11.9 11.9L11.9 18.6L18.6 18.6L18.6 11.9Z",
    solid
);
pub(crate) const OVERLAP: Icon = line_icon!(
    "overlap",
    "M9 9L15 9L15 15L9 15ZM4 4L15 4L15 7.6L13.6 7.6L13.6 5.4L5.4 5.4L5.4 13.6L7.6 13.6L7.6 15L4 15ZM20 20L9 20L9 16.4L10.4 16.4L10.4 18.6L18.6 18.6L18.6 10.4L16.4 10.4L16.4 9L20 9Z",
    solid
);
pub(crate) const EXCLUDE: Icon =
    line_icon!("exclude", "M4 4L15 4L15 9L20 9L20 20L9 20L9 15L4 15ZM9 9L9 15L15 15L15 9Z", solid);
const COMBINE: Icon = line_icon!("combine shapes", "M4 4L15 4L15 15L4 15ZM9 15L9 20L20 20L20 9L15 9");
/// How many buttons the shapes' bar has.
const SHAPE_BUTTONS: usize = 6;
/// A shape no bigger than this is drawn anew as it is dragged; a bigger one beside, the last of it as soon
/// as that is done (canvas pixels).
const DRAWN_AT_ONCE: u64 = 300_000;
const WAYS: [(Way, &str, Icon); 5] = [
    (Way::Linear, "Linear", line_icon!("way linear", "M5 5L5 19M9 5L9 19M14 5L14 19M20 5L20 19")),
    (
        Way::Radial,
        "Radial",
        line_icon!(
            "way radial",
            "M12 4C16.4 4 20 7.6 20 12C20 16.4 16.4 20 12 20C7.6 20 4 16.4 4 12C4 7.6 7.6 4 12 4ZM12 8.5C13.9 8.5 15.5 10.1 15.5 12C15.5 13.9 13.9 15.5 12 15.5C10.1 15.5 8.5 13.9 8.5 12C8.5 10.1 10.1 8.5 12 8.5Z"
        ),
    ),
    (
        Way::Reflected,
        "Reflected",
        line_icon!("way reflected", "M12 5L12 19M8.5 5L8.5 19M15.5 5L15.5 19M4 5L4 19M20 5L20 19"),
    ),
    (
        Way::Angle,
        "Angle",
        line_icon!(
            "way angle",
            "M12 12L12 4C16.4 4 20 7.6 20 12C20 16.4 16.4 20 12 20C7.6 20 4 16.4 4 12C4 9.8 4.9 7.8 6.3 6.3L12 12"
        ),
    ),
    (
        Way::Diamond,
        "Diamond",
        line_icon!("way diamond", "M12 3.5L20.5 12L12 20.5L3.5 12ZM12 8.5L15.5 12L12 15.5L8.5 12Z"),
    ),
];
/// The top bar's own buttons for these, and for text.
pub const SHAPES_ICON: Icon = line_icon!(
    "bar shapes",
    "M4 4L13 4L13 13L4 13ZM15.6 10.4C18.3 10.7 20.4 12.9 20.4 15.6C20.4 18.5 18.1 20.8 15.2 20.8C12.5 20.8 10.3 18.7 10 16"
);
pub const GRADIENT_ICON: Icon = Icon {
    name: "bar gradient",
    width: 24.0,
    height: 24.0,
    parts: &[
        Part { d: "M4 4L20 4L20 20L4 20Z", stroke: 1.5, fill: false, even_odd: false },
        Part { d: "M4 4L20 4L4 20Z", stroke: 0.0, fill: true, even_odd: false },
    ],
};
pub const TEXT_ICON: Icon = line_icon!(
    "bar text",
    "M5 4L19 4L19 8.2L17.4 8.2L16.8 6L13.1 6L13.1 18.2L15.3 18.8L15.3 20L8.7 20L8.7 18.8L10.9 18.2L10.9 6L7.2 6L6.6 8.2L5 8.2Z",
    solid
);
pub(crate) const FILL_COLOUR: Icon = line_icon!(
    "fill colour",
    "M12 4C16.4 4 20 7.6 20 12C20 16.4 16.4 20 12 20C7.6 20 4 16.4 4 12C4 7.6 7.6 4 12 4Z",
    solid
);
const LINE_COLOUR: Icon = line_icon!(
    "line colour",
    "M12 4C16.4 4 20 7.6 20 12C20 16.4 16.4 20 12 20C7.6 20 4 16.4 4 12C4 7.6 7.6 4 12 4ZM12 8C9.8 8 8 9.8 8 12C8 14.2 9.8 16 12 16C14.2 16 16 14.2 16 12C16 9.8 14.2 8 12 8Z",
    solid
);
pub(crate) const OPTIONS: Icon = line_icon!(
    "draw options",
    "M4 7.5L13 7.5M18 7.5L20 7.5M4 16.5L6 16.5M11 16.5L20 16.5M15.5 5C16.9 5 18 6.1 18 7.5C18 8.9 16.9 10 15.5 10C14.1 10 13 8.9 13 7.5C13 6.1 14.1 5 15.5 5ZM8.5 14C9.9 14 11 15.1 11 16.5C11 17.9 9.9 19 8.5 19C7.1 19 6 17.9 6 16.5C6 15.1 7.1 14 8.5 14Z"
);
const FIT: Icon = line_icon!(
    "gradient fit",
    "M4 8L4 4L8 4M16 4L20 4L20 8M20 16L20 20L16 20M8 20L4 20L4 16M12 7L12 17M9 14L12 17L15 14"
);
const LIBRARY: Icon =
    line_icon!("gradient library", "M4 5L20 5L20 9L4 9ZM4 11L20 11L20 15L4 15ZM4 17L20 17L20 20L4 20Z");
const REVERSE: Icon = line_icon!("gradient reverse", "M4 8.5L19 8.5M15 4.5L19 8.5L15 12.5M20 16L5 16M9 12L5 16L9 20");
const TRANSFORM: Icon = line_icon!(
    "array transform",
    "M6 6L18 6L18 18L6 18ZM4 4L8 4L8 8L4 8ZM16 4L20 4L20 8L16 8ZM4 16L8 16L8 20L4 20ZM16 16L20 16L20 20L16 20Z"
);
pub(crate) const REMOVE_POINT: Icon =
    line_icon!("curve point remove", "M3 18C6 8 10 8 12 12C14 16 18 16 21 6M15.5 19.5L21.5 19.5");
const REMOVE: Icon = line_icon!(
    "gradient remove",
    "M12 4C16.4 4 20 7.6 20 12C20 16.4 16.4 20 12 20C7.6 20 4 16.4 4 12C4 7.6 7.6 4 12 4ZM8 12L16 12"
);

const ADD_ONE: Icon = line_icon!(
    "array more",
    "M12 4C16.4 4 20 7.6 20 12C20 16.4 16.4 20 12 20C7.6 20 4 16.4 4 12C4 7.6 7.6 4 12 4ZM8 12L16 12M12 8L12 16"
);
/// The top bar's button for painting a seamless tile.
pub const TILE_ICON: Icon = line_icon!(
    "bar tile",
    "M8 8L16 8L16 16L8 16ZM8 3L8 5M16 3L16 5M8 19L8 21M16 19L16 21M3 8L5 8M3 16L5 16M19 8L21 8M19 16L21 16"
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Shapes,
    Gradient,
    Array,
    Warp,
}

/// One of a gradient's colours, as it is set here.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Colour {
    at: f32,
    rgb: u32,
    opacity: f32,
}

/// What a press on the canvas holds, with what it began from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hold {
    /// A new shape or line, from here (canvas pixels).
    New(Point),
    Move(Point, Point),
    /// A box's side or corner: which (-1, 0, 1 each way), and the box as it was.
    Size(f32, f32, Figure),
    /// Turned: the shape's turn, and the pointer's about its middle, as it began.
    Turn(f32, f32),
    /// An end of a line, 0 or 1.
    End(usize),
    Colour(usize, bool),
    Pan,
    /// The array's handle, from where the press was and it was.
    Array(Point, Point),
    /// A point of an array's curve.
    CurvePoint(usize),
    /// What a warp's grid says is held.
    Mesh,
    /// Nothing until it is let go (it closed a popover).
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Popup {
    Shapes,
    /// A shape's gradient.
    Blend,
    /// How shapes go together.
    Combine,
    Library,
    Options,
}

enum Picks {
    Fill,
    Outline,
    Stop(usize),
}

/// The picture of what is set out, and what it was drawn from.
struct Seen {
    texture: egui::TextureHandle,
    /// Where it lies (canvas pixels).
    from: Point,
    to: Point,
}

/// What is set out and how, as undo and redo step through it.
#[derive(Clone, Debug, PartialEq)]
struct Set {
    kind: Shape,
    figure: Option<Figure>,
    paint: usize,
    fill: u32,
    outline: u32,
    /// Its width, opacity and corners, a star's depth, and its points.
    numbers: [f32; 4],
    points: u32,
    way: Way,
    line: Option<(Point, Point)>,
    colours: Vec<Colour>,
    ends: Ends,
    vivid: bool,
    own_layer: bool,
    inside: bool,
    array: Array,
    own_layers: bool,
    /// A shape is filled with the gradient, turned so (radians).
    blends: bool,
    turn: f32,
    pieces: Vec<Piece>,
    piece: usize,
    rest_wide: f32,
    follows: Option<(Figure, Point, Point)>,
    warp: Option<MeshWarp>,
}

pub struct DrawTool {
    pub open: bool,
    tool: Tool,
    // a shape
    kind: Shape,
    figure: Option<Figure>,
    paint: usize,
    fill: u32,
    outline: u32,
    width: f32,
    opacity: f32,
    corner: f32,
    points: u32,
    inner: f32,
    /// It is filled with the gradient, which fits it, turned so far (radians).
    blends: bool,
    turn: f32,
    /// Or lies as it was laid when the shape was so.
    follows: Option<(Figure, Point, Point)>,
    /// All the figures of the shape set out, `figure` standing for one of them; none for one alone.
    pieces: Vec<Piece>,
    piece: usize,
    /// How wide the shape's outline is, while a line of it has its own width.
    rest_wide: f32,
    /// The layer whose shape it is, as that was; and how the next was to look before it was taken up.
    edits: Option<(u64, LayerShape)>,
    aside: Option<Box<Set>>,
    /// How the next goes with it.
    joins: Option<Combine>,
    /// What that is to be, where it isn't the kind in hand.
    next: Option<Shape>,
    drawing: Option<std::sync::mpsc::Receiver<(ShapeDraw, Vec<u8>)>>,
    // a gradient
    way: Way,
    line: Option<(Point, Point)>,
    colours: Vec<Colour>,
    chosen: usize,
    ends: Ends,
    vivid: bool,
    own_layer: bool,
    /// The layer it goes on as an effect, to be changed later, and which effect it was already.
    on: Option<(u64, Option<u32>)>,
    /// It takes the paint's shape, rather than lying behind it.
    inside: bool,
    /// What the layer is shown with now.
    shown: Option<(Gradient, bool)>,
    /// Where what is painted on the layer lies: its least and most corners.
    fits: Option<(Point, Point)>,
    /// Drawn into the layer, or onto one of its own, for good: a model's layers have no effects.
    painted: bool,
    array: ArrayTool,
    mesh: MeshTool,
    /// What the array is of is to be transformed next.
    transforms: bool,
    // the interface
    hold: Option<Hold>,
    /// A new shape has been dragged out.
    begun: bool,
    fingers: Fingers,
    /// What was set out as the press began, and of which layer.
    before: Option<(Option<u64>, Set)>,
    /// Shapes are drawn and sized even, as with Shift held.
    even: bool,
    /// Where the pointer was last.
    last: Option<Pos2>,
    popup: Option<Popup>,
    picking: Option<(Picks, CompactColours)>,
    size: Point,
    steps: Steps<Set>,
    /// The shapes painted since it opened, and those of them undone since.
    laid: usize,
    relaid: usize,
    reach: Option<DrawnReach>,
    seen: Option<Seen>,
    changed: bool,
}

impl Default for DrawTool {
    fn default() -> DrawTool {
        DrawTool {
            open: false,
            tool: Tool::Shapes,
            kind: Shape::Rectangle,
            figure: None,
            paint: 0,
            fill: 0,
            outline: 0,
            width: 0.0,
            opacity: 1.0,
            corner: 0.0,
            points: 5,
            inner: 0.45,
            blends: false,
            turn: 0.0,
            follows: None,
            pieces: Vec::new(),
            piece: 0,
            rest_wide: 0.0,
            edits: None,
            aside: None,
            joins: None,
            next: None,
            drawing: None,
            way: Way::Linear,
            line: None,
            colours: Vec::new(),
            chosen: 0,
            ends: Ends::Hold,
            vivid: true,
            own_layer: false,
            on: None,
            inside: false,
            shown: None,
            fits: None,
            painted: false,
            array: ArrayTool::default(),
            mesh: MeshTool::default(),
            transforms: false,
            hold: None,
            begun: false,
            fingers: Fingers::default(),
            before: None,
            even: false,
            last: None,
            popup: None,
            picking: None,
            size: Point::new(1.0, 1.0),
            steps: Steps::default(),
            laid: 0,
            relaid: 0,
            reach: None,
            seen: None,
            changed: true,
        }
    }
}

/// How it ended: with nothing more to do, or with no room for a layer.
pub enum Ended {
    Closed,
    NoRoom,
    /// Closed, and what was repeated is to be transformed.
    Transform,
}

/// The canvas on the window: its points to the window's, and back.
pub(crate) struct View {
    m: [f32; 6],
    ppp: f32,
    /// How near a press takes what is near it, by what presses.
    reach: f32,
}

impl View {
    pub(crate) fn of(ctx: &egui::Context, session: &CanvasSession) -> Option<View> {
        let m: [f32; 6] = session.view_matrix().try_into().ok()?;
        let [a, b, c, d, ..] = m;
        ((a * d - b * c).abs() > 1e-9).then(|| View { m, ppp: ctx.pixels_per_point(), reach: 1.0 })
    }

    pub(crate) fn out(&self, p: Point) -> Pos2 {
        let [a, b, c, d, e, f] = self.m;
        pos2((a * p.x + c * p.y + e) / self.ppp, (b * p.x + d * p.y + f) / self.ppp)
    }

    pub(crate) fn back(&self, p: Pos2) -> Point {
        let [a, b, c, d, e, f] = self.m;
        let (x, y) = (p.x * self.ppp - e, p.y * self.ppp - f);
        let det = a * d - b * c;
        Point::new((d * x - c * y) / det, (a * y - b * x) / det)
    }

    /// The same of what lies on the canvas as `m` has it.
    fn on(&self, m: Affine) -> View {
        let [a, b, c, d, e, f] = self.m;
        let to = m.then(Affine { a, b, c, d, e, f });
        View { m: [to.a, to.b, to.c, to.d, to.e, to.f], ppp: self.ppp, reach: self.reach }
    }

    /// The same, pressed by what reaches `reach` times as far as a pen.
    pub(crate) fn reaching(&self, reach: f32) -> View {
        View { reach, ..*self }
    }

    pub(crate) fn near(&self, by: f32) -> f32 {
        by * self.reach
    }

    pub(crate) fn pixels_per_point(&self) -> f32 {
        self.ppp
    }

    /// Window pixels a canvas pixel takes.
    pub(crate) fn scale(&self) -> f32 {
        let [a, b, c, d, ..] = self.m;
        (a * d - b * c).abs().sqrt()
    }
}

/// The band over the canvas while one of these tools is open: its name `title`, what to do (`said`), Cancel
/// and the tick. True once it is done, false once it is let go.
pub(crate) fn header(ctx: &egui::Context, look: &mut Look, title: &str, said: &str) -> Option<bool> {
    let screen = ctx.content_rect();
    let mut done = None;
    egui::Area::new(Id::unique("draw tool top")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
        let band = Rect::from_min_size(screen.min, vec2(screen.width(), BAND));
        ui.allocate_rect(band, Sense::click());
        ui.painter().rect_filled(band, 0, argb(TOP));
        let at = band.min + vec2(32.0, 27.0);
        text(ui.painter(), at, Align2::LEFT_TOP, title, 20.0, Weight::Bold, argb(TITLE));
        if !said.is_empty() {
            let faint = argb(TITLE).gamma_multiply(0.7);
            text(ui.painter(), band.center(), Align2::CENTER_CENTER, said, 15.0, Weight::Regular, faint);
        }
        let tick = Rect::from_min_size(pos2(band.right() - 64.0, band.top() + 20.0), vec2(44.0, 44.0));
        let cancel = Rect::from_min_size(pos2(tick.left() - 86.0, band.top() + 20.0), vec2(73.0, 43.0));
        ui.painter().rect_filled(cancel, 21.5, argb(TOP_BUTTON));
        ui.painter().rect_stroke(cancel, 21.5, Stroke::new(1.0, argb(TOP_EDGE)), egui::StrokeKind::Inside);
        let ink = argb(TITLE);
        text(ui.painter(), cancel.center(), Align2::CENTER_CENTER, tr("Cancel"), 17.0, Weight::Regular, ink);
        ui.painter().circle_filled(tick.center(), 22.0, argb(DONE));
        look.icon(ui, &icons::DONE_TICK, tick.center(), 40.0, Color32::WHITE);
        if ui.interact(cancel, ui.scope_id().with("cancel"), Sense::click()).clicked() {
            done = Some(false);
        }
        if ui.interact(tick, ui.scope_id().with("done"), Sense::click()).clicked() {
            done = Some(true);
        }
    });
    done
}

/// The wheel, the trackpad and two fingers move the canvas, as they do outside the tool.
pub(crate) fn move_view(ui: &Ui, session: &CanvasSession, response: &egui::Response) {
    if !response.contains_pointer() {
        return;
    }
    let ppp = ui.ctx().pixels_per_point();
    let (events, at, fingers) =
        ui.input(|i| (i.events.clone(), i.pointer.latest_pos().unwrap_or(response.rect.center()), i.multi_touch()));
    for event in events {
        let egui::Event::MouseWheel { unit, delta, modifiers, .. } = event else { continue };
        let (x, y) = (at.x * ppp, at.y * ppp);
        let notches = unit != egui::MouseWheelUnit::Point;
        if modifiers.shift {
            let turn = if delta.y == 0.0 { delta.x } else { delta.y };
            let turn = turn * if notches { 5.0_f32.to_radians() } else { 0.003 };
            session.view_gesture(x, y, 0.0, 0.0, 1.0, turn);
        } else if notches || modifiers.command {
            let zoom = if notches { 1.1_f32.powf(delta.y) } else { (delta.y * ppp * 0.005).exp() };
            session.view_gesture(x, y, 0.0, 0.0, zoom, 0.0);
        } else {
            session.view_gesture(x, y, delta.x * ppp, delta.y * ppp, 1.0, 0.0);
        }
    }
    if let Some(f) = fingers {
        let (c, by) = (f.center_pos * ppp, f.translation_delta * ppp);
        session.view_gesture(c.x, c.y, by.x, by.y, f.zoom_delta, f.rotation_delta);
    }
}

fn turned(p: Point, angle: f32) -> Point {
    let (sin, cos) = angle.sin_cos();
    Point::new(p.x * cos - p.y * sin, p.x * sin + p.y * cos)
}

fn is_line(kind: Shape) -> bool {
    matches!(kind, Shape::Line | Shape::Arrow)
}

/// The end `to` of a line from `from`, with Shift on the nearest step of 15°.
fn stepped(from: Point, to: Point, shift: bool) -> Point {
    if !shift {
        return to;
    }
    let d = to - from;
    let angle = (d.y.atan2(d.x) / STEP).round() * STEP;
    from + turned(Point::new(d.length(), 0.0), angle)
}

fn rgb_colour(rgb: u32) -> Color32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// The gradient begun with: `rgb` to white, or white to black (nothing would be seen of it else).
fn first_colours(rgb: u32) -> Vec<Colour> {
    let other = if rgb == 0xFF_FFFF { 0 } else { 0xFF_FFFF };
    vec![Colour { at: 0.0, rgb, opacity: 1.0 }, Colour { at: 1.0, rgb: other, opacity: 1.0 }]
}

fn stops_of(colours: &[Colour]) -> Vec<Stop> {
    let stop = |c: &Colour| {
        let [_, r, g, b] = c.rgb.to_be_bytes();
        Stop { position: c.at, colour: [r, g, b].map(|v| f32::from(v) / 255.0), opacity: c.opacity }
    };
    colours.iter().map(stop).collect()
}

impl DrawTool {
    /// Opens `tool` with the brush's colour, `rgb`, over a canvas of `size` pixels.
    /// False if there is nothing for it to work on.
    pub fn begin(
        &mut self,
        ctx: &egui::Context,
        session: &CanvasSession,
        tool: Tool,
        rgb: u32,
        size: (u32, u32),
        effect: Option<u32>,
    ) -> bool {
        self.close(session);
        self.steps = Steps::default();
        (self.laid, self.relaid) = (0, 0);
        self.tool = tool;
        self.size = Point::new(size.0 as f32, size.1 as f32);
        if tool == Tool::Array {
            self.open = self.array.begin(ctx, session, self.size, effect);
            return self.open;
        }
        if tool == Tool::Warp {
            self.open = self.mesh.begin(session, effect);
            self.steps.landed(self.set());
            return self.open;
        }
        self.open = true;
        self.fill = rgb;
        if self.width <= 0.0 {
            self.width = (self.size.x.min(self.size.y) / 120.0).clamp(2.0, 60.0).round();
            self.outline = if rgb == 0 { 0xFF_FFFF } else { 0 };
        }
        if tool == Tool::Shapes {
            self.colours = first_colours(rgb);
            (self.vivid, self.ends, self.chosen) = (true, Ends::Hold, 0);
        }
        self.fits = None;
        if tool == Tool::Gradient {
            self.fits = session.painted_corners(None);
            self.begin_gradient(session, rgb, effect);
        }
        self.reach = session.drawn_reach(self.new_layer(), REACH_SIDE);
        true
    }

    /// A gradient as the current layer has it already (`effect`, or its last), to be changed; or a new
    /// one, which goes on that layer where nothing is painted on it, in a text's letters, else on a
    /// layer of its own.
    fn begin_gradient(&mut self, session: &CanvasSession, rgb: u32, effect: Option<u32>) {
        self.chosen = 0;
        self.painted = session.model_info().is_some();
        let current = session.gradients_current();
        let had = current.and_then(|(layer, _)| session.gradient_on(layer, effect));
        self.on = current.map(|(layer, _)| (layer, had.as_ref().map(|(id, ..)| *id)));
        if let Some((_, g, inside)) = had {
            self.take_colours(&g);
            self.opacity = g.opacity;
            self.line = Some((g.from, g.to));
            (self.inside, self.own_layer) = (inside, false);
            return;
        }
        self.colours = first_colours(rgb);
        self.opacity = 1.0;
        let on = current.map(|(_, on)| on);
        let within = on == Some(GradientOn::Text) || session.layers().iter().any(|l| l.current && l.alpha_lock);
        self.inside = within || on == Some(GradientOn::Paint);
        self.own_layer = match on {
            Some(on) => on == GradientOn::Paint && !within,
            None => !self.painted || !session.paints_current(),
        };
    }

    /// Its kind and colours as `g` has them.
    fn take_colours(&mut self, g: &Gradient) {
        let colour = |s: &Stop| {
            let [r, g, b] = s.colour.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            Colour { at: s.position, rgb: u32::from_be_bytes([0, r, g, b]), opacity: s.opacity }
        };
        self.colours = g.stops.iter().map(colour).collect();
        if g.reversed {
            self.colours.iter_mut().for_each(|c| c.at = 1.0 - c.at);
        }
        (self.way, self.ends, self.vivid) = (g.kind, g.ends, g.vivid);
        self.chosen = 0;
    }

    /// Whether the gradient is an effect of the layer it is on.
    fn is_effect(&self) -> bool {
        self.tool == Tool::Gradient && self.on.is_some() && !self.own_layer
    }

    /// The layer shown with the gradient on it, or as it is where it is laid elsewhere.
    fn show_on_layer(&mut self, ctx: &egui::Context, session: &CanvasSession) {
        let Some((layer, effect)) = self.on else { return };
        match self.gradient().filter(|_| self.is_effect()) {
            Some(g) => {
                if self.shown.as_ref().is_none_or(|(was, inside)| *was != g || *inside != self.inside) {
                    session.show_gradient(layer, effect, &g, self.inside);
                    self.shown = Some((g, self.inside));
                    ctx.request_repaint();
                }
            }
            None if self.shown.take().is_some() => {
                session.keep_gradient(layer, effect, None);
                ctx.request_repaint();
            }
            None => {}
        }
    }

    /// Lets go of what is set out and closes.
    pub fn close(&mut self, session: &CanvasSession) {
        self.open = false;
        self.let_shape_go(session, false);
        (self.joins, self.next, self.drawing) = (None, None, None);
        self.array.close(session);
        self.mesh.close(session);
        if let Some((layer, effect)) = self.on.take().filter(|_| self.shown.take().is_some()) {
            session.keep_gradient(layer, effect, None);
        }
        self.figure = None;
        self.line = None;
        self.hold = None;
        self.popup = None;
        self.picking = None;
        self.seen = None;
        self.reach = None;
        self.changed = true;
    }

    fn set(&self) -> Set {
        Set {
            kind: self.kind,
            figure: self.figure,
            paint: self.paint,
            fill: self.fill,
            outline: self.outline,
            numbers: [self.width, self.opacity, self.corner, self.inner],
            points: self.points,
            way: self.way,
            line: self.line,
            colours: self.colours.clone(),
            ends: self.ends,
            vivid: self.vivid,
            own_layer: self.own_layer,
            inside: self.inside,
            array: self.array.array,
            own_layers: self.array.own_layers,
            blends: self.blends,
            turn: self.turn,
            pieces: self.pieces.clone(),
            piece: self.piece,
            rest_wide: self.rest_wide,
            follows: self.follows,
            warp: self.mesh.warp.clone(),
        }
    }

    fn put(&mut self, session: &CanvasSession, to: Set) {
        (self.kind, self.figure, self.paint) = (to.kind, to.figure, to.paint);
        (self.fill, self.outline, self.points) = (to.fill, to.outline, to.points);
        [self.width, self.opacity, self.corner, self.inner] = to.numbers;
        (self.way, self.line, self.colours) = (to.way, to.line, to.colours);
        (self.ends, self.vivid, self.inside) = (to.ends, to.vivid, to.inside);
        (self.array.array, self.array.own_layers) = (to.array, to.own_layers);
        (self.blends, self.turn, self.follows) = (to.blends, to.turn, to.follows);
        (self.pieces, self.piece, self.rest_wide) = (to.pieces, to.piece, to.rest_wide);
        self.mesh.put(to.warp);
        if self.own_layer != to.own_layer {
            self.own_layer = to.own_layer;
            self.reach = session.drawn_reach(self.new_layer(), REACH_SIDE);
        }
        self.chosen = self.chosen.min(self.colours.len().saturating_sub(1));
        self.array.point = None;
        (self.hold, self.picking) = (None, None);
        self.changed = true;
    }

    /// The last change made here taken back (`undo`), or made again: what is set out, then the shapes
    /// painted before it since the tool opened.
    pub fn step(&mut self, session: &CanvasSession, undo: bool) {
        let now = self.set();
        if !undo && self.relaid > 0 {
            self.let_shape_go(session, true);
            session.redo();
            (self.laid, self.relaid) = (self.laid + 1, self.relaid - 1);
        } else if let Some(to) = self.steps.step(undo, &now) {
            self.put(session, to);
        } else if undo && self.laid > 0 {
            self.let_shape_go(session, true);
            session.undo();
            (self.laid, self.relaid) = (self.laid - 1, self.relaid + 1);
        }
    }

    /// Whether there is a change to undo here, and one to redo.
    pub fn steps_left(&self) -> (bool, bool) {
        let (undo, redo) = self.steps.left();
        (undo || self.laid > 0, redo || self.relaid > 0)
    }

    /// Something is set out and not painted yet.
    #[cfg(test)]
    pub fn pending(&self) -> bool {
        self.set_out() || self.tool == Tool::Array
    }

    /// A shape or a gradient's line is on the canvas.
    fn set_out(&self) -> bool {
        self.figure.is_some() || self.line.is_some()
    }

    /// Nothing on the canvas is held.
    #[cfg(test)]
    pub fn idle(&self) -> bool {
        self.hold.is_none()
    }

    fn new_layer(&self) -> bool {
        self.tool == Tool::Shapes || self.own_layer
    }

    /// The shape set out: its figures, and what it is painted with.
    pub(crate) fn whole(&self) -> Option<LayerShape> {
        let f = self.figure?;
        let mut parts = self.pieces.clone();
        match parts.get_mut(self.piece) {
            Some(p) => *p = p.with_figure(&f),
            None => parts = vec![Piece::new(&f, Combine::Join)],
        }
        let mut width = self.width;
        if self.own_width() {
            width = self.rest_wide;
            parts.iter_mut().skip(self.piece).take(1).for_each(|p| p.width = Some(self.width));
        }
        let lines = parts.iter().all(|p| is_line(p.kind));
        let (fill, outline) = match self.paint {
            _ if lines => (None, Some(self.outline_shown())),
            0 => (Some(self.fill), None),
            1 => (None, Some(self.outline)),
            _ => (Some(self.fill), Some(self.outline)),
        };
        let mut shape = LayerShape { parts, fill, outline, width, opacity: self.opacity, gradient: None };
        if self.blends {
            match self.follows {
                // (laid by hand: carried as the shape is)
                Some((was, from, to)) => {
                    let to_now = |p: Point| {
                        let q = turned(p - was.centre, -was.angle);
                        let k = |now: f32, was: f32| now / was.max(0.01);
                        let q = Point::new(q.x * k(f.half.x, was.half.x), q.y * k(f.half.y, was.half.y));
                        f.centre + turned(q, f.angle)
                    };
                    shape.fill_with(&self.gradient_along(to_now(from), to_now(to), 1.0), None);
                }
                None => {
                    let (from, to) = f.gradient_line(self.way, self.turn);
                    shape.fill_with(&self.gradient_along(from, to, 1.0), Some(self.turn));
                }
            }
        }
        Some(shape)
    }

    /// Whether the figure in hand is a line among others, as wide as it is itself.
    fn own_width(&self) -> bool {
        self.pieces.len() > 1 && is_line(self.kind)
    }

    /// The window as the figure in hand lies on it.
    fn figure_view(&self, view: &View) -> View {
        let lean = self.pieces.get(self.piece).map_or(Affine::IDENTITY, |p| {
            let [a, b, c, d, e, f] = p.lean;
            Affine { a, b, c, d, e, f }
        });
        view.on(lean)
    }

    /// Opens on layer `id`'s shape; false if it is none any more.
    pub fn begin_shape(&mut self, ctx: &egui::Context, session: &CanvasSession, id: u64, rgb: u32) -> bool {
        let info = session.info();
        self.begin(ctx, session, Tool::Shapes, rgb, (info.width, info.height), None);
        let taken = self.edit_shape(session, id, None);
        self.open = taken;
        taken
    }

    /// Takes up the shape layer `id` is, the figure of it at `at` in hand; false if it is none.
    pub fn edit_shape(&mut self, session: &CanvasSession, id: u64, at: Option<Point>) -> bool {
        self.let_shape_go(session, true);
        let Some(shape) = session.shape_begin(id) else { return false };
        self.aside.get_or_insert(Box::new(self.set()));
        self.edits = Some((id, shape.clone()));
        let lines = shape.lines();
        self.paint = match (shape.fill, shape.outline) {
            _ if lines => 1,
            (Some(_), None) => 0,
            (None, _) => 1,
            _ => 2,
        };
        self.fill = shape.fill.unwrap_or(self.fill);
        self.outline = shape.outline.or(shape.fill.filter(|_| lines)).unwrap_or(self.outline);
        (self.width, self.rest_wide, self.opacity) = (shape.width, shape.width, shape.opacity);
        let gradient = shape.gradient();
        (self.blends, self.follows) = (gradient.is_some(), None);
        self.pieces = if shape.parts.len() > 1 || !shape.parts.iter().all(|p| p.lean == Piece::lean_none()) {
            shape.parts.clone()
        } else {
            Vec::new()
        };
        // (the last under the pointer: it was drawn over the others)
        let under = |p: &Piece| {
            let one = LayerShape { parts: vec![*p], fill: Some(0), outline: None, gradient: None, ..shape.clone() };
            at.is_some_and(|at| one.takes(at, 2.0))
        };
        let piece = shape.parts.iter().rposition(under).unwrap_or(shape.parts.len().saturating_sub(1));
        let Some(first) = shape.parts.get(piece) else { return false };
        self.take_piece(piece, first);
        if let Some(g) = gradient {
            self.take_colours(&g);
            match shape.gradient.as_ref().and_then(|g| g.fits) {
                Some(turn) => self.turn = turn,
                None => self.follows = self.figure.map(|f| (f, g.from, g.to)),
            }
        }
        self.steps = Steps::default();
        self.steps.landed(self.set());
        self.changed = true;
        true
    }

    /// Figure `i` of the shape, `p`, in hand.
    fn take_piece(&mut self, i: usize, p: &Piece) {
        let f = p.figure();
        if self.own_width() {
            self.width = self.rest_wide;
        }
        (self.piece, self.kind, self.figure) = (i, f.kind, Some(f));
        (self.corner, self.points, self.inner) = (f.corner, f.points, f.inner);
        if self.own_width() {
            self.rest_wide = self.width;
            self.width = p.width.unwrap_or(self.width);
        }
    }

    /// Another figure of the shape in hand, that under `at`, if there is one.
    fn turn_to(&mut self, at: Point) -> bool {
        let Some(shape) = self.whole().filter(|s| s.parts.len() > 1) else { return false };
        let under = |p: &Piece| {
            LayerShape { parts: vec![*p], fill: Some(0), outline: None, gradient: None, ..shape.clone() }.takes(at, 2.0)
        };
        let Some((i, p)) = shape.parts.iter().enumerate().rev().find(|(i, p)| *i != self.piece && under(p)) else {
            return false;
        };
        self.pieces.clone_from(&shape.parts);
        self.take_piece(i, p);
        self.changed = true;
        true
    }

    /// Ends what is being done to a layer's shape, kept (`keep`) or not; true if there was one, and it changed.
    fn let_shape_go(&mut self, session: &CanvasSession, keep: bool) -> bool {
        let Some((_, was)) = self.edits.take() else { return false };
        let now = self.whole().filter(|now| keep && *now != was);
        if let Some(now) = &now {
            session.set_shape(now);
        }
        session.shape_end(now.is_some());
        self.pieces.clear();
        self.piece = 0;
        if let Some(aside) = self.aside.take() {
            self.put(session, *aside);
        }
        (self.figure, self.follows) = (None, None);
        self.steps = Steps::default();
        self.steps.landed(self.set());
        now.is_some()
    }

    /// What is set out ends here, and the next begins: what was painted can be undone from here on.
    fn next_shape(&mut self, session: &CanvasSession) -> bool {
        let before = session.layer_stats().used;
        let changed = self.edits.is_some();
        let kept = if changed {
            self.laid += usize::from(self.let_shape_go(session, true));
            true
        } else {
            self.keep(session)
        };
        self.laid += usize::from(!changed && session.layer_stats().used > before);
        self.relaid = 0;
        self.steps = Steps::default();
        self.steps.landed(self.set());
        kept
    }

    /// The figure in hand taken away: out of its shape, or with its layer.
    fn remove_figure(&mut self, session: &CanvasSession) {
        let several = self.whole().filter(|s| s.parts.len() > 1);
        if let Some(mut shape) = several {
            shape.remove(self.piece);
            let i = self.piece.min(shape.parts.len().saturating_sub(1));
            if self.own_width() {
                self.width = self.rest_wide;
            }
            self.pieces.clone_from(&shape.parts);
            self.kind = Shape::Rectangle;
            if let Some(p) = shape.parts.get(i) {
                self.take_piece(i, p);
            }
        } else if let Some((id, _)) = &self.edits {
            let id = *id;
            self.let_shape_go(session, false);
            if session.delete_layer(id) {
                self.laid += 1;
                self.relaid = 0;
            }
        } else {
            self.figure = None;
        }
        self.changed = true;
    }

    /// The shape's layer drawn as the shape is now.
    fn show_shape(&mut self, ctx: &egui::Context, session: &CanvasSession) {
        if self.edits.is_some()
            && self.changed
            && let Some(shape) = self.whole()
        {
            self.changed = false;
            session.set_shape(&shape);
        }
        if let Some(drawn) = self.drawing.as_ref().map(std::sync::mpsc::Receiver::try_recv) {
            match drawn {
                Ok(drawn) => {
                    session.shape_draw_put(drawn);
                    self.drawing = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint();
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.drawing = None,
            }
        }
        let Some(job) = session.shape_draw_start() else { return };
        ctx.request_repaint();
        if job.area() <= DRAWN_AT_ONCE {
            session.shape_draw_put(job.draw());
            return;
        }
        let (done, drawing) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            _ = done.send(job.draw());
            ctx.request_repaint();
        });
        self.drawing = Some(drawing);
    }

    /// A line is all outline: in the fill's colour where only a fill is chosen.
    fn outline_shown(&self) -> u32 {
        if self.paint == 0 { self.fill } else { self.outline }
    }

    fn gradient(&self) -> Option<Gradient> {
        let (from, to) = self.line?;
        Some(self.gradient_along(from, to, self.opacity))
    }

    fn gradient_along(&self, from: Point, to: Point, opacity: f32) -> Gradient {
        Gradient {
            kind: self.way,
            from,
            to,
            stops: stops_of(&self.colours),
            ends: self.ends,
            reversed: false,
            vivid: self.vivid,
            opacity,
        }
    }

    /// Paints what is set out, if anything; false if there was no room for its layer.
    fn keep(&mut self, session: &CanvasSession) -> bool {
        self.seen = None;
        self.changed = true;
        self.picking = None;
        if self.tool == Tool::Array {
            return self.array.keep(session);
        }
        if self.tool == Tool::Warp {
            return self.mesh.keep(session);
        }
        if self.edits.is_some() {
            self.let_shape_go(session, true);
            return true;
        }
        if let Some(shape) = self.whole() {
            self.figure = None;
            let name = SHAPES.iter().find(|s| s.0 == self.kind).map_or("Shape", |s| s.1);
            let stats = session.layer_stats();
            let id = session.draw_shape(&shape, tr(name), tr("Outline"));
            // (all of it off the canvas, or of what is selected: nothing to paint, but no failure)
            return id.is_some() || stats.used < stats.maximum;
        }
        if let Some(gradient) = self.gradient() {
            self.line = None;
            if self.is_effect()
                && let Some((layer, effect)) = self.on.take()
            {
                self.shown = None;
                return session.keep_gradient(layer, effect, Some((&gradient, self.inside))).is_some();
            }
            if self.own_layer && !self.painted {
                return session.gradient_on_new_layer(&gradient, tr("Gradient"));
            }
            let name = self.own_layer.then(|| tr("Gradient"));
            return session.draw_gradient(&gradient, name) || name.is_none();
        }
        true
    }

    /// The tool for a frame; how it ended, once it does.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        colours: &Colours,
        gradients: &Gradients,
    ) -> Option<Ended> {
        let view = View::of(ctx, session)?;
        let mut kept = true;
        if let Some(undo) = self.fingers.read(ctx) {
            self.take_back(session);
            self.step(session, undo);
        }
        self.canvas(ctx, session, &view, &mut kept);
        self.see(ctx, session, &view);
        self.marks(ctx, &view);
        let mut done = self.header(ctx, look);
        if self.popup.is_none() && self.picking.is_none() {
            let (enter, escape, delete) = ctx.input_mut(|i| {
                (
                    i.key_pressed(Key::Enter),
                    i.consume_key(egui::Modifiers::NONE, Key::Escape),
                    i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                )
            });
            if enter {
                done = Some(true);
            }
            // (one the layer had already is let go of as it was)
            let had = self.is_effect() && self.on.is_some_and(|(_, effect)| effect.is_some());
            if had && escape {
                done = Some(false);
            } else if delete && self.tool == Tool::Shapes {
                self.remove_figure(session);
            } else if escape && self.edits.is_some() {
                self.let_shape_go(session, false);
            } else if escape && self.set_out() {
                self.figure = None;
                self.line = None;
                self.changed = true;
            } else if escape {
                done = Some(false);
            } else if delete && self.tool == Tool::Array {
                self.array.remove_point();
            } else if delete && self.tool == Tool::Gradient {
                self.remove_colour(self.chosen);
            }
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            self.popup = None;
            self.picking = None;
        }
        if self.toolbar(ctx, look) {
            // kept as it is set out, what it is of then to be moved
            done = Some(true);
        }
        let quiet = self.hold.is_none() && steps::settled(ctx);
        if self.steps.watch(&self.set(), quiet) {
            self.relaid = 0;
        }
        let transforms = done == Some(true) && std::mem::take(&mut self.transforms);
        self.popover(ctx, look, session, gradients);
        self.pick(ctx, look, session, colours);
        match done {
            Some(true) => kept &= self.keep(session),
            Some(false) => {}
            None if kept => return None,
            None => {}
        }
        self.close(session);
        Some(match kept {
            true if transforms => Ended::Transform,
            true => Ended::Closed,
            false => Ended::NoRoom,
        })
    }

    /// The header: the tool's name, Cancel and the tick. True once it is done, false once it is let go.
    fn header(&mut self, ctx: &egui::Context, look: &mut Look) -> Option<bool> {
        let title = match self.tool {
            Tool::Shapes => tr("Shapes"),
            Tool::Gradient => tr("Gradient fill"),
            Tool::Array => tr("Array"),
            Tool::Warp => tr("Mesh Warp"),
        };
        let said = match self.tool {
            Tool::Shapes if self.set_out() && self.joins.is_some() => tr("Drag to add to this shape."),
            _ if self.set_out() => "",
            Tool::Shapes => tr("Drag on the canvas to draw. Tap a shape to change it."),
            Tool::Gradient => tr("Drag across the canvas to lay the gradient."),
            Tool::Array if self.array.array.kind == Kind::Curve => {
                tr("Drag the points. Tap the line, or past its end, to add one.")
            }
            Tool::Array => tr("Drag anywhere to spread the copies."),
            Tool::Warp => tr("Drag the points, or anywhere inside the grid."),
        };
        header(ctx, look, title, said)
    }

    /// The canvas: what is dragged on it, and the view moved.
    fn canvas(&mut self, ctx: &egui::Context, session: &CanvasSession, view: &View, kept: &mut bool) {
        let screen = ctx.content_rect();
        egui::Area::new(Id::unique("draw tool canvas")).fixed_pos(screen.min).order(Order::Middle).show(ctx, |ui| {
            let response = ui.allocate_rect(screen, Sense::click_and_drag());
            move_view(ui, session, &response);
            let (shift, alt, space, primary, middle) = ui.input(|i| {
                let p = &i.pointer;
                (
                    i.modifiers.shift,
                    i.modifiers.alt,
                    i.key_down(Key::Space),
                    p.primary_down(),
                    p.middle_down() || p.secondary_down(),
                )
            });
            // (a pen or a finger lifted takes its pointer with it, in the same frame: what it held is
            // let go of where it last was)
            let at = ui
                .input(|i| i.pointer.latest_pos())
                .or(self.last.filter(|_| self.hold.is_some() || self.fingers.waiting()));
            self.last = at;
            let Some(at) = at else { return };
            let p = view.back(at);
            let even = self.even && self.tool == Tool::Shapes && !matches!(self.hold, Some(Hold::Turn(..)));
            let shift = shift || even;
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
                    ui.ctx().set_cursor_icon(if space { CursorIcon::Grab } else { self.cursor(view, at) });
                }
                let from = if let Press::Tapped(from) = press { from } else { from };
                if on || press != Press::Goes {
                    self.before = Some((self.edits.as_ref().map(|e| e.0), self.set()));
                    self.hold = Some(if self.popup.take().is_some() || self.picking.take().is_some() {
                        Hold::Nothing
                    } else if middle || space {
                        Hold::Pan
                    } else {
                        self.pressed(session, view, from, kept, shift)
                    });
                }
                if press != Press::Goes {
                    self.let_go(session, view, from);
                }
                return;
            }
            if primary || middle {
                self.dragged(session, view, p, at, ui.input(|i| i.pointer.delta()), (shift, alt));
                ui.ctx().request_repaint();
            } else {
                self.let_go(session, view, at);
            }
        });
    }

    /// What a finger took before a second landed beside it is as it was.
    fn take_back(&mut self, session: &CanvasSession) {
        if self.hold.take().is_none() {
            return;
        }
        (self.begun, self.changed) = (false, true);
        // (a shape added to meanwhile is another's: that stays)
        if let Some((layer, was)) = self.before.take()
            && layer == self.edits.as_ref().map(|e| e.0)
        {
            self.put(session, was);
        }
    }

    /// A shape's box: its corners and the middles of its sides, on the window, each with which it is.
    fn handles(view: &View, f: &Figure) -> Vec<(f32, f32, Pos2)> {
        let at = |x: f32, y: f32| view.out(f.centre + turned(Point::new(f.half.x * x, f.half.y * y), f.angle));
        if is_line(f.kind) {
            return vec![(-1.0, 0.0, at(-1.0, 0.0)), (1.0, 0.0, at(1.0, 0.0))];
        }
        [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (-1.0, 1.0), (-1.0, 0.0)]
            .into_iter()
            .map(|(x, y)| (x, y, at(x, y)))
            .collect()
    }

    /// What a press at `at` takes of the shape set out, if any of it.
    fn takes_figure(view: &View, f: &Figure, at: Pos2) -> Option<Hold> {
        let p = view.back(at);
        let handles = DrawTool::handles(view, f);
        let near = |reach: f32| {
            let mut found: Option<(f32, (f32, f32))> = None;
            for &(x, y, h) in &handles {
                let far = h.distance(at);
                if far < reach && found.is_none_or(|(d, _)| far < d) {
                    found = Some((far, (x, y)));
                }
            }
            found.map(|(_, h)| h)
        };
        // (a small one leaves its middle to be moved by)
        let side = view.scale() / view.ppp * f.half.x.min(if is_line(f.kind) { f.half.x } else { f.half.y }) * 2.0;
        if let Some((x, y)) = near(view.near(NEAR).min((side / 3.0).max(NEAR))) {
            return Some(if is_line(f.kind) { Hold::End(usize::from(x > 0.0)) } else { Hold::Size(x, y, *f) });
        }
        let q = turned(p - f.centre, -f.angle);
        // a line is taken within reach of it, a shape anywhere in its box
        let slack = view.near(NEAR) * view.ppp / view.scale();
        let (w, h) = if is_line(f.kind) { (f.half.x, slack) } else { (f.half.x, f.half.y) };
        if q.x.abs() <= w && q.y.abs() <= h {
            return Some(Hold::Move(p, f.centre));
        }
        // just past a corner, it turns
        let corner = !is_line(f.kind) && near(view.near(TURNS)).is_some_and(|(x, y)| x != 0.0 && y != 0.0);
        corner.then(|| Hold::Turn(f.angle, (p - f.centre).y.atan2((p - f.centre).x)))
    }

    /// Where a gradient's colours show, beside its line on the window; which way beside is.
    fn colour_places(&self, view: &View) -> Option<(Pos2, Pos2, Vec2, Vec<Pos2>)> {
        let (a, b) = self.line?;
        let (a, b) = (view.out(a), view.out(b));
        let along = b - a;
        let side = if along.length() > 1.0 { along.normalized().rot90() } else { vec2(0.0, -1.0) };
        let side = if side.y > 0.0 { -side } else { side } * BESIDE;
        Some((a, b, side, self.colours.iter().map(|c| a + along * c.at + side).collect()))
    }

    /// What a press at `at` takes of the gradient's line, if any of it; `Err` where along it a new
    /// colour goes.
    fn takes_line(&self, view: &View, at: Pos2) -> Option<Result<Hold, f32>> {
        let (a, b, side, places) = self.colour_places(view)?;
        let nearest = places.iter().enumerate().map(|(i, p)| (p.distance(at), i)).min_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((far, i)) = nearest
            && far < view.near(NEAR)
        {
            return Some(Ok(Hold::Colour(i, false)));
        }
        for (i, end) in [a, b].into_iter().enumerate() {
            if end.distance(at) < view.near(NEAR) {
                return Some(Ok(Hold::End(i)));
            }
        }
        let along = b - a;
        let t = (at - a).dot(along) / along.length_sq().max(1.0);
        let off = (at - (a + along * t)).length();
        // on the line, or among the colours beside it
        let among = (at - (a + along * t + side)).length();
        ((0.0..=1.0).contains(&t) && off.min(among) < view.near(9.0)).then_some(Err(t))
    }

    /// The point of an array's curve a press at `at` takes, or, on the curve between two, which one
    /// it makes there; none off it.
    fn takes_curve(&self, view: &View, at: Pos2) -> Option<Result<usize, usize>> {
        let points = self.array.points();
        let near = points.iter().enumerate().map(|(i, p)| (view.out(*p).distance(at), i));
        if let Some((d, i)) = near.min_by(|a, b| a.0.total_cmp(&b.0))
            && d <= view.near(NEAR) * 1.3
        {
            return Some(Ok(i));
        }
        let line = self.array.line();
        let near = line.windows(2).filter_map(|w| {
            let [(a, _), (b, stretch)] = w else { return None };
            let (a, b) = (view.out(*a), view.out(*b));
            let t = ((at - a).dot(b - a) / (b - a).length_sq().max(1e-6)).clamp(0.0, 1.0);
            Some(((a + (b - a) * t).distance(at), *stretch))
        });
        near.min_by(|a, b| a.0.total_cmp(&b.0)).filter(|(d, _)| *d <= view.near(NEAR)).map(|(_, i)| Err(i))
    }

    fn cursor(&self, view: &View, at: Pos2) -> CursorIcon {
        if self.tool == Tool::Warp {
            return self.mesh.cursor(at, view.back(at), |p| view.out(p));
        }
        if self.tool == Tool::Array {
            return match self.takes_curve(view, at) {
                _ if self.array.array.kind != Kind::Curve => CursorIcon::Move,
                Some(Ok(_)) => CursorIcon::PointingHand,
                _ => CursorIcon::Copy,
            };
        }
        if let Some(f) = &self.figure {
            let view = &self.figure_view(view);
            return match DrawTool::takes_figure(view, f, at) {
                Some(Hold::Size(x, y, _)) => {
                    let to = view.out(f.centre + turned(Point::new(f.half.x * x, f.half.y * y), f.angle));
                    let d = to - view.out(f.centre);
                    match ((d.y.atan2(d.x) / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(4) {
                        0 => CursorIcon::ResizeHorizontal,
                        1 => CursorIcon::ResizeNwSe,
                        2 => CursorIcon::ResizeVertical,
                        _ => CursorIcon::ResizeNeSw,
                    }
                }
                Some(Hold::Turn(..)) => CursorIcon::Alias,
                Some(Hold::Move(..)) => CursorIcon::Move,
                Some(_) => CursorIcon::PointingHand,
                None => CursorIcon::Crosshair,
            };
        }
        match self.takes_line(view, at) {
            Some(Ok(_)) => CursorIcon::PointingHand,
            Some(Err(_)) => CursorIcon::Copy,
            None => CursorIcon::Crosshair,
        }
    }

    fn pressed(&mut self, session: &CanvasSession, view: &View, at: Pos2, kept: &mut bool, shift: bool) -> Hold {
        let p = view.back(at);
        match self.tool {
            Tool::Array if self.array.array.kind == Kind::Curve => {
                let held = match self.takes_curve(view, at) {
                    Some(Ok(i)) => {
                        self.array.point = Some(i);
                        Some(i)
                    }
                    Some(Err(i)) => self.array.add_point(i, p),
                    None => self.array.add_point(usize::MAX, p),
                };
                held.map_or(Hold::Nothing, Hold::CurvePoint)
            }
            Tool::Warp => {
                self.mesh.pressed(at, p, shift, view.reach, |p| view.out(p));
                Hold::Mesh
            }
            Tool::Array => self.array.handle().map_or(Hold::Nothing, |(_, at)| Hold::Array(p, at)),
            Tool::Shapes => {
                if let Some(f) = &self.figure {
                    if let Some(hold) = DrawTool::takes_figure(&self.figure_view(view), f, at) {
                        return hold;
                    }
                    // another of its figures is taken up, and moved with the same press
                    if self.turn_to(p)
                        && let Some(f) = &self.figure
                    {
                        let own = self.figure_view(view).back(at);
                        return Hold::Move(own, f.centre);
                    }
                    if self.joins.is_some() {
                        return Hold::New(p);
                    }
                    // a press elsewhere is done with this one, and begins the next
                    *kept &= self.next_shape(session);
                }
                Hold::New(p)
            }
            Tool::Gradient => match self.takes_line(view, at) {
                Some(Ok(hold)) => {
                    if let Hold::Colour(i, _) = hold {
                        self.chosen = i;
                    }
                    hold
                }
                Some(Err(t)) => {
                    self.add_colour(t);
                    Hold::Colour(self.chosen, true)
                }
                None => Hold::New(p),
            },
        }
    }

    fn dragged(
        &mut self,
        session: &CanvasSession,
        view: &View,
        p: Point,
        at: Pos2,
        delta: Vec2,
        (shift, alt): (bool, bool),
    ) {
        if delta == Vec2::ZERO && !matches!(self.hold, Some(Hold::New(_) | Hold::Size(..))) {
            return;
        }
        // (what is in hand may lie on the canvas leaning)
        let own = self.figure_view(view).back(at);
        match self.hold {
            Some(Hold::Pan) => {
                let (x, y) = (at.x * view.ppp, at.y * view.ppp);
                session.view_gesture(x, y, delta.x * view.ppp, delta.y * view.ppp, 1.0, 0.0);
                return;
            }
            Some(Hold::New(from)) => {
                if (view.out(from) - at).length() < 4.0 && !self.begun && self.line.is_none() {
                    return;
                }
                if self.tool == Tool::Gradient {
                    if (view.out(from) - at).length() >= 4.0 {
                        self.line = Some((from, stepped(from, p, shift)));
                    }
                } else {
                    if !std::mem::replace(&mut self.begun, true) && self.figure.is_some() && !self.add_piece(session) {
                        self.hold = Some(Hold::Nothing);
                        return;
                    }
                    self.figure = Some(self.new_figure(from, p, shift, alt));
                }
            }
            Some(Hold::Array(from, was)) => {
                let to = was + (p - from);
                let begins = self.array.handle().map_or(to, |(a, _)| a);
                self.array.bring(if self.array.array.kind == Kind::Line { stepped(begins, to, shift) } else { to });
            }
            Some(Hold::CurvePoint(i)) => self.array.bring_point(i, p),
            Some(Hold::Mesh) => self.mesh.dragged(p),
            Some(Hold::Move(from, centre)) => {
                if let Some(f) = &mut self.figure {
                    f.centre = centre + (own - from);
                }
            }
            Some(Hold::Turn(angle, from)) => {
                if let Some(f) = &mut self.figure {
                    let d = own - f.centre;
                    let to = angle + d.y.atan2(d.x) - from;
                    f.angle = if shift { (to / STEP).round() * STEP } else { to };
                }
            }
            Some(Hold::Size(x, y, was)) => {
                if let Some(f) = &mut self.figure {
                    *f = sized(&was, (x, y), own, shift, alt);
                }
            }
            Some(Hold::End(i)) => {
                if let Some(f) = &mut self.figure {
                    let out = turned(Point::new(f.half.x, 0.0), f.angle);
                    let (mut a, mut b) = (f.centre - out, f.centre + out);
                    if i == 0 {
                        a = stepped(b, own, shift)
                    } else {
                        b = stepped(a, own, shift)
                    }
                    lay_line(f, a, b);
                } else if let Some((a, b)) = &mut self.line {
                    if i == 0 { *a = stepped(*b, p, shift) } else { *b = stepped(*a, p, shift) }
                }
            }
            Some(Hold::Colour(i, _)) => {
                self.hold = Some(Hold::Colour(i, true));
                let Some((a, b, side, _)) = self.colour_places(view) else { return };
                let along = b - a;
                let t = ((at - a - side).dot(along) / along.length_sq().max(1.0)).clamp(0.0, 1.0);
                if let Some(c) = self.colours.get_mut(i) {
                    c.at = t;
                }
            }
            Some(Hold::Nothing) | None => return,
        }
        self.changed = true;
    }

    /// A figure more in the shape set out, going with it as is chosen, to be drawn next: false with no room.
    fn add_piece(&mut self, session: &CanvasSession) -> bool {
        // (one not on its layer yet goes there first)
        if self.edits.is_none() {
            let id = self.whole().and_then(|shape| {
                let name = SHAPES.iter().find(|s| s.0 == self.kind).map_or("Shape", |s| s.1);
                session.draw_shape(&shape, tr(name), tr("Outline"))
            });
            let Some(id) = id else { return false };
            let joins = self.joins;
            (self.laid, self.relaid) = (self.laid + 1, 0);
            if !self.edit_shape(session, id, None) {
                self.figure = None;
                return true;
            }
            self.joins = joins;
        }
        let Some(shape) = self.whole().filter(|s| s.parts.len() < MOST_PARTS) else { return false };
        if self.own_width() {
            self.width = self.rest_wide;
        }
        self.pieces = shape.parts;
        self.piece = self.pieces.len();
        let Some(f) = self.figure else { return false };
        self.kind = self.next.take().unwrap_or(self.kind);
        self.pieces.push(Piece::new(&f, self.joins.unwrap_or_default()));
        self.rest_wide = self.width;
        true
    }

    fn let_go(&mut self, session: &CanvasSession, view: &View, at: Pos2) {
        let hold = self.hold.take();
        self.changed = true;
        if hold == Some(Hold::Mesh) {
            self.mesh.let_go();
            return;
        }
        if let Some(Hold::New(from)) = hold
            && self.tool == Tool::Shapes
            && !std::mem::take(&mut self.begun)
        {
            // tapped: the shape there is taken up
            let slack = view.near(NEAR) * view.ppp / view.scale();
            if self.figure.is_some() {
                self.next_shape(session);
            }
            if let Some(id) = session.shape_at(from, slack) {
                self.edit_shape(session, id, Some(from));
            }
            return;
        }
        let Some(Hold::Colour(i, moved)) = hold else { return };
        if !moved {
            // tapped: its colour is picked
            self.pick_colour(Picks::Stop(i));
        } else if let Some((a, b, side, _)) = self.colour_places(view) {
            // dragged well off the line, it goes
            let line = Rect::from_two_pos(a + side, b + side);
            if line.distance_to_pos(at) > OFF && self.colours.len() > 2 {
                self.remove_colour(i);
            }
        }
    }

    fn new_figure(&self, from: Point, to: Point, shift: bool, alt: bool) -> Figure {
        let mut f = Figure {
            kind: self.kind,
            centre: from,
            half: Point::new(0.5, 0.5),
            angle: 0.0,
            corner: self.corner,
            points: self.points,
            inner: self.inner,
        };
        if is_line(self.kind) {
            lay_line(&mut f, from, stepped(from, to, shift));
            return f;
        }
        let mut d = to - from;
        if shift {
            let side = d.x.abs().max(d.y.abs());
            d = Point::new(side.copysign(d.x), side.copysign(d.y));
        }
        if alt {
            f.half = Point::new(d.x.abs().max(0.5), d.y.abs().max(0.5));
        } else {
            f.centre = from + d * 0.5;
            f.half = Point::new((d.x / 2.0).abs().max(0.5), (d.y / 2.0).abs().max(0.5));
        }
        f
    }

    fn add_colour(&mut self, at: f32) {
        let sorted = {
            let mut colours = self.colours.clone();
            colours.sort_by(|a, b| a.at.total_cmp(&b.at));
            colours
        };
        let before = sorted.iter().rev().find(|c| c.at <= at).or(sorted.first()).copied();
        let after = sorted.iter().find(|c| c.at >= at).or(sorted.last()).copied();
        let (Some(a), Some(b)) = (before, after) else { return };
        let k = ((at - a.at) / (b.at - a.at).max(1e-6)).clamp(0.0, 1.0);
        let mix = |x: f32, y: f32| x + (y - x) * k;
        let g = Gradient {
            kind: Way::Linear,
            from: Point::new(0.0, 0.0),
            to: Point::new(1000.0, 0.0),
            stops: stops_of(&[Colour { opacity: 1.0, ..a }, Colour { opacity: 1.0, ..b }]),
            ends: Ends::Hold,
            reversed: false,
            vivid: self.vivid,
            opacity: 1.0,
        };
        let mut px = [[0u8; 4]];
        g.draw(Point::new(at * 1000.0 - 0.5, 0.0), 1.0, 1, &mut px);
        let [[red, green, blue, _]] = px;
        let rgb = u32::from_be_bytes([0, red, green, blue]);
        self.colours.push(Colour { at, rgb, opacity: mix(a.opacity, b.opacity) });
        self.chosen = self.colours.len() - 1;
        self.changed = true;
    }

    fn remove_colour(&mut self, i: usize) {
        if self.colours.len() > 2 && i < self.colours.len() {
            self.colours.remove(i);
            self.chosen = 0;
            self.changed = true;
        }
    }

    /// What is set out, drawn over the canvas as it will be painted: drawn again only once it, or
    /// how big it shows, has changed.
    fn see(&mut self, ctx: &egui::Context, session: &CanvasSession, view: &View) {
        if self.tool == Tool::Array {
            self.array.see(ctx, session, |p| view.out(p));
            return;
        }
        if self.tool == Tool::Warp {
            self.mesh.show(ctx, session);
            return;
        }
        self.show_on_layer(ctx, session);
        self.show_shape(ctx, session);
        if !self.set_out() || self.is_effect() || self.edits.is_some() {
            self.seen = None;
            return;
        }
        if self.changed || self.seen.is_none() {
            self.changed = false;
            self.seen = self.draw(ctx, view);
        }
        let Some(seen) = &self.seen else { return };
        let mut mesh = egui::Mesh::with_texture(seen.texture.id());
        for (u, v) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            let at =
                Point::new(seen.from.x + (seen.to.x - seen.from.x) * u, seen.from.y + (seen.to.y - seen.from.y) * v);
            mesh.vertices.push(egui::epaint::Vertex { pos: view.out(at), uv: pos2(u, v), color: Color32::WHITE });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ctx.layer_painter(egui::LayerId::background()).add(egui::Shape::mesh(mesh));
    }

    fn draw(&self, ctx: &egui::Context, view: &View) -> Option<Seen> {
        let (from, to, scale);
        let mut pixels;
        let size: [usize; 2];
        if let Some(shape) = self.whole() {
            let reach = shape.reach();
            from = Point::new(reach.x0.max(0) as f32, reach.y0.max(0) as f32);
            to = Point::new((reach.x1 as f32).min(self.size.x), (reach.y1 as f32).min(self.size.y));
            let (w, h) = (to.x - from.x, to.y - from.y);
            if w < 1.0 || h < 1.0 {
                return None;
            }
            scale = view.scale().min(1.0).min((SEEN / (w * h)).sqrt());
            size = [(w * scale).ceil().max(1.0) as usize, (h * scale).ceil().max(1.0) as usize];
            let [w, h] = size.map(|n| n as u32);
            pixels = shape.draw(from, scale, w, h);
        } else {
            let gradient = self.gradient()?;
            (from, to) = (Point::new(0.0, 0.0), self.size);
            scale = (GRADIENT_SIDE / to.x.max(to.y)).min(1.0);
            size = [(to.x * scale).ceil().max(1.0) as usize, (to.y * scale).ceil().max(1.0) as usize];
            let mut px = vec![[0u8; 4]; size[0] * size[1]];
            gradient.draw(from, scale, size[0] as u32, &mut px);
            pixels = px.into_flattened();
        }
        // (the picture may go part of a pixel past what it shows)
        let to = from + Point::new(size[0] as f32, size[1] as f32) * (1.0 / scale);
        if let Some(reach) = &self.reach {
            for (i, px) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = ((i % size[0]) as f32 + 0.5, (i / size[0]) as f32 + 0.5);
                let m = reach.at((from.x + x / scale) / self.size.x, (from.y + y / scale) / self.size.y);
                if m < 255 {
                    px.iter_mut().for_each(|c| *c = ((u16::from(*c) * u16::from(m) + 127) / 255) as u8);
                }
            }
        }
        let image = egui::ColorImage::from_rgba_premultiplied(size, &pixels);
        let texture = ctx.load_texture("drawn", image, egui::TextureOptions::LINEAR);
        Some(Seen { texture, from, to })
    }

    /// The shape's box and handles, or the gradient's line and its colours.
    fn marks(&self, ctx: &egui::Context, view: &View) {
        let painter = ctx.layer_painter(egui::LayerId::background());
        let shade = Color32::from_black_alpha(90);
        let blue = argb(pc::ACCENT);
        let line = |a: Pos2, b: Pos2| {
            painter.line_segment([a, b], Stroke::new(3.0, shade));
            painter.line_segment([a, b], Stroke::new(1.5, Color32::WHITE));
        };
        let dot = |at: Pos2| {
            painter.circle_filled(at, 7.5, shade);
            painter.circle_filled(at, 6.5, Color32::WHITE);
            painter.circle_filled(at, 4.5, blue);
        };
        if self.tool == Tool::Warp {
            self.mesh.marks(&painter, |p| view.out(p));
            return;
        }
        if self.tool == Tool::Array {
            let out: Vec<Pos2> = self.array.line().iter().map(|(p, _)| view.out(*p)).collect();
            if out.len() > 1 {
                painter.add(egui::Shape::line(out.clone(), Stroke::new(3.0, shade)));
                painter.add(egui::Shape::line(out, Stroke::new(1.5, Color32::WHITE)));
            }
            for (i, p) in self.array.points().into_iter().enumerate() {
                if self.array.point == Some(i) {
                    painter.circle_filled(view.out(p), 10.0, blue);
                }
                dot(view.out(p));
            }
        }
        if let Some((a, b)) = self.array.handle().filter(|_| self.tool == Tool::Array) {
            line(view.out(a), view.out(b));
            dot(view.out(b));
            return;
        }
        // the shape's other figures, faintly
        let others = self.pieces.iter().enumerate().filter(|(i, _)| *i != self.piece && self.pieces.len() > 1);
        for piece in others.map(|(_, p)| p) {
            let one = LayerShape {
                parts: vec![Piece { width: piece.width.or(Some(self.rest_wide)), ..*piece }],
                fill: Some(0),
                outline: None,
                width: 1.0,
                opacity: 1.0,
                gradient: None,
            };
            for edge in one.edges() {
                let out: Vec<Pos2> = edge.iter().map(|p| view.out(*p)).collect();
                painter.add(egui::Shape::closed_line(out.clone(), Stroke::new(2.5, shade)));
                painter.add(egui::Shape::closed_line(out, Stroke::new(1.0, blue)));
            }
        }
        if let Some(f) = &self.figure {
            let handles = DrawTool::handles(&self.figure_view(view), f);
            if !is_line(f.kind) {
                let corners: Vec<Pos2> = handles.iter().filter(|h| h.0 != 0.0 && h.1 != 0.0).map(|h| h.2).collect();
                for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
                    line(*a, *b);
                }
            }
            if !matches!(self.hold, Some(Hold::New(_))) {
                handles.iter().for_each(|h| dot(h.2));
            }
        }
        let Some((a, b, side, places)) = self.colour_places(view) else { return };
        line(a, b);
        dot(a);
        dot(b);
        for (i, (c, &at)) in self.colours.iter().zip(&places).enumerate() {
            painter.line_segment([at - side * 0.55, at - side], Stroke::new(1.5, Color32::WHITE));
            painter.circle_filled(at, if i == self.chosen { 15.5 } else { 12.5 }, shade);
            let chosen = i == self.chosen;
            painter.circle_filled(at, if chosen { 14.5 } else { 11.5 }, Color32::WHITE);
            if chosen {
                painter.circle_filled(at, 13.0, blue);
                painter.circle_filled(at, 10.5, Color32::WHITE);
            }
            painter.circle_filled(at, 9.0, Color32::WHITE);
            painter.circle_filled(at, 9.0, rgb_colour(c.rgb).gamma_multiply(c.opacity));
        }
    }

    /// The tool's buttons; true once one is done with it.
    fn toolbar(&mut self, ctx: &egui::Context, look: &mut Look) -> bool {
        let picking = |what: &dyn Fn(&Picks) -> bool| self.picking.as_ref().is_some_and(|(p, _)| what(p));
        let open = |p: Popup| self.popup == Some(p);
        if self.tool == Tool::Array {
            let segments: Vec<(&Icon, &str, bool)> =
                KINDS.iter().map(|(kind, name, icon)| (icon, tr(name), self.array.array.kind == *kind)).collect();
            let mut buttons = vec![
                Button::new(&REMOVE, tr("Fewer"), 34.0),
                Button::new(&ADD_ONE, tr("More"), 34.0),
                Button::new(&OPTIONS, tr("Options"), 34.0).active(open(Popup::Options)),
                Button::new(&TRANSFORM, tr("Transform"), 34.0),
            ];
            let points = self.array.points().len();
            if points > 0 {
                buttons.push(Button::new(&REMOVE_POINT, tr("Remove point"), 34.0).enabled(points > 1));
            }
            match floating_toolbar(ctx, look, "draw toolbar", ROOMY * 1.7, &segments, &buttons, 24.0) {
                Some(Tapped::Segment(i)) => {
                    if let Some(kind) = KINDS.get(i) {
                        self.array.choose(kind.0, self.size);
                    }
                }
                Some(Tapped::Button(0)) => self.array.more(-1),
                Some(Tapped::Button(1)) => self.array.more(1),
                Some(Tapped::Button(2)) => self.toggle(Popup::Options),
                Some(Tapped::Button(3)) => {
                    self.transforms = true;
                    return true;
                }
                Some(Tapped::Button(4)) => self.array.remove_point(),
                _ => {}
            }
            return false;
        }
        if self.tool == Tool::Warp {
            let smooth = self.mesh.warp.as_ref().is_some_and(|w| w.smooth);
            let segments =
                [(&mesh_tool::SMOOTH, tr("Smooth"), smooth), (&mesh_tool::STRAIGHT, tr("Straight"), !smooth)];
            let buttons = [
                Button::new(&REMOVE, tr("Fewer"), 34.0),
                Button::new(&ADD_ONE, tr("More"), 34.0),
                Button::new(&mesh_tool::CHOOSE, tr("Select points"), 34.0).active(self.mesh.choosing),
                Button::new(&mesh_tool::RESET, tr("Reset"), 34.0),
                Button::new(&OPTIONS, tr("Options"), 34.0).active(open(Popup::Options)),
            ];
            match floating_toolbar(ctx, look, "draw toolbar", ROOMY, &segments, &buttons, 24.0) {
                Some(Tapped::Segment(i)) => self.mesh.warp.iter_mut().for_each(|w| w.smooth = i == 0),
                Some(Tapped::Button(0)) => self.mesh.more(-1),
                Some(Tapped::Button(1)) => self.mesh.more(1),
                Some(Tapped::Button(2)) => self.mesh.choosing = !self.mesh.choosing,
                Some(Tapped::Button(3)) => self.mesh.reset(),
                Some(Tapped::Button(4)) => self.toggle(Popup::Options),
                _ => {}
            }
            return false;
        }
        if self.tool == Tool::Shapes {
            let segments: Vec<(&Icon, &str, bool)> =
                PAINTS.iter().enumerate().map(|(i, (name, icon))| (icon, tr(name), self.paint == i)).collect();
            let shape = SHAPES.iter().find(|s| s.0 == self.next.unwrap_or(self.kind));
            let Some(shape) = shape else { return false };
            let fills = self.paint != 1;
            let outlines = self.paint != 0;
            let buttons = [
                Button::new(&shape.2, tr("Shape"), 34.0).active(open(Popup::Shapes)),
                Button::new(&FILL_COLOUR, tr("Fill color"), 34.0)
                    .active(picking(&|p| matches!(p, Picks::Fill)))
                    .enabled(fills && !self.blends),
                Button::new(&LINE_COLOUR, tr("Outline color"), 34.0)
                    .active(picking(&|p| matches!(p, Picks::Outline)))
                    .enabled(outlines),
                Button::new(&GRADIENT_ICON, tr("Gradient"), 34.0)
                    .active(open(Popup::Blend) || picking(&|p| matches!(p, Picks::Stop(_)))),
                Button::new(&COMBINE, tr("Combine"), 34.0).active(open(Popup::Combine) || self.joins.is_some()),
                Button::new(&OPTIONS, tr("Options"), 34.0).active(open(Popup::Options)),
            ];
            match floating_toolbar(ctx, look, "draw toolbar", ROOMY, &segments, &buttons, 24.0) {
                Some(Tapped::Segment(i)) => {
                    self.paint = i;
                    self.changed = true;
                }
                Some(Tapped::Button(0)) => self.toggle(Popup::Shapes),
                Some(Tapped::Button(1)) => self.pick_colour(Picks::Fill),
                Some(Tapped::Button(2)) => self.pick_colour(Picks::Outline),
                Some(Tapped::Button(3)) => {
                    // (asked for: it is on from the first)
                    self.changed |= !std::mem::replace(&mut self.blends, true);
                    self.toggle(Popup::Blend);
                }
                Some(Tapped::Button(4)) => self.toggle(Popup::Combine),
                Some(Tapped::Button(5)) => self.toggle(Popup::Options),
                _ => {}
            }
            return false;
        }
        let segments: Vec<(&Icon, &str, bool)> =
            WAYS.iter().map(|(way, name, icon)| (icon, tr(name), self.way == *way)).collect();
        let buttons = [
            Button::new(&LIBRARY, tr("Library"), 34.0).active(open(Popup::Library)),
            Button::new(&FILL_COLOUR, tr("Color"), 34.0).active(picking(&|p| matches!(p, Picks::Stop(_)))),
            Button::new(&REMOVE, tr("Remove color"), 34.0).enabled(self.colours.len() > 2),
            Button::new(&REVERSE, tr("Reverse"), 34.0),
            Button::new(&FIT, tr("Fit to shape"), 34.0).enabled(self.fits.is_some()),
            Button::new(&OPTIONS, tr("Options"), 34.0).active(open(Popup::Options)),
        ];
        match floating_toolbar(ctx, look, "draw toolbar", ROOMY, &segments, &buttons, 24.0) {
            Some(Tapped::Segment(i)) => {
                if let Some(way) = WAYS.get(i) {
                    self.way = way.0;
                    self.changed = true;
                }
            }
            Some(Tapped::Button(0)) => self.toggle(Popup::Library),
            Some(Tapped::Button(1)) => self.pick_colour(Picks::Stop(self.chosen)),
            Some(Tapped::Button(2)) => self.remove_colour(self.chosen),
            Some(Tapped::Button(3)) => {
                self.colours.iter_mut().for_each(|c| c.at = 1.0 - c.at);
                self.changed = true;
            }
            Some(Tapped::Button(4)) => self.fit(),
            Some(Tapped::Button(5)) => self.toggle(Popup::Options),
            _ => {}
        }
        false
    }

    /// The gradient laid over what is painted on the layer, from its top to its foot or from its middle out,
    /// and in its shape.
    fn fit(&mut self) {
        let Some((lo, hi)) = self.fits else { return };
        let mut box_of = self.new_figure(lo, hi, false, false);
        box_of.kind = Shape::Rectangle;
        self.line = Some(box_of.gradient_line(self.way, 0.0));
        (self.inside, self.own_layer) = (true, self.own_layer && self.on.is_none());
        self.changed = true;
    }

    fn toggle(&mut self, popup: Popup) {
        self.picking = None;
        self.popup = if self.popup == Some(popup) { None } else { Some(popup) };
    }

    fn pick_colour(&mut self, what: Picks) {
        self.popup = None;
        let rgb = match &what {
            Picks::Fill => self.fill,
            Picks::Outline => self.outline,
            Picks::Stop(i) => self.colours.get(*i).map_or(0, |c| c.rgb),
        };
        self.picking = Some((what, CompactColours::new(rgb, 0.0)));
    }

    fn pick(&mut self, ctx: &egui::Context, look: &mut Look, session: &CanvasSession, colours: &Colours) {
        let Some((what, picker)) = &mut self.picking else { return };
        let (index, count) = match what {
            Picks::Fill => (1, SHAPE_BUTTONS),
            Picks::Outline => (2, SHAPE_BUTTONS),
            Picks::Stop(_) if self.tool == Tool::Shapes => (3, SHAPE_BUTTONS),
            Picks::Stop(_) => (1, GRADIENT_BUTTONS),
        };
        let (tip_x, tip_y) = button_tip(ctx, ROOMY, index, count);
        let screen = ctx.content_rect();
        let size = picker.size();
        let left = crate::panel::within(tip_x - size.x / 2.0, screen.left(), screen.right() - size.x);
        let rect = Rect::from_min_size(pos2(left, tip_y - size.y), size);
        let p3 = procraft_core::colours_in_p3(session.profile());
        match picker.show(ctx, look, rect, tip_x, &colours.palettes, colours.harmony, p3) {
            Some(Picked::Colour(rgb)) => {
                match what {
                    Picks::Fill => self.fill = rgb,
                    Picks::Outline => self.outline = rgb,
                    Picks::Stop(i) => {
                        if let Some(c) = self.colours.get_mut(*i) {
                            c.rgb = rgb;
                        }
                    }
                }
                self.changed = true;
            }
            Some(Picked::Closed) => self.picking = None,
            None => {}
        }
    }

    /// The popover open over the toolbar.
    fn popover(&mut self, ctx: &egui::Context, look: &mut Look, session: &CanvasSession, gradients: &Gradients) {
        let Some(popup) = self.popup else { return };
        let shapes = self.tool == Tool::Shapes;
        let arrays = self.tool == Tool::Array;
        let warp = self.tool == Tool::Warp;
        let (index, count) = match popup {
            _ if warp => (4, 5),
            _ if arrays => (2, if self.array.array.kind == Kind::Curve { 5 } else { 4 }),
            Popup::Shapes | Popup::Library => (0, if shapes { SHAPE_BUTTONS } else { GRADIENT_BUTTONS }),
            Popup::Blend => (3, SHAPE_BUTTONS),
            Popup::Combine => (4, SHAPE_BUTTONS),
            Popup::Options => (5, if shapes { SHAPE_BUTTONS } else { GRADIENT_BUTTONS }),
        };
        let height = match popup {
            Popup::Shapes => 40.0 + 3.0 * 84.0,
            Popup::Library => 40.0 + 300.0,
            Popup::Combine => 44.0 + 2.0 * 84.0 + 2.0 * 48.0 + 4.0,
            Popup::Blend => 44.0 + 48.0 + 52.0 + 52.0 + 59.0 + 8.0 + 170.0,
            Popup::Options if warp => 44.0 + 59.0 * 2.0 + 16.0,
            Popup::Options if arrays => {
                44.0 + 59.0 * self.array.sliders().len() as f32 + 48.0 * self.array.switches().len() as f32 + 12.0
            }
            Popup::Options if shapes => 44.0 + 59.0 * self.sliders().len() as f32 + 48.0 + 16.0,
            Popup::Options => 44.0 + 59.0 * 2.0 + if self.is_effect() { 5.0 } else { 4.0 } * 48.0 + 8.0,
        } + 20.0;
        let roomy = if arrays { ROOMY * 1.7 } else { ROOMY };
        let (tip_x, tip_y) = button_tip(ctx, roomy, index, count);
        let screen = ctx.content_rect();
        let left = crate::panel::within(tip_x - MENU_WIDTH / 2.0, screen.left(), screen.right() - MENU_WIDTH);
        let rect = Rect::from_min_size(pos2(left, tip_y - MENU_ARROW - height), vec2(MENU_WIDTH, height));
        egui::Area::new(Id::unique("draw popover")).fixed_pos(rect.min).order(Order::Tooltip).show(ctx, |ui| {
            popover_frame(ui, rect, tip_x, tip_y);
            let inner = rect.shrink(10.0);
            match popup {
                Popup::Shapes => self.shape_tiles(ui, look, inner),
                Popup::Library => self.library(ui, look, inner, gradients),
                Popup::Blend => self.blend(ui, look, inner, gradients),
                Popup::Combine => self.combining(ui, look, session, inner),
                Popup::Options => self.options(ui, session, inner, shapes),
            }
        });
    }

    fn shape_tiles(&mut self, ui: &mut Ui, look: &mut Look, inner: Rect) {
        menu_title(ui, inner, tr("Shape"));
        let wide = inner.width() / 3.0;
        for (i, (kind, name, icon)) in SHAPES.iter().enumerate() {
            let at = inner.min + vec2(wide * (i % 3) as f32, 44.0 + 84.0 * (i / 3) as f32);
            let tile = Rect::from_min_size(at, vec2(wide, 80.0)).shrink2(vec2(3.0, 1.0));
            draw_tile(ui, look, tile, icon, tr(name), self.next.unwrap_or(self.kind) == *kind);
            if ui.interact(tile, ui.scope_id().with(("shape", i)), Sense::click()).clicked() {
                self.choose(*kind);
                self.popup = None;
            }
        }
    }

    /// How the figure in hand goes with those before it, or how the next will; and the shape taken apart.
    fn combining(&mut self, ui: &mut Ui, look: &mut Look, session: &CanvasSession, inner: Rect) {
        menu_title(ui, inner, tr("Combine"));
        let within = self.pieces.get(self.piece).filter(|_| self.piece > 0).map(|p| p.combine);
        let wide = inner.width() / 3.0;
        for (i, (way, name, icon)) in JOINS.iter().enumerate() {
            let at = inner.min + vec2(wide * (i % 3) as f32, 44.0 + 84.0 * (i / 3) as f32);
            let tile = Rect::from_min_size(at, vec2(wide, 80.0)).shrink2(vec2(3.0, 1.0));
            let on = if within.is_some() && self.joins.is_some() { within == *way } else { self.joins == *way };
            draw_tile(ui, look, tile, icon, tr(name), on);
            if ui.interact(tile, ui.scope_id().with(("join", i)), Sense::click()).clicked() {
                self.joins = *way;
                self.next = self.next.filter(|_| way.is_some());
                // (the one in hand goes so too, and those after it)
                if let (Some(way), Some(_)) = (way, within)
                    && let Some(p) = self.pieces.get_mut(self.piece)
                {
                    p.combine = *way;
                }
                self.changed = true;
            }
        }
        let group = Rect::from_min_max(inner.min + vec2(0.0, 44.0 + 2.0 * 84.0), inner.max);
        ui.painter().rect_filled(group, 13, argb(MENU_GROUP));
        let several = self.pieces.len() > 1;
        for (i, name) in [tr("Remove this part"), tr("Separate into layers")].into_iter().enumerate() {
            let row = Rect::from_min_size(group.min + vec2(0.0, 48.0 * i as f32 + 2.0), vec2(group.width(), 48.0));
            let ink = if several { argb(pc::ACCENT) } else { argb(MENU_TEXT).gamma_multiply(0.35) };
            text(ui.painter(), row.center(), Align2::CENTER_CENTER, name, 16.0, Weight::Regular, ink);
            let tapped = ui.interact(row, ui.scope_id().with(("shape does", i)), Sense::click()).clicked();
            if !tapped || !several {
                continue;
            }
            if i == 0 {
                self.remove_figure(session);
                continue;
            }
            let Some((id, _)) = &self.edits else { continue };
            let id = *id;
            self.next_shape(session);
            if session.separate_shapes(id).is_some() {
                self.laid += 1;
            } else {
                crate::files::no_room(session);
            }
            self.popup = None;
        }
    }

    /// The next shape is `kind`, and the one set out too, in the same box (a line goes across it).
    /// With one going to be added to it, that alone is.
    fn choose(&mut self, kind: Shape) {
        if self.joins.is_some() && self.figure.is_some() {
            self.next = Some(kind);
            return;
        }
        let was = self.kind;
        self.kind = kind;
        self.changed = true;
        let Some(f) = &mut self.figure else { return };
        f.kind = kind;
        if is_line(was) && !is_line(kind) {
            f.half.y = f.half.x;
        }
    }

    /// The sliders the shape has: each its name, where it stands (0..1) and what that says.
    fn sliders(&self) -> Vec<(&'static str, f32, String)> {
        let percent = |v: f32| format!("{}%", (v * 100.0).round() as i32);
        let mut out = Vec::new();
        if is_line(self.kind) || self.paint != 0 {
            let words = if is_line(self.kind) { tr("Width") } else { tr("Outline width") };
            out.push((words, self.width_at(), format!("{} px", self.width.round() as i32)));
        }
        if matches!(self.kind, Shape::Polygon | Shape::Star) {
            let words = if self.kind == Shape::Star { tr("Points") } else { tr("Sides") };
            out.push((words, (self.points - 3) as f32 / 21.0, self.points.to_string()));
        }
        match self.kind {
            Shape::Star => out.push((tr("Depth"), (1.0 - self.inner) / 0.95, percent((1.0 - self.inner) / 0.95))),
            Shape::Arrow => out.push((tr("Head size"), self.inner, percent(self.inner))),
            _ => {}
        }
        if !is_line(self.kind) && !matches!(self.kind, Shape::Ellipse | Shape::Heart) {
            out.push((tr("Round corners"), self.corner, percent(self.corner)));
        }
        out.push((tr("Opacity"), self.opacity, percent(self.opacity)));
        out
    }

    /// The widest an outline goes; the slider's first half is its thinnest quarter.
    fn widest(&self) -> f32 {
        (self.size.x.min(self.size.y) / 4.0).max(8.0)
    }

    fn width_at(&self) -> f32 {
        ((self.width - 1.0) / (self.widest() - 1.0)).clamp(0.0, 1.0).sqrt()
    }

    fn slid(&mut self, name: &str, v: f32) {
        if name == tr("Width") || name == tr("Outline width") {
            self.width = (1.0 + v * v * (self.widest() - 1.0)).round();
        } else if name == tr("Points") || name == tr("Sides") {
            self.points = 3 + (v * 21.0).round() as u32;
        } else if name == tr("Depth") {
            self.inner = 1.0 - v * 0.95;
        } else if name == tr("Head size") {
            self.inner = v;
        } else if name == tr("Round corners") {
            self.corner = v;
        } else {
            self.opacity = v;
        }
        if let Some(f) = &mut self.figure {
            (f.corner, f.points, f.inner) = (self.corner, self.points, self.inner);
        }
        self.changed = true;
    }

    fn options(&mut self, ui: &mut Ui, session: &CanvasSession, inner: Rect, shapes: bool) {
        menu_title(ui, inner, tr("Options"));
        let group = Rect::from_min_max(inner.min + vec2(0.0, 44.0), inner.max);
        ui.painter().rect_filled(group, 13, argb(MENU_GROUP));
        let row =
            |i: usize| Rect::from_min_size(group.min + vec2(0.0, 6.0 + 59.0 * i as f32), vec2(group.width(), 59.0));
        if self.tool == Tool::Warp {
            for (i, (name, at, said)) in self.mesh.sliders().into_iter().enumerate() {
                let slid = menu_slider_typed(ui, row(i), name, at, &said);
                let most = (procraft_engine::mesh_warp::MOST_CELLS - 1) as f32;
                if let Some(v) = slid.typed.map(|n| ((n - 1.0) / most).clamp(0.0, 1.0)).or(slid.at) {
                    self.mesh.slid(i, v);
                }
            }
            return;
        }
        if self.tool == Tool::Array {
            let sliders = self.array.sliders();
            let foot = row(sliders.len()).top() + 4.0;
            for (i, (name, at, said)) in sliders.into_iter().enumerate() {
                let slid = menu_slider_typed(ui, row(i), name, at, &said);
                let typed = slid.typed.map(|n| {
                    along(n, |k| {
                        self.array.slid(name, k);
                        let reads = self.array.sliders().into_iter().find(|s| s.0 == name);
                        reads.and_then(|s| number(&s.2)).unwrap_or(0.0)
                    })
                });
                if let Some(v) = typed.or(slid.at) {
                    self.array.slid(name, v);
                }
            }
            for (i, (name, on)) in self.array.switches().into_iter().enumerate() {
                if switch_row(ui, group, foot, i, name, on) {
                    self.array.switched(i);
                }
            }
            return;
        }
        if shapes {
            for (i, (name, at, said)) in self.sliders().into_iter().enumerate() {
                let slid = menu_slider_typed(ui, row(i), name, at, &said);
                let typed = slid.typed.map(|n| {
                    along(n, |k| {
                        self.slid(name, k);
                        let reads = self.sliders().into_iter().find(|s| s.0 == name);
                        reads.and_then(|s| number(&s.2)).unwrap_or(0.0)
                    })
                });
                if let Some(v) = typed.or(slid.at) {
                    self.slid(name, v);
                }
            }
            if switch_row(ui, group, row(self.sliders().len()).top() + 4.0, 0, tr("Keep even"), self.even) {
                self.even = !self.even;
            }
            return;
        }
        let percent = |v: f32| format!("{}%", (v * 100.0).round() as i32);
        if let Some(v) = menu_slider(ui, row(0), tr("Opacity"), self.opacity, &percent(self.opacity)) {
            self.opacity = v;
            self.changed = true;
        }
        if let Some(c) = self.colours.get_mut(self.chosen)
            && let Some(v) = menu_slider(ui, row(1), tr("Chosen color's opacity"), c.opacity, &percent(c.opacity))
        {
            c.opacity = v;
            self.changed = true;
        }
        let top = row(2).top() + 4.0;
        let mut switches = vec![
            (tr("Vivid colors"), self.vivid),
            (tr("Repeat"), self.ends == Ends::Repeat),
            (tr("Mirror"), self.ends == Ends::Mirror),
            (tr("On a new layer"), self.own_layer),
        ];
        if self.is_effect() {
            switches.push((tr("Keep to the shape"), self.inside));
        }
        for (i, (name, on)) in switches.into_iter().enumerate() {
            if !switch_row(ui, group, top, i, name, on) {
                continue;
            }
            match i {
                0 => self.vivid = !on,
                1 => self.ends = if on { Ends::Hold } else { Ends::Repeat },
                2 => self.ends = if on { Ends::Hold } else { Ends::Mirror },
                4 => self.inside = !on,
                // (a layer that can't be painted on leaves only a new one)
                _ => {
                    self.own_layer = !on || (self.on.is_none() && !session.paints_current());
                    self.reach = session.drawn_reach(self.own_layer, REACH_SIDE);
                }
            }
            self.changed = true;
        }
    }

    /// The gradients to begin from: the colour chosen going clear, then the library that Gradient
    /// Map has too, where "+" keeps this one.
    fn library(&mut self, ui: &mut Ui, look: &mut Look, inner: Rect, gradients: &Gradients) {
        menu_title(ui, inner, tr("Library"));
        self.keep_button(ui, look, inner, gradients);
        self.cards(ui, Rect::from_min_max(inner.min + vec2(0.0, 44.0), inner.max), gradients);
    }

    /// A shape's gradient: on or off, which way it goes, its colours, how it is turned, and the library's.
    fn blend(&mut self, ui: &mut Ui, look: &mut Look, inner: Rect, gradients: &Gradients) {
        menu_title(ui, inner, tr("Gradient"));
        self.keep_button(ui, look, inner, gradients);
        let group = Rect::from_min_size(inner.min + vec2(0.0, 44.0), vec2(inner.width(), 48.0 + 52.0 + 52.0 + 59.0));
        ui.painter().rect_filled(group, 13, argb(MENU_GROUP));
        if switch_row(ui, group, group.top(), 0, tr("Fill with a gradient"), self.blends) {
            self.blends = !self.blends;
            self.changed = true;
        }
        let row = |top: f32| Rect::from_min_size(group.min + vec2(0.0, top), vec2(group.width(), 52.0));
        let ways = row(48.0);
        let wide = ways.width() / WAYS.len() as f32;
        for (i, (way, name, icon)) in WAYS.iter().enumerate() {
            let at = Rect::from_min_size(ways.min + vec2(wide * i as f32, 0.0), vec2(wide, ways.height()));
            let on = self.way == *way;
            if on {
                ui.painter().rect_filled(at.shrink(6.0), 9, argb(pc::ACCENT));
            }
            look.icon(ui, icon, at.center(), 24.0, if on { Color32::WHITE } else { argb(MENU_TEXT) });
            let touch = ui.interact(at, ui.scope_id().with(("way", i)), Sense::click());
            if touch.on_hover_text(tr(name)).clicked() {
                (self.way, self.follows) = (*way, None);
                self.changed = true;
            }
        }
        // its colours: one tapped is picked, "+" puts one more half way along
        let line = row(100.0);
        let mut order: Vec<usize> = (0..self.colours.len()).collect();
        let place = |i: &usize| self.colours.get(*i).map_or(0.0, |c| c.at);
        order.sort_by(|a, b| place(a).total_cmp(&place(b)));
        let step = (line.width() - 28.0) / (order.len() + 1).max(5) as f32;
        let at = |n: usize| pos2(line.left() + 14.0 + step * (n as f32 + 0.5), line.center().y);
        let mut picked = None;
        for (n, i) in order.iter().enumerate() {
            let rgb = self.colours.get(*i).map_or(0, |c| c.rgb);
            ui.painter().circle_filled(at(n), 14.0, argb(MENU_TEXT).gamma_multiply(0.4));
            ui.painter().circle_filled(at(n), 13.0, rgb_colour(rgb));
            let touch = Rect::from_center_size(at(n), vec2(step.min(44.0), 44.0));
            if ui.interact(touch, ui.scope_id().with(("stop", n)), Sense::click()).clicked() {
                picked = Some(*i);
            }
        }
        if order.len() < 8 {
            let more = at(order.len());
            look.icon(ui, &icons::ADD, more, 34.0, argb(MENU_TEXT));
            let touch = Rect::from_center_size(more, vec2(step.min(44.0), 44.0));
            if ui.interact(touch, ui.scope_id().with("one more colour"), Sense::click()).clicked() {
                let ends = [order.len().saturating_sub(2), order.len().saturating_sub(1)];
                let between = ends.map(|n| order.get(n).map_or(0.0, place));
                self.add_colour((between[0] + between[1]) / 2.0);
            }
        }
        let turn = row(152.0);
        let turn = Rect::from_min_size(turn.min, vec2(turn.width(), 59.0));
        let degrees = self.turn.to_degrees().round();
        let shown = format!("{}\u{b0}", if degrees == 0.0 { 0.0 } else { degrees });
        let slid = menu_slider_typed(ui, turn, tr("Angle"), self.turn / std::f32::consts::TAU + 0.5, &shown);
        // (on its steps of 15 degrees as it is slid)
        let to = slid.at.map(|v| ((v - 0.5) * std::f32::consts::TAU / STEP).round() * STEP);
        if let Some(turn) = slid.typed.map(f32::to_radians).or(to) {
            let half = std::f32::consts::PI;
            (self.turn, self.follows) = (turn.clamp(-half, half), None);
            self.changed = true;
        }
        if self.cards(ui, Rect::from_min_max(group.left_bottom() + vec2(0.0, 8.0), inner.max), gradients) {
            self.blends = true;
        }
        if let Some(i) = picked {
            self.blends = true;
            self.pick_colour(Picks::Stop(i));
        }
    }

    /// "+", which keeps the colours in the library.
    fn keep_button(&self, ui: &Ui, look: &mut Look, inner: Rect, gradients: &Gradients) {
        let add = Rect::from_min_size(pos2(inner.right() - 40.0, inner.top() + 2.0), vec2(40.0, 36.0));
        look.icon(ui, &icons::ADD, add.center(), 40.0, argb(MENU_TEXT));
        if ui.interact(add, ui.scope_id().with("keep gradient"), Sense::click()).clicked() {
            keep_in_library(gradients, &self.colours);
        }
    }

    /// The library's gradients in `body`; true once one is taken.
    fn cards(&mut self, ui: &mut Ui, body: Rect, gradients: &Gradients) -> bool {
        let list = gradients.list();
        let mut taken: Option<Vec<Colour>> = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            crate::scroll::ScrollArea::vertical().id_salt("gradients to fill with").show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 6.0);
                let clear = vec![
                    Colour { at: 0.0, rgb: self.fill, opacity: 1.0 },
                    Colour { at: 1.0, rgb: self.fill, opacity: 0.0 },
                ];
                if card(ui, tr("Color to clear"), &clear, body.width()) {
                    taken = Some(clear);
                }
                for g in &list {
                    let colours = of_library(g);
                    if card(ui, &g.name, &colours, body.width()) {
                        taken = Some(colours);
                    }
                }
            });
        });
        let Some(colours) = taken else { return false };
        self.colours = colours;
        self.chosen = 0;
        self.changed = true;
        true
    }
}

/// One of a popover's tiles: its icon over its name, lit where it is chosen.
fn draw_tile(ui: &Ui, look: &mut Look, tile: Rect, icon: &'static Icon, name: &str, on: bool) {
    ui.painter().rect_filled(tile, 12, if on { argb(pc::ACCENT) } else { argb(TILE) });
    let ink = if on { Color32::WHITE } else { argb(MENU_TEXT) };
    look.icon(ui, icon, tile.center_top() + vec2(0.0, 30.0), 34.0, ink);
    let under = tile.center_bottom() - vec2(0.0, 15.0);
    let room = tile.width() - 6.0;
    crate::look::text_in(ui.painter(), under, Align2::CENTER_CENTER, name, 12.0, Weight::Regular, ink, room);
}

fn of_library(g: &GradientInfo) -> Vec<Colour> {
    g.stops.iter().map(|s| Colour { at: s.position, rgb: s.rgb, opacity: 1.0 }).collect()
}

fn keep_in_library(gradients: &Gradients, colours: &[Colour]) {
    let mut colours = colours.to_vec();
    colours.sort_by(|a, b| a.at.total_cmp(&b.at));
    let (Some(first), Some(last)) = (colours.first(), colours.last()) else { return };
    let index = gradients.add_first();
    for (stop, c) in [(0, first), (1, last)] {
        gradients.set_stop_colour(index, stop, c.rgb);
        gradients.move_stop(index, stop, c.at);
    }
    for c in colours.iter().skip(1).take(colours.len().saturating_sub(2)) {
        let stop = gradients.add_stop(index, c.at);
        gradients.set_stop_colour(index, stop, c.rgb);
    }
}

/// Row `i` of switches in `group`, the first at `top`; true once it is tapped.
fn switch_row(ui: &Ui, group: Rect, top: f32, i: usize, name: &str, on: bool) -> bool {
    let at = Rect::from_min_size(pos2(group.left(), top + 48.0 * i as f32), vec2(group.width(), 48.0));
    ui.painter().line_segment([at.left_top(), at.right_top()], Stroke::new(1.0, argb(MENU_LINE)));
    let words = pos2(at.left() + 14.0, at.center().y);
    let room = at.width() - 14.0 - 63.0 - 20.0;
    crate::look::text_in(ui.painter(), words, Align2::LEFT_CENTER, name, 16.0, Weight::Regular, argb(MENU_TEXT), room);
    switch(ui, pos2(at.right() - 8.0 - 63.0, at.center().y - 14.0), on, ("draw switch", i));
    ui.interact(at, ui.scope_id().with(("draw row", i)), Sense::click()).clicked()
}

/// A gradient to choose, its name under it; true once it is tapped.
fn card(ui: &mut Ui, name: &str, colours: &[Colour], width: f32) -> bool {
    let (at, response) = ui.allocate_exact_size(vec2(width, 48.0), Sense::click());
    if !ui.is_rect_visible(at) {
        return false;
    }
    ui.painter().rect_filled(at, 10, argb(TILE));
    let strip = Rect::from_min_max(at.min + vec2(5.0, 5.0), pos2(at.right() - 5.0, at.top() + 26.0));
    ui.painter().rect_filled(strip, 0, Color32::from_gray(0xE8));
    let g = Gradient {
        kind: Way::Linear,
        from: Point::new(0.0, 0.0),
        to: Point::new(48.0, 0.0),
        stops: stops_of(colours),
        ends: Ends::Hold,
        reversed: false,
        vivid: false,
        opacity: 1.0,
    };
    let mut px = [[0u8; 4]; 49];
    g.draw(Point::new(-0.5, 0.0), 1.0, 49, &mut px);
    let mut mesh = egui::Mesh::default();
    for (i, [r, g, b, a]) in px.into_iter().enumerate() {
        let x = strip.left() + strip.width() * i as f32 / 48.0;
        let colour = Color32::from_rgba_premultiplied(r, g, b, a);
        mesh.colored_vertex(pos2(x, strip.top()), colour);
        mesh.colored_vertex(pos2(x, strip.bottom()), colour);
        if i > 0 {
            let k = i as u32 * 2;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k, k + 1);
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    let under = pos2(at.left() + 9.0, at.bottom() - 11.0);
    text(ui.painter(), under, Align2::LEFT_CENTER, name, 12.0, Weight::Regular, argb(MENU_TEXT));
    response.clicked()
}

/// `f`, a line, laid from `a` to `b`.
fn lay_line(f: &mut Figure, a: Point, b: Point) {
    let d = b - a;
    f.centre = a + d * 0.5;
    f.half = Point::new((d.length() / 2.0).max(0.5), f.half.y);
    f.angle = d.y.atan2(d.x);
}

/// The box `was` with its side or corner (`x`, `y`) brought to `p`, the other side staying (with
/// `alt`, its middle); a corner keeps the box's proportions with `shift`.
fn sized(was: &Figure, (x, y): (f32, f32), p: Point, shift: bool, alt: bool) -> Figure {
    let fixed = if alt { Point::new(0.0, 0.0) } else { Point::new(-was.half.x * x, -was.half.y * y) };
    let d = turned(p - was.centre, -was.angle) - fixed;
    let halves = if alt { 1.0 } else { 0.5 };
    let mut half = Point::new(
        if x == 0.0 { was.half.x } else { (d.x * x * halves).abs().max(0.5) },
        if y == 0.0 { was.half.y } else { (d.y * y * halves).abs().max(0.5) },
    );
    if shift && x != 0.0 && y != 0.0 {
        let k = (half.x / was.half.x).max(half.y / was.half.y);
        half = was.half * k;
    }
    // (dragged past the side that stays, it goes on the other way)
    let way = Point::new(if d.x * x < 0.0 { -x } else { x }, if d.y * y < 0.0 { -y } else { y });
    let middle = if alt { Point::new(0.0, 0.0) } else { fixed + Point::new(half.x * way.x, half.y * way.y) };
    Figure { half, centre: was.centre + turned(middle, was.angle), ..*was }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(angle: f32) -> Figure {
        let (centre, half) = (Point::new(100.0, 100.0), Point::new(40.0, 20.0));
        Figure { kind: Shape::Rectangle, centre, half, angle, corner: 0.0, points: 5, inner: 0.4 }
    }

    #[test]
    fn a_corner_follows_the_pointer_and_the_one_across_from_it_stays() {
        for angle in [0.0, 0.6, 2.5] {
            let f = boxed(angle);
            let corner =
                |f: &Figure, x: f32, y: f32| f.centre + turned(Point::new(f.half.x * x, f.half.y * y), f.angle);
            let to = corner(&f, 1.0, 1.0) + Point::new(13.0, 9.0);
            let g = sized(&f, (1.0, 1.0), to, false, false);
            assert!((corner(&g, 1.0, 1.0) - to).length() < 0.01, "{angle}");
            assert!((corner(&g, -1.0, -1.0) - corner(&f, -1.0, -1.0)).length() < 0.01, "{angle}");
            let g = sized(&f, (1.0, 1.0), to, false, true);
            assert!((g.centre - f.centre).length() < 0.01, "from its middle");
            let g = sized(&f, (1.0, 1.0), to, true, false);
            assert!((g.half.x / g.half.y - 2.0).abs() < 0.001, "its proportions kept");
        }
    }

    #[test]
    fn a_side_moves_alone_and_goes_on_past_the_other() {
        let f = boxed(0.0);
        let g = sized(&f, (1.0, 0.0), Point::new(200.0, 0.0), false, false);
        assert_eq!((g.half, g.centre), (Point::new(70.0, 20.0), Point::new(130.0, 100.0)));
        let g = sized(&f, (1.0, 0.0), Point::new(20.0, 0.0), false, false);
        assert_eq!((g.half, g.centre), (Point::new(20.0, 20.0), Point::new(40.0, 100.0)));
    }

    #[test]
    fn shift_keeps_a_new_shape_even_and_a_line_on_its_steps() {
        let mut t = DrawTool { size: Point::new(500.0, 500.0), ..DrawTool::default() };
        let f = t.new_figure(Point::new(10.0, 10.0), Point::new(110.0, 50.0), true, false);
        assert_eq!((f.half, f.centre), (Point::new(50.0, 50.0), Point::new(60.0, 60.0)));
        t.kind = Shape::Line;
        let f = t.new_figure(Point::new(0.0, 0.0), Point::new(100.0, 4.0), true, false);
        assert!(f.angle.abs() < 1e-6);
    }

    #[test]
    fn a_colour_added_is_the_gradient_s_there_and_two_always_stay() {
        let mut t = DrawTool { vivid: false, ..DrawTool::default() };
        let colour = |at: f32, rgb: u32| Colour { at, rgb, opacity: 1.0 };
        t.colours = vec![colour(0.0, 0), colour(1.0, 0xFF_FFFF)];
        t.add_colour(0.5);
        assert!((t.colours[2].rgb & 0xFF).abs_diff(128) <= 1);
        assert_eq!(t.chosen, 2);
        t.remove_colour(2);
        t.remove_colour(0);
        assert_eq!(t.colours.len(), 2);
    }
}
