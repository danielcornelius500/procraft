//! Layers whose pixels are a shape (`procraft_engine::shape`): changed at any time after they were drawn, put
//! together and taken apart. (The desktop's; not in the apps' bindings.)

use procraft_engine::document::{Document, LayerFilter, LayerId, LayerKind};
use procraft_engine::geom::{Affine, IRect, Vec2};
use procraft_engine::gradient_fill::Gradient;
use procraft_engine::shape::{Combine, LayerShape};

use crate::drawn_on::cut;
use crate::layer_ops::{mask_part, mask_rect};
use crate::{CanvasSession, State};

const EDIT: &str = crate::message!("edit shape");
const COMBINE: &str = crate::message!("combine shapes");
const SEPARATE: &str = crate::message!("separate shapes");

/// The gradient a shape is filled with, asked for as its layer's effect.
pub(crate) const SHAPE_GRADIENT: u32 = u32::MAX - 1;

/// A shape being changed: its layer's pixels are set aside until that ends, in one step.
pub(crate) struct ShapeEdit {
    layer: LayerId,
    pub(crate) before: Document,
    /// Where it was drawn last, and as what.
    drawn: IRect,
    drawn_as: LayerShape,
}

/// Why shapes weren't combined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotCombined {
    /// Fewer than two are chosen.
    Few,
    /// One chosen is no shape, or has been painted on.
    Painted,
    Locked,
    /// Too many figures for one shape.
    Many,
}

/// A shape to be drawn into its layer, on any thread, then put there.
pub struct ShapeDraw {
    layer: LayerId,
    shape: LayerShape,
    region: IRect,
    drawn: IRect,
}

impl ShapeDraw {
    /// How many pixels it draws.
    pub fn area(&self) -> u64 {
        self.region.area()
    }

    pub fn draw(self) -> (ShapeDraw, Vec<u8>) {
        let part = drawn(&self.shape, self.region);
        (self, part)
    }
}

/// `shape` within `rect`.
fn drawn(shape: &LayerShape, rect: IRect) -> Vec<u8> {
    shape.draw(Vec2::new(rect.x0 as f32, rect.y0 as f32), 1.0, rect.width(), rect.height())
}

impl State {
    fn whole(&self) -> IRect {
        IRect::from_size(self.doc.width(), self.doc.height())
    }

    /// The shape layer `id` is, as long as its pixels are what that draws.
    pub(crate) fn shape_of(&mut self, id: LayerId) -> Option<LayerShape> {
        let layer = self.doc.layer(id)?;
        if layer.link.is_some() || layer.kind != LayerKind::Paint || self.scene.is_some() {
            return None;
        }
        let shape = layer.shape.clone()?;
        let painted = self.painted_box(id)?;
        let rect = shape.reach().union(painted).intersect(self.whole());
        let part = self.layer_part(id, rect)?;
        shape.drawn_as(rect, &part)
    }

    /// Shapes on `layers` carried by `m` as their pixels were (shown within `shown`), and drawn again there:
    /// sharp, however they were sized and turned. Where they were drawn.
    pub(crate) fn carry_shapes(&mut self, layers: &[(LayerId, LayerShape)], m: Affine, shown: IRect) -> Option<IRect> {
        let mut all: Option<IRect> = None;
        for (id, shape) in layers {
            let Some(to) = shape.transformed(m) else { continue };
            let region = shown.union(to.reach()).intersect(self.whole());
            if !self.doc.set_shape(*id, Some(to.clone())) || region.is_empty() {
                continue;
            }
            self.put_shape(*id, region, drawn(&to, region));
            all = Some(all.map_or(region, |a| a.union(region)));
        }
        all
    }

    fn put_shape(&mut self, id: LayerId, region: IRect, part: Vec<u8>) {
        if let Some(canvas) = self.canvas.as_mut() {
            let (x, y) = (region.x0.max(0) as u32, region.y0.max(0) as u32);
            canvas.put_layer_region(id, x, y, region.width(), region.height(), part);
        }
    }
}

