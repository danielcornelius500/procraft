//! A layer's own effects: what its paint shows run through, one after another, before it goes onto
//! what is below it. Its pixels stay as they are painted. An effect is one of the canvas's own
//! ([`OwnEffect`]: a shadow, a glow, an outline, one colour, a blur), or a filter of the kind filter
//! layers run (see `filter_layers.rs`), run over the layer alone.
//!
//! The layer is drawn on its own, through its mask and with the stroke being drawn on it, into one
//! of a pair of textures, and each effect reads the one and writes the other. Nothing is made, and
//! nothing drawn otherwise than before, for a layer without effects. What an effect reads round a
//! pixel counts into how far a change reaches (`Canvas::filter_reach`), as a filter layer's does.

use procraft_engine::array;
use procraft_engine::document::{Document, EffectClip, LayerEffect, LayerFilter, LayerId};
use procraft_engine::geom::IRect;
use procraft_engine::gradient_fill::{self, Gradient};
use procraft_engine::mesh_warp::{self, MeshWarp};

use super::adjust_effects::{is_adjustment, kinds};
use super::filter_layers::{FilterTable, draw_in_pieces};
use super::plugin_filter::PROBE_SIZE;
use super::{
    Canvas, FilterUniform, LayerUniform, OnDemand, UniformData, blended_pipeline, copy_at, draw_within, extent,
    render_pass,
};
use crate::Gpu;

/// The canvas's own effects, by the names layers keep them under, and what each of their values is
/// where a layer keeps none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnEffect {
    DropShadow,
    InnerShadow,
    OuterGlow,
    InnerGlow,
    Outline,
    ColorFill,
    /// A gradient behind the paint, or in its shape ([`Gradient::kept`]).
    GradientFill,
    Blur,
    /// The paint repeated, as [`procraft_engine::array::Array`] sets the copies out.
    Array,
    /// The paint bent by a grid of points ([`MeshWarp`]).
    Warp,
}

/// The keys of an own effect's values: its colour's red, green and blue, how strong it is, how far
/// and which way (degrees, a quarter turn down the canvas) it is cast, its size, and whether it is
/// inside the paint.
pub const EFFECT_VALUES: [&str; 8] = ["red", "green", "blue", "strength", "distance", "angle", "size", "inside"];

impl OwnEffect {
    pub const ALL: [OwnEffect; 10] = [
        OwnEffect::DropShadow,
        OwnEffect::InnerShadow,
        OwnEffect::OuterGlow,
        OwnEffect::InnerGlow,
        OwnEffect::Outline,
        OwnEffect::ColorFill,
        OwnEffect::GradientFill,
        OwnEffect::Blur,
        OwnEffect::Array,
        OwnEffect::Warp,
    ];

    pub fn name(self) -> &'static str {
        match self {
            OwnEffect::DropShadow => "effect.drop_shadow",
            OwnEffect::InnerShadow => "effect.inner_shadow",
            OwnEffect::OuterGlow => "effect.outer_glow",
            OwnEffect::InnerGlow => "effect.inner_glow",
            OwnEffect::Outline => "effect.outline",
            OwnEffect::ColorFill => "effect.color_fill",
            OwnEffect::GradientFill => gradient_fill::EFFECT,
            OwnEffect::Blur => "effect.blur",
            OwnEffect::Array => array::EFFECT,
            OwnEffect::Warp => mesh_warp::EFFECT,
        }
    }

    pub fn named(name: &str) -> Option<OwnEffect> {
        OwnEffect::ALL.into_iter().find(|e| e.name() == name)
    }

    /// How far from a pixel it reads, with `v`'s values; none: anywhere.
    fn reach(self, v: &Values) -> Option<u32> {
        let r = match self {
            OwnEffect::Array | OwnEffect::Warp => return None,
            OwnEffect::DropShadow | OwnEffect::InnerShadow => v.size + v.offset[0].abs().max(v.offset[1].abs()) + 1.0,
            OwnEffect::OuterGlow | OwnEffect::InnerGlow | OwnEffect::Blur => v.size + 1.0,
            OwnEffect::Outline => v.rings.as_ref().map_or(v.size, |r| r.reach).max(3.0) + 2.0,
            OwnEffect::ColorFill | OwnEffect::GradientFill => 0.0,
        };
        Some(r.ceil() as u32)
    }
}

/// The farthest a size goes, canvas pixels (what the passes read).
const MOST_SIZE: f32 = 200.0;
/// The farthest a shadow is cast.
const MOST_DISTANCE: f32 = 1000.0;

