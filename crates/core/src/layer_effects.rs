//! The effects inside a layer: shadows, glows, an outline, and most of the filters filter layers
//! have, each kept with the layer (`LayerEffect` in the document) and drawn as the layer shows
//! (procraft-gpu's `layer_effects.rs`), its own pixels as they were painted. This lists what can be
//! added and changes what a layer has, each change an undo step, a slider's when it is let go; and
//! makes a layer's pixels what they show where it is merged. (The desktop's; not in the apps'
//! bindings.)
//!
//! The filters are the ones the Infinite plugin's filter layers run, their code built in: they work
//! with the plugin on or off.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use procraft_engine::array::{self, Array};
use procraft_engine::document::{EffectClip, LayerEffect, LayerFilter, LayerId};
use procraft_engine::geom::{IRect, Vec2};
use procraft_engine::gradient_fill::{self, Gradient};
use procraft_engine::mesh_warp::{self, MeshWarp};
use procraft_gpu::adjusted::{BALANCE_KEYS, kinds};
use procraft_gpu::{FilterReach, OwnEffect, clip_way};

pub use crate::adjusting::effect_adjustment;

use crate::filter_layers::{FilterEditor, FilterTouch, LayerFilterDef};
use crate::plugins::{PluginControl, PluginSlider};
use crate::shape_layer::SHAPE_GRADIENT;
use crate::{CanvasSession, State};

const ADD: &str = crate::message!("Add Effect");
const SETTINGS: &str = crate::message!("Effect Settings");
const MOVE: &str = crate::message!("Move Effect");
const DELETE: &str = crate::message!("Delete Effect");
const SHOW: &str = crate::message!("Toggle Effect");
const APPLY: &str = crate::message!("Apply Effect");
const FLATTEN: &str = crate::message!("Flatten Effects");
const ARRAY: &str = crate::message!("array");
const WARP: &str = crate::message!("mesh warp");
const GRADIENT: &str = crate::message!("gradient fill");
const PASTE: &str = crate::message!("Paste Effects");

/// An effect that can be added, the heading it is listed under, and its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectKind {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
}

/// One of a layer's effects as its row shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectInfo {
    pub id: u32,
    pub kind: String,
    pub label: String,
    pub on: bool,
    pub opacity: f32,
    pub controls: Vec<EffectControl>,
    /// How it goes with what is clipped to its layer.
    pub clip: EffectClip,
}

/// One of an effect's settings.
#[derive(Clone, Debug, PartialEq)]
pub enum EffectControl {
    /// Set out on the canvas, with the array tool.
    OnCanvas,
    /// Set in the adjustment's own panel too, with more there than is listed here.
    InPanel,
    /// One of a few kinds (its place among `names`).
    Choice {
        names: &'static [&'static str],
        at: usize,
    },
    /// It reads as the value times `times`, then `unit`.
    Slider {
        key: &'static str,
        label: &'static str,
        least: f32,
        most: f32,
        starts: f32,
        value: f32,
        times: f32,
        unit: &'static str,
    },
    /// 0xRRGGBB.
    Color {
        rgb: u32,
    },
    /// The colour the last of several ends in, those between on the way to it.
    LastColor {
        rgb: u32,
    },
    Switch {
        key: &'static str,
        label: &'static str,
        on: bool,
    },
    /// Its randomness, drawn afresh by a press.
    Shuffle {
        key: &'static str,
        label: &'static str,
    },
    /// Points (x, y, in 0..1) of the curve of all the colours, then red's, green's and blue's.
    Curves {
        curves: [Vec<(f32, f32)>; 4],
    },
    /// The colours dark, middling and light paint takes.
    Tones {
        colors: [u32; 3],
    },
}

/// A slider: its key, label, least, most and first value.
type Setting = (&'static str, &'static str, f32, f32, f32);

/// A filter built in: its key, label, least, most and first value, how far it reads, what a touch
/// sets on a filter layer of it, its editor, and its code.
struct BuiltIn {
    id: &'static str,
    label: &'static str,
    range: Option<(f32, f32, f32)>,
    /// The sliders of one with several: each its key, label, least, most and first value.
    sliders: &'static [Setting],
    reach: FilterReach,
    touch: Option<FilterTouch>,
    editor: Option<FilterEditor>,
    text: &'static str,
}

const COLOR: &str = crate::message!("Color");
const REPEAT: &str = crate::message!("Repeat");
const SHAPE: &str = crate::message!("Shape");
const BLURS: &str = crate::message!("Blur and sharpen");
const STYLE: &str = crate::message!("Texture and style");
const DISTORT: &str = crate::message!("Distort");

const NEAR: FilterReach = FilterReach::Within(0.0);

macro_rules! filter {
    ($key:literal, $label:expr, $range:expr, $reach:expr, $touch:expr, $editor:expr) => {
        BuiltIn {
            id: concat!("effect.", $key),
            label: $label,
            range: $range,
            sliders: &[],
            reach: $reach,
            touch: $touch,
            editor: $editor,
            text: include_str!(concat!("../../../plugins/infinite-plugins/filters/", $key, ".wgsl")),
        }
    };
}

const fn by(times: f32, plus: f32) -> FilterReach {
    FilterReach::ByValue { value: 0, times, plus }
}

const EVEN: Option<(f32, f32, f32)> = Some((-1.0, 1.0, 0.0));
const HALF: Option<(f32, f32, f32)> = Some((0.0, 1.0, 0.5));
const POINT: Option<FilterTouch> = Some(FilterTouch::Point);
const SEED: Option<FilterTouch> = Some(FilterTouch::Seed);
const ANGLE: Option<FilterTouch> = Some(FilterTouch::Angle);

const fn several(id: &'static str, label: &'static str, sliders: &'static [Setting], text: &'static str) -> BuiltIn {
    BuiltIn { id, label, range: None, sliders, reach: NEAR, touch: None, editor: None, text }
}

