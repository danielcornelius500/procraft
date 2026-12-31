//! Undo and redo inside a tool or a page that keeps what it is set to itself: each change a step, once
//! what made it is let go. And the buttons for them, which show wherever the side bar's don't.

use egui::{Context, Id, Key, Modifiers, Order, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::icons;
use crate::look::{Look, Themed, argb};

/// The most steps kept: the first go.
const MOST: usize = 200;
const SIZE: egui::Vec2 = vec2(92.0, 43.0);
const FILL: Themed = Themed(0xFF1C1C1C, 0xFFF5F8F9);
const EDGE: Themed = Themed(0xFF383838, 0xFFDCDEDF);
const INK: Themed = Themed(0xFFD8D8D8, 0xFF3A3A3A);

/// What something was set to before each change, and after those taken back.
pub struct Steps<T> {
    past: Vec<T>,
    future: Vec<T>,
    now: Option<T>,
}

impl<T> Default for Steps<T> {
    fn default() -> Steps<T> {
        Steps { past: Vec::new(), future: Vec::new(), now: None }
    }
}

impl<T: Clone + PartialEq> Steps<T> {
    /// It is set to `now`: a step if that is new and what changed it is let go (`settled`). True once one
    /// is made.
    pub fn watch(&mut self, now: &T, settled: bool) -> bool {
        match &self.now {
            Some(was) if !settled || was == now => false,
            Some(_) => {
                self.past.extend(self.now.replace(now.clone()));
                if self.past.len() > MOST {
                    self.past.remove(0);
                }
                self.future.clear();
                true
            }
            None => {
                self.now = Some(now.clone());
                false
            }
        }
    }

    /// Set to `now`, what it goes to a step back (`undo`) or on; none with no more.
    pub fn step(&mut self, undo: bool, now: &T) -> Option<T> {
        // (one still going on is a step first)
        self.watch(now, true);
        let (from, to) = if undo { (&mut self.past, &mut self.future) } else { (&mut self.future, &mut self.past) };
        let there = from.pop()?;
        to.extend(self.now.replace(there.clone()));
        Some(there)
    }

    /// What it was put to came out as `now`: no step of its own.
    pub fn landed(&mut self, now: T) {
        self.now = Some(now);
    }

    /// Whether there is one to undo, and one to redo.
    pub fn left(&self) -> (bool, bool) {
        (!self.past.is_empty(), !self.future.is_empty())
    }
}

/// Whether nothing is held: what changed is done changing.
pub fn settled(ctx: &Context) -> bool {
    ctx.input(|i| !i.pointer.any_down())
}

/// The keys for undo (true) and redo pressed in a page that takes its own, no field having them.
pub fn keys(ctx: &Context) -> Option<bool> {
    if ctx.egui_wants_keyboard_input() {
        return None;
    }
    ctx.input_mut(|i| {
        let redo =
            i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || i.consume_key(Modifiers::COMMAND, Key::Y);
        let undo = i.consume_key(Modifiers::COMMAND, Key::Z);
        if redo { Some(false) } else { undo.then_some(true) }
    })
}

/// How wide the buttons are, to be set beside others.
pub const WIDTH: f32 = SIZE.x;

/// Undo and redo side by side from `at`; the one tapped (true undo), again and again while held.
pub fn buttons(ui: &Ui, look: &mut Look, at: Pos2, (undo, redo): (bool, bool)) -> Option<bool> {
    let rect = Rect::from_min_size(at, SIZE);
    ui.painter().rect_filled(rect, SIZE.y / 2.0, argb(FILL));
    ui.painter().rect_stroke(rect, SIZE.y / 2.0, Stroke::new(1.0, argb(EDGE)), egui::StrokeKind::Inside);
    let mut asked = None;
    for (icon, can, back) in [(&icons::UNDO, undo, true), (&icons::REDO, redo, false)] {
        let half = Rect::from_min_size(
            pos2(if back { rect.left() } else { rect.center().x }, rect.top()),
            vec2(SIZE.x / 2.0, SIZE.y),
        );
        let ink = if can { argb(INK) } else { argb(INK).gamma_multiply(0.3) };
        look.icon(ui, icon, half.center(), 34.0, ink);
        if crate::chrome::repeating(ui, half, ui.scope_id().with(("step", back))) > 0 && can {
            asked = Some(back);
        }
    }
    asked
}

/// [`buttons`] over the canvas while a mode has put the side bar away, `top` from the window's top.
pub fn over_canvas(ctx: &Context, look: &mut Look, top: f32, right: bool, can: (bool, bool)) -> Option<bool> {
    let screen = ctx.content_rect();
    let left = if right { screen.right() - 16.0 - SIZE.x } else { screen.left() + 16.0 };
    let at = pos2(left, screen.top() + top);
    let area = egui::Area::new(Id::unique("undo and redo")).fixed_pos(at).order(Order::Foreground); // i18n: literal
    area.fade_in(false)
        .show(ctx, |ui| {
            ui.allocate_rect(Rect::from_min_size(at, SIZE), Sense::click_and_drag());
            buttons(ui, look, at, can)
        })
        .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_a_step_once_it_is_let_go_and_a_new_one_drops_what_was_taken_back() {
        let mut s = Steps::default();
        assert!(!s.watch(&0, true), "what it begins as");
        for going in 1..5 {
            assert!(!s.watch(&going, false));
        }
        assert!(s.watch(&5, true) && !s.watch(&5, true));
        assert!(s.watch(&9, true));
        assert_eq!((s.step(true, &9), s.step(true, &5), s.step(true, &0)), (Some(5), Some(0), None));
        assert_eq!((s.step(false, &0), s.left()), (Some(5), (true, true)));
        // undone while it is still held: that goes, no more
        assert_eq!(s.step(true, &7), Some(5));
        assert_eq!((s.step(false, &5), s.step(false, &7)), (Some(7), None));
        s.step(true, &7);
        s.watch(&1, true);
        assert_eq!((s.step(false, &1), s.left()), (None, (true, false)));
    }
}
