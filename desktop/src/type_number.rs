//! A setting's number, typed: tapped, the number a slider reads becomes a field to type another in.
//! Enter, or a tap elsewhere, sets it; Escape leaves it as it was.

use egui::{Align2, Color32, Id, Key, Pos2, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use crate::look::{Themed, Weight, argb, pc, text};

const FIELD: Themed = Themed(0xFF1B_1B1D, 0xFFFF_FFFF);

#[derive(Clone, Default)]
struct Typing {
    typed: String,
    focused: bool,
    /// The pass it was last drawn in: a panel closed while a number is typed has it begin again.
    drawn: u64,
}

/// Whether a number is being typed in one: what else types gives the keys up meanwhile.
pub fn typing(ctx: &egui::Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(typing_id())).is_some_and(|drawn| drawn + 2 >= pass)
}

fn typing_id() -> Id {
    Id::unique("a number typed") // i18n: literal
}

/// The number `said` reads as ("37.5%", "-12 px", "45°"), if it begins with one.
pub fn number(said: &str) -> Option<f32> {
    let said = said.trim().replace(',', ".").replace('\u{2212}', "-");
    let ends = said
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || (i == 0 && (c == '-' || c == '+'))))
        .map_or(said.len(), |(i, _)| i);
    said.get(..ends)?.parse().ok().filter(|v: &f32| v.is_finite())
}

/// Where along a slider (0..1) reading `least` at its beginning and `most` at its end evenly between
/// `typed` is.
pub fn between(typed: f32, (least, most): (f32, f32)) -> f32 {
    ((typed - least) / (most - least)).clamp(0.0, 1.0)
}

/// Where along a slider (0..1) it reads `wanted`: `read` says what it reads at a place along it,
/// rising or falling all the way.
pub fn along(wanted: f32, mut read: impl FnMut(f32) -> f32) -> f32 {
    let (first, last) = (read(0.0), read(1.0));
    let rises = last >= first;
    let (least, most) = if rises { (first, last) } else { (last, first) };
    if wanted <= least {
        return if rises { 0.0 } else { 1.0 };
    }
    if wanted >= most {
        return if rises { 1.0 } else { 0.0 };
    }
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if (read(mid) >= wanted) == rises { hi = mid } else { lo = mid }
    }
    let far = |v: f32| (v - wanted).abs();
    let (mut k, way) = if far(read(lo)) < far(read(hi)) { (lo, -1.0) } else { (hi, 1.0) };
    // (what it reads goes in steps: well inside the one wanted, not at its very edge)
    let edge = k;
    for step in [0.002, 0.004, 0.008] {
        let next = (edge + way * step).clamp(0.0, 1.0);
        if far(read(next)) > 1e-3 {
            break;
        }
        k = next;
    }
    k
}

