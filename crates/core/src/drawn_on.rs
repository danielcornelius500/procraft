//! Shapes and gradients drawn onto the canvas as they were set out on it: a shape on a layer of its
//! own, a gradient on the current layer or a new one, each one undo step and only where something is
//! selected, if anything is. (The desktop's; not in the apps' bindings.)

use procraft_engine::document::{LayerId, LayerKind};
use procraft_engine::figure::{Figure, Paint};
use procraft_engine::geom::{IRect, Vec2};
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

impl CanvasSession {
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

    /// Whether the current layer can be painted on as it is (else a gradient takes a new one).
    pub fn paints_current(&self) -> bool {
        let st = self.shared.lock();
        let id = st.doc.current();
        !st.doc.is_locked(id) && st.doc.layer(id).is_some_and(|l| l.kind != LayerKind::Group && !l.drawn_from_data())
    }

    /// `figure` painted with `paint` on a new layer called `name`, over the current one; its id, or
    /// none if there is no room for the layer or nothing of it is on the canvas.
    pub fn draw_figure(&self, figure: &Figure, paint: &Paint, name: &str) -> Option<u64> {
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
        let mut part = figure.draw(paint, from, 1.0, rect.width(), rect.height());
        if let Some(mask) = &mask {
            cut(&mut part, &mask_part(mask, rect));
        }
        self.draw_on_new_layer(crate::message!("add shape"), name, rect, &part)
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
            return self.draw_on_new_layer(step, name, rect, &part).is_some();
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

    fn draw_on_new_layer(&self, step: &str, name: &str, rect: IRect, part: &[u8]) -> Option<u64> {
        let id = self.change(step, |d| {
            d.has_room(1).then(|| {
                let id = d.add_layer();
                d.rename(id, name);
                id.0
            })
        })?;
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) {
            canvas.upload_layer_part(gpu, LayerId(id), rect, part).ok()?;
        }
        st.revision += 1;
        self.shared.frame(st);
        Some(id)
    }
}
