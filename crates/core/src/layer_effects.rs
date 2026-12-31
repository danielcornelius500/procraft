//! The effects inside a layer: shadows, glows, an outline, and most of the filters filter layers
//! have, each kept with the layer (`LayerEffect` in the document) and drawn as the layer shows
//! (procraft-gpu's `layer_effects.rs`), its own pixels as they were painted. This lists what can be
//! added and changes what a layer has, each change an undo step, a slider's when it is let go; and
//! makes a layer's pixels what they show where it is merged. (The desktop's; not in the apps'
//! bindings.)
//!
//! The filters are the ones the Infinite plugin's filter layers run, their code built in: they work
//! with the plugin on or off.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use procraft_engine::array::{self, Array};
use procraft_engine::document::{LayerEffect, LayerFilter, LayerId};
use procraft_engine::geom::Vec2;
use procraft_gpu::{FilterReach, OwnEffect};

use crate::filter_layers::{FilterEditor, FilterTouch, LayerFilterDef};
use crate::plugins::{PluginControl, PluginSlider};
use crate::{CanvasSession, State};

const ADD: &str = crate::message!("Add Effect");
const SETTINGS: &str = crate::message!("Effect Settings");
const MOVE: &str = crate::message!("Move Effect");
const DELETE: &str = crate::message!("Delete Effect");
const SHOW: &str = crate::message!("Toggle Effect");
const FLATTEN: &str = crate::message!("Flatten Effects");
const ARRAY: &str = crate::message!("array");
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
}