/// The farthest outlines go from the paint, and how far they are found by looking at every pixel between.
const MOST_RINGS: f32 = 1000.0;
const NEAR_RINGS: f32 = 48.0;

/// Outlines one round another, or one that stands off the paint.
struct Rings {
    /// How far the first is from the paint, how far apart they are, how wide the first is, how many.
    shape: [f32; 4],
    /// How wide each is beside the one before.
    each: f32,
    fade: f32,
    last: [f32; 3],
    /// How far from the paint the last ends.
    reach: f32,
}

impl Rings {
    /// Those of an outline, if it is more than the one against the paint.
    fn of(filter: &LayerFilter) -> Option<Rings> {
        let v = |key: &str, none: f32, least: f32, most: f32| {
            filter.value(key).filter(|v| v.is_finite()).unwrap_or(none).clamp(least, most)
        };
        let count = v("count", 1.0, 1.0, MOST_OUTLINES).round();
        let (away, apart, width) =
            (v("away", 0.0, 0.0, 400.0), v("distance", 0.0, 0.0, 400.0), v("size", 0.0, 0.0, MOST_SIZE));
        if count < 2.0 && away <= 0.0 {
            return None;
        }
        let each = v("each", 1.0, 0.25, 4.0);
        let (mut reach, mut wide) = (away - apart, width);
        for _ in 0..count as u32 {
            reach += apart + wide;
            wide *= each;
        }
        let last = [("last_red", "red"), ("last_green", "green"), ("last_blue", "blue")];
        Some(Rings {
            shape: [away, apart, width, count],
            each,
            fade: v("fade", 0.0, 0.0, 1.0),
            last: last.map(|(key, first)| v(key, v(first, 0.0, 0.0, 1.0), 0.0, 1.0)),
            reach: reach.clamp(0.0, MOST_RINGS),
        })
    }

    /// The strides the nearest paint is told in, where it can be far.
    fn strides(&self) -> impl Iterator<Item = u32> {
        let far = (self.reach.ceil() as u32 + 2).next_power_of_two();
        // (and once more a pixel away, for what the wide strides passed over)
        std::iter::successors(Some(far / 2), |s| (*s > 1).then_some(s / 2)).chain([1])
    }
}

/// The most outlines round one layer.
pub const MOST_OUTLINES: f32 = 20.0;

struct Values {
    colour: [f32; 4],
    offset: [f32; 2],
    size: f32,
    inside: bool,
    /// An outline's, where it is not only the one against the paint.
    rings: Option<Rings>,
}

impl Values {
    fn of(filter: &LayerFilter) -> Values {
        let v = |key: &str, none: f32, least: f32, most: f32| {
            filter.value(key).filter(|v| v.is_finite()).unwrap_or(none).clamp(least, most)
        };
        let distance = v("distance", 0.0, 0.0, MOST_DISTANCE);
        let angle = v("angle", 0.0, -36_000.0, 36_000.0).to_radians();
        Values {
            colour: [
                v("red", 0.0, 0.0, 1.0),
                v("green", 0.0, 0.0, 1.0),
                v("blue", 0.0, 0.0, 1.0),
                v("strength", 1.0, 0.0, 1.0),
            ],
            offset: [distance * angle.cos(), distance * angle.sin()],
            size: v("size", 0.0, 0.0, MOST_SIZE),
            inside: v("inside", 0.0, 0.0, 1.0) >= 0.5,
            rings: Rings::of(filter),
        }
    }
}

/// The passes the canvas's own effects are made of.
pub(super) struct EffectPipelines {
    blur: wgpu::RenderPipeline,
    near: wgpu::RenderPipeline,
    outline: wgpu::RenderPipeline,
    outlines: wgpu::RenderPipeline,
    places: wgpu::RenderPipeline,
    spread: wgpu::RenderPipeline,
    outlines_far: wgpu::RenderPipeline,
    cast: wgpu::RenderPipeline,
    colour: wgpu::RenderPipeline,
    gradient: wgpu::RenderPipeline,
    aside: wgpu::RenderPipeline,
    copy: wgpu::RenderPipeline,
    beside_warp: wgpu::RenderPipeline,
    warp: wgpu::RenderPipeline,
}

