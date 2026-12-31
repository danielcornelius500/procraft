//! Seamless tile from the top bar: a small card under its button that turns it on, dims the canvas's
//! repeats and lines the page itself; and those drawn over the canvas.

use egui::{Align2, Color32, Id, Order, Pos2, Rect, Sense, Stroke, pos2, vec2};
use procraft_core::{CanvasSession, tr};

use crate::look::{Themed, Weight, argb, pc, text};

const CARD: Themed = Themed(0xFF26_2628, 0xFFF5_F5F7);
const EDGE: Themed = Themed(0xFF3E_3E41, 0xFFD6_D6DA);
const INK: Themed = Themed(0xFFE2_E2E4, 0xFF2A_2A2C);
/// What the repeats fade into: what is about the canvas.
const ABOUT: Themed = Themed(0xFF1E_1E1E, 0xFFD8_D8DA);
const WIDTH: f32 = 300.0;
const HEIGHT: f32 = 16.0 + 32.0 + 8.0 + 59.0 + 42.0 + 12.0;
/// As dark as the repeats get: what is painted there can still be made out.
const MOST: f32 = 0.92;
/// How far out the dimming goes, in canvases.
const OUT: f32 = 60.0;

/// How the repeats show: how dim (0..1), and whether the page itself is lined.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub dim: f32,
    pub line: bool,
}

impl Default for Shown {
    fn default() -> Shown {
        Shown { dim: 0.35, line: true }
    }
}

#[derive(Default)]
pub struct Seamless {
    pub open: bool,
}

/// The page's corners on the window, from its top left on, and those `out` canvases further out.
fn corners(session: &CanvasSession, ppp: f32) -> Option<[[Pos2; 4]; 2]> {
    let [a, b, c, d, e, f]: [f32; 6] = session.view_matrix().try_into().ok()?;
    let info = session.info();
    let (w, h) = (info.width as f32, info.height as f32);
    let at = |x: f32, y: f32| pos2((a * x + c * y + e) / ppp, (b * x + d * y + f) / ppp);
    let round = |by: f32| {
        let (l, t, r, b) = (-w * by, -h * by, w * (1.0 + by), h * (1.0 + by));
        [at(l, t), at(r, t), at(r, b), at(l, b)]
    };
    Some([round(0.0), round(OUT)])
}

/// The repeats dimmed and the page lined, over the canvas and under the bars.
pub fn draw(painter: &egui::Painter, session: &CanvasSession, shown: Shown) {
    if !session.seamless() || (shown.dim <= 0.0 && !shown.line) {
        return;
    }
    let ppp = painter.ctx().pixels_per_point();
    let Some([page, out]) = corners(session, ppp) else { return };
    if shown.dim > 0.0 {
        let veil = argb(ABOUT).gamma_multiply(shown.dim.min(1.0) * MOST);
        let mut mesh = egui::Mesh::default();
        page.iter().chain(&out).for_each(|p| mesh.colored_vertex(*p, veil));
        for i in 0..4 {
            let next = (i + 1) % 4;
            mesh.add_triangle(i, next, i + 4);
            mesh.add_triangle(next, next + 4, i + 4);
        }
        painter.add(egui::Shape::mesh(mesh));
    }
    if shown.line {
        painter.add(egui::Shape::closed_line(page.to_vec(), Stroke::new(1.0 / ppp, argb(pc::ACCENT))));
    }
}

impl Seamless {
    /// Its button tapped: on, and its card shown; tapped again the card is put away.
    pub fn tapped(&mut self, session: &CanvasSession) {
        self.open = !self.open;
        if self.open && !session.seamless() {
            session.set_seamless(true);
        }
    }

    /// The card under `button`. True once `shown` was changed and let go of, to be kept.
    pub fn show(&mut self, ctx: &egui::Context, session: &CanvasSession, button: Rect, shown: &mut Shown) -> bool {
        if !self.open {
            return false;
        }
        let screen = ctx.content_rect();
        let left =
            crate::panel::within(button.center().x - WIDTH / 2.0, screen.left() + 8.0, screen.right() - WIDTH - 8.0);
        let card = Rect::from_min_size(pos2(left, button.bottom() + 10.0), vec2(WIDTH, HEIGHT));
        let mut keep = false;
        egui::Area::new(Id::unique("seamless tile")).fixed_pos(card.min).order(Order::Foreground).show(ctx, |ui| {
            ui.allocate_rect(card, Sense::click_and_drag());
            let painter = ui.painter().clone();
            painter.rect_filled(card.translate(vec2(0.0, 3.0)).expand(1.0), 19, Color32::from_black_alpha(0x50));
            painter.rect_filled(card, 18, argb(CARD));
            painter.rect_stroke(card, 18, Stroke::new(1.0, argb(EDGE)), egui::StrokeKind::Inside);
            let ink = argb(INK);
            let inner = card.shrink(16.0);
            let on = session.seamless();
            let top = Rect::from_min_size(inner.min, vec2(inner.width(), 32.0));
            text(&painter, top.left_center(), Align2::LEFT_CENTER, tr("Seamless tile"), 18.0, Weight::Bold, ink);
            crate::transform::switch(ui, pos2(top.right() - 63.0, top.center().y - 14.0), on, "tile on");
            if ui.interact(top, ui.scope_id().with("on"), Sense::click()).clicked() {
                session.set_seamless(!on);
            }
            // (its words in line with the rest)
            let at = pos2(inner.left() - 14.0, top.bottom() + 8.0);
            let row = Rect::from_min_size(at, vec2(inner.width() + 27.0, 59.0));
            let said = format!("{}%", (shown.dim * 100.0).round());
            let (dim, let_go) = crate::transform::menu_slider_let_go(ui, row, tr("Dim the repeats"), shown.dim, &said);
            shown.dim = dim.unwrap_or(shown.dim);
            keep |= let_go;
            let row = Rect::from_min_size(pos2(inner.left(), row.bottom()), vec2(inner.width(), 42.0));
            text(&painter, row.left_center(), Align2::LEFT_CENTER, tr("Outline the page"), 16.0, Weight::Regular, ink);
            crate::transform::switch(ui, pos2(row.right() - 63.0, row.center().y - 14.0), shown.line, "tile line");
            if ui.interact(row, ui.scope_id().with("line"), Sense::click()).clicked() {
                shown.line = !shown.line;
                keep = true;
            }
        });
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| !card.contains(p) && !button.contains(p))
        });
        if outside || crate::ui::escape(ctx) {
            self.open = false;
        }
        keep
    }
}