static FILTERS: [BuiltIn; 40] = [
    several(
        "effect.light",
        crate::message!("Exposure, Contrast, Gamma"),
        &[
            ("exposure", crate::message!("Exposure"), -1.0, 1.0, 0.0),
            ("contrast", crate::message!("Contrast"), -1.0, 1.0, 0.0),
            ("gamma", crate::message!("Gamma"), -1.0, 1.0, 0.0),
        ],
        include_str!("effect_filters/light.wgsl"),
    ),
    several(
        "effect.warmth",
        crate::message!("Temperature, Tint, Vibrance"),
        &[
            ("temperature", crate::message!("Temperature"), -1.0, 1.0, 0.0),
            ("tint", crate::message!("Tint"), -1.0, 1.0, 0.0),
            ("vibrance", crate::message!("Vibrance"), -1.0, 1.0, 0.0),
        ],
        include_str!("effect_filters/warmth.wgsl"),
    ),
    several(
        "effect.mono",
        crate::message!("Black & White, Sepia"),
        &[("tone", crate::message!("Lightness"), -1.0, 1.0, 0.0), ("sepia", crate::message!("Sepia"), 0.0, 1.0, 0.0)],
        include_str!("effect_filters/mono.wgsl"),
    ),
    filter!("brightness", crate::message!("Brightness"), EVEN, NEAR, None, None),
    filter!("contrast", crate::message!("Contrast"), EVEN, NEAR, None, None),
    filter!("exposure", crate::message!("Exposure"), EVEN, NEAR, None, None),
    filter!("gamma", crate::message!("Gamma"), EVEN, NEAR, None, None),
    filter!("curves", crate::message!("Curves"), None, NEAR, None, Some(FilterEditor::Curves)),
    filter!("saturation", crate::message!("Saturation"), EVEN, NEAR, None, None),
    filter!("vibrance", crate::message!("Vibrance"), EVEN, NEAR, None, None),
    filter!("hue", crate::message!("Hue"), EVEN, NEAR, None, None),
    filter!("temperature", crate::message!("Temperature"), EVEN, NEAR, None, None),
    filter!("tint", crate::message!("Tint"), EVEN, NEAR, None, None),
    filter!("gradient_map", crate::message!("Gradient Map"), None, NEAR, None, Some(FilterEditor::Gradient)),
    filter!("black_white", crate::message!("Black & White"), EVEN, NEAR, None, None),
    filter!("sepia", crate::message!("Sepia"), HALF, NEAR, None, None),
    filter!("invert", crate::message!("Invert"), Some((0.0, 1.0, 1.0)), NEAR, None, None),
    filter!("smooth", crate::message!("Smooth"), HALF, by(3.0, 2.0), None, None),
    filter!("direction", crate::message!("Motion Blur"), HALF, by(64.0, 1.0), ANGLE, None),
    filter!("zoom", crate::message!("Zoom Blur"), HALF, FilterReach::Whole, POINT, None),
    filter!("spin", crate::message!("Spin Blur"), HALF, FilterReach::Whole, POINT, None),
    filter!("bokeh", crate::message!("Bokeh"), HALF, by(46.0, 3.0), None, None),
    filter!("sharpen", crate::message!("Sharpen"), HALF, FilterReach::Within(2.0), None, None),
    filter!("glow", crate::message!("Bloom"), HALF, NEAR, None, None),
    filter!("grain", crate::message!("Grain"), HALF, NEAR, SEED, None),
    filter!("halftone", crate::message!("Halftone"), HALF, NEAR, None, None),
    filter!("manga", crate::message!("Manga"), HALF, FilterReach::Within(1.0), None, None),
    filter!("pixelate", crate::message!("Pixelate"), HALF, by(100.0, 1.0), None, None),
    filter!("hexagons", crate::message!("Hexagons"), HALF, by(100.0, 2.0), None, None),
    filter!("stained_glass", crate::message!("Stained Glass"), HALF, FilterReach::Whole, None, None),
    filter!("stamp", crate::message!("Stamp"), HALF, NEAR, None, None),
    filter!("edges", crate::message!("Edges"), HALF, FilterReach::Within(1.0), None, None),
    filter!("emboss", crate::message!("Emboss"), HALF, FilterReach::Within(2.0), None, None),
    filter!("lens_flare", crate::message!("Lens Flare"), HALF, NEAR, POINT, None),
    filter!("dilate", crate::message!("Dilate"), HALF, by(8.0, 9.0), None, None),
    filter!("erode", crate::message!("Erode"), HALF, by(8.0, 9.0), None, None),
    filter!("scatter", crate::message!("Scatter"), HALF, by(100.0, 1.0), SEED, None),
    filter!("stereo", crate::message!("Stereo"), Some((0.0, 1.0, 0.1)), by(256.0, 1.0), None, None),
    filter!("fisheye", crate::message!("Fisheye"), HALF_EVEN, FilterReach::Whole, POINT, None),
    filter!("kaleidoscope", crate::message!("Kaleidoscope"), HALF, FilterReach::Whole, POINT, None),
];

const HALF_EVEN: Option<(f32, f32, f32)> = Some((-1.0, 1.0, 0.5));

/// The canvas's own effects, first of those listed.
const OWN: [(OwnEffect, &str); 10] = [
    (OwnEffect::DropShadow, crate::message!("Drop Shadow")),
    (OwnEffect::InnerShadow, crate::message!("Inner Shadow")),
    (OwnEffect::OuterGlow, crate::message!("Outer Glow")),
    (OwnEffect::InnerGlow, crate::message!("Inner Glow")),
    (OwnEffect::Outline, crate::message!("Outline")),
    (OwnEffect::ColorFill, crate::message!("Color Fill")),
    (OwnEffect::GradientFill, crate::message!("Gradient Fill")),
    (OwnEffect::Blur, crate::message!("Blur")),
    (OwnEffect::Array, crate::message!("Array")),
    (OwnEffect::Warp, crate::message!("Mesh Warp")),
];

/// What the Adjustments menu offers, a heading's together, in the order they are listed there: one of
/// each kind, those alike as one. The rest still draw where an artwork has them.
static LISTED: [(&str, &str, &str); 37] = [
    (kinds::HSB, crate::message!("Hue, Saturation, Brightness"), COLOR),
    ("effect.light", crate::message!("Exposure, Contrast, Gamma"), COLOR),
    ("effect.warmth", crate::message!("Temperature, Tint, Vibrance"), COLOR),
    (kinds::BALANCE, crate::message!("Color Balance"), COLOR),
    (kinds::CURVES, crate::message!("Curves"), COLOR),
    (kinds::GRADIENT, crate::message!("Gradient Map"), COLOR),
    ("effect.mono", crate::message!("Black & White, Sepia"), COLOR),
    ("effect.invert", crate::message!("Invert"), COLOR),
    ("effect.drop_shadow", crate::message!("Shadow"), SHAPE),
    ("effect.outer_glow", crate::message!("Glow"), SHAPE),
    ("effect.outline", crate::message!("Outline"), SHAPE),
    ("effect.color_fill", crate::message!("Color Fill"), SHAPE),
    (gradient_fill::EFFECT, crate::message!("Gradient Fill"), SHAPE),
    (array::EFFECT, crate::message!("Array"), REPEAT),
    (kinds::GAUSSIAN, crate::message!("Gaussian Blur"), BLURS),
    (kinds::MOTION, crate::message!("Motion Blur"), BLURS),
    (kinds::PERSPECTIVE, crate::message!("Perspective Blur"), BLURS),
    ("effect.spin", crate::message!("Spin Blur"), BLURS),
    ("effect.bokeh", crate::message!("Bokeh"), BLURS),
    ("effect.smooth", crate::message!("Smooth"), BLURS),
    (kinds::SHARPEN, crate::message!("Sharpen"), BLURS),
    (kinds::NOISE, crate::message!("Noise"), STYLE),
    (kinds::BLOOM, crate::message!("Bloom"), STYLE),
    (kinds::GLITCH, crate::message!("Glitch"), STYLE),
    (kinds::HALFTONE, crate::message!("Halftone"), STYLE),
    (kinds::CHROMATIC, crate::message!("Chromatic Aberration"), STYLE),
    ("effect.pixelate", crate::message!("Mosaic"), STYLE),
    ("effect.manga", crate::message!("Manga"), STYLE),
    ("effect.stamp", crate::message!("Stamp"), STYLE),
    ("effect.edges", crate::message!("Edges"), STYLE),
    ("effect.emboss", crate::message!("Emboss"), STYLE),
    ("effect.lens_flare", crate::message!("Lens Flare"), STYLE),
    (mesh_warp::EFFECT, crate::message!("Mesh Warp"), DISTORT),
    ("effect.dilate", crate::message!("Grow, Shrink"), DISTORT),
    ("effect.scatter", crate::message!("Scatter"), DISTORT),
    ("effect.fisheye", crate::message!("Fisheye"), DISTORT),
    ("effect.kaleidoscope", crate::message!("Kaleidoscope"), DISTORT),
];

/// Effects alike offered as one, the first's, and what each is called where one is chosen: they keep the
/// same values.
struct Alike {
    kinds: &'static [&'static str],
    names: &'static [&'static str],
}

static ALIKE: [Alike; 4] = [
    Alike {
        kinds: &["effect.drop_shadow", "effect.inner_shadow"],
        names: &[crate::message!("Drop"), crate::message!("Inner")],
    },
    Alike {
        kinds: &["effect.outer_glow", "effect.inner_glow"],
        names: &[crate::message!("Outer"), crate::message!("Inner")],
    },
    Alike {
        kinds: &["effect.pixelate", "effect.hexagons", "effect.stained_glass"],
        names: &[crate::message!("Squares"), crate::message!("Hexagons"), crate::message!("Glass")],
    },
    Alike { kinds: &["effect.dilate", "effect.erode"], names: &[crate::message!("Grow"), crate::message!("Shrink")] },
];