impl EffectPipelines {
    fn new(gpu: &Gpu, layout: &wgpu::PipelineLayout) -> EffectPipelines {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("layer effects"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/layer_effect.wgsl").into()),
        });
        let make = |entry: &str| {
            blended_pipeline(device, None, layout, &module, "layer effect", ("vs", entry), super::LAYER_FORMAT, None)
        };
        let shader = |label, source: &'static str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            })
        };
        let warp = shader("layer warp", include_str!("../shaders/layer_warp.wgsl"));
        EffectPipelines {
            blur: make("fs_blur"),
            near: make("fs_near"),
            outline: make("fs_outline"),
            outlines: make("fs_outlines"),
            places: make("fs_places"),
            spread: make("fs_spread"),
            outlines_far: make("fs_outlines_far"),
            cast: make("fs_cast"),
            colour: make("fs_colour"),
            gradient: make("fs_gradient_fill"),
            aside: make("fs_aside"),
            copy: laid_pipeline(
                gpu,
                layout,
                &shader("layer array", include_str!("../shaders/layer_array.wgsl")),
                wgpu::PrimitiveTopology::TriangleStrip,
                wgpu::VertexBufferLayout {
                    array_stride: 32,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
                },
            ),
            beside_warp: blended_pipeline(
                device,
                None,
                layout,
                &warp,
                "layer warp",
                ("vs_rest", "fs_rest"),
                super::LAYER_FORMAT,
                None,
            ),
            warp: laid_pipeline(
                gpu,
                layout,
                &warp,
                wgpu::PrimitiveTopology::TriangleList,
                wgpu::VertexBufferLayout {
                    array_stride: 16,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x4],
                },
            ),
        }
    }
}

/// A pass that lays pieces of the paint over those before them: an array's copies, a warp's triangles.
fn laid_pipeline(
    gpu: &Gpu,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    topology: wgpu::PrimitiveTopology,
    corners: wgpu::VertexBufferLayout,
) -> wgpu::RenderPipeline {
    crate::render_pipeline(
        &gpu.device,
        &wgpu::RenderPipelineDescriptor {
            label: Some("layer pieces"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(corners)],
            },
            primitive: wgpu::PrimitiveState { topology, ..Default::default() },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: super::LAYER_FORMAT,
                    blend: Some(super::PREMULTIPLIED_OVER),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        },
    )
}

/// The textures effects are drawn in and the passes that draw them, each made as it is first wanted.
pub(super) struct Effects {
    /// What the layer shows so far, and what the next effect makes of it, in turns.
    pair: [OnDemand; 2],
    /// What an effect's own passes leave for its last.
    between: [OnDemand; 2],
    /// What effects beside the clipped layers made, and it with those layers.
    aside: [OnDemand; 2],
    passes: std::sync::OnceLock<EffectPipelines>,
    /// Layers shown with these effects in place of their own, while those are being set.
    pub(super) instead: std::collections::HashMap<LayerId, Vec<LayerEffect>>,
}

impl Effects {
    pub(super) fn new(width: u32, height: u32) -> Effects {
        let made = |label| OnDemand::new(label, width, height, super::LAYER_FORMAT);
        Effects {
            pair: [made("layer effect"), made("layer effect 2")],
            between: [made("layer effect pass"), made("layer effect pass 2")],
            aside: [made("layer effect aside"), made("layer effect aside 2")],
            passes: std::sync::OnceLock::new(),
            instead: std::collections::HashMap::new(),
        }
    }

    pub(super) fn let_go(&mut self) {
        self.pair.iter_mut().chain(&mut self.between).chain(&mut self.aside).for_each(OnDemand::let_go);
    }

    pub(super) fn made(&self) -> impl Iterator<Item = &wgpu::Texture> {
        self.pair.iter().chain(&self.between).chain(&self.aside).filter_map(OnDemand::made)
    }

    /// The pair, for the layer to be drawn into as onto any stack.
    pub(super) fn stack<'a>(&'a self, gpu: &'a Gpu) -> super::Stack<'a> {
        let [first, second] = &self.pair;
        super::Stack { first: first.get(gpu), second: super::Second::OnDemand(second, gpu) }
    }
}

/// The most uniform slots a composite of a layer with `effects` takes beyond those of one without.
pub(super) fn slots(effects: &[LayerEffect]) -> usize {
    // (three passes at most, a blurred adjustment's eight, and one that mixes what they make)
    // (outlines far from the paint: one for each stride, one before and one after)
    let of = |e: &LayerEffect| match OwnEffect::named(&e.filter.filter) {
        Some(OwnEffect::Outline) => 4 + Rings::of(&e.filter).map_or(0, |r| r.strides().count()),
        _ if is_adjustment(&e.filter.filter) => 10,
        _ => 4,
    };
    if effects.is_empty() { 0 } else { 4 + effects.iter().map(of).sum::<usize>() }
}

