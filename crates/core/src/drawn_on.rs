//! Shapes and gradients drawn onto the canvas as they were set out on it: a shape on a layer of its
//! own, a gradient on the current layer or a new one, each one undo step and only where something is
//! selected, if anything is. (The desktop's; not in the apps' bindings.)

use procraft_engine::array;
use procraft_engine::document::{LayerFilter, LayerId, LayerKind};
use procraft_engine::figure::{Figure, Paint};
use procraft_engine::geom::{Affine, IRect, Vec2};
use procraft_engine::gradient_fill::Gradient;

use crate::CanvasSession;
use crate::layer_ops::{mask_part, mask_rect};

/// How far what is drawn takes at each place, the canvas made small: 255 wholly, 0 not at all.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnReach {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl DrawnReach {
    /// At (`u`, `v`), each 0..1 across the canvas.
    pub fn at(&self, u: f32, v: f32) -> u8 {
        let x = ((u * self.width as f32) as u32).min(self.width.saturating_sub(1));
        let y = ((v * self.height as f32) as u32).min(self.height.saturating_sub(1));
        self.data.get(y as usize * self.width as usize + x as usize).copied().unwrap_or(0)
    }
}

fn cut(pixels: &mut [u8], by: &[u8]) {
    for (px, &m) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(by) {
        for c in px {
            *c = ((u16::from(*c) * u16::from(m) + 127) / 255) as u8;
        }
    }
}

impl crate::State {
    /// The canvas's size while it is painted as a seamless tile.
    pub(crate) fn tile_size(&self) -> Option<[f32; 2]> {
        self.seamless.then(|| [self.doc.width() as f32, self.doc.height() as f32])
    }
}