/// Those `kind` is one of, and which.
fn alike(kind: &str) -> Option<(&'static Alike, usize)> {
    ALIKE.iter().find_map(|a| a.kinds.iter().position(|k| *k == kind).map(|at| (a, at)))
}

/// What the Adjustments menu offers, a heading's together, in the order they are listed.
pub fn effect_kinds() -> Vec<EffectKind> {
    LISTED.iter().map(|&(id, label, group)| EffectKind { id, label, group }).collect()
}

/// What effect `kind` is called.
fn label_of(kind: &str) -> Option<&'static str> {
    let first = alike(kind).and_then(|(a, _)| a.kinds.first().copied()).unwrap_or(kind);
    let listed = LISTED.iter().find(|(id, ..)| *id == first).map(|(_, label, _)| *label);
    let own = || OWN.iter().find(|(own, _)| own.name() == kind).map(|(_, label)| *label);
    listed.or_else(own).or_else(|| built_in(kind).map(|b| b.label))
}

/// Its sliders: its one value, or its several.
fn settings(b: &BuiltIn) -> Vec<Setting> {
    let one = b.range.map(|(least, most, starts)| ("value", b.label, least, most, starts));
    one.into_iter().chain(b.sliders.iter().copied()).collect()
}

fn plugin_sliders(b: &BuiltIn) -> Vec<PluginControl> {
    let slider = |(key, label, least, most, starts): Setting| PluginSlider {
        key: format!("{}.{key}", b.id),
        label: label.to_owned(),
        least,
        most,
        step: 0.01,
        value: starts,
        starts,
        shown_times: 100.0,
        unit: "%".to_owned(),
        at_least: None,
        names: Vec::new(),
        live: true,
        lifts: false,
        resets_to: None,
    };
    settings(b).into_iter().map(|s| PluginControl::Slider { control: slider(s) }).collect()
}

/// The built-in filters as the canvas is given them, by the names layers keep them under.
pub(crate) fn defs() -> &'static HashMap<String, LayerFilterDef> {
    static DEFS: OnceLock<HashMap<String, LayerFilterDef>> = OnceLock::new();
    DEFS.get_or_init(|| {
        let def = |b: &BuiltIn| LayerFilterDef {
            plugin: String::new(),
            label: b.label.to_owned(),
            values: plugin_sliders(b),
            reach: b.reach,
            touch: b.touch,
            editor: b.editor,
            text: Arc::from(b.text),
            store: None,
        };
        FILTERS.iter().map(|b| (b.id.to_owned(), def(b))).collect()
    })
}

fn built_in(kind: &str) -> Option<&'static BuiltIn> {
    FILTERS.iter().find(|b| b.id == kind)
}

fn color_values(rgb: u32) -> [(String, f32); 3] {
    let of = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    [("red".to_owned(), of(16)), ("green".to_owned(), of(8)), ("blue".to_owned(), of(0))]
}

/// Effect `kind` as it is first added to a layer of a canvas `width` × `height`, in colour `rgb`
/// where it has one to choose; and how much of it shows.
fn starting(kind: &str, rgb: u32, width: u32, height: u32) -> Option<(LayerFilter, f32)> {
    if kind == array::EFFECT {
        let mut filter = LayerFilter::new(kind, []);
        let step = Vec2::new(width as f32 / 6.0, 0.0);
        let array = Array { step, ..Array::plain() };
        array.keep(Vec2::new(width as f32 / 2.0, height as f32 / 2.0), &mut filter);
        return Some((filter, 1.0));
    }
    if kind == mesh_warp::EFFECT {
        let whole = Vec2::new(width as f32, height as f32);
        return Some((MeshWarp::over_box(Vec2::ZERO, whole, 3, 3).filter(), 1.0));
    }
    if effect_adjustment(kind).is_some() {
        return Some((adjusted_at_first(kind), 1.0));
    }
    if kind == gradient_fill::EFFECT {
        let mut filter = LayerFilter::new(kind, []);
        let stop = |position, colour: [f32; 3]| gradient_fill::Stop { position, colour, opacity: 1.0 };
        let [(_, r), (_, g), (_, b)] = color_values(rgb);
        let gradient = Gradient {
            kind: gradient_fill::Kind::Linear,
            from: Vec2::new(0.0, height as f32 * 0.1),
            to: Vec2::new(0.0, height as f32 * 0.9),
            stops: vec![stop(0.0, [r, g, b]), stop(1.0, [1.0; 3])],
            ends: gradient_fill::Ends::Hold,
            reversed: false,
            vivid: true,
            opacity: 1.0,
        };
        gradient.keep(false, &mut filter);
        return Some((filter, 1.0));
    }
    if let Some(own) = OwnEffect::named(kind) {
        // sizes that look the same whatever the canvas's
        let unit = (width.max(height) as f32 / 2048.0).clamp(0.25, 4.0);
        let round = |v: f32| (v * unit).round().max(1.0);
        let (color, opacity, sizes): (u32, f32, Vec<(&str, f32)>) = match own {
            OwnEffect::DropShadow => (0, 0.6, vec![("distance", round(18.0)), ("angle", 45.0), ("size", round(20.0))]),
            OwnEffect::InnerShadow => (0, 0.6, vec![("distance", round(10.0)), ("angle", 45.0), ("size", round(16.0))]),
            OwnEffect::OuterGlow => (0xFF_F0_B0, 1.0, vec![("size", round(48.0))]),
            OwnEffect::InnerGlow => (0xFF_F0_B0, 1.0, vec![("size", round(32.0))]),
            OwnEffect::Outline => {
                let more = [("away", 0.0), ("count", 1.0), ("distance", round(8.0)), ("each", 1.0), ("fade", 0.0)];
                (rgb, 1.0, [("size", round(8.0)), ("inside", 0.0)].into_iter().chain(more).collect())
            }
            OwnEffect::ColorFill | OwnEffect::GradientFill => (rgb, 1.0, Vec::new()),
            OwnEffect::Blur | OwnEffect::Array | OwnEffect::Warp => (0, 1.0, vec![("size", round(12.0))]),
        };
        let sizes = sizes.into_iter().map(|(k, v)| (k.to_owned(), v));
        let colored = (own != OwnEffect::Blur).then(|| color_values(color)).into_iter().flatten();
        return Some((LayerFilter::new(kind, colored.chain(sizes)), opacity));
    }
    let def = defs().get(kind)?;
    let mut filter = LayerFilter::new(kind, def.starting(width, height));
    for (key, numbers) in def.editor.map(FilterEditor::starting).unwrap_or_default() {
        filter.set_table(&key, &numbers);
    }
    Some((filter, 1.0))
}

fn own_controls(own: OwnEffect, filter: &LayerFilter, width: u32, height: u32) -> Vec<EffectControl> {
    let value = |key: &str| filter.value(key).unwrap_or(0.0);
    let slider = |key, label, least, most, starts, unit| EffectControl::Slider {
        key,
        label,
        least,
        most,
        starts,
        value: value(key),
        times: 1.0,
        unit,
    };
    let byte = |key: &str| (value(key).clamp(0.0, 1.0) * 255.0).round() as u32;
    let color = EffectControl::Color { rgb: byte("red") << 16 | byte("green") << 8 | byte("blue") };
    let size = |label, least| slider("size", label, least, 200.0, 20.0, " px");
    match own {
        OwnEffect::DropShadow | OwnEffect::InnerShadow => vec![
            color,
            slider("distance", crate::message!("Distance"), 0.0, 300.0, 18.0, " px"),
            slider("angle", crate::message!("Angle"), 0.0, 360.0, 45.0, "\u{b0}"),
            size(crate::message!("Softness"), 0.0),
        ],
        OwnEffect::OuterGlow | OwnEffect::InnerGlow => vec![color, size(crate::message!("Size"), 1.0)],
        OwnEffect::Outline => outline_controls(filter, color),
        OwnEffect::ColorFill => vec![color],
        OwnEffect::GradientFill => vec![EffectControl::OnCanvas],
        OwnEffect::Blur => vec![size(crate::message!("Amount"), 0.0)],
        OwnEffect::Array => array_controls(filter, width, height),
        OwnEffect::Warp => vec![
            EffectControl::OnCanvas,
            EffectControl::Switch { key: "smooth", label: crate::message!("Smooth bends"), on: value("smooth") >= 0.5 },
        ],
    }
}

