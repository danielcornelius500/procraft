//! Linked layers: copies of one picture, each where it was moved to, and what is done to one done to
//! them all. A stroke (or anything else that changes one's pixels) is laid as it always is, and what
//! it changed is then carried to the others, as part of its own undo step; a layer moved, turned or
//! sized whole takes the picture it shares with it, and the others stay as they are.

use std::collections::HashMap;

use procraft_engine::array;
use procraft_engine::document::{LayerId, LayerKind};
use procraft_engine::geom::{Affine, IRect};

use crate::{CanvasSession, State};

#[derive(Default)]
pub(crate) struct Links {
    /// The linked layers' versions as they were last seen the same, on which canvas.
    seen: HashMap<LayerId, u64>,
    canvas: u64,
    steps: u64,
    /// An undo or a redo changed them together.
    pub(crate) stepped: bool,
    /// How the transform just ended moved the layers it took, where it did that whole.
    pub(crate) moved: Option<Affine>,
}

/// The box `m` carries `rect` into, whole pixels, a pixel more round it where they don't land whole.
fn carried(rect: IRect, m: Affine) -> IRect {
    let there = array::reach(rect, &[(m, 1.0)], IRect::new(-1_000_000, -1_000_000, 1_000_000, 1_000_000));
    if lands_whole(m) {
        let (x, y) = (m.e.round() as i32, m.f.round() as i32);
        return IRect::new(rect.x0 + x, rect.y0 + y, rect.x1 + x, rect.y1 + y);
    }
    IRect::new(there.x0 - 1, there.y0 - 1, there.x1 + 1, there.y1 + 1)
}

/// `m` only moves, by whole pixels.
fn lands_whole(m: Affine) -> bool {
    let near = |v: f32, to: f32| (v - to).abs() < 1e-4;
    near(m.a, 1.0)
        && near(m.b, 0.0)
        && near(m.c, 0.0)
        && near(m.d, 1.0)
        && near(m.e, m.e.round())
        && near(m.f, m.f.round())
}

impl State {
    fn linked_versions(&self) -> Option<(u64, HashMap<LayerId, u64>)> {
        let canvas = self.canvas.as_ref()?;
        let linked = self.doc.layers().iter().filter(|l| l.link.is_some());
        Some((canvas.id(), linked.map(|l| (l.id, canvas.layer_version(l.id))).collect()))
    }

    /// Carries what changed on one linked layer since they were last the same to the others.
    fn sync_links(&mut self) {
        if !self.doc.layers().iter().any(|l| l.link.is_some()) {
            self.links = Links::default();
            return;
        }
        // (nothing half done)
        if self.stroke.is_some() || self.transform.is_some() || self.adjusting || self.pixels_waiting() {
            return;
        }
        let Some((canvas, now)) = self.linked_versions() else { return };
        let steps = self.canvas.as_ref().map_or(0, |c| c.steps_made());
        let moved = self.links.moved.take();
        if self.links.canvas != canvas || std::mem::take(&mut self.links.stepped) {
            self.links = Links { seen: now, canvas, steps, ..Links::default() };
            return;
        }
        if now == self.links.seen {
            return;
        }
        let changed: Vec<LayerId> =
            now.iter().filter(|(id, v)| self.links.seen.get(id).is_some_and(|s| s != *v)).map(|(id, _)| *id).collect();
        if let Some(m) = moved {
            if steps > self.links.steps && !changed.is_empty() {
                let before = self.doc.clone();
                changed.iter().for_each(|id| self.doc.move_link(*id, m));
                if let Some(canvas) = self.canvas.as_mut() {
                    canvas.mark_last_step();
                    canvas.record_document(before);
                    canvas.collapse_steps();
                }
                self.revision += 1;
            }
        } else if let [id] = changed[..] {
            self.carry_link(id, steps == self.links.steps + 1);
        }
        self.flush();
        if let Some((canvas, seen)) = self.linked_versions() {
            let steps = self.canvas.as_ref().map_or(0, |c| c.steps_made());
            self.links = Links { seen, canvas, steps, ..Links::default() };
        }
    }