/// How effect `e` goes with the layers clipped to its layer: as it is set, or as is usual for its kind.
/// What is about the paint goes over them; what changes it, under.
pub fn clip_way(e: &LayerEffect) -> EffectClip {
    use OwnEffect::{DropShadow, InnerGlow, InnerShadow, OuterGlow, Outline};
    match (e.clip, OwnEffect::named(&e.filter.filter)) {
        (EffectClip::Usual, Some(DropShadow | InnerShadow | OuterGlow | InnerGlow | Outline)) => EffectClip::Over,
        (EffectClip::Usual, _) => EffectClip::Under,
        (way, _) => way,
    }
}

/// Those of `effects` that go `way` with the layers clipped to theirs, in their order.
pub(super) fn going(effects: &[LayerEffect], way: EffectClip) -> Vec<LayerEffect> {
    effects.iter().filter(|e| e.shows() && clip_way(e) == way).cloned().collect()
}

impl Canvas {
    /// Layer `layer` shown with `effects` in place of its own until told otherwise (none: its own
    /// again), as they are being set or carried by a transform: the document isn't changed.
    pub fn show_effects(&mut self, layer: LayerId, effects: Option<Vec<LayerEffect>>) {
        let changed = match effects {
            Some(effects) => {
                self.effects.instead.get(&layer) != Some(&effects) && {
                    self.effects.instead.insert(layer, effects);
                    true
                }
            }
            None => self.effects.instead.remove(&layer).is_some(),
        };
        if changed {
            // (one not among the layers worked on is in a cache, which knows nothing of this)
            if !self.caches.as_ref().is_some_and(|c| c.live_layers.contains(&layer)) {
                self.let_go_caches(false);
            }
            self.dirty = self.full();
        }
    }

    /// Every layer shown with its own effects again.
    pub fn show_own_effects(&mut self) {
        let layers: Vec<LayerId> = self.effects.instead.keys().copied().collect();
        layers.into_iter().for_each(|l| self.show_effects(l, None));
    }

    /// The effects layer `layer` shows with.
    pub(super) fn effects_of<'a>(&'a self, layer: &'a procraft_engine::document::Layer) -> &'a [LayerEffect] {
        self.effects.instead.get(&layer.id).unwrap_or(&layer.effects)
    }

    /// Whether any of `effects` changes what is drawn: one that shows, and that the canvas has.
    pub(super) fn effects_show(&self, effects: &[LayerEffect]) -> bool {
        effects.iter().any(|e| self.effect_shows(e))
    }

    fn effect_shows(&self, e: &LayerEffect) -> bool {
        let kind = &e.filter.filter;
        e.shows() && (OwnEffect::named(kind).is_some() || is_adjustment(kind) || self.layer_filters.contains_key(kind))
    }

    /// How far a change to a layer reaches through its effects, canvas pixels; none: anywhere.
    pub(super) fn effects_reach(&self, effects: &[LayerEffect]) -> Option<u32> {
        let mut total = 0_u32;
        for e in effects.iter().filter(|e| e.shows()) {
            let reach = match OwnEffect::named(&e.filter.filter) {
                Some(own) => own.reach(&Values::of(&e.filter))?,
                None if is_adjustment(&e.filter.filter) => self.adjustment_reach(&e.filter)?,
                None => match self.layer_filters.get(&e.filter.filter) {
                    Some(program) => program.reach_of(&e.filter)?,
                    None => 0,
                },
            };
            total = total.saturating_add(reach);
        }
        Some(total)
    }

    /// Whether a layer of `doc` that shows has effects that do.
    pub(super) fn effects_in(&self, doc: &Document, ids: &[LayerId]) -> bool {
        ids.iter().any(|id| doc.layer(*id).is_some_and(|l| self.effects_show(self.effects_of(l))))
    }

