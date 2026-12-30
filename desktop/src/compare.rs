//! Before and after: the artwork as it was when it was opened, left of a line dragged across the
//! canvas, and as it is now right of it. The picture of before is taken once, as the artwork opens, on
//! a thread of its own; nothing is drawn or read while this is off.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use egui::{Align2, Color32, Id, LayerId, Order, Pos2, Rect, Sense, Stroke, pos2, vec2};
use procraft_core::{CanvasSession, ThumbnailImage, tr};

use crate::look::{Weight, argb, text};

/// The longest side the picture of before is kept at (pixels).
const SIDE: u32 = 2560;
/// Behind a picture of before that is clear in places, so that what is there now doesn't show.
const UNDER: Color32 = Color32::from_rgb(0xE8, 0xE8, 0xE8);
const GRIP: f32 = 17.0;

#[derive(Default)]
struct Before {
    picture: Option<ThumbnailImage>,
}

pub struct Compare {
    pub on: bool,
    /// Where the line is, as a share of the canvas's width on the window.
    split: f32,
    /// The canvas's size when the picture was taken.
    size: (f32, f32),
    before: Arc<Mutex<Before>>,
    shown: Option<egui::TextureHandle>,
}

impl Default for Compare {
    fn default() -> Compare {
        Compare { on: false, split: 0.5, size: (0.0, 0.0), before: Arc::default(), shown: None }
    }
}

impl Compare {
    /// `session`'s artwork was just opened: how it is now is its before. A `model` has none.
    pub fn begin(&mut self, session: &Arc<CanvasSession>, model: bool) {
        let info = session.info();
        *self = Compare { size: (info.width as f32, info.height as f32), ..Compare::default() };
        if model {
            return;
        }
        let (session, before) = (Arc::downgrade(session), Arc::downgrade(&self.before));
        std::thread::spawn(move || {
            // (none until the canvas is first drawn; the artwork may be left before then)
            for _ in 0..200 {
                let (Some(session), Some(before)) = (session.upgrade(), before.upgrade()) else { return };
                if let Some(picture) = session.canvas_thumbnail(SIDE) {
                    before.lock().unwrap_or_else(PoisonError::into_inner).picture = Some(picture);
                    return;
                }
                drop((session, before));
                std::thread::sleep(Duration::from_millis(50));
            }
        });
    }

    /// While on, draws what was there left of the line over `canvas` (the window's part the canvas
    /// shows in), and the line, dragged by its grip.
    pub fn show(&mut self, ctx: &egui::Context, session: &CanvasSession, canvas: Rect) {
        if !self.on {
            self.shown = None;
            return;
        }
        let canvas = canvas.intersect(ctx.content_rect());
        if canvas.width() < 80.0 || canvas.height() < 80.0 {
            return;
        }
        if self.shown.is_none() {
            let held = self.before.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(p) = &held.picture else {
                ctx.request_repaint_after(Duration::from_millis(50));
                return;
            };
            let size = [p.width as usize, p.height as usize];
            let image = egui::ColorImage::from_rgba_premultiplied(size, &p.rgba);
            self.shown = Some(ctx.load_texture("before", image, egui::TextureOptions::LINEAR));
        }
        let Some(before) = &self.shown else { return };
        let x = canvas.left() + canvas.width() * self.split;
        let left = Rect::from_min_max(canvas.min, pos2(x, canvas.bottom()));
        let ppp = ctx.pixels_per_point();
        let m = session.view_matrix();
        let [a, b, c, d, e, f] = m.as_slice() else { return };
        let at = |u: f32, v: f32| -> Pos2 {
            let (x, y) = (u * self.size.0, v * self.size.1);
            pos2((a * x + c * y + e) / ppp, (b * x + d * y + f) / ppp)
        };
        let painter = ctx.layer_painter(LayerId::background()).with_clip_rect(left);
        for (texture, colour) in [(egui::TextureId::default(), UNDER), (before.id(), Color32::WHITE)] {
            let mut mesh = egui::Mesh::with_texture(texture);
            for (u, v) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                let uv = if texture == before.id() { pos2(u, v) } else { egui::epaint::WHITE_UV };
                mesh.vertices.push(egui::epaint::Vertex { pos: at(u, v), uv, color: colour });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(egui::Shape::mesh(mesh));
        }
        self.line(ctx, canvas, x);
    }

    /// The line at `x` with its grip and what each side is.
    fn line(&mut self, ctx: &egui::Context, canvas: Rect, x: f32) {
        let grip = pos2(x, canvas.center().y);
        let area = egui::Area::new(Id::unique("before and after line"))
            .order(Order::Background)
            .fixed_pos(grip - vec2(GRIP, GRIP))
            .constrain(false);
        area.show(ctx, |ui| {
            let (at, held) = ui.allocate_exact_size(vec2(GRIP * 2.0, GRIP * 2.0), Sense::drag());
            // (the line lies among the canvas's own: a press on its grip, or as near as takes it, is not one
            // on the canvas)
            crate::screen::claim(ui, at.expand(ui.ctx().global_style().interaction.interact_radius + 2.0));
            let painter = ui.painter().clone().with_clip_rect(canvas);
            let ends = [pos2(x, canvas.top()), pos2(x, canvas.bottom())];
            painter.line_segment(ends, Stroke::new(3.0, Color32::from_black_alpha(70)));
            painter.line_segment(ends, Stroke::new(1.5, Color32::WHITE));
            painter.circle(grip, GRIP - 2.0, Color32::WHITE, Stroke::new(1.0, Color32::from_black_alpha(70)));
            let ink = Stroke::new(1.8, argb(crate::look::pc::ACCENT));
            for side in [-1.0, 1.0] {
                let tip = grip + vec2(9.0 * side, 0.0);
                painter.line_segment([tip, tip + vec2(-4.0 * side, -4.0)], ink);
                painter.line_segment([tip, tip + vec2(-4.0 * side, 4.0)], ink);
            }
            for (said, side, align) in
                [(tr("Before"), -1.0, Align2::RIGHT_CENTER), (tr("After"), 1.0, Align2::LEFT_CENTER)]
            {
                let at = pos2(x + 14.0 * side, canvas.top() + 26.0);
                let wide = painter.layout_no_wrap(said.to_owned(), Weight::Medium.font(13.0), Color32::WHITE).size().x;
                let pill = align.anchor_size(at + vec2(8.0 * -side, 0.0), vec2(wide + 16.0, 24.0));
                let pill = pill.translate(vec2(8.0 * side, 0.0));
                painter.rect_filled(pill, 12.0, Color32::from_black_alpha(150));
                text(&painter, pill.center(), Align2::CENTER_CENTER, said, 13.0, Weight::Medium, Color32::WHITE);
            }
            if held.hovered() || held.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if let Some(at) = held.interact_pointer_pos().filter(|_| held.dragged()) {
                self.split = ((at.x - canvas.left()) / canvas.width()).clamp(0.02, 0.98);
                ui.ctx().request_repaint();
            }
        });
    }
}
