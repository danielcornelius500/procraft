//! The picked layers named together: a name, how the first of them will be called, and which end
//! they are numbered from.

use egui::{Align2, Color32, Id, Key, Order, Rect, Sense, UiBuilder, pos2, vec2};
use procraft_core::{CanvasSession, numbered_names, tr};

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
    from_top: bool,
    focused: bool,
}

impl RenameMany {
    pub fn new(session: &CanvasSession) -> RenameMany {
        let count = session.chosen_layers().len() as u32;
        RenameMany { name: String::new(), count, from_top: true, focused: false }
    }

    /// Draws it; true once it is done with (named, or let go).
    pub fn show(&mut self, ctx: &egui::Context, session: &CanvasSession) -> bool {
        let screen = ctx.content_rect();
        let mut done = false;
        egui::Area::new(Id::unique("rename layers")).fixed_pos(screen.min).order(Order::Tooltip).show(ctx, |ui| {
            done |= ui.allocate_rect(screen, Sense::click()).clicked();
            ui.painter().rect_filled(screen, 0, Color32::from_black_alpha(90));
            let card = Rect::from_center_size(screen.center(), vec2(WIDTH, HEIGHT));
            ui.interact(card, ui.scope_id().with("card"), Sense::click());
            let painter = ui.painter().clone();
            painter.rect_filled(card, 20, argb(CARD));
            let ink = argb(INK);
            let title = procraft_core::trf("Rename {0} layers", &[("0", &self.count)]);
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
                .id(Id::unique("rename layers name"))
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
            let names = numbered_names(&self.name, self.count);
            let said = if names.is_empty() {
                tr("Use # where the number goes").to_owned()
            } else {
                let first: Vec<&str> = names.iter().take(3).map(String::as_str).collect();
                first.join(", ") + if names.len() > 3 { "…" } else { "" }
            };
            let at = pos2(field.left() + 2.0, field.bottom() + 17.0);
            text_in(&painter, at, Align2::LEFT_CENTER, &said, 13.0, Weight::Regular, argb(DIM), field.width());
            let row = pos2(field.left(), field.bottom() + 50.0);
            text(&painter, row, Align2::LEFT_CENTER, tr("Number from the top"), 16.0, Weight::Regular, ink);
            let switch = Rect::from_min_size(pos2(field.right() - 63.0, row.y - 14.0), vec2(63.0, 28.0));
            crate::transform::switch(ui, switch.min, self.from_top, "from the top");
            if ui.interact(switch, ui.scope_id().with("from top"), Sense::click()).clicked() {
                self.from_top = !self.from_top;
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
                session.rename_chosen(self.name.clone(), self.from_top);
                done = true;
            }
        });
        done || crate::ui::escape(ctx)
    }
}