impl CanvasSession {
    /// The canvas painted as a seamless tile, or not: the window shows it again on every side, and
    /// a stroke that goes off one side comes in at the other, wherever it is drawn. A way of seeing
    /// and painting the artwork, not part of it.
    pub fn set_seamless(&self, on: bool) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.seamless = on;
        st.doc.guide.tile = st.tile_size();
        self.shared.frame(st);
    }

    pub fn seamless(&self) -> bool {
        self.shared.lock().seamless
    }

    /// Where something drawn on the current layer (or, `new_layer`, on one of its own) would show:
    /// what is selected, and what is painted if the layer's alpha is locked; none if everywhere.
    /// No side longer than `longest`.
    pub fn drawn_reach(&self, new_layer: bool, longest: u32) -> Option<DrawnReach> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let (w, h) = (st.doc.width(), st.doc.height());
        let mask = st.reach_selection();
        let id = st.doc.current();
        let locked = !new_layer && st.doc.layer(id).is_some_and(|l| l.alpha_lock);
        let whole = IRect::from_size(w, h);
        let painted = if locked { st.layer_part(id, whole) } else { None };
        if mask.is_none() && painted.is_none() {
            return None;
        }
        drop(guard);
        let k = (longest.max(1) as f32 / w.max(h).max(1) as f32).min(1.0);
        let (sw, sh) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
        let mut data = Vec::with_capacity(sw as usize * sh as usize);
        for y in 0..sh {
            let row = (u64::from(y) * u64::from(h) / u64::from(sh)) as usize * w as usize;
            for x in 0..sw {
                let at = row + (u64::from(x) * u64::from(w) / u64::from(sw)) as usize;
                let m = mask.as_ref().map_or(255, |m| m.data.get(at).copied().unwrap_or(0));
                let a = painted.as_ref().map_or(255, |p| p.get(at * 4 + 3).copied().unwrap_or(0));
                data.push(((u16::from(m) * u16::from(a) + 127) / 255) as u8);
            }
        }
        Some(DrawnReach { width: sw, height: sh, data })
    }

    /// The least and most corners of what is painted on layer `id` (none: the current one), if anything is.
    pub fn painted_corners(&self, id: Option<u64>) -> Option<(Vec2, Vec2)> {
        let mut st = self.shared.lock();
        let id = id.map_or(st.doc.current(), LayerId);
        let r = st.painted_box(id).filter(|r| !r.is_empty())?;
        Some((Vec2::new(r.x0 as f32, r.y0 as f32), Vec2::new(r.x1 as f32, r.y1 as f32)))
    }

    /// Whether the current layer can be painted on as it is (else a gradient takes a new one).
    pub fn paints_current(&self) -> bool {
        let st = self.shared.lock();
        let id = st.doc.current();
        !st.doc.is_locked(id) && st.doc.layer(id).is_some_and(|l| l.kind != LayerKind::Group && !l.drawn_from_data())
    }

    /// `figure` painted with `paint` on a new layer called `name`, over the current one; its id, or
    /// none if there is no room for the layer or nothing of it is on the canvas. With a `gradient` it is
    /// filled with that (only outlined, its outline is), kept as the layer's effect to be changed later,
    /// and an outline round a fill goes on a layer over it called `outline`.
    pub fn draw_figure(
        &self,
        figure: &Figure,
        paint: &Paint,
        name: &str,
        gradient: Option<(&Gradient, &str)>,
    ) -> Option<u64> {
        self.keep_text_and_fill();
        let (mask, full) = {
            let mut st = self.shared.lock();
            (st.reach_selection(), IRect::from_size(st.doc.width(), st.doc.height()))
        };
        let (lo, hi) = figure.bounds(paint);
        let rect = IRect::new(
            lo.x.floor() as i32 - 1,
            lo.y.floor() as i32 - 1,
            hi.x.ceil() as i32 + 1,
            hi.y.ceil() as i32 + 1,
        )
        .intersect(full);
        let rect = mask.as_ref().map_or(Some(rect), |m| mask_rect(m).map(|m| m.intersect(rect)));
        let rect = rect.filter(|r| !r.is_empty())?;
        let from = Vec2::new(rect.x0 as f32, rect.y0 as f32);
        let drawn = |paint: &Paint| {
            let mut part = figure.draw(paint, from, 1.0, rect.width(), rect.height());
            if let Some(mask) = &mask {
                cut(&mut part, &mask_part(mask, rect));
            }
            part
        };
        let mut layers = Vec::new();
        match gradient {
            Some((gradient, outline)) => {
                let (filled, over) = paint.apart();
                let filter = crate::layer_effects::gradient_filter(gradient, true);
                layers.push(NewLayer { name: name.to_owned(), part: drawn(&filled), effect: Some(filter) });
                layers.extend(over.map(|p| NewLayer { name: outline.to_owned(), part: drawn(&p), effect: None }));
            }
            None => layers.push(NewLayer { name: name.to_owned(), part: drawn(paint), effect: None }),
        }
        self.draw_on_new_layers(crate::message!("add shape"), rect, layers)
    }

    /// `gradient` over what the current layer holds, or (`new_layer`, its name) on one of its own;
    /// false if it took nothing.
    pub fn draw_gradient(&self, gradient: &Gradient, new_layer: Option<&str>) -> bool {
        self.keep_text_and_fill();
        let step = crate::message!("gradient fill");
        let (mask, rect, id, alpha_lock) = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            st.finish_stroke();
            st.settle();
            let id = st.doc.current();
            let Some(layer) = st.doc.layer(id).cloned() else { return false };
            if new_layer.is_none()
                && (st.doc.is_locked(id) || layer.drawn_from_data() || layer.kind == LayerKind::Group)
            {
                return false;
            }
            let alpha_lock = new_layer.is_none() && layer.alpha_lock;
            let whole = IRect::from_size(st.doc.width(), st.doc.height());
            let mask = st.reach_selection();
            let selected = mask.as_ref().map_or(Some(whole), mask_rect);
            let painted = if alpha_lock { st.painted_box(id) } else { Some(whole) };
            let rect = selected.zip(painted).map(|(a, b)| a.intersect(b)).filter(|r| !r.is_empty());
            let Some(rect) = rect else { return false };
            (mask, rect, id, alpha_lock)
        };
        // (worked out with nothing held: the canvas goes on being shown)
        let mut part = vec![[0u8; 4]; rect.width() as usize * rect.height() as usize];
        gradient.draw(Vec2::new(rect.x0 as f32, rect.y0 as f32), 1.0, rect.width(), &mut part);
        let mut part = part.into_flattened();
        if let Some(mask) = &mask {
            cut(&mut part, &mask_part(mask, rect));
        }
        if let Some(name) = new_layer {
            let layer = NewLayer { name: name.to_owned(), part, effect: None };
            return self.draw_on_new_layers(step, rect, vec![layer]).is_some();
        }
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        // where it hides what was there, that needn't be read back
        let covers = !alpha_lock && part.as_chunks::<4>().0.iter().all(|px| px[3] == 255);
        if !covers {
            let Some(under) = st.layer_part(id, rect) else { return false };
            for (px, under) in part.as_chunks_mut::<4>().0.iter_mut().zip(under.as_chunks::<4>().0) {
                let (a, b) = (u32::from(px[3]), u32::from(under[3]));
                for (c, u) in px.iter_mut().zip(under) {
                    let over = if alpha_lock { (u32::from(*c) * b + 127) / 255 } else { u32::from(*c) };
                    *c = (over + (u32::from(*u) * (255 - a) + 127) / 255).min(255) as u8;
                }
                if alpha_lock {
                    px[3] = under[3];
                    px.iter_mut().for_each(|c| *c = (*c).min(under[3]));
                }
            }
        }
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.name_next_step(step);
        }
        st.rewrite_layer(id, rect, part);
        self.shared.frame(st);
        true
    }

    /// `layers` added over the current layer, the first the lowest and made current, each with what is
    /// painted on it at `rect`: one step; the first's id.
    fn draw_on_new_layers(&self, step: &str, rect: IRect, layers: Vec<NewLayer>) -> Option<u64> {
        let ids = self.change(step, |d| {
            d.has_room(layers.len()).then(|| {
                let add = |l: &NewLayer| {
                    let id = d.add_layer();
                    d.rename(id, &l.name);
                    if let Some(effect) = &l.effect {
                        d.add_effect(id, effect.clone());
                    }
                    id
                };
                let ids: Vec<LayerId> = layers.iter().map(add).collect();
                if let Some(first) = ids.first() {
                    d.set_current(*first);
                }
                ids
            })
        })?;
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) {
            for (id, layer) in ids.iter().zip(&layers) {
                canvas.upload_layer_part(gpu, *id, rect, &layer.part).ok()?;
            }
        }
        st.revision += 1;
        self.shared.frame(st);
        ids.first().map(|id| id.0)
    }
}