    /// `input` run through `effects` of layer `layer` within each of `rects`; the view holding what
    /// comes of it. `at` says which of the pair `input` is, if it is one: what is made goes into the
    /// other. `first` is the place of the first of `effects` among all of the layer's.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_effects<'a>(
        &'a self,
        gpu: &'a Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
        rects: &[IRect],
        layer: LayerId,
        effects: &[LayerEffect],
        input: &'a wgpu::TextureView,
        at: Option<usize>,
    ) -> &'a wgpu::TextureView {
        let [first, second] = &self.effects.pair;
        let mut now = input;
        let mut at = at;
        for effect in effects.iter().filter(|e| self.effect_shows(e)) {
            let (texture, into) = if at == Some(0) { (second, 1) } else { (first, 0) };
            let target = texture.get(gpu).1;
            let part = effect.opacity.clamp(0.0, 1.0);
            // (one that shows in part is drawn aside, then mixed with what it was made of)
            let drawn = if part < 1.0 { self.filter_out.get(gpu).1 } else { target };
            match OwnEffect::named(&effect.filter.filter) {
                Some(own) => self.own_effect(gpu, encoder, uniforms, rects, own, (layer, effect), now, drawn),
                None if is_adjustment(&effect.filter.filter) => {
                    self.adjust_effect(gpu, encoder, uniforms, rects, (layer, effect), now, drawn);
                }
                None => self.filter_effect(gpu, encoder, uniforms, rects, (layer, effect), now, drawn),
            }
            if part < 1.0 {
                let offset = uniforms.push(&LayerUniform { opacity: part, ..Default::default() });
                let none = &self.stroke_view;
                let bind = self.quad(gpu, [drawn, none, none, now]);
                let mut pass = render_pass(encoder, "layer effect mixed", target, wgpu::LoadOp::Load);
                pass.set_pipeline(&self.pipelines.filter_layer);
                pass.set_bind_group(0, &bind, &[]);
                pass.set_bind_group(1, &self.uniform_bind, &[offset]);
                draw_within(&mut pass, rects);
            }
            now = target;
            at = Some(into);
        }
        now
    }

    /// A filter of the kind filter layers run, over `from` into `target`.
    #[allow(clippy::too_many_arguments)]
    fn filter_effect(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
        rects: &[IRect],
        (layer, effect): (LayerId, &LayerEffect),
        from: &wgpu::TextureView,
        target: &wgpu::TextureView,
    ) {
        let Some(program) = self.layer_filters.get(&effect.filter.filter) else { return };
        let [a, b] = program.values_in_two(&effect.filter);
        let reach = program.reach_of(&effect.filter).map_or(-1.0, |r| r as f32);
        let probe = PROBE_SIZE as f32;
        let size = [self.width as f32, self.height as f32, 0.0, 0.0];
        let offset = uniforms.push(&FilterUniform { a, b, size, c: [probe, probe, reach, 0.0] });
        let source = self.filter_source(&gpu.device, from);
        let before = self.filter_before(&gpu.device, Some((layer, effect.id)));
        let mut pass = render_pass(encoder, "layer effect", target, wgpu::LoadOp::Load);
        pass.set_pipeline(program.program.draw_pipeline());
        pass.set_bind_group(0, &source, &[]);
        pass.set_bind_group(1, &self.uniform_bind, &[offset]);
        pass.set_bind_group(2, &before, &[]);
        draw_in_pieces(&mut pass, rects, program.program.worst());
    }

    /// One of the canvas's own effects, over `from` into `target`.
    #[allow(clippy::too_many_arguments)]
    fn own_effect(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
        rects: &[IRect],
        own: OwnEffect,
        (layer, effect): (LayerId, &LayerEffect),
        from: &wgpu::TextureView,
        target: &wgpu::TextureView,
    ) {
        let passes = self.effects.passes.get_or_init(|| EffectPipelines::new(gpu, &self.pipelines.filter_layout));
        let filter = &effect.filter;
        if own == OwnEffect::Array {
            self.copies(gpu, encoder, uniforms, &passes.copy, filter, from, target);
            return;
        }
        if own == OwnEffect::Warp {
            self.warped(gpu, encoder, uniforms, passes, filter, from, target);
            return;
        }
        if own == OwnEffect::GradientFill {
            let (Some((g, inside)), Some(table)) = (Gradient::kept(filter), self.effect_table((layer, effect.id)))
            else {
                return;
            };
            let shape = [g.kind as u8 as f32, g.ends as u8 as f32, if inside { 1.0 } else { 0.0 }, 0.0];
            let values = ([g.from.x, g.from.y, g.to.x, g.to.y], shape);
            self.effect_pass(gpu, encoder, uniforms, rects, &passes.gradient, [from, table], target, values);
            return;
        }
        let v = Values::of(filter);
        if let (OwnEffect::Outline, Some(rings)) = (own, &v.rings) {
            self.rings(gpu, encoder, uniforms, rects, passes, (&v, rings), from, target);
            return;
        }
        let nothing = self.filter_before(&gpu.device, None);
        let mut pass = |pipeline: &wgpu::RenderPipeline,
                        source: &wgpu::TextureView,
                        other: &wgpu::TextureView,
                        into: &wgpu::TextureView,
                        way: [f32; 4]| {
            let offset = uniforms.push(&FilterUniform {
                a: v.colour,
                b: [v.offset[0], v.offset[1], v.size, 0.0],
                size: [self.width as f32, self.height as f32, 0.0, 0.0],
                c: way,
            });
            let bind = self.filter_source_with(&gpu.device, source, other);
            let mut pass = render_pass(encoder, "layer effect", into, wgpu::LoadOp::Load);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.set_bind_group(1, &self.uniform_bind, &[offset]);
            pass.set_bind_group(2, &nothing, &[]);
            draw_within(&mut pass, rects);
        };
        let none = &self.everything;
        let [one, two] = &self.effects.between;
        let across = [0.0, 0.0, 1.0, 0.0];
        let down = [1.0, 0.0, 1.0, 0.0];
        match own {
            OwnEffect::Blur => {
                let one = one.get(gpu).1;
                pass(&passes.blur, from, none, one, across);
                pass(&passes.blur, one, none, target, down);
            }
            OwnEffect::DropShadow | OwnEffect::InnerShadow | OwnEffect::OuterGlow | OwnEffect::InnerGlow => {
                let inside = matches!(own, OwnEffect::InnerShadow | OwnEffect::InnerGlow);
                // (a glow shows beyond the edge as strongly as it does at it)
                let gain = if matches!(own, OwnEffect::OuterGlow | OwnEffect::InnerGlow) { 1.8 } else { 1.0 };
                let (one, two) = (one.get(gpu).1, two.get(gpu).1);
                pass(&passes.blur, from, none, one, across);
                pass(&passes.blur, one, none, two, down);
                pass(&passes.cast, from, two, target, [0.0, if inside { 1.0 } else { 0.0 }, gain, 0.0]);
            }
            OwnEffect::Outline => {
                let one = one.get(gpu).1;
                let inside = if v.inside { 1.0 } else { 0.0 };
                pass(&passes.near, from, none, one, [0.0, inside, 0.0, 0.0]);
                pass(&passes.outline, from, one, target, [0.0, inside, 0.0, 0.0]);
            }
            OwnEffect::ColorFill => pass(&passes.colour, from, none, target, across),
            OwnEffect::Array | OwnEffect::Warp | OwnEffect::GradientFill => {}
        }
    }

    /// Outlines one round another, about what `from` shows or inside it.
    #[allow(clippy::too_many_arguments)]
    fn rings(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
        rects: &[IRect],
        passes: &EffectPipelines,
        (v, rings): (&Values, &Rings),
        from: &wgpu::TextureView,
        target: &wgpu::TextureView,
    ) {
        let nothing = self.filter_before(&gpu.device, None);
        let inside = if v.inside { 1.0 } else { 0.0 };
        let [r, g, b] = rings.last;
        let mut pass = |pipeline: &wgpu::RenderPipeline, other: &wgpu::TextureView, into: &wgpu::TextureView, shape| {
            let offset = uniforms.push(&FilterUniform {
                a: v.colour,
                b: shape,
                size: [self.width as f32, self.height as f32, rings.each, rings.fade],
                c: [r, inside, g, b],
            });
            let bind = self.filter_source_with(&gpu.device, from, other);
            let mut pass = render_pass(encoder, "layer effect", into, wgpu::LoadOp::Load);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.set_bind_group(1, &self.uniform_bind, &[offset]);
            pass.set_bind_group(2, &nothing, &[]);
            draw_within(&mut pass, rects);
        };
        let [one, two] = &self.effects.between;
        let none = &self.everything;
        if rings.reach <= NEAR_RINGS {
            let one = one.get(gpu).1;
            pass(&passes.near, none, one, [0.0, 0.0, rings.reach, 0.0]);
            pass(&passes.outlines, one, target, rings.shape);
            return;
        }
        let (mut read, mut write) = (two.get(gpu).1, one.get(gpu).1);
        pass(&passes.places, none, write, [0.0; 4]);
        for stride in rings.strides() {
            std::mem::swap(&mut read, &mut write);
            pass(&passes.spread, read, write, [0.0, 0.0, stride as f32, 0.0]);
        }
        pass(&passes.outlines_far, write, target, rings.shape);
    }

    /// One pass of an effect's over `views` into `target`, given `values`.
    #[allow(clippy::too_many_arguments)]
    fn effect_pass(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
        rects: &[IRect],
        pipeline: &wgpu::RenderPipeline,
        [source, other]: [&wgpu::TextureView; 2],
        target: &wgpu::TextureView,
        (a, b): ([f32; 4], [f32; 4]),
    ) {
        let size = [self.width as f32, self.height as f32, 0.0, 0.0];
        let offset = uniforms.push(&FilterUniform { a, b, size, c: [0.0; 4] });
        let bind = self.filter_source_with(&gpu.device, source, other);
        let nothing = self.filter_before(&gpu.device, None);
        let mut pass = render_pass(encoder, "layer effect", target, wgpu::LoadOp::Load);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.set_bind_group(1, &self.uniform_bind, &[offset]);
        pass.set_bind_group(2, &nothing, &[]);
        draw_within(&mut pass, rects);
    }

    /// Base `layer` of a clipping group, drawn into `view`, run through `effects`, those beside what is
    /// clipped to it, and kept for [`Canvas::with_aside`]: what is clipped to it goes on `view` meanwhile.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn keep_aside<'a>(
        &'a self,
        gpu: &'a Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
        rects: &[IRect],
        layer: LayerId,
        effects: &[LayerEffect],
        view: &'a wgpu::TextureView,
    ) {
        let made = self.run_effects(gpu, encoder, uniforms, rects, layer, effects, view, None);
        let passes = self.effects.passes.get_or_init(|| EffectPipelines::new(gpu, &self.pipelines.filter_layout));
        let kept = self.effects.aside[0].get(gpu).1;
        // (nothing clipped yet: as it is)
        self.effect_pass(gpu, encoder, uniforms, rects, &passes.aside, [made, made], kept, ([0.0; 4], [0.0; 4]));
    }

    /// What [`Canvas::keep_aside`] kept, with `view`, the group without it, over it.
    pub(super) fn with_aside<'a>(
        &'a self,
        gpu: &'a Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
        rects: &[IRect],
        view: &wgpu::TextureView,
    ) -> &'a wgpu::TextureView {
        let passes = self.effects.passes.get_or_init(|| EffectPipelines::new(gpu, &self.pipelines.filter_layout));
        let [kept, with] = &self.effects.aside;
        let (kept, with) = (kept.get(gpu).1, with.get(gpu).1);
        self.effect_pass(gpu, encoder, uniforms, rects, &passes.aside, [kept, view], with, ([0.0; 4], [0.0; 4]));
        with
    }

    /// The copies of `from` array `filter` sets out, each over those before it, the first where it is,
    /// into `target`.
    #[allow(clippy::too_many_arguments)]
    fn copies(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
        copy: &wgpu::RenderPipeline,
        filter: &LayerFilter,
        from: &wgpu::TextureView,
        target: &wgpu::TextureView,
    ) {
        let bind = self.filter_source(&gpu.device, from);
        let nothing = self.filter_before(&gpu.device, None);
        let copies = array::Array::kept(filter).map(|(a, middle)| a.copies(middle)).unwrap_or_default();
        let (w, h) = (self.width as f32, self.height as f32);
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        let mut pass = render_pass(encoder, "layer array", target, clear);
        pass.set_pipeline(copy);
        pass.set_bind_group(0, &bind, &[]);
        pass.set_bind_group(2, &nothing, &[]);
        let mut laid: Vec<[f32; 8]> = Vec::with_capacity(copies.len());
        for (m, shows) in copies {
            // (one only moved lands on whole pixels: as sharp as what it is of)
            let moved = (m.a - 1.0).abs() + m.b.abs() + m.c.abs() + (m.d - 1.0).abs() < 1e-6;
            let (e, f) = if moved { (m.e.round(), m.f.round()) } else { (m.e, m.f) };
            if ![m.a, m.b, m.c, m.d, e, f, shows].iter().all(|v| v.is_finite()) {
                continue;
            }
            laid.push([m.a, m.b, m.c, m.d, e, f, shows.clamp(0.0, 1.0), 0.0]);
        }
        let Ok(count) = u32::try_from(laid.len()) else { return };
        if count == 0 {
            return;
        }
        let bytes: &[u8] = bytemuck::cast_slice(&laid);
        let places = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("layer array copies"),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        gpu.queue.write_buffer(&places, 0, bytes);
        let size = [w, h, 0.0, 0.0];
        let offset = uniforms.push(&FilterUniform { a: size, b: [0.0; 4], size, c: [0.0; 4] });
        pass.set_bind_group(1, &self.uniform_bind, &[offset]);
        pass.set_vertex_buffer(0, places.slice(..));
        pass.draw(0..4, 0..count);
    }

    /// `from` bent as warp `filter` has it, into `target`; as it is where that is none.
    #[allow(clippy::too_many_arguments)]
    fn warped(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
        passes: &EffectPipelines,
        filter: &LayerFilter,
        from: &wgpu::TextureView,
        target: &wgpu::TextureView,
    ) {
        let warp = MeshWarp::kept(filter);
        let back = warp.as_ref().and_then(|w| w.over.inverse());
        // (with none, all of it lies off the grid)
        let b = back.unwrap_or(procraft_engine::geom::Affine { a: 0.0, b: 0.0, c: 0.0, d: 0.0, e: -1.0, f: -1.0 });
        let bind = self.filter_source(&gpu.device, from);
        let nothing = self.filter_before(&gpu.device, None);
        let offset = uniforms.push(&FilterUniform {
            a: [b.a, b.b, b.c, b.d],
            b: [b.e, b.f, 0.0, 0.0],
            size: [self.width as f32, self.height as f32, 0.0, 0.0],
            c: [0.0; 4],
        });
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        let mut pass = render_pass(encoder, "layer warp", target, clear);
        pass.set_bind_group(0, &bind, &[]);
        pass.set_bind_group(1, &self.uniform_bind, &[offset]);
        pass.set_bind_group(2, &nothing, &[]);
        pass.set_pipeline(&passes.beside_warp);
        pass.draw(0..3, 0..1);
        let corners = warp.filter(|_| back.is_some()).map(|w| w.triangles()).unwrap_or_default();
        let whole = corners.iter().flatten().all(|v| v.is_finite());
        let Some(count) = u32::try_from(corners.len()).ok().filter(|n| *n > 0 && whole) else { return };
        let bytes: &[u8] = bytemuck::cast_slice(&corners);
        let places = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("layer warp corners"),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        gpu.queue.write_buffer(&places, 0, bytes);
        pass.set_pipeline(&passes.warp);
        pass.set_vertex_buffer(0, places.slice(..));
        pass.draw(0..count, 0..1);
    }

    /// Layer `layer` of `doc` made what it shows: through its mask and its effects, its pixels
    /// written over. The caller takes the two off it in the document.
    pub(super) fn bake_effects(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &mut UniformData,
        doc: &Document,
        (layer, only): (LayerId, Option<u32>),
    ) -> Option<super::Snapshot> {
        let settings = doc.layer(layer)?;
        let target = self.layers.get(&layer)?;
        let snapshot = self.snapshot(gpu, encoder, layer, self.full());
        let mask = doc.mask_of(layer).filter(|m| doc.layer(*m).is_some_and(|l| l.visible));
        if mask.is_some() {
            self.redraw_in_place(gpu, encoder, uniforms, layer, mask, 1.0)?;
        }
        let full = self.full();
        let effects: Vec<LayerEffect> =
            settings.effects.iter().filter(|e| only.is_none_or(|id| id == e.id)).cloned().collect();
        let made = self.run_effects(gpu, encoder, uniforms, &[full], layer, &effects, &target.view, None);
        // which texture that is
        let pair = self.effects.pair.iter().find(|t| t.made.get().is_some_and(|(_, view)| std::ptr::eq(view, made)));
        if let Some(texture) = pair.and_then(OnDemand::made) {
            let size = extent(self.width, self.height);
            gpu.copy_texture_to_texture(encoder, copy_at(texture, 0, 0), copy_at(&target.texture, 0, 0), size);
        }
        snapshot
    }

    /// The lists the editors of `doc`'s layers' effects set (curves, a gradient), each with the
    /// layer and the effect it is for.
    pub(super) fn effect_tables(&self, doc: &Document) -> Vec<((LayerId, u32), LayerFilter, String, FilterTable)> {
        let of = |id: LayerId, e: &LayerEffect| {
            let (key, table) = match e.filter.filter.as_str() {
                kinds::CURVES => ("curves".to_owned(), FilterTable::AllCurves),
                gradient_fill::EFFECT => ("stops".to_owned(), FilterTable::Fill),
                kinds::GRADIENT => ("gradient".to_owned(), FilterTable::Tones),
                kind => self.layer_filters.get(kind)?.table.clone()?,
            };
            Some(((id, e.id), e.filter.clone(), key, table))
        };
        doc.layers().iter().flat_map(|l| self.effects_of(l).iter().filter_map(move |e| of(l.id, e))).collect()
    }
}
