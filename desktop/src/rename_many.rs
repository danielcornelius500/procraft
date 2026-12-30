//! The artworks picked in the gallery named together: a name, how the first of them will be called, and
//! which end they are numbered from.

use egui::{Align2, Color32, Id, Key, Order, Rect, Sense, UiBuilder, pos2, vec2};
use procraft_core::{numbered_names, tr};

use crate::look::{Themed, Weight, argb, text, text_in};

const CARD: Themed = Themed(0xFF2C2C2E, 0xFFF2F2F2);
const FIELD: Themed = Themed(0xFF1C1C1E, 0xFFFFFFFF);
const INK: Themed = Themed(0xFFE6E6E6, 0xFF222222);
const DIM: Themed = Themed(0xFF9A9A9A, 0xFF6E6E6E);
const WIDTH: f32 = 320.0;
const HEIGHT: f32 = 224.0;

pub struct RenameMany {
    name: String,
    count: u32,
    from_first: bool,
    focused: bool,
}

/// What came of the card this frame.
pub enum Named {
    Open,
    Cancelled,
    /// The names, for each in the order they show.
    Names(Vec<String>),
}

impl RenameMany {
    /// For `count` artworks; one alone begins with its name, `was`.
    pub fn new(count: usize, was: &str) -> RenameMany {
        let name = if count == 1 { was.to_owned() } else { String::new() };
        RenameMany { name, count: u32::try_from(count).unwrap_or(u32::MAX), from_first: true, focused: false }
    }

    /// What they are named; none with nothing typed.
    fn names(&self) -> Vec<String> {
        if self.count == 1 {
            return Some(self.name.trim().to_owned()).filter(|n| !n.is_empty()).into_iter().collect();
        }
        numbered_names(&self.name, self.count)
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Named {
        let screen = ctx.content_rect();
        let mut done = false;
        let mut given = None;
        egui::Area::new(Id::unique("rename artworks")).fixed_pos(screen.min).order(Order::Tooltip).show(ctx, |ui| {
            done |= ui.allocate_rect(screen, Sense::click()).clicked();
            ui.painter().rect_filled(screen, 0, Color32::from_black_alpha(90));
            let card = Rect::from_center_size(screen.center(), vec2(WIDTH, HEIGHT));
            ui.interact(card, ui.scope_id().with("card"), Sense::click());
            let painter = ui.painter().clone();
            painter.rect_filled(card, 20, argb(CARD));
            let ink = argb(INK);
            let title = if self.count == 1 {
                tr("Rename").to_owned()
            } else {
                procraft_core::trf("Rename {0} artworks", &[("0", &self.count)])
            };
            text(
                &painter,
                pos2(card.center().x, card.top() + 28.0),
                Align2::CENTER_CENTER,
                &title,
                17.0,
                Weight::Bold,
                ink,
            );
            let field = Rect::from_min_size(card.min + vec2(18.0, 52.0), vec2(WIDTH - 36.0, 40.0));
            painter.rect_filled(field, 10, argb(FIELD));
            if self.name.is_empty() {
                let at = field.left_center() + vec2(12.0, 0.0);
                text(&painter, at, Align2::LEFT_CENTER, tr("Name"), 16.0, Weight::Regular, argb(DIM));
            }
            let words = field.shrink2(vec2(12.0, 0.0));
            let edit = egui::TextEdit::singleline(&mut self.name)
                .id(Id::unique("rename artworks name"))
                .font(Weight::Regular.font(16.0))
                .text_color(ink)
                .frame(egui::Frame::NONE)
                .margin(vec2(0.0, 0.0))
                .align(Align2::LEFT_CENTER)
                .min_size(words.size())
                .desired_width(words.width())
                .char_limit(200)
                .show(&mut ui.new_child(UiBuilder::new().max_rect(words)));
            if !std::mem::replace(&mut self.focused, true) {
                edit.response.request_focus();
            }
            let entered = edit.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let names = self.names();
            let said = if names.is_empty() {
                tr("Use # where the number goes").to_owned()
            } else {
                let first: Vec<&str> = names.iter().take(3).map(String::as_str).collect();
                first.join(", ") + if names.len() > 3 { "…" } else { "" }
            };
            let at = pos2(field.left() + 2.0, field.bottom() + 17.0);
            text_in(&painter, at, Align2::LEFT_CENTER, &said, 13.0, Weight::Regular, argb(DIM), field.width());
            let row = pos2(field.left(), field.bottom() + 50.0);
            text(&painter, row, Align2::LEFT_CENTER, tr("Number from the first"), 16.0, Weight::Regular, ink);
            let switch = Rect::from_min_size(pos2(field.right() - 63.0, row.y - 14.0), vec2(63.0, 28.0));
            crate::transform::switch(ui, switch.min, self.from_first, "from the first");
            if ui.interact(switch, ui.scope_id().with("from first"), Sense::click()).clicked() {
                self.from_first = !self.from_first;
            }
            let ends = Rect::from_min_max(pos2(card.left(), card.bottom() - 48.0), card.max);
            let (left, right) = ends.split_left_right_at_fraction(0.5);
            let blue = argb(crate::look::pc::ACCENT);
            text(&painter, left.center(), Align2::CENTER_CENTER, tr("Cancel"), 17.0, Weight::Regular, ink);
            let can = !names.is_empty();
            let rename = if can { blue } else { argb(DIM) };
            text(&painter, right.center(), Align2::CENTER_CENTER, tr("Rename"), 17.0, Weight::Medium, rename);
            done |= ui.interact(left, ui.scope_id().with("cancel"), Sense::click()).clicked();
            let named = ui.interact(right, ui.scope_id().with("rename"), Sense::click()).clicked() || entered;
            if named && can {
                let mut names = names;
                if !self.from_first {
                    names.reverse();
                }
                given = Some(names);
            }
        });
        match given {
            Some(names) => Named::Names(names),
            None if done || crate::ui::escape(ctx) => Named::Cancelled,
            None => Named::Open,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_are_numbered_and_one_alone_is_just_named() {
        let mut r = RenameMany::new(3, "");
        assert!(r.names().is_empty());
        r.name = "Cat".to_owned();
        assert_eq!(r.names(), ["Cat 01", "Cat 02", "Cat 03"]);
        r.name = "Cat #b".to_owned();
        assert_eq!(r.names()[2], "Cat 3b");
        let one = RenameMany::new(1, "Dog");
        assert_eq!(one.names(), ["Dog"]);
    }
}