impl CanvasSession {
    /// `shape` on a new layer called `name`, over the current one; its id, or none if there is no room for
    /// the layer or nothing of it is on the canvas. Where something is selected it is painted there alone,
    /// and is paint (a gradient in it the layer's effect, an outline over that on a layer called `outline`).
    pub fn draw_shape(&self, shape: &LayerShape, name: &str, outline: &str) -> Option<u64> {
        self.keep_text_and_fill();
        let (mask, full) = {
            let mut st = self.shared.lock();
            (st.reach_selection(), st.whole())
        };
        let rect = shape.reach().intersect(full);
        let rect = mask.as_ref().map_or(Some(rect), |m| mask_rect(m).map(|m| m.intersect(rect)));
        let rect = rect.filter(|r| !r.is_empty())?;
        let new = |name: &str, shape: LayerShape, effect: Option<LayerFilter>| {
            let mut part = drawn(&shape, rect);
            if let Some(mask) = &mask {
                cut(&mut part, &mask_part(mask, rect));
            }
            crate::drawn_on::NewLayer { name: name.to_owned(), part, effect, shape: mask.is_none().then_some(shape) }
        };
        let gradient = shape.gradient.as_ref().filter(|_| mask.is_some()).map(|g| g.filter.clone());
        let mut layers = Vec::new();
        match gradient {
            Some(filter) => {
                const WHITE: Option<u32> = Some(0xFF_FFFF);
                let plain = LayerShape { gradient: None, ..shape.clone() };
                let on_line = shape.fill.is_none();
                let taken = if on_line {
                    LayerShape { outline: WHITE, ..plain.clone() }
                } else {
                    LayerShape { fill: WHITE, outline: None, ..plain.clone() }
                };
                layers.push(new(name, taken, Some(filter)));
                if !on_line && shape.outline.is_some() {
                    layers.push(new(outline, LayerShape { fill: None, ..plain }, None));
                }
            }
            None => layers.push(new(name, shape.clone(), None)),
        }
        self.draw_on_new_layers(crate::message!("add shape"), rect, layers)
    }

    /// The layers drawn as shapes, painted on since or not.
    pub fn shape_layers(&self) -> Vec<u64> {
        self.shared.lock().doc.layers().iter().filter(|l| l.shape.is_some()).map(|l| l.id.0).collect()
    }

    /// The shape layer `id` is, if it still is one.
    pub fn shape_on(&self, id: u64) -> Option<LayerShape> {
        let mut st = self.shared.lock();
        st.flush();
        st.shape_of(LayerId(id))
    }

    /// The topmost shape there is at `p` (within `slack` of its line, canvas pixels) that can be changed.
    pub fn shape_at(&self, p: Vec2, slack: f32) -> Option<u64> {
        let found: Vec<LayerId> = {
            let st = self.shared.lock();
            let takes = |l: &procraft_engine::document::Layer| l.shape.as_ref().is_some_and(|s| s.takes(p, slack));
            let layers = st.doc.layers().iter().rev();
            layers.filter(|l| st.doc.in_picture(l.id) && !st.doc.is_locked(l.id) && takes(l)).map(|l| l.id).collect()
        };
        let mut st = self.shared.lock();
        st.flush();
        found.into_iter().find(|id| st.shape_of(*id).is_some()).map(|id| id.0)
    }