fn outline_controls(filter: &LayerFilter, color: EffectControl) -> Vec<EffectControl> {
    let value = |key: &str, none: f32| filter.value(key).unwrap_or(none);
    let slider = |key, label, (least, most, starts): (f32, f32, f32), times, unit| EffectControl::Slider {
        key,
        label,
        least,
        most,
        starts,
        value: value(key, starts),
        times,
        unit,
    };
    let count = value("count", 1.0).round();
    let mut out = vec![
        color,
        slider("size", crate::message!("Width"), (1.0, 100.0, 8.0), 1.0, " px"),
        slider("away", crate::message!("Offset"), (0.0, 200.0, 0.0), 1.0, " px"),
        slider("count", crate::message!("Outlines"), (1.0, procraft_gpu::MOST_OUTLINES, 1.0), 1.0, ""),
    ];
    if count > 1.0 {
        out.push(slider("distance", crate::message!("Distance"), (0.0, 200.0, 8.0), 1.0, " px"));
        out.push(slider("each", crate::message!("Thinner, Thicker"), (0.5, 1.5, 1.0), 100.0, "%"));
        out.push(slider("fade", crate::message!("Fade"), (0.0, 1.0, 0.0), 100.0, "%"));
        let byte = |[last, first]: [&str; 2]| (value(last, value(first, 0.0)).clamp(0.0, 1.0) * 255.0).round() as u32;
        let rgb = LAST_COLOR.into_iter().fold(0, |rgb, keys| rgb << 8 | byte(keys));
        out.push(EffectControl::LastColor { rgb });
    }
    out.push(EffectControl::Switch {
        key: "inside",
        label: crate::message!("Inside"),
        on: value("inside", 0.0) >= 0.5,
    });
    out
}

/// The keys of the last outline's colour, each with the first's, which it is until it is set.
const LAST_COLOR: [[&str; 2]; 3] = [["last_red", "red"], ["last_green", "green"], ["last_blue", "blue"]];

fn array_controls(filter: &LayerFilter, width: u32, height: u32) -> Vec<EffectControl> {
    use procraft_engine::array::Kind;
    let Some((a, _)) = Array::kept(filter) else { return Vec::new() };
    let slider = |key, label, (least, most, starts): (f32, f32, f32), value, times, unit| EffectControl::Slider {
        key,
        label,
        least,
        most,
        starts,
        value,
        times,
        unit,
    };
    let mut out = vec![EffectControl::OnCanvas];
    if a.kind == Kind::Grid {
        out.push(slider("columns", crate::message!("Columns"), (1.0, 20.0, 3.0), a.columns as f32, 1.0, ""));
        out.push(slider("rows", crate::message!("Rows"), (1.0, 20.0, 3.0), a.rows as f32, 1.0, ""));
    } else {
        out.push(slider("count", crate::message!("Copies"), (2.0, 100.0, 5.0), a.count as f32, 1.0, ""));
    }
    let (w, h) = (width as f32, height as f32);
    match a.kind {
        Kind::Line | Kind::Grid | Kind::Step => {
            out.push(slider("step_x", crate::message!("Across"), (-w, w, 0.0), a.step.x, 1.0, " px"));
            out.push(slider("step_y", crate::message!("Down"), (-h, h, 0.0), a.step.y, 1.0, " px"));
        }
        Kind::Scatter => {
            out.push(slider("spread_x", crate::message!("Across"), (0.0, w, w * 0.4), a.spread.x, 1.0, " px"));
            out.push(slider("spread_y", crate::message!("Down"), (0.0, h, h * 0.4), a.spread.y, 1.0, " px"));
            out.push(slider("unalike", crate::message!("Variety"), (0.0, 1.0, 0.5), a.unalike, 100.0, "%"));
            out.push(EffectControl::Shuffle { key: "seed", label: crate::message!("Shuffle") });
        }
        Kind::Curve => {
            let label = crate::message!("Follow the curve");
            out.push(EffectControl::Switch { key: "turns", label, on: a.turns });
        }
        Kind::Radial => {
            let range = if a.sweep < 0.0 { (-1.0, 0.0, -1.0) } else { (0.0, 1.0, 1.0) };
            out.push(slider("sweep", crate::message!("Sweep"), range, a.sweep, 360.0, "\u{b0}"));
            out.push(EffectControl::Switch { key: "turns", label: crate::message!("Turn the copies"), on: a.turns });
        }
    }
    if a.kind == Kind::Step {
        let half = std::f32::consts::PI;
        let degrees = 180.0 / half;
        out.push(slider("turn", crate::message!("Turn each"), (-half, half, 0.0), a.turn, degrees, "\u{b0}"));
        out.push(slider("each", crate::message!("Size each"), (0.5, 1.5, 1.0), a.size, 100.0, "%"));
    }
    out.push(slider("fade", crate::message!("Fade"), (0.0, 1.0, 0.0), a.fade, 100.0, "%"));
    out
}

fn filter_controls(b: &BuiltIn, filter: &LayerFilter, width: u32, height: u32) -> Vec<EffectControl> {
    let mut out = Vec::new();
    for (key, label, least, most, starts) in settings(b) {
        let value = filter.value(key).unwrap_or(starts);
        let label = if key == "value" { crate::message!("Amount") } else { label };
        out.push(EffectControl::Slider { key, label, least, most, starts, value, times: 100.0, unit: "%" });
    }
    let value = |key: &str| filter.value(key).unwrap_or(0.0);
    match b.touch {
        Some(FilterTouch::Point) => {
            for (key, label, most) in [
                ("touch_x", crate::message!("Center across"), width as f32),
                ("touch_y", crate::message!("Center down"), height as f32),
            ] {
                let (starts, times) = (most / 2.0, 100.0 / most.max(1.0));
                let value = value(key);
                out.push(EffectControl::Slider { key, label, least: 0.0, most, starts, value, times, unit: "%" });
            }
        }
        Some(FilterTouch::Angle) => out.push(EffectControl::Slider {
            key: "touch_angle",
            label: crate::message!("Angle"),
            least: 0.0,
            most: std::f32::consts::PI,
            starts: 0.0,
            value: value("touch_angle"),
            times: 180.0 / std::f32::consts::PI,
            unit: "\u{b0}",
        }),
        Some(FilterTouch::Seed) => {
            out.push(EffectControl::Shuffle { key: "touch_seed", label: crate::message!("Shuffle") });
        }
        None => {}
    }
    match b.editor {
        Some(FilterEditor::Curves) => {
            let curves = curves_of(filter);
            out.push(EffectControl::Curves { curves });
        }
        Some(FilterEditor::Gradient) => {
            let stops = filter.table("gradient").unwrap_or_default().as_chunks::<4>().0;
            let colors = std::array::from_fn(|n| {
                let [_, r, g, b] = stops.get(n).copied().unwrap_or_default();
                let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
                byte(r) << 16 | byte(g) << 8 | byte(b)
            });
            out.push(EffectControl::Tones { colors });
        }
        None => {}
    }
    out
}

