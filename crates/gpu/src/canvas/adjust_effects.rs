//! The adjustments kept as a layer's effects: each the pass the adjustment itself is
//! (`shaders/filter.wgsl`), run over what the layer shows rather than over its pixels, from the values
//! kept under its name. And what each adjustment's sliders come to, the same for both.

use procraft_engine::document::{LayerEffect, LayerFilter, LayerId};
use procraft_engine::geom::IRect;
use procraft_engine::selection::feather_radius;

use super::{Canvas, Filter, UniformData, draw_within, render_pass};
use crate::Gpu;

/// The names they are kept under.
pub mod kinds {
    pub const HSB: &str = "adjust.hsb";
    pub const BALANCE: &str = "adjust.balance";
    pub const CURVES: &str = "adjust.curves";
    pub const GRADIENT: &str = "adjust.gradient";
    pub const GAUSSIAN: &str = "adjust.gaussian";
    pub const MOTION: &str = "adjust.motion";
    pub const PERSPECTIVE: &str = "adjust.perspective";
    pub const NOISE: &str = "adjust.noise";
    pub const SHARPEN: &str = "adjust.sharpen";
    pub const BLOOM: &str = "adjust.bloom";
    pub const GLITCH: &str = "adjust.glitch";
    pub const HALFTONE: &str = "adjust.halftone";
    pub const CHROMATIC: &str = "adjust.chromatic";
}

/// The motion blur the whole amount is, canvas pixels.
pub const MOTION_LENGTH: f32 = 256.0;
/// At its whole amount a perspective blur draws each pixel out this much of the way to its puck;
/// directional, this many times that straight along its arrow (it reads a little stronger).
pub const PERSPECTIVE_REACH: f32 = 0.25;
pub const DIRECTIONAL_GAIN: f32 = 1.25;
/// Where bloom's light starts.
const BLOOM_THRESHOLD: f32 = 0.5;

/// Perspective blur from `centre` (canvas pixels), `amount` (0..1) of it; with an `arrow` (a canvas
/// angle, radians), towards it alone.
pub fn perspective(centre: [f32; 2], amount: f32, arrow: Option<f32>) -> Filter {
    match arrow {
        None => Filter::Zoom { centre, amount: amount * PERSPECTIVE_REACH, toward: [0.0; 2] },
        Some(arrow) => Filter::Zoom {
            centre,
            amount: amount * PERSPECTIVE_REACH * DIRECTIONAL_GAIN,
            toward: if arrow.is_finite() { [arrow.cos(), arrow.sin()] } else { [0.0, -1.0] },
        },
    }
}

/// Noise from its sliders (0..1): the amount reads three times as strong (mixed in, all of it by a
/// third, then stronger); the scale makes it coarser, the octaves add finer layers (one to five),
/// the turbulence swirls it (up to a third of its lumps either way).
pub fn noise(amount: f32, kind: u32, [scale, octaves, turbulence]: [f32; 3], multi: bool, added: bool) -> Filter {
    Filter::Noise {
        amount: amount * 3.0,
        frequency: 0.0000517 + 0.4564 * (scale - 1.0).powi(4),
        octaves: (octaves * 4.0) as u32 + 1,
        turbulence: turbulence * 0.32,
        kind,
        multi,
        added,
    }
}

/// Bloom from its sliders (0..1): the size through the blur's own curve, the burn from a little
/// weaker to much stronger.
pub fn bloom(amount: f32, transition: f32, size: f32, burn: f32) -> Filter {
    Filter::Bloom {
        sigma: feather_radius(size.powf(1.8)),
        amount,
        threshold: BLOOM_THRESHOLD,
        transition,
        burn: -0.3 + 1.3 * burn,
    }
}

/// Chromatic aberration from its sliders (0..1): perspective pulls from `centre` by the amount,
/// `a` smearing the fringes and `b` keeping them off the middle; displaced, they move by `offset`
/// (canvas pixels), `a` smearing them and `b` making them transparent.
pub fn chromatic(centre: [f32; 2], displace: bool, amount: f32, offset: [f32; 2], a: f32, b: f32) -> Filter {
    Filter::Chromatic {
        centre,
        amount: amount * 0.05,
        displace,
        offset,
        blur: a,
        falloff: if displace { 0.0 } else { b },
        transparency: if displace { b } else { 0.0 },
    }
}