    /// Layer `id`'s picture carried to those linked with it: only where its last step changed it, if
    /// it is the one step made since (`one`).
    fn carry_link(&mut self, id: LayerId, one: bool) {
        let whole = IRect::from_size(self.doc.width(), self.doc.height());
        let changed = self.canvas.as_ref().and_then(|c| c.last_step_changed(id)).filter(|_| one).unwrap_or(whole);
        let changed = changed.intersect(whole);
        let place = |st: &State, id: LayerId| st.doc.layer(id).and_then(|l| l.link).map(|l| l.matrix());
        let Some(back) = place(self, id).and_then(|m| m.inverse()) else { return };
        let others: Vec<(LayerId, Affine)> = self
            .doc
            .linked(id)
            .into_iter()
            .filter(|other| *other != id && self.doc.layer(*other).is_some_and(|l| !l.drawn_from_data()))
            .filter_map(|other| Some((other, back.then(place(self, other)?))))
            .collect();
        if changed.is_empty() || others.is_empty() {
            return;
        }
        let mut parts = Vec::new();
        for (other, m) in others {
            let there = carried(changed, m).intersect(whole);
            let Some(inverse) = m.inverse().filter(|_| !there.is_empty()) else { continue };
            // what of the changed layer shows there, and what is there now, where not all of it does
            let from = if lands_whole(m) { changed } else { carried(there, inverse).intersect(whole) };
            let Some(pixels) = self.layer_part(id, from) else { continue };
            let covered = lands_whole(m) && carried(from, m) == there;
            let under = if covered {
                Some(vec![0; there.width() as usize * there.height() as usize * 4])
            } else {
                self.layer_part(other, there)
            };
            let Some(mut under) = under else { continue };
            let (out, _) = under.as_chunks_mut::<4>();
            array::replace(out, there, pixels.as_chunks::<4>().0, from, m, whole);
            parts.push((other, there, under));
        }
        if parts.is_empty() {
            return;
        }
        if let Some(canvas) = self.canvas.as_mut() {
            canvas.mark_last_step();
            for (other, there, part) in parts {
                canvas.write_layer_part(other, there, part);
            }
            canvas.collapse_steps();
        }
        self.revision += 1;
    }
}

impl CanvasSession {
    /// Linked layers brought to show the same picture again after one of them changed: asked each
    /// frame while nothing is being drawn. Nothing without linked layers.
    pub fn sync_linked(&self) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let before = st.revision;
        st.sync_links();
        if st.revision != before {
            self.shared.frame(st);
        }
    }

    /// [`CanvasSession::sync_linked`] at once, what was just painted laid first: before an undo, a
    /// redo, or a change to what is linked.
    pub(crate) fn sync_linked_now(&self) {
        {
            let mut st = self.shared.lock();
            if !st.doc.layers().iter().any(|l| l.link.is_some()) {
                return;
            }
            if st.stroke.is_none() && st.transform.is_none() && !st.adjusting {
                st.flush();
            }
        }
        self.sync_linked();
    }

    /// A copy just above the current layer, made current, linked with it: what is painted on either
    /// is painted on both. None for a layer that isn't plain paint, or with no room for it.
    pub fn linked_copy(&self) -> Option<u64> {
        self.keep_text_and_fill();
        let id = {
            let st = self.shared.lock();
            let id = st.doc.current();
            let plain = st.doc.layer(id).is_some_and(|l| l.kind == LayerKind::Paint && !l.drawn_from_data());
            plain.then_some(id)?
        };
        self.sync_linked_now();
        let copy = self.duplicated(id.0, crate::message!("linked copy"), |d, copy| _ = d.link(id, copy))?;
        self.shared.lock().links.stepped = true;
        Some(copy)
    }

    /// Lets the current layer go from those it is linked with: it stays as it is, on its own.
    pub fn unlink_layer(&self) -> bool {
        self.sync_linked_now();
        let id = self.shared.lock().doc.current();
        self.change(crate::message!("unlink layer"), |d| d.unlink(id).then_some(())).is_some()
    }

    /// Whether the current layer is linked with others.
    pub fn current_linked(&self) -> bool {
        let st = self.shared.lock();
        !st.doc.linked(st.doc.current()).is_empty()
    }
}