/// One of an effect's settings.
#[derive(Clone, Debug, PartialEq)]
pub enum EffectControl {
    /// Set out on the canvas, with the array tool.
    OnCanvas,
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

/// A filter built in: its key, label, least, most and first value, how far it reads, what a touch
/// sets on a filter layer of it, its editor, and its code.
struct BuiltIn {
    id: &'static str,
    label: &'static str,
    group: &'static str,
    range: Option<(f32, f32, f32)>,
    reach: FilterReach,
    touch: Option<FilterTouch>,
    editor: Option<FilterEditor>,
    text: &'static str,
}

const COLOR: &str = crate::message!("Color");
const REPEAT: &str = crate::message!("Repeat");
const SHAPE: &str = crate::message!("Shadow and glow");
const BLURS: &str = crate::message!("Blur and sharpen");
const STYLE: &str = crate::message!("Texture and style");
const DISTORT: &str = crate::message!("Distort");

const NEAR: FilterReach = FilterReach::Within(0.0);

macro_rules! filter {
    ($key:literal, $label:expr, $group:expr, $range:expr, $reach:expr, $touch:expr, $editor:expr) => {
        BuiltIn {
            id: concat!("effect.", $key),
            label: $label,
            group: $group,
            range: $range,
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

static FILTERS: [BuiltIn; 37] = [
    filter!("brightness", crate::message!("Brightness"), COLOR, EVEN, NEAR, None, None),
    filter!("contrast", crate::message!("Contrast"), COLOR, EVEN, NEAR, None, None),
    filter!("exposure", crate::message!("Exposure"), COLOR, EVEN, NEAR, None, None),
    filter!("gamma", crate::message!("Gamma"), COLOR, EVEN, NEAR, None, None),
    filter!("curves", crate::message!("Curves"), COLOR, None, NEAR, None, Some(FilterEditor::Curves)),
    filter!("saturation", crate::message!("Saturation"), COLOR, EVEN, NEAR, None, None),
    filter!("vibrance", crate::message!("Vibrance"), COLOR, EVEN, NEAR, None, None),
    filter!("hue", crate::message!("Hue"), COLOR, EVEN, NEAR, None, None),
    filter!("temperature", crate::message!("Temperature"), COLOR, EVEN, NEAR, None, None),
    filter!("tint", crate::message!("Tint"), COLOR, EVEN, NEAR, None, None),
    filter!("gradient_map", crate::message!("Gradient Map"), COLOR, None, NEAR, None, Some(FilterEditor::Gradient)),
    filter!("black_white", crate::message!("Black & White"), COLOR, EVEN, NEAR, None, None),
    filter!("sepia", crate::message!("Sepia"), COLOR, HALF, NEAR, None, None),
    filter!("invert", crate::message!("Invert"), COLOR, Some((0.0, 1.0, 1.0)), NEAR, None, None),
    filter!("smooth", crate::message!("Smooth"), BLURS, HALF, by(3.0, 2.0), None, None),
    filter!("direction", crate::message!("Motion Blur"), BLURS, HALF, by(64.0, 1.0), ANGLE, None),
    filter!("zoom", crate::message!("Zoom Blur"), BLURS, HALF, FilterReach::Whole, POINT, None),
    filter!("spin", crate::message!("Spin Blur"), BLURS, HALF, FilterReach::Whole, POINT, None),
    filter!("bokeh", crate::message!("Bokeh"), BLURS, HALF, by(46.0, 3.0), None, None),
    filter!("sharpen", crate::message!("Sharpen"), BLURS, HALF, FilterReach::Within(2.0), None, None),
    filter!("glow", crate::message!("Bloom"), BLURS, HALF, NEAR, None, None),
    filter!("grain", crate::message!("Grain"), STYLE, HALF, NEAR, SEED, None),
    filter!("halftone", crate::message!("Halftone"), STYLE, HALF, NEAR, None, None),
    filter!("manga", crate::message!("Manga"), STYLE, HALF, FilterReach::Within(1.0), None, None),
    filter!("pixelate", crate::message!("Pixelate"), STYLE, HALF, by(100.0, 1.0), None, None),
    filter!("hexagons", crate::message!("Hexagons"), STYLE, HALF, by(100.0, 2.0), None, None),
    filter!("stained_glass", crate::message!("Stained Glass"), STYLE, HALF, FilterReach::Whole, None, None),
    filter!("stamp", crate::message!("Stamp"), STYLE, HALF, NEAR, None, None),
    filter!("edges", crate::message!("Edges"), STYLE, HALF, FilterReach::Within(1.0), None, None),
    filter!("emboss", crate::message!("Emboss"), STYLE, HALF, FilterReach::Within(2.0), None, None),
    filter!("lens_flare", crate::message!("Lens Flare"), STYLE, HALF, NEAR, POINT, None),
    filter!("dilate", crate::message!("Dilate"), DISTORT, HALF, by(8.0, 9.0), None, None),
    filter!("erode", crate::message!("Erode"), DISTORT, HALF, by(8.0, 9.0), None, None),
    filter!("scatter", crate::message!("Scatter"), DISTORT, HALF, by(100.0, 1.0), SEED, None),
    filter!("stereo", crate::message!("Stereo"), DISTORT, Some((0.0, 1.0, 0.1)), by(256.0, 1.0), None, None),
    filter!("fisheye", crate::message!("Fisheye"), DISTORT, HALF_EVEN, FilterReach::Whole, POINT, None),
    filter!("kaleidoscope", crate::message!("Kaleidoscope"), DISTORT, HALF, FilterReach::Whole, POINT, None),
];

const HALF_EVEN: Option<(f32, f32, f32)> = Some((-1.0, 1.0, 0.5));

/// The canvas's own effects, first of those listed.
const OWN: [(OwnEffect, &str, &str); 8] = [
    (OwnEffect::DropShadow, crate::message!("Drop Shadow"), SHAPE),
    (OwnEffect::InnerShadow, crate::message!("Inner Shadow"), SHAPE),
    (OwnEffect::OuterGlow, crate::message!("Outer Glow"), SHAPE),
    (OwnEffect::InnerGlow, crate::message!("Inner Glow"), SHAPE),
    (OwnEffect::Outline, crate::message!("Outline"), SHAPE),
    (OwnEffect::ColorFill, crate::message!("Color Fill"), SHAPE),
    (OwnEffect::Blur, crate::message!("Blur"), BLURS),
    (OwnEffect::Array, crate::message!("Array"), REPEAT),
];

/// What can be added to a layer, a heading's together, in the order they are listed.
pub fn effect_kinds() -> Vec<EffectKind> {
    let own = OWN.iter().map(|&(own, label, group)| EffectKind { id: own.name(), label, group });
    let filters = FILTERS.iter().map(|f| EffectKind { id: f.id, label: f.label, group: f.group });
    let all: Vec<EffectKind> = own.chain(filters).collect();
    [REPEAT, SHAPE, COLOR, BLURS, STYLE, DISTORT]
        .into_iter()
        .flat_map(|g| all.iter().copied().filter(move |k| k.group == g).collect::<Vec<_>>())
        .collect()
}

fn slider(b: &BuiltIn) -> Option<PluginControl> {
    let (least, most, starts) = b.range?;
    let control = PluginSlider {
        key: format!("{}.value", b.id),
        label: b.label.to_owned(),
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
    Some(PluginControl::Slider { control })
}

/// The built-in filters as the canvas is given them, by the names layers keep them under.
pub(crate) fn defs() -> &'static HashMap<String, LayerFilterDef> {
    static DEFS: OnceLock<HashMap<String, LayerFilterDef>> = OnceLock::new();
    DEFS.get_or_init(|| {
        let def = |b: &BuiltIn| LayerFilterDef {
            plugin: String::new(),
            label: b.label.to_owned(),
            values: slider(b).into_iter().collect(),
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
    if let Some(own) = OwnEffect::named(kind) {
        // sizes that look the same whatever the canvas's
        let unit = (width.max(height) as f32 / 2048.0).clamp(0.25, 4.0);
        let round = |v: f32| (v * unit).round().max(1.0);
        let (color, opacity, sizes): (u32, f32, Vec<(&str, f32)>) = match own {
            OwnEffect::DropShadow => (0, 0.6, vec![("distance", round(18.0)), ("angle", 45.0), ("size", round(20.0))]),
            OwnEffect::InnerShadow => (0, 0.6, vec![("distance", round(10.0)), ("angle", 45.0), ("size", round(16.0))]),
            OwnEffect::OuterGlow => (0xFF_F0_B0, 1.0, vec![("size", round(48.0))]),
            OwnEffect::InnerGlow => (0xFF_F0_B0, 1.0, vec![("size", round(32.0))]),
            OwnEffect::Outline => (rgb, 1.0, vec![("size", round(8.0)), ("inside", 0.0)]),
            OwnEffect::ColorFill => (rgb, 1.0, Vec::new()),
            OwnEffect::Blur | OwnEffect::Array => (0, 1.0, vec![("size", round(12.0))]),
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
        OwnEffect::Outline => vec![
            color,
            slider("size", crate::message!("Width"), 1.0, 100.0, 8.0, " px"),
            EffectControl::Switch { key: "inside", label: crate::message!("Inside"), on: value("inside") >= 0.5 },
        ],
        OwnEffect::ColorFill => vec![color],
        OwnEffect::Blur => vec![size(crate::message!("Amount"), 0.0)],
        OwnEffect::Array => array_controls(filter, width, height),
    }
}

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
    if let Some((least, most, starts)) = b.range {
        let value = filter.value("value").unwrap_or(starts);
        let label = crate::message!("Amount");
        out.push(EffectControl::Slider { key: "value", label, least, most, starts, value, times: 100.0, unit: "%" });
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
            let curves = std::array::from_fn(|n| {
                let numbers = filter.table(&format!("curves.{n}")).unwrap_or_default();
                let points: Vec<(f32, f32)> = numbers.as_chunks::<2>().0.iter().map(|&[x, y]| (x, y)).collect();
                if points.len() < 2 { vec![(0.0, 0.0), (1.0, 1.0)] } else { points }
            });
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

fn info(e: &LayerEffect, width: u32, height: u32) -> EffectInfo {
    let kind = &e.filter.filter;
    let (label, controls) = if let Some(own) = OwnEffect::named(kind) {
        let label = OWN.iter().find(|(o, ..)| *o == own).map_or("", |(_, label, _)| *label);
        (label.to_owned(), own_controls(own, &e.filter, width, height))
    } else if let Some(b) = built_in(kind) {
        (b.label.to_owned(), filter_controls(b, &e.filter, width, height))
    } else {
        // one a later version adds: kept, and shown by its name
        (kind.trim_start_matches("effect.").replace('_', " "), Vec::new())
    };
    EffectInfo { id: e.id, kind: kind.clone(), label, on: e.on, opacity: e.opacity, controls }
}

impl State {
    /// Layer `id`'s effects, and its mask with them, made part of its pixels, as an undo step; false
    /// where it has none that could show. They go off it.
    pub(crate) fn bake_effects(&mut self, id: LayerId) -> bool {
        let Some(layer) = self.doc.layer(id).filter(|l| !l.effects.is_empty()) else { return false };
        let shows = layer.effects.iter().any(LayerEffect::shows);
        self.give_layer_filters();
        let before = self.doc.clone();
        if shows {
            if let Some(canvas) = self.canvas.as_mut() {
                canvas.name_next_step(FLATTEN);
                canvas.bake_layer_effects(id, before);
            }
            // its mask went into it (one hidden did nothing, and goes on doing so)
            if let Some(mask) = self.doc.mask_of(id).filter(|m| self.doc.layer(*m).is_some_and(|m| m.visible)) {
                let current = self.doc.current();
                self.doc.delete_layer(mask);
                self.doc.set_current(if current == mask { id } else { current });
            }
            self.doc.rasterize(id);
        } else if let Some(canvas) = self.canvas.as_mut() {
            canvas.name_next_step(FLATTEN);
            canvas.record_document(before);
        }
        self.doc.set_effects(id, Vec::new());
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

impl CanvasSession {
    /// The effects of every layer that has some, each layer's the last its paint goes through first,
    /// as they are listed under it.
    pub fn layer_effects(&self) -> HashMap<u64, Vec<EffectInfo>> {
        let st = self.shared.lock();
        let (w, h) = (st.doc.width(), st.doc.height());
        let with = st.doc.layers().iter().filter(|l| !l.effects.is_empty());
        with.map(|l| (l.id.0, l.effects.iter().rev().map(|e| info(e, w, h)).collect())).collect()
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
                (e.on, e.opacity) = (was.on, was.opacity);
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
        let baked = st.bake_effects(LayerId(layer));
        self.shared.frame(st);
        baked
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

    /// Layer `layer` shown with its array `effect` (none: one more) set out as `array`, the artwork
    /// itself not changed.
    pub fn show_array(&self, layer: u64, effect: Option<u32>, array: &Array, middle: Vec2) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(l) = st.doc.layer(LayerId(layer)) else { return };
        let mut effects = l.effects.clone();
        let mut filter = LayerFilter::new(array::EFFECT, []);
        array.keep(middle, &mut filter);
        match effects.iter_mut().find(|e| Some(e.id) == effect) {
            Some(e) => (e.filter, e.on) = (filter, true),
            None => effects.push(LayerEffect { id: u32::MAX, filter, on: true, opacity: 1.0 }),
        }
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.show_effects(LayerId(layer), Some(effects));
        }
        self.shared.frame(st);
    }

    /// Ends [`Self::show_array`]: layer `layer` has `array` as its effect `effect`, or as one more, in one
    /// step; with none, it is as it was. The effect's id.
    pub fn keep_array(&self, layer: u64, effect: Option<u32>, array: Option<(&Array, Vec2)>) -> Option<u32> {
        let id = LayerId(layer);
        let kept = array.and_then(|(array, middle)| {
            let mut filter = LayerFilter::new(array::EFFECT, []);
            array.keep(middle, &mut filter);
            self.change(ARRAY, |d| match effect {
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
                            (added.on, added.opacity) = (e.on, e.opacity);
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