/// The Gaussian blur's sigma (canvas pixels) at `amount` (0..1), on the layer. It runs on the
/// layer made smaller by 32 × the amount (rounded up), as many taps as one more than 63 × the
/// amount's root, a third of them its sigma there at the share of that smaller size the amount
/// reaches: so on the canvas a third of the taps times 32 × the amount, and a step narrower where
/// that is a whole number (the smaller layer then as small as it reaches).
pub fn gaussian_blur_sigma(amount: f32) -> f32 {
    if amount.is_nan() || amount <= 0.0 {
        return 0.0;
    }
    let a = amount.min(1.0);
    let taps = (a.sqrt() * 63.0).floor() + 1.0;
    let steps = a * 32.0;
    let whole = steps >= 1.0 && steps.fract() == 0.0;
    taps / 3.0 * if whole { steps - 1.0 } else { steps }
}

/// A halftone's cells (canvas pixels) for the amount.
pub fn halftone_pitch(amount: f32) -> f32 {
    amount * 96.0 + 2.0
}

/// The adjustment effect `kept` is, on a canvas of `size`; none if it is another kind of effect, or
/// has nothing to do as it is set.
pub fn adjustment(kept: &LayerFilter, [width, height]: [f32; 2]) -> Option<Filter> {
    let v = |key: &str, none: f32| kept.value(key).unwrap_or(none);
    let unit = |key: &str, none: f32| v(key, none).clamp(0.0, 1.0);
    let on = |key: &str| v(key, 0.0) >= 0.5;
    let kind = || v("kind", 0.0).clamp(0.0, 8.0).round() as u32;
    let amount = unit("amount", 0.0);
    let some = |filter| (amount > 0.0).then_some(filter);
    match kept.filter.as_str() {
        kinds::HSB => {
            let [h, s, b] = ["hue", "saturation", "brightness"].map(|k| (unit(k, 0.5) - 0.5) * 2.0);
            Some(Filter::Hsb { hue: h * std::f32::consts::PI, saturation: 1.0 + s, brightness: b })
        }
        kinds::BALANCE => {
            let [a, b, c, d, e, f, g, h, i] = BALANCE_KEYS.map(|k| (unit(k, 0.5) - 0.5) * 2.0);
            Some(Filter::ColorBalance { shadows: [a, b, c], midtones: [d, e, f], highlights: [g, h, i] })
        }
        kinds::CURVES => Some(Filter::Curves),
        kinds::GRADIENT => some(Filter::GradientMap { amount }),
        kinds::GAUSSIAN => some(Filter::Blur { sigma: gaussian_blur_sigma(amount) }),
        kinds::SHARPEN => some(Filter::Sharpen { amount }),
        kinds::MOTION => {
            let (length, angle) = (amount * MOTION_LENGTH, v("angle", 0.0));
            some(Filter::Motion { along: [length * angle.cos(), length * angle.sin()] })
        }
        kinds::PERSPECTIVE => {
            let centre = [v("touch_x", width / 2.0), v("touch_y", height / 2.0)];
            some(perspective(centre, amount, (kind() == 1).then(|| v("arrow", 0.0))))
        }
        kinds::NOISE => {
            let sliders = [unit("scale", 0.0), unit("octaves", 0.0), unit("turbulence", 0.7)];
            some(noise(amount, kind(), sliders, on("multi"), v("added", 1.0) >= 0.5))
        }
        kinds::BLOOM => some(bloom(amount, unit("transition", 1.0), unit("spread", 0.3), unit("burn", 0.35))),
        kinds::HALFTONE => some(Filter::Halftone { pitch: halftone_pitch(amount), kind: kind() }),
        kinds::CHROMATIC => {
            let offset = [v("offset_x", 0.0), v("offset_y", 0.0)];
            let centre = [width / 2.0, height / 2.0];
            some(chromatic(centre, kind() == 1, amount, offset, unit("a", 0.0), unit("b", 0.0)))
        }
        kinds::GLITCH => {
            let value = |key: &str| v(key, 0.0).clamp(-1.0, 1.0);
            let values = [value("v0"), value("v1"), value("v2")];
            some(Filter::Glitch { kind: kind(), amount, values, zoom: unit("zoom", 1.0), seed: v("seed", 0.0) })
        }
        _ => None,
    }
}