/// The curves `filter` keeps, straight where it keeps none.
fn curves_of(filter: &LayerFilter) -> [Vec<(f32, f32)>; 4] {
    std::array::from_fn(|n| {
        let numbers = filter.table(&format!("curves.{n}")).unwrap_or_default();
        let points: Vec<(f32, f32)> = numbers.as_chunks::<2>().0.iter().map(|&[x, y]| (x, y)).collect();
        if points.len() < 2 { vec![(0.0, 0.0), (1.0, 1.0)] } else { points }
    })
}

/// An adjustment's effect as it starts, changing nothing: what its panel's sliders start at.
fn adjusted_at_first(kind: &str) -> LayerFilter {
    let half = |keys: &[&'static str]| keys.iter().map(|k| ((*k).to_owned(), 0.5)).collect::<Vec<_>>();
    match kind {
        kinds::HSB => LayerFilter::new(kind, half(&["hue", "saturation", "brightness"])),
        kinds::BALANCE => LayerFilter::new(kind, half(&BALANCE_KEYS)),
        kinds::CURVES => {
            let mut filter = LayerFilter::new(kind, []);
            (0..4).for_each(|n| _ = filter.set_table(&format!("curves.{n}"), &[0.0, 0.0, 1.0, 1.0]));
            filter
        }
        kinds::GLITCH => {
            let mut filter = LayerFilter::new(kind, [("amount".to_owned(), 0.0)]);
            glitch_as(&mut filter, 0);
            filter
        }
        _ => LayerFilter::new(kind, [("amount".to_owned(), 0.0)]),
    }
}

/// A glitch turned into its kind `at`, that kind's own values as they start.
fn glitch_as(filter: &mut LayerFilter, at: usize) {
    let starts = [[1.0, 0.09, 0.0, 1.0], [0.2, 0.3, 0.0, 1.0], [0.8, 0.19, 0.0, 1.0], [0.98, -0.5, 0.85, 0.5]];
    filter.set("kind", at as f32);
    for (key, v) in ["v0", "v1", "v2", "zoom"].into_iter().zip(starts.get(at).copied().unwrap_or_default()) {
        filter.set(key, v);
    }
}

/// The kinds an adjustment has, as its panel calls them.
fn adjusted_kinds(kind: &str) -> &'static [&'static str] {
    match kind {
        kinds::PERSPECTIVE => &[crate::message!("Positional"), crate::message!("Directional")],
        kinds::NOISE => &[crate::message!("Clouds"), crate::message!("Billows"), crate::message!("Ridges")],
        kinds::GLITCH => &[
            crate::message!("Artifact"),
            crate::message!("Wave"),
            crate::message!("Signal"),
            crate::message!("Diverge"),
        ],
        kinds::HALFTONE => {
            &[crate::message!("Full Color"), crate::message!("Screen Print"), crate::message!("Newspaper")]
        }
        kinds::CHROMATIC => &[crate::message!("Perspective"), crate::message!("Displace")],
        _ => &[],
    }
}

/// The settings of an adjustment's effect that are listed under its layer; its panel has them all.
fn adjusted_controls(kind: &str, filter: &LayerFilter) -> Vec<EffectControl> {
    let slider = |key, label, starts: f32| {
        let value = filter.value(key).unwrap_or(starts);
        EffectControl::Slider { key, label, least: 0.0, most: 1.0, starts, value, times: 100.0, unit: "%" }
    };
    let amount = || slider("amount", crate::message!("Amount"), 0.0);
    let mut out = Vec::new();
    let names = adjusted_kinds(kind);
    if !names.is_empty() {
        let at = filter.value("kind").unwrap_or(0.0).max(0.0) as usize;
        out.push(EffectControl::Choice { names, at });
    }
    match kind {
        kinds::HSB => out.extend([
            slider("hue", crate::message!("Hue"), 0.5),
            slider("saturation", crate::message!("Saturation"), 0.5),
            slider("brightness", crate::message!("Brightness"), 0.5),
        ]),
        kinds::BALANCE => {}
        kinds::CURVES => out.push(EffectControl::Curves { curves: curves_of(filter) }),
        kinds::MOTION => {
            let half = std::f32::consts::PI;
            // (either end of its line is the same blur)
            let value = filter.value("angle").unwrap_or(0.0).rem_euclid(half);
            let label = crate::message!("Angle");
            let times = 180.0 / half;
            let (least, unit) = (0.0, "\u{b0}");
            out.push(amount());
            out.push(EffectControl::Slider { key: "angle", label, least, most: half, starts: 0.0, value, times, unit });
        }
        kinds::NOISE => out.extend([
            amount(),
            slider("scale", crate::message!("Scale"), 0.0),
            slider("octaves", crate::message!("Octaves"), 0.0),
            slider("turbulence", crate::message!("Turbulence"), 0.7),
        ]),
        kinds::BLOOM => out.extend([
            amount(),
            slider("transition", crate::message!("Transition"), 1.0),
            slider("spread", crate::message!("Size"), 0.3),
            slider("burn", crate::message!("Burn"), 0.35),
        ]),
        _ => out.push(amount()),
    }
    out.push(EffectControl::InPanel);
    out
}

fn info(e: &LayerEffect, width: u32, height: u32) -> EffectInfo {
    let kind = &e.filter.filter;
    let mut controls = if effect_adjustment(kind).is_some() {
        adjusted_controls(kind, &e.filter)
    } else if let Some(own) = OwnEffect::named(kind) {
        own_controls(own, &e.filter, width, height)
    } else {
        built_in(kind).map(|b| filter_controls(b, &e.filter, width, height)).unwrap_or_default()
    };
    if let Some((alike, at)) = alike(kind) {
        controls.insert(0, EffectControl::Choice { names: alike.names, at });
    }
    // (one a later version adds: kept, and shown by its name)
    let label =
        label_of(kind).map_or_else(|| kind.rsplit('.').next().unwrap_or(kind).replace('_', " "), ToOwned::to_owned);
    let clip = clip_way(e);
    EffectInfo { id: e.id, kind: kind.clone(), label, on: e.on, opacity: e.opacity, controls, clip }
}

impl State {
    /// Layer `id`'s effects, and its mask with them, made part of its pixels, as an undo step; false
    /// where it has none that could show. They go off it.
    pub(crate) fn bake_effects(&mut self, id: LayerId) -> bool {
        self.bake_some(id, None)
    }

    /// [`State::bake_effects`], of effect `only` alone if one is named: the others stay as they are.
    fn bake_some(&mut self, id: LayerId, only: Option<u32>) -> bool {
        let step = if only.is_some() { APPLY } else { FLATTEN };
        let Some(layer) = self.doc.layer(id).filter(|l| !l.effects.is_empty()) else { return false };
        let one = |e: &&LayerEffect| only.is_none_or(|id| id == e.id);
        let shows = layer.effects.iter().filter(one).any(LayerEffect::shows);
        let left: Vec<LayerEffect> = layer.effects.iter().filter(|e| !one(e)).cloned().collect();
        self.give_layer_filters();
        let before = self.doc.clone();
        if shows {
            if let Some(canvas) = self.canvas.as_mut() {
                canvas.name_next_step(step);
                canvas.bake_layer_effects(id, only, before);
            }
            // its mask went into it (one hidden did nothing, and goes on doing so)
            if let Some(mask) = self.doc.mask_of(id).filter(|m| self.doc.layer(*m).is_some_and(|m| m.visible)) {
                let current = self.doc.current();
                self.doc.delete_layer(mask);
                self.doc.set_current(if current == mask { id } else { current });
            }
            self.doc.rasterize(id);
        } else if let Some(canvas) = self.canvas.as_mut() {
            canvas.name_next_step(step);
            canvas.record_document(before);
        }
        self.doc.set_effects(id, left);
        self.revision += 1;
        true
    }

