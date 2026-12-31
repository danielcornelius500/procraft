//! Symmetry from the top bar: a small card under its button that turns it on and says which kind it is.
//! The drawing guide's own symmetry: the same as Edit Drawing Guide sets, a tap away.

use egui::{Align2, Color32, Id, Order, Rect, Sense, Stroke, pos2, vec2};
use procraft_core::{CanvasSession, GuideType, RADIAL_PARTS, SymmetryType, tr};

use crate::icons::{Icon, Part};
use crate::look::{Look, Themed, Weight, argb, pc, text};

macro_rules! line_icon {
    ($name:literal, $d:literal) => {
        Icon {
            name: $name,
            width: 24.0,
            height: 24.0,
            parts: &[Part { d: $d, stroke: 1.5, fill: false, even_odd: false }],
        }
    };
}

pub const ICON: Icon = line_icon!(
    "bar symmetry",
    "M12 3L12 5.5M12 8L12 10.5M12 13L12 15.5M12 18L12 21M9 7L3.5 17L9 17ZM15 7L20.5 17L15 17Z"
);
const KINDS: [(SymmetryType, &str, Icon); 4] = [
    (
        SymmetryType::Vertical,
        "Vertical",
        line_icon!("symmetry vertical", "M12 3L12 21M9 8L4 16L9 16ZM15 8L20 16L15 16Z"),
    ),
    (
        SymmetryType::Horizontal,
        "Horizontal",
        line_icon!("symmetry horizontal", "M3 12L21 12M8 9L16 4L16 9ZM8 15L16 20L16 15Z"),
    ),
    (
        SymmetryType::Quadrant,
        "Quadrant",
        line_icon!(
            "symmetry quadrant",
            "M12 3L12 21M3 12L21 12M9 5L5 9L9 9ZM15 5L19 9L15 9ZM9 19L5 15L9 15ZM15 19L19 15L15 15Z"
        ),
    ),
    (
        SymmetryType::Radial,
        "Radial",
        line_icon!("symmetry radial", "M12 3L12 21M3 12L21 12M5.6 5.6L18.4 18.4M18.4 5.6L5.6 18.4"),
    ),
];

const CARD: Themed = Themed(0xFF26_2628, 0xFFF5_F5F7);
const EDGE: Themed = Themed(0xFF3E_3E41, 0xFFD6_D6DA);
const TILE: Themed = Themed(0xFF38_383B, 0xFFE4_E4E8);
const INK: Themed = Themed(0xFFE2_E2E4, 0xFF2A_2A2C);
const WIDTH: f32 = 300.0;
const HEIGHT: f32 = 16.0 + 32.0 + 12.0 + 72.0 + 8.0 + 42.0 + 42.0 + 8.0;

const PARTS: f32 = 59.0;

/// How many parts radial symmetry makes, slid or typed: two by two where every other one is mirrored.
fn parts_row(ui: &egui::Ui, session: &CanvasSession, row: Rect, turned: bool) {
    let (least, most) = (RADIAL_PARTS.0 as f32, RADIAL_PARTS.1 as f32);
    let now = session.guide_parts();
    // (the few used most take most of the slider)
    let along = ((now as f32 - least) / (most - least)).clamp(0.0, 1.0).sqrt();
    let slid = crate::transform::menu_slider_typed(ui, row, tr("Sections"), along, &now.to_string());
    let wants = slid.typed.or(slid.at.map(|k| least + k * k * (most - least)));
    let Some(wants) = wants else { return };
    let step = if turned { 1.0 } else { 2.0 };
    let parts = ((wants / step).round() * step).clamp(least, most) as u32;
    if parts != now {
        session.set_guide_parts(parts);
    }
}

#[derive(Default)]
pub struct Symmetry {
    pub open: bool,
}

/// Whether strokes on the current layer are drawn with symmetry.
pub fn on(session: &CanvasSession) -> bool {
    let g = session.guide();
    g.on && g.kind == GuideType::Symmetry && g.assisted
}

fn set(session: &CanvasSession, on: bool) {
    if !on {
        session.set_guide_on(false);
        return;
    }
    let g = session.guide();
    if g.kind != GuideType::Symmetry {
        session.set_guide_kind(GuideType::Symmetry);
    }
    if !g.on {
        session.set_guide_on(true);
    }
    if !session.guide().assisted {
        session.set_guide_assisted(true);
    }
}

impl Symmetry {
    /// Its button tapped: on, and its kinds shown; tapped again they are put away.
    pub fn tapped(&mut self, session: &CanvasSession) {
        self.open = !self.open;
        if self.open && !on(session) {
            set(session, true);
        }
    }