    /// Begins changing layer `id`'s shape, and makes the layer the current one; the shape as it is. None if
    /// it is none any more, or is locked. Ended with [`Self::shape_end`].
    pub fn shape_begin(&self, id: u64) -> Option<LayerShape> {
        self.keep_text_and_fill();
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        st.flush();
        let layer = LayerId(id);
        if st.doc.is_locked(layer) {
            return None;
        }
        let shape = st.shape_of(layer)?;
        let before = st.doc.clone();
        st.doc.set_current(layer);
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.hold_layer(layer);
        }
        let drawn = shape.reach().intersect(st.whole());
        // (filled anew since: what it was drawn from says so too)
        st.doc.set_shape(layer, Some(shape.clone()));
        st.shape_edit = Some(ShapeEdit { layer, before, drawn, drawn_as: shape.clone() });
        st.revision += 1;
        self.shared.frame(st);
        Some(shape)
    }

    /// The layer whose shape is being changed.
    pub fn shape_editing(&self) -> Option<u64> {
        self.shared.lock().shape_edit.as_ref().map(|e| e.layer.0)
    }

    /// The shape being changed is `shape` now; drawn by [`Self::shape_draw_start`].
    pub fn set_shape(&self, shape: &LayerShape) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(layer) = st.shape_edit.as_ref().map(|e| e.layer) else { return false };
        st.revision += 1;
        st.doc.set_shape(layer, Some(shape.clone()))
    }

    /// The shape being changed, to be drawn as it is now; none if it is drawn already.
    pub fn shape_draw_start(&self) -> Option<ShapeDraw> {
        let st = self.shared.lock();
        let edit = st.shape_edit.as_ref()?;
        let shape = st.doc.layer(edit.layer)?.shape.clone().filter(|s| *s != edit.drawn_as)?;
        let now = shape.reach().intersect(st.whole());
        Some(ShapeDraw { layer: edit.layer, shape, region: edit.drawn.union(now), drawn: now })
    }

    /// Puts what was drawn into its layer, unless another is edited now, or this was drawn over since.
    pub fn shape_draw_put(&self, (job, part): (ShapeDraw, Vec<u8>)) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(edit) = st.shape_edit.as_mut().filter(|e| e.layer == job.layer) else { return false };
        // (what was drawn before it and it doesn't cover: one drawn after it began)
        if edit.drawn.union(job.region) != job.region && !edit.drawn.is_empty() {
            return false;
        }
        (edit.drawn, edit.drawn_as) = (job.drawn, job.shape);
        if !job.region.is_empty() {
            st.put_shape(job.layer, job.region, part);
        }
        self.shared.frame(st);
        true
    }

    /// Ends changing a shape: what was changed is one step (`keep`), or as it was.
    pub fn shape_end(&self, keep: bool) {
        if keep && let Some(job) = self.shape_draw_start() {
            self.shape_draw_put(job.draw());
        }
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(ShapeEdit { layer, before, .. }) = st.shape_edit.take() else { return };
        let of = |d: &Document| d.layer(layer).and_then(|l| l.shape.clone());
        let keep = keep && of(&before) != of(&st.doc);
        if let Some(canvas) = st.canvas.as_mut() {
            if keep {
                canvas.name_next_step(EDIT);
            }
            canvas.release_layer(keep, keep.then(|| before.clone()));
        }
        if !keep {
            let edited = std::mem::replace(&mut st.doc, before);
            st.doc.keep_ids_from(&edited);
            st.doc.set_current(layer);
        }
        st.revision += 1;
        self.shared.frame(st);
    }

    /// Layers `ids`, all shapes, made one going `way`: on the lowest's layer, painted as that is, each still
    /// to be changed. One step.
    pub fn combine_shapes(&self, ids: &[u64], way: Combine) -> Result<u64, NotCombined> {
        self.keep_text_and_fill();
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        st.flush();
        let order: Vec<LayerId> = st.doc.layers().iter().map(|l| l.id).filter(|id| ids.contains(&id.0)).collect();
        let (&base, over) = order.split_first().ok_or(NotCombined::Few)?;
        if over.is_empty() {
            return Err(NotCombined::Few);
        }
        if order.iter().any(|id| st.doc.is_locked(*id)) {
            return Err(NotCombined::Locked);
        }
        let mut shape = st.shape_of(base).ok_or(NotCombined::Painted)?;
        let mut region = shape.reach();
        for id in over {
            let other = st.shape_of(*id).ok_or(NotCombined::Painted)?;
            if !shape.combine(&other, way) {
                return Err(NotCombined::Many);
            }
        }
        region = region.union(shape.reach()).intersect(st.whole());
        let before = st.doc.clone();
        over.iter().for_each(|id| _ = st.doc.delete_layer(*id));
        st.doc.set_shape(base, Some(shape.clone()));
        st.doc.set_current(base);
        self.write_shapes(st, COMBINE, before, vec![(base, region, drawn(&shape, region))]);
        Ok(base.0)
    }

    /// The figures of layer `id`'s shape each on a layer of its own, one over the other: one step. How many;
    /// none if there is but one, or no room for them.
    pub fn separate_shapes(&self, id: u64) -> Option<usize> {
        self.keep_text_and_fill();
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        st.flush();
        let layer = LayerId(id);
        let shape = st.shape_of(layer).filter(|s| s.parts.len() > 1 && !st.doc.is_locked(layer))?;
        let apart = shape.apart();
        if !st.doc.has_room(apart.len() - 1) {
            return None;
        }
        let before = st.doc.clone();
        let name = st.doc.layer(layer)?.name.clone();
        let (count, whole) = (apart.len(), st.whole());
        st.doc.set_current(layer);
        let mut parts = Vec::with_capacity(count);
        for (i, one) in apart.into_iter().enumerate() {
            let on = if i == 0 { layer } else { st.doc.add_layer() };
            if i > 0 {
                st.doc.rename(on, &format!("{name} {}", i + 1));
            }
            let old = if i == 0 { shape.reach() } else { IRect::EMPTY };
            let region = one.reach().union(old).intersect(whole);
            parts.push((on, region, drawn(&one, region)));
            st.doc.set_shape(on, Some(one));
        }
        self.write_shapes(st, SEPARATE, before, parts);
        Some(count)
    }

    fn write_shapes(&self, st: &mut State, step: &str, before: Document, parts: Vec<(LayerId, IRect, Vec<u8>)>) {
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.name_next_step(step);
            canvas.write_layer_parts_and_document(parts, before);
        }
        st.revision += 1;
        self.shared.frame(st);
    }

    /// The gradient layer `layer` is filled with as a shape.
    pub(crate) fn shape_gradient(&self, layer: u64) -> Option<Gradient> {
        self.shape_on(layer)?.gradient()
    }

    /// Layer `layer`'s shape filled with `gradient` where that lies, to be seen until it is kept.
    pub(crate) fn show_shape_gradient(&self, layer: u64, gradient: &Gradient) {
        if self.shape_editing() != Some(layer) && self.shape_begin(layer).is_none() {
            return;
        }
        let shape = self.shared.lock().doc.layer(LayerId(layer)).and_then(|l| l.shape.clone());
        if let Some(mut shape) = shape {
            shape.fill_with(gradient, None);
            self.set_shape(&shape);
        }
    }
}