    /// The effects of each of `ids` made part of its pixels, the history marked before the first, for
    /// what is done next to be joined with them ([`procraft_gpu::Canvas::collapse_steps`]); whether
    /// any had some.
    pub(crate) fn bake_before_merge(&mut self, ids: &[LayerId]) -> bool {
        let with: Vec<LayerId> =
            ids.iter().copied().filter(|&id| self.doc.layer(id).is_some_and(|l| !l.effects.is_empty())).collect();
        if with.is_empty() {
            return false;
        }
        if let Some(canvas) = self.canvas.as_mut() {
            canvas.mark_steps();
        }
        for id in with {
            self.bake_effects(id);
        }
        true
    }
}

fn array_filter(array: &Array, middle: Vec2) -> LayerFilter {
    let mut filter = LayerFilter::new(array::EFFECT, []);
    array.keep(middle, &mut filter);
    filter
}

pub(crate) fn gradient_filter(gradient: &Gradient, inside: bool) -> LayerFilter {
    let mut filter = LayerFilter::new(gradient_fill::EFFECT, []);
    gradient.keep(inside, &mut filter);
    filter
}

/// What a gradient would be laid on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientOn {
    Empty,
    Paint,
    Text,
}

/// The ways effect `kind` can go with what is clipped to its layer: beside it only where it makes something
/// about the paint.
pub fn clip_ways(kind: &str, inside: bool) -> &'static [EffectClip] {
    let about = match OwnEffect::named(kind) {
        Some(OwnEffect::Outline) => !inside,
        Some(own) => !matches!(own, OwnEffect::InnerShadow | OwnEffect::InnerGlow | OwnEffect::ColorFill),
        None => matches!(
            kind,
            kinds::GAUSSIAN
                | kinds::MOTION
                | kinds::PERSPECTIVE
                | kinds::BLOOM
                | kinds::GLITCH
                | kinds::CHROMATIC
                | "effect.dilate"
                | "effect.spin"
                | "effect.bokeh"
                | "effect.scatter"
                | "effect.fisheye"
                | "effect.kaleidoscope"
        ),
    };
    if about {
        &[EffectClip::Under, EffectClip::Aside, EffectClip::Over]
    } else {
        &[EffectClip::Under, EffectClip::Over]
    }
}

impl CanvasSession {
    /// The effects of every layer that has some, each layer's the last its paint goes through first,
    /// as they are listed under it.
    pub fn layer_effects(&self) -> HashMap<u64, Vec<EffectInfo>> {
        let st = self.shared.lock();
        let (w, h) = (st.doc.width(), st.doc.height());
        let with = st.doc.layers().iter().filter(|l| !l.effects.is_empty());
        with.map(|l| (l.id.0, l.effects.iter().rev().map(|e| info(e, w, h)).collect())).collect()
    }

    /// The layers others are clipped to.
    pub fn clip_bases(&self) -> HashSet<u64> {
        let st = self.shared.lock();
        st.doc.layers().iter().filter_map(|l| st.doc.clip_base(l.id)).map(|base| base.0).collect()
    }

    /// Whether layer `layer` can have effects: one of paint or text, not locked.
    pub fn takes_effects(&self, layer: u64) -> bool {
        let st = self.shared.lock();
        st.doc.takes_effects(LayerId(layer)) && !st.doc.is_locked(LayerId(layer))
    }

    /// Adds effect `kind` to layer `layer`, over those it has, in colour `rgb` where it has one to
    /// choose; its id on that layer. None where the layer takes no more, or there is no such effect.
    pub fn add_layer_effect(&self, layer: u64, kind: &str, rgb: u32) -> Option<u32> {
        let id = LayerId(layer);
        if !self.takes_effects(layer) {
            return None;
        }
        let new = self.change(ADD, |d| {
            let (filter, opacity) = starting(kind, rgb, d.width(), d.height())?;
            let new = d.add_effect(id, filter)?;
            d.effect_mut(id, new)?.opacity = opacity;
            Some(new)
        });
        // its filter made now, so whatever draws the canvas next shows it
        self.shared.lock().give_layer_filters();
        new
    }

    /// Takes effect `effect` off layer `layer`.
    pub fn remove_layer_effect(&self, layer: u64, effect: u32) -> bool {
        self.takes_effects(layer)
            && self.change(DELETE, |d| d.remove_effect(LayerId(layer), effect).then_some(())).is_some()
    }

    /// Moves effect `effect` of layer `layer` to place `to` in its list, 0 the topmost.
    pub fn move_layer_effect(&self, layer: u64, effect: u32, to: usize) -> bool {
        let id = LayerId(layer);
        self.takes_effects(layer)
            && self
                .change(MOVE, |d| {
                    let last = d.layer(id)?.effects.len().checked_sub(1)?;
                    d.move_effect(id, effect, last.saturating_sub(to)).then_some(())
                })
                .is_some()
    }

    /// Shows or hides effect `effect` of layer `layer`.
    pub fn set_layer_effect_on(&self, layer: u64, effect: u32, on: bool) -> bool {
        self.takes_effects(layer)
            && self
                .change(SHOW, |d| {
                    let e = d.effect_mut(LayerId(layer), effect).filter(|e| e.on != on)?;
                    e.on = on;
                    Some(())
                })
                .is_some()
    }

    /// Effect `effect` of layer `layer` changed by `set`, shown at once; an undo step when `done`.
    fn set_effect(&self, layer: u64, effect: u32, done: bool, set: impl FnOnce(&mut LayerEffect) -> bool) -> bool {
        let id = LayerId(layer);
        self.takes_effects(layer)
            && self.change_live_of(SETTINGS, done, Some(id), |d| d.effect_mut(id, effect).is_some_and(set))
    }

    /// How much of effect `effect` shows, 0..1.
    pub fn set_layer_effect_opacity(&self, layer: u64, effect: u32, opacity: f32, done: bool) -> bool {
        self.set_effect(layer, effect, done, |e| {
            e.opacity = if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { e.opacity };
            true
        })
    }

    /// Setting `key` of effect `effect` set to `value`.
    pub fn set_layer_effect_value(&self, layer: u64, effect: u32, key: &str, value: f32, done: bool) -> bool {
        self.set_effect(layer, effect, done, |e| e.filter.set(key, value))
    }

    /// The randomness of effect `effect` drawn afresh.
    pub fn shuffle_layer_effect(&self, layer: u64, effect: u32, key: &str) -> bool {
        self.set_effect(layer, effect, true, |e| {
            // (a step prime to how many there are: every one comes before one comes again)
            let next = (e.filter.value(key).unwrap_or(0.0) + 389.0) % 1024.0;
            e.filter.set(key, next)
        })
    }

    /// Effect `effect`'s colour, 0xRRGGBB.
    pub fn set_layer_effect_color(&self, layer: u64, effect: u32, rgb: u32, done: bool) -> bool {
        self.set_effect(layer, effect, done, |e| color_values(rgb).iter().all(|(k, v)| e.filter.set(k, *v)))
    }

    /// The colour the last of effect `effect`'s outlines ends in, 0xRRGGBB.
    pub fn set_layer_effect_last_color(&self, layer: u64, effect: u32, rgb: u32, done: bool) -> bool {
        self.set_effect(layer, effect, done, |e| {
            LAST_COLOR.iter().zip(color_values(rgb)).all(|([key, _], (_, v))| e.filter.set(key, v))
        })
    }