/// A layer to be added: what it is called, what is painted on it (premultiplied RGBA8), and its effect.
struct NewLayer {
    name: String,
    part: Vec<u8>,
    effect: Option<LayerFilter>,
}

/// What an array repeats: what is painted on the current layer (where something is selected, only
/// that), and where it lies.
pub struct ArrayOf {
    pub rect: IRect,
    /// Premultiplied RGBA8.
    pub pixels: Vec<[u8; 4]>,
}

impl CanvasSession {
    /// What an array of the current layer repeats; none with nothing painted there.
    pub fn array_of(&self) -> Option<ArrayOf> {
        self.keep_text_and_fill();
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let id = st.doc.current();
        let mask = st.reach_selection();
        let painted = st.painted_box(id)?;
        let rect = mask.as_ref().map_or(Some(painted), |m| mask_rect(m).map(|r| r.intersect(painted)))?;
        if rect.is_empty() {
            return None;
        }
        let mut part = st.layer_part(id, rect)?;
        drop(guard);
        if let Some(mask) = &mask {
            cut(&mut part, &mask_part(mask, rect));
        }
        Some(ArrayOf { rect, pixels: part.as_chunks::<4>().0.to_vec() })
    }

    /// `of` painted again at each of `copies` but the first (itself), over the current layer or
    /// (`own_layers`, or on one that can't be painted on) each on a new layer named as its own with a
    /// number. One undo step; how many layers it added, or none if it couldn't be done.
    pub fn draw_array(&self, of: &ArrayOf, copies: &[(Affine, f32)], own_layers: bool) -> Option<usize> {
        self.keep_text_and_fill();
        let step = crate::message!("array");
        let full = {
            let st = self.shared.lock();
            IRect::from_size(st.doc.width(), st.doc.height())
        };
        let copies = copies.get(1..).unwrap_or_default();
        let drawn = |copies: &[(Affine, f32)], under: Option<Vec<u8>>, rect: IRect| -> Vec<u8> {
            let mut out = under.map_or_else(
                || vec![[0u8; 4]; rect.width() as usize * rect.height() as usize],
                |u| u.as_chunks::<4>().0.to_vec(),
            );
            array::draw(&mut out, rect, &of.pixels, of.rect, copies);
            out.into_flattened()
        };
        if !own_layers && self.paints_current() {
            let rect = array::reach(of.rect, copies, full);
            if rect.is_empty() {
                return Some(0);
            }
            let (id, under) = {
                let mut st = self.shared.lock();
                let id = st.doc.current();
                (id, st.layer_part(id, rect)?)
            };
            let part = drawn(copies, Some(under), rect);
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            if let Some(canvas) = st.canvas.as_mut() {
                canvas.name_next_step(step);
            }
            st.rewrite_layer(id, rect, part);
            self.shared.frame(st);
            return Some(0);
        }
        // a layer each, or one for them all on a layer that can't be painted on
        let lots: Vec<(&[(Affine, f32)], IRect)> = if own_layers {
            copies.chunks(1).map(|c| (c, array::reach(of.rect, c, full))).filter(|(_, r)| !r.is_empty()).collect()
        } else {
            vec![(copies, array::reach(of.rect, copies, full))].into_iter().filter(|(_, r)| !r.is_empty()).collect()
        };
        if lots.is_empty() {
            return Some(0);
        }
        let ids: Vec<u64> = self.change(step, |d| {
            let name = d.layer(d.current()).map(|l| l.name.clone()).unwrap_or_default();
            d.has_room(lots.len()).then(|| {
                (0..lots.len())
                    .map(|i| {
                        let id = d.add_layer();
                        d.rename(id, &if lots.len() > 1 { format!("{name} {}", i + 2) } else { name.clone() });
                        id.0
                    })
                    .collect()
            })
        })?;
        for (id, (copies, rect)) in ids.iter().zip(&lots) {
            let part = drawn(copies, None, *rect);
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            if let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) {
                canvas.upload_layer_part(gpu, LayerId(*id), *rect, &part).ok()?;
            }
            st.revision += 1;
            self.shared.frame(st);
        }
        Some(ids.len())
    }
}