    /// The card under `button`. True when the guide is to be placed on the canvas.
    pub fn show(&mut self, ctx: &egui::Context, look: &mut Look, session: &CanvasSession, button: Rect) -> bool {
        if !self.open {
            return false;
        }
        let screen = ctx.content_rect();
        let left =
            crate::panel::within(button.center().x - WIDTH / 2.0, screen.left() + 8.0, screen.right() - WIDTH - 8.0);
        // (how many parts, where it goes round)
        let radial = session.guide().symmetry == SymmetryType::Radial;
        let height = HEIGHT + if radial { PARTS } else { 0.0 };
        let card = Rect::from_min_size(pos2(left, button.bottom() + 10.0), vec2(WIDTH, height));
        let mut places = false;
        egui::Area::new(Id::unique("symmetry")).fixed_pos(card.min).order(Order::Foreground).show(ctx, |ui| {
            ui.allocate_rect(card, Sense::click_and_drag());
            let painter = ui.painter().clone();
            painter.rect_filled(card.translate(vec2(0.0, 3.0)).expand(1.0), 19, Color32::from_black_alpha(0x50));
            painter.rect_filled(card, 18, argb(CARD));
            painter.rect_stroke(card, 18, Stroke::new(1.0, argb(EDGE)), egui::StrokeKind::Inside);
            let ink = argb(INK);
            let g = session.guide();
            let shown = on(session);
            let inner = card.shrink(16.0);
            let top = Rect::from_min_size(inner.min, vec2(inner.width(), 32.0));
            text(&painter, top.left_center(), Align2::LEFT_CENTER, tr("Symmetry"), 18.0, Weight::Bold, ink);
            crate::transform::switch(ui, pos2(top.right() - 63.0, top.center().y - 14.0), shown, "symmetry on");
            if ui.interact(top, ui.scope_id().with("on"), Sense::click()).clicked() {
                set(session, !shown);
            }
            let gap = 8.0;
            let each = (inner.width() - gap * 3.0) / 4.0;
            for (i, (kind, name, icon)) in KINDS.iter().enumerate() {
                let at = pos2(inner.left() + (each + gap) * i as f32, top.bottom() + 12.0);
                let tile = Rect::from_min_size(at, vec2(each, 72.0));
                let chosen = shown && g.symmetry == *kind;
                painter.rect_filled(tile, 12, if chosen { argb(pc::ACCENT) } else { argb(TILE) });
                let ink = if chosen { Color32::WHITE } else { ink };
                look.icon(ui, icon, tile.center() - vec2(0.0, 9.0), 30.0, ink);
                let words = pos2(tile.center().x, tile.bottom() - 13.0);
                crate::look::text_in(
                    &painter,
                    words,
                    Align2::CENTER_CENTER,
                    tr(name),
                    12.0,
                    Weight::Regular,
                    ink,
                    each - 6.0,
                );
                if ui.interact(tile, ui.scope_id().with(("kind", i)), Sense::click()).clicked() {
                    set(session, true);
                    session.set_guide_symmetry(*kind, g.rotational);
                }
            }
            let first = top.bottom() + 12.0 + 72.0 + 8.0;
            if radial {
                let at = pos2(inner.left() - 14.0, first);
                parts_row(ui, session, Rect::from_min_size(at, vec2(inner.width() + 27.0, PARTS)), g.rotational);
            }
            let first = first + if radial { PARTS } else { 0.0 };
            let row = |i: usize| {
                let top = first + 42.0 * i as f32;
                Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), 42.0))
            };
            let words = |i: usize, said: &str, ink: Color32| {
                text(&painter, row(i).left_center(), Align2::LEFT_CENTER, said, 15.0, Weight::Regular, ink);
            };
            words(0, tr("Rotational Symmetry"), ink);
            let at = pos2(row(0).right() - 63.0, row(0).center().y - 14.0);
            crate::transform::switch(ui, at, g.rotational, "symmetry turned");
            if ui.interact(row(0), ui.scope_id().with("turned"), Sense::click()).clicked() {
                session.set_guide_symmetry(g.symmetry, !g.rotational);
            }
            words(1, tr("Move or turn the line"), argb(pc::ACCENT));
            places = ui.interact(row(1), ui.scope_id().with("place"), Sense::click()).clicked();
        });
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| !card.contains(p) && !button.contains(p))
        });
        if places || outside || crate::ui::escape(ctx) {
            self.open = false;
        }
        places
    }
}