    /// Curve `channel` (0 all the colours, then red, green, blue) of effect `effect`.
    pub fn set_layer_effect_curve(
        &self,
        layer: u64,
        effect: u32,
        channel: usize,
        points: &[(f32, f32)],
        done: bool,
    ) -> bool {
        let numbers: Vec<f32> = points.iter().flat_map(|&(x, y)| [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)]).collect();
        channel < 4
            && self.set_effect(layer, effect, done, |e| e.filter.set_table(&format!("curves.{channel}"), &numbers))
    }

    /// The colours dark, middling and light paint takes from effect `effect`.
    pub fn set_layer_effect_tones(&self, layer: u64, effect: u32, colors: [u32; 3], done: bool) -> bool {
        let numbers: Vec<f32> = [0.0, 0.5, 1.0]
            .into_iter()
            .zip(colors)
            .flat_map(|(at, rgb)| {
                let [(_, r), (_, g), (_, b)] = color_values(rgb);
                [at, r, g, b]
            })
            .collect();
        self.set_effect(layer, effect, done, |e| e.filter.set_table("gradient", &numbers))
    }

    /// Effect `effect` as it is when it is first added, but for its colour.
    pub fn reset_layer_effect(&self, layer: u64, effect: u32) -> bool {
        let (w, h) = {
            let st = self.shared.lock();
            (st.doc.width(), st.doc.height())
        };
        self.set_effect(layer, effect, true, |e| {
            let Some((mut filter, opacity)) = starting(&e.filter.filter, 0, w, h) else { return false };
            if let Some(stops) = e.filter.table("gradient").filter(|_| e.filter.filter == kinds::GRADIENT) {
                filter.set_table("gradient", stops);
            }
            for key in ["red", "green", "blue"] {
                if let Some(v) = e.filter.value(key) {
                    filter.set(key, v);
                }
            }
            (e.filter, e.opacity) = (filter, opacity);
            true
        })
    }

    /// Another of effect `effect`, just over it; the new one's id.
    pub fn duplicate_layer_effect(&self, layer: u64, effect: u32) -> Option<u32> {
        let id = LayerId(layer);
        if !self.takes_effects(layer) {
            return None;
        }
        self.change(ADD, |d| {
            let effects = &d.layer(id)?.effects;
            let at = effects.iter().position(|e| e.id == effect)?;
            let was = effects.get(at)?.clone();
            let new = d.add_effect(id, was.filter)?;
            if let Some(e) = d.effect_mut(id, new) {
                (e.on, e.opacity, e.clip) = (was.on, was.opacity, was.clip);
            }
            d.move_effect(id, new, at + 1);
            Some(new)
        })
    }

    /// Takes every effect off layer `layer`.
    pub fn clear_layer_effects(&self, layer: u64) -> bool {
        let id = LayerId(layer);
        self.takes_effects(layer)
            && self
                .change(DELETE, |d| {
                    let any = d.layer(id).is_some_and(|l| !l.effects.is_empty());
                    (any && d.set_effects(id, Vec::new())).then_some(())
                })
                .is_some()
    }

    /// Layer `layer`'s effects made part of its paint (its mask with them), as one step.
    pub fn flatten_layer_effects(&self, layer: u64) -> bool {
        self.bake_into(layer, None)
    }

    /// Effect `effect` alone made part of layer `layer`'s paint for good (its mask with it), as one step;
    /// its others go on over what that makes.
    pub fn apply_layer_effect(&self, layer: u64, effect: u32) -> bool {
        self.bake_into(layer, Some(effect))
    }

    /// Whether effect `effect` applied alone could look otherwise than it does now: others that show come
    /// before it.
    pub fn applies_out_of_order(&self, layer: u64, effect: u32) -> bool {
        let st = self.shared.lock();
        let Some(l) = st.doc.layer(LayerId(layer)) else { return false };
        l.effects.iter().take_while(|e| e.id != effect).any(LayerEffect::shows)
    }

    fn bake_into(&self, layer: u64, only: Option<u32>) -> bool {
        if !self.takes_effects(layer) {
            return false;
        }
        self.keep_text_and_fill();
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        if st.pixels_waiting() {
            return false;
        }
        let baked = st.bake_some(LayerId(layer), only);
        self.shared.frame(st);
        baked
    }

    /// Effect `effect` turned into the kind at `at` of those it offers (see [`EffectControl::Choice`]).
    pub fn set_layer_effect_choice(&self, layer: u64, effect: u32, at: usize) -> bool {
        let done = self.set_effect(layer, effect, true, |e| {
            if let Some((alike, _)) = alike(&e.filter.filter) {
                let Some(kind) = alike.kinds.get(at) else { return false };
                e.filter.filter = (*kind).to_owned();
                return true;
            }
            if at >= adjusted_kinds(&e.filter.filter).len() {
                return false;
            }
            if e.filter.filter == kinds::GLITCH {
                glitch_as(&mut e.filter, at);
                return true;
            }
            e.filter.set("kind", at as f32)
        });
        self.shared.lock().give_layer_filters();
        done
    }

    /// How effect `effect` goes with the layers clipped to layer `layer`.
    pub fn set_layer_effect_clip(&self, layer: u64, effect: u32, clip: EffectClip) -> bool {
        self.set_effect(layer, effect, true, |e| {
            let changed = clip_way(e) != clip;
            e.clip = clip;
            changed
        })
    }

    /// The gradient layer `layer` has as an effect (`effect`, or its topmost): which effect it is, how it is
    /// laid, and whether it is in the paint's shape alone.
    pub fn gradient_on(&self, layer: u64, effect: Option<u32>) -> Option<(u32, Gradient, bool)> {
        let own = {
            let st = self.shared.lock();
            let effects = &st.doc.layer(LayerId(layer))?.effects;
            let mut asked = effects.iter().rev().filter(|e| effect.is_none_or(|id| id == e.id));
            asked.find_map(|e| Gradient::kept(&e.filter).map(|(g, inside)| (e.id, g, inside)))
        };
        // (else the one it is filled with as a shape)
        let shape = || effect.is_none_or(|id| id == SHAPE_GRADIENT).then(|| self.shape_gradient(layer)).flatten();
        own.or_else(|| shape().map(|g| (SHAPE_GRADIENT, g, true)))
    }

    /// The current layer where a gradient can be an effect of it (nothing selected, not a group or
    /// locked), and whether it is text or has something painted on it.
    pub fn gradients_current(&self) -> Option<(u64, GradientOn)> {
        self.keep_text_and_fill();
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let id = st.doc.current();
        if !st.doc.takes_effects(id) || st.doc.is_locked(id) || st.selection.is_some() || st.scene.is_some() {
            return None;
        }
        let text = st.doc.layer(id).is_some_and(|l| l.text.is_some());
        let on = if text {
            GradientOn::Text
        } else if st.painted_box(id).is_some_and(|r| !r.is_empty()) {
            GradientOn::Paint
        } else {
            GradientOn::Empty
        };
        Some((id.0, on))
    }

    /// Layer `layer` shown with its gradient `effect` (none: one more) laid as `gradient`, the artwork
    /// itself not changed.
    pub fn show_gradient(&self, layer: u64, effect: Option<u32>, gradient: &Gradient, inside: bool) {
        if effect == Some(SHAPE_GRADIENT) {
            self.show_shape_gradient(layer, gradient);
            return;
        }
        self.show_effect_as(layer, effect, gradient_filter(gradient, inside));
    }

    /// Ends [`Self::show_gradient`]: layer `layer` has `gradient` as its effect `effect`, or as one more, in
    /// one step; with none, it is as it was. The effect's id.
    pub fn keep_gradient(&self, layer: u64, effect: Option<u32>, gradient: Option<(&Gradient, bool)>) -> Option<u32> {
        if effect == Some(SHAPE_GRADIENT) {
            if let Some((g, _)) = gradient {
                self.show_shape_gradient(layer, g);
            }
            self.shape_end(gradient.is_some());
            return effect;
        }
        self.keep_effect_as(GRADIENT, layer, effect, gradient.map(|(g, inside)| gradient_filter(g, inside)))
    }

    /// `gradient` on a new layer called `name` as its effect, over the current one: behind what is painted
    /// there after, or with something selected, in that shape. One step; false with no room for it.
    pub fn gradient_on_new_layer(&self, gradient: &Gradient, name: &str) -> bool {
        self.keep_text_and_fill();
        let (mask, whole) = {
            let mut st = self.shared.lock();
            (st.reach_selection(), IRect::from_size(st.doc.width(), st.doc.height()))
        };
        let filter = gradient_filter(gradient, mask.is_some());
        let new = self.change(GRADIENT, |d| {
            d.has_room(1).then(|| {
                let id = d.add_layer();
                d.rename(id, name);
                d.add_effect(id, filter);
                id
            })
        });
        let Some(new) = new else { return false };
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if let (Some(mask), Some(canvas), Some(gpu)) = (mask, st.canvas.as_mut(), st.gpu.as_ref()) {
            // (white as far as it is selected: the gradient takes its shape)
            let shape: Vec<u8> = mask.data.iter().flat_map(|&m| [m; 4]).collect();
            if canvas.upload_layer_part(gpu, new, whole, &shape).is_err() {
                log::warn!("what is selected couldn't be put on the gradient's layer");
            }
        }
        st.revision += 1;
        self.shared.frame(st);
        true
    }

    /// Whether an array of the current layer can be an effect of its own: one that takes more, with
    /// nothing selected.
    pub fn arrays_current(&self) -> Option<u64> {
        let st = self.shared.lock();
        let id = st.doc.current();
        let takes = st.doc.takes_effects(id) && !st.doc.is_locked(id) && st.selection.is_none();
        takes.then_some(id.0)
    }

    /// The array layer `layer` has (`effect`, or its topmost): which effect it is, how it is set out,
    /// and the middle of what it repeats.
    pub fn array_on(&self, layer: u64, effect: Option<u32>) -> Option<(u32, Array, Vec2)> {
        let st = self.shared.lock();
        let effects = &st.doc.layer(LayerId(layer))?.effects;
        effects
            .iter()
            .rev()
            .filter(|e| effect.is_none_or(|id| id == e.id))
            .find_map(|e| Array::kept(&e.filter).map(|(a, middle)| (e.id, a, middle)))
    }

    /// The warp layer `layer` has (`effect`, or its topmost): which effect it is, and its grid.
    pub fn warp_on(&self, layer: u64, effect: Option<u32>) -> Option<(u32, MeshWarp)> {
        let st = self.shared.lock();
        let effects = &st.doc.layer(LayerId(layer))?.effects;
        let mut asked = effects.iter().rev().filter(|e| effect.is_none_or(|id| id == e.id));
        asked.find_map(|e| MeshWarp::kept(&e.filter).map(|w| (e.id, w)))
    }

    /// Layer `layer` shown with its warp `effect` (none: one more) as `warp` has it, the artwork itself not
    /// changed.
    pub fn show_warp(&self, layer: u64, effect: Option<u32>, warp: &MeshWarp) {
        self.show_effect_as(layer, effect, warp.filter());
    }

    /// Ends [`Self::show_warp`], as [`Self::keep_array`] ends an array's.
    pub fn keep_warp(&self, layer: u64, effect: Option<u32>, warp: Option<&MeshWarp>) -> Option<u32> {
        self.keep_effect_as(WARP, layer, effect, warp.map(MeshWarp::filter))
    }

    /// Layer `layer` shown with its array `effect` (none: one more) set out as `array`, the artwork
    /// itself not changed.
    pub fn show_array(&self, layer: u64, effect: Option<u32>, array: &Array, middle: Vec2) {
        self.show_effect_as(layer, effect, array_filter(array, middle));
    }

    fn show_effect_as(&self, layer: u64, effect: Option<u32>, filter: LayerFilter) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(l) = st.doc.layer(LayerId(layer)) else { return };
        let mut effects = l.effects.clone();
        match effects.iter_mut().find(|e| Some(e.id) == effect) {
            Some(e) => (e.filter, e.on) = (filter, true),
            None => effects.push(LayerEffect::new(u32::MAX, filter)),
        }
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.show_effects(LayerId(layer), Some(effects));
        }
        self.shared.frame(st);
    }

    /// Ends [`Self::show_array`]: layer `layer` has `array` as its effect `effect`, or as one more, in one
    /// step; with none, it is as it was. The effect's id.
    pub fn keep_array(&self, layer: u64, effect: Option<u32>, array: Option<(&Array, Vec2)>) -> Option<u32> {
        self.keep_effect_as(ARRAY, layer, effect, array.map(|(array, middle)| array_filter(array, middle)))
    }

    fn keep_effect_as(&self, step: &str, layer: u64, effect: Option<u32>, to: Option<LayerFilter>) -> Option<u32> {
        let id = LayerId(layer);
        let kept = to.and_then(|filter| {
            self.change(step, |d| match effect {
                Some(effect) => {
                    let e = d.effect_mut(id, effect).filter(|e| e.filter != filter || !e.on)?;
                    (e.filter, e.on) = (filter, true);
                    Some(effect)
                }
                None => d.add_effect(id, filter),
            })
        });
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.show_own_effects();
        }
        self.shared.frame(st);
        kept.or(effect)
    }

    /// `of`, what is selected of the current layer, taken off it onto a layer of its own over it, set
    /// out as `array`: one step. False with no room for another layer.
    pub fn array_selected(&self, of: &crate::ArrayOf, array: &Array, middle: Vec2) -> bool {
        let mut filter = LayerFilter::new(array::EFFECT, []);
        array.keep(middle, &mut filter);
        let (from, whole) = {
            let mut st = self.shared.lock();
            let from = st.doc.current();
            let Some(whole) = st.layer_part(from, of.rect) else { return false };
            if let Some(canvas) = st.canvas.as_mut() {
                canvas.mark_steps();
            }
            (from, whole)
        };
        let new = self.change(ARRAY, |d| {
            let name = d.layer(from)?.name.clone();
            d.has_room(1).then(|| {
                let id = d.add_layer();
                d.rename(id, &name);
                d.add_effect(id, filter);
                id
            })
        });
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if let Some(new) = new {
            // what goes with the selection leaves the layer under it
            let mut left = whole;
            for (px, taken) in left.as_chunks_mut::<4>().0.iter_mut().zip(&of.pixels) {
                for (c, t) in px.iter_mut().zip(taken) {
                    *c = c.saturating_sub(*t);
                }
            }
            if let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) {
                let _ = canvas.upload_layer_part(gpu, new, of.rect, of.pixels.as_flattened());
                canvas.write_layer_part(from, of.rect, left);
            }
        }
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.collapse_steps();
            canvas.name_next_step(ARRAY);
        }
        st.revision += 1;
        self.shared.frame(st);
        new.is_some()
    }

    /// Layer `layer`'s effects, to be put on another.
    pub fn copy_layer_effects(&self, layer: u64) -> Vec<LayerEffect> {
        self.shared.lock().doc.layer(LayerId(layer)).map(|l| l.effects.clone()).unwrap_or_default()
    }

    /// Puts copies of `effects` on layer `layer`, over those it has.
    pub fn paste_layer_effects(&self, layer: u64, effects: &[LayerEffect]) -> bool {
        let id = LayerId(layer);
        let done = self.takes_effects(layer)
            && self
                .change(PASTE, |d| {
                    let mut any = None;
                    for e in effects {
                        let Some(new) = d.add_effect(id, e.filter.clone()) else { break };
                        if let Some(added) = d.effect_mut(id, new) {
                            (added.on, added.opacity, added.clip) = (e.on, e.opacity, e.clip);
                        }
                        any = Some(());
                    }
                    any
                })
                .is_some();
        self.shared.lock().give_layer_filters();
        done
    }
}
