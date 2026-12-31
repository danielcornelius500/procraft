//! Visibility boxes set together: a press on one drawn on over those above or below it sets each it goes
//! over as it set the first, layers' among layers' and effects' among effects'; gone back over, they are
//! as they were. All of it is one undo step.

use egui::{Rect, Response, Ui, Vec2};
use procraft_core::CanvasSession;
use procraft_core::layers::Shown;

use crate::panel;

/// A press that has moved this far up or down is no tap.
const SWEEPS: f32 = 7.0;

struct Held {
    from: Shown,
    /// Whether the boxes gone over are to be shown.
    on: bool,
    /// Those gone over, and what they were.
    was: Vec<(Shown, bool)>,
}

#[derive(Default)]
pub struct Sweep {
    /// The boxes drawn this frame, and whether each is ticked.
    boxes: Vec<(Shown, Rect, bool)>,
    held: Option<Held>,
}

/// Whether two boxes are of a kind: a layer's and the background's are, an effect's only with its layer's
/// other effects'.
fn alike(a: Shown, b: Shown) -> bool {
    match (a, b) {
        (Shown::Effect(a, _), Shown::Effect(b, _)) => a == b,
        (Shown::Effect(..), _) | (_, Shown::Effect(..)) => false,
        _ => true,
    }
}

impl Sweep {
    /// The box of `which` at `rect`, `on` or not, with what is done to it: a press on it drawn on up or down
    /// begins here. True while it goes on: the press is then neither a tap nor a hold.
    pub fn touch(&mut self, ui: &Ui, response: &Response, which: Shown, rect: Rect, on: bool) -> bool {
        // (a box out of view is still gone over: its place is known all the same)
        self.boxes.push((which, rect, on));
        let far = response.total_drag_delta().map_or(Vec2::ZERO, |d| panel::in_panel_by(ui.ctx(), d));
        if self.held.is_none() && response.dragged() && far.y.abs() > SWEEPS.max(far.x.abs()) {
            self.held = Some(Held { from: which, on: !on, was: Vec::new() });
        }
        self.held.is_some()
    }

    /// Whether a press is setting boxes.
    pub fn goes_on(&self) -> bool {
        self.held.is_some()
    }

    /// The boxes gone over set, once all are drawn; the pointer's height while a sweep goes on.
    pub fn follow(&mut self, ctx: &egui::Context, session: &CanvasSession) -> Option<f32> {
        let boxes = std::mem::take(&mut self.boxes);
        let held = self.held.as_mut()?;
        let (down, at, began) = ctx.input(|i| (i.pointer.any_down(), i.pointer.latest_pos(), i.pointer.press_origin()));
        if let (true, Some(began)) = (held.was.is_empty(), began) {
            // (a quick press is first seen where it has got to: it began at the box it came down on)
            let y = panel::in_panel(ctx, began).y;
            let off = |r: &Rect| (r.top() - y).max(y - r.bottom()).max(0.0);
            let nearest = boxes.iter().filter(|b| alike(b.0, held.from)).min_by(|a, b| off(&a.1).total_cmp(&off(&b.1)));
            if let Some(&(which, _, on)) = nearest {
                (held.from, held.on) = (which, !on);
            }
        }
        let first = boxes.iter().find(|b| b.0 == held.from).map(|b| b.1);
        let y = at.map(|p| panel::in_panel(ctx, p).y);
        if let (true, Some(first), Some(y)) = (down, first, y) {
            let (top, bottom) = (first.top().min(y), first.bottom().max(y));
            let over = |r: &Rect| r.bottom() > top && r.top() < bottom;
            let mut set = Vec::new();
            for (which, rect, shown) in boxes.iter().filter(|b| alike(b.0, held.from)) {
                let was = held.was.iter().find(|w| w.0 == *which).map(|w| w.1);
                if was.is_none() && over(rect) {
                    held.was.push((*which, *shown));
                }
                let to = if over(rect) { held.on } else { was.unwrap_or(*shown) };
                if to != *shown {
                    set.push((*which, to));
                }
            }
            session.show_or_hide(&set);
            ctx.request_repaint();
        }
        if !down {
            self.held = None;
            session.finish_shown();
            return None;
        }
        y
    }
}