/// Draws `said` right-aligned at `at` (its right end's middle), to be tapped and typed over; where it
/// lies, and the number typed once it is done.
pub fn reading(
    ui: &Ui,
    id: impl std::hash::Hash,
    at: Pos2,
    said: &str,
    size: f32,
    ink: Color32,
) -> (Rect, Option<f32>) {
    let id = ui.scope_id().with(("typed number", Id::unique(HashOf::of(id))));
    let pass = ui.ctx().cumulative_pass_nr();
    let typing: Option<Typing> = ui.data(|d| d.get_temp(id)).filter(|t: &Typing| t.drawn + 2 >= pass);
    let Some(mut typing) = typing else {
        let drawn = text(ui.painter(), at, Align2::RIGHT_CENTER, said, size, Weight::Regular, ink);
        let place = drawn.expand2(vec2(8.0, 5.0));
        let response = ui.interact(place, id.with("tap"), Sense::click());
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
            let y = drawn.bottom() + 1.0;
            let line = egui::Stroke::new(1.0, ink.gamma_multiply(0.6));
            ui.painter().line_segment([pos2(drawn.left(), y), pos2(drawn.right(), y)], line);
        }
        if response.clicked() {
            let typed = number(said).map_or(String::new(), |v| v.to_string());
            ui.data_mut(|d| {
                d.insert_temp(id, Typing { typed, focused: false, drawn: pass });
                d.insert_temp(typing_id(), pass);
            });
            ui.ctx().request_repaint();
        }
        return (drawn, None);
    };
    typing.drawn = pass;
    ui.data_mut(|d| d.insert_temp(typing_id(), pass));
    // (small ones stand close to a slider's end)
    let wide = if size < 15.5 { 42.0 } else { 74.0 };
    let field = Rect::from_min_max(pos2(at.x - wide, at.y - 13.0), pos2(at.x + 6.0, at.y + 13.0));
    ui.painter().rect_filled(field, 6, argb(FIELD));
    ui.painter().rect_stroke(field, 6, egui::Stroke::new(1.5, argb(pc::ACCENT)), egui::StrokeKind::Inside);
    let words = field.shrink2(vec2(if size < 15.5 { 4.0 } else { 7.0 }, 0.0));
    let edit = egui::TextEdit::singleline(&mut typing.typed)
        .id(id.with("field"))
        .font(Weight::Regular.font(size))
        .text_color(ink)
        .frame(egui::Frame::NONE)
        .margin(vec2(0.0, 0.0))
        .align(Align2::RIGHT_CENTER)
        .min_size(words.size())
        .desired_width(words.width())
        .char_limit(9);
    let place = UiBuilder::new().max_rect(words).layer_id(ui.layer_id());
    let mut inside = Ui::new(ui.ctx().clone(), id.with("typing"), place);
    inside.set_clip_rect(ui.clip_rect());
    let mut output = edit.show(&mut inside);
    if !std::mem::replace(&mut typing.focused, true) {
        output.response.request_focus();
        // all of it chosen: what is typed goes in its place
        let all = egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(typing.typed.chars().count()),
        );
        output.state.cursor.set_char_range(Some(all));
        output.state.store(ui.ctx(), output.response.id);
        ui.data_mut(|d| d.insert_temp(id, typing));
        return (field, None);
    }
    let left = ui.input(|i| i.key_pressed(Key::Escape));
    // (a press elsewhere may close the panel before the field is seen to be let go of)
    let elsewhere =
        ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !field.contains(p)));
    if left || elsewhere || output.response.lost_focus() {
        ui.data_mut(|d| {
            d.remove_temp::<Typing>(id);
            d.remove_temp::<u64>(typing_id());
        });
        let typed = number(&typing.typed).filter(|_| !left && number(said) != number(&typing.typed));
        return (field, typed);
    }
    ui.data_mut(|d| d.insert_temp(id, typing));
    (field, None)
}

/// [`reading`] in the corner of something whose whole face is dragged (`face`, drawn already): the number,
/// and whether the press on it is the number's.
pub fn reading_over(
    ui: &Ui,
    id: impl std::hash::Hash,
    at: Pos2,
    said: &str,
    size: f32,
    ink: Color32,
) -> (bool, Option<f32>) {
    let (place, typed) = reading(ui, id, at, said, size, ink);
    let place = place.expand2(vec2(8.0, 5.0));
    let pressed = ui.input(|i| i.pointer.press_origin().or(i.pointer.interact_pos()));
    (pressed.is_some_and(|p| place.contains(p)), typed)
}

/// What `id` hashes to, for an id to be made of.
#[derive(Debug, Hash)]
struct HashOf(u64);

impl HashOf {
    fn of(id: impl std::hash::Hash) -> HashOf {
        use std::hash::Hasher;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        id.hash(&mut h);
        HashOf(h.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_read_with_or_without_its_unit() {
        assert_eq!(["37%", " 12.5 px", "-8\u{b0}", "3,5"].map(number), [Some(37.0), Some(12.5), Some(-8.0), Some(3.5)]);
        assert_eq!(["None", "", "px 3"].map(number), [None; 3]);
    }

    #[test]
    fn a_typed_number_finds_its_place_along_any_slider() {
        let whole = |k: f32| (1.0 + k * k * 99.0).round();
        for wanted in [1.0, 2.0, 7.0, 50.0, 99.0, 100.0] {
            assert_eq!(whole(along(wanted, whole)), wanted);
        }
        let falls = |k: f32| 100.0 - 100.0 * k;
        assert!((falls(along(30.0, falls)) - 30.0).abs() < 0.9);
        assert_eq!((along(500.0, whole), along(-3.0, whole)), (1.0, 0.0));
    }
}