/// Colour balance's sliders: red, green and blue of the shadows, the midtones and the highlights.
pub const BALANCE_KEYS: [&str; 9] = ["b0", "b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8"];

/// Whether effect `kind` is one of the adjustments.
pub(super) fn is_adjustment(kind: &str) -> bool {
    kind.starts_with("adjust.")
}

/// How far from a pixel `filter` reads on a canvas of `size`, canvas pixels; none: anywhere.
fn reach(filter: &Filter, [width, height]: [f32; 2]) -> Option<u32> {
    let pixels = match *filter {
        // (what it is blurred at, made smaller, reads a few of its own bigger pixels further)
        Filter::Blur { sigma } | Filter::Bloom { sigma, .. } => sigma * 4.0 + 8.0,
        Filter::Sharpen { .. } => 1.0,
        Filter::Motion { along: [x, y] } => x.hypot(y) / 2.0 + 2.0,
        Filter::Chromatic { displace: true, offset: [x, y], .. } => x.hypot(y) + 2.0,
        Filter::Chromatic { amount, .. } => amount * width.hypot(height) + 2.0,
        Filter::Zoom { .. } | Filter::Glitch { .. } | Filter::Liquify { .. } | Filter::Clone { .. } => return None,
        _ => 0.0,
    };
    (pixels.is_finite() && pixels < width.max(height)).then(|| pixels.ceil() as u32)
}

impl Canvas {
    fn canvas_size(&self) -> [f32; 2] {
        [self.width as f32, self.height as f32]
    }

    /// How far effect `kept`, one of the adjustments, reads; none: anywhere.
    pub(super) fn adjustment_reach(&self, kept: &LayerFilter) -> Option<u32> {
        let size = self.canvas_size();
        adjustment(kept, size).map_or(Some(0), |filter| reach(&filter, size))
    }

    /// An adjustment kept as effect `effect` of layer `layer`, over `from` into `target`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn adjust_effect(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
        rects: &[IRect],
        (layer, effect): (LayerId, &LayerEffect),
        from: &wgpu::TextureView,
        target: &wgpu::TextureView,
    ) {
        let device = &gpu.device;
        let [width, height] = self.canvas_size();
        // (set to nothing, it hands on what it was given)
        let filter = adjustment(&effect.filter, [width, height]).unwrap_or(Filter::Sharpen { amount: 0.0 });
        let within = effect.filter.value("within").is_some_and(|v| v >= 0.5);
        let (pass, uniform) = self.filter_pass(&filter, [width, height, 0.0, if within { 1.0 } else { 0.0 }]);
        let blurred = match filter {
            Filter::Blur { sigma } | Filter::Bloom { sigma, .. } => {
                self.blur_copy(gpu, encoder, uniforms, sigma, Some(from))
            }
            _ => None,
        };
        let Some(pipeline) = self.pipelines.filters.get(pass) else { return };
        let offset = uniforms.push(&uniform);
        let source = self.adjustment_bind(device, blurred.as_ref().unwrap_or(from), false);
        let last = self.effect_before(device, from, (layer, effect.id));
        let mut out = render_pass(encoder, "layer effect", target, wgpu::LoadOp::Load);
        out.set_pipeline(pipeline);
        out.set_bind_group(0, &source, &[]);
        out.set_bind_group(1, &self.uniform_bind, &[offset]);
        out.set_bind_group(2, &last, &[]);
        draw_within(&mut out, rects);
    }
}
