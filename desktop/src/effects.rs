//! A layer's own effects in the layers panel: a short row for each under the layer's, the last its
//! paint goes through on top, as layers lie. A tap on one opens its settings under it, its box shows
//! or hides it, its grip drags it up or down; under them, a row that adds another and a menu for them
//! all. They show while the layer's "fx" mark, on its thumbnail, has them open.

use std::collections::HashSet;

use egui::{Align2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use procraft_core::layer_effects::{EffectControl, EffectInfo, effect_kinds};
use procraft_core::{CanvasSession, PluginLayerFilter, message, tr};
use procraft_engine::document::LayerEffect;

use crate::colours::{Colours, to_hex};
use crate::compact_colours::{CompactColours, Picked};
use crate::filter_list::{self, FilterList};
use crate::icons;
use crate::layers::check_box;
use crate::look::{Look, Themed, Weight, argb, pc, text, text_in};
use crate::menu::{self, Entry, Menu};
use crate::panel::{self, PANEL_TITLE};
use crate::transform::{Slid, menu_slider_let_go, menu_slider_typed, switch};

const ROW: f32 = 40.0;
const GAP: f32 = 1.0;
/// How far in the rows lie under their layer's.
const INDENT: f32 = 20.0;
const FILL: Themed = Themed(0xFF26_2628, 0xFFE4_E4E6);
const OPEN_FILL: Themed = Themed(0xFF33_3336, 0xFFDA_DADD);
const FAINT: Themed = Themed(0xFF8E_8E93, 0xFF7C_7C80);
const CHECK: Themed = Themed(0xFFC7_C7C7, 0xFF57_5757);
const LINE: Themed = Themed(0xFF48_484A, 0xFFC6_C6C8);
const EDGE: Themed = Themed(0x40FF_FFFF, 0x4000_0000);
const DANGER: u32 = 0xFFFF_473D;

/// Where a picker beside the panel has its arrow: off it.
const NO_ARROW: f32 = -10_000.0;
const SLIDER: f32 = 59.0;
const PLAIN: f32 = 42.0;
const CURVE: f32 = 150.0;
const CHANNELS: [u32; 4] = [0xFFC7_C7C7, 0xFFFF_5A52, 0xFF3C_C864, 0xFF4A_90FF];
/// A press this near a curve's point takes it.
const NEAR: f32 = 16.0;

/// What a colour being picked is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Color,
    /// Of a gradient map: what dark, middling or light paint takes.
    Tone(usize),
}

struct Picking {
    layer: u64,
    effect: u32,
    slot: Slot,
    colors: CompactColours,
    /// The swatch tapped, on the window.
    at: Rect,
}

/// An effect dragged by its grip, and where the pointer was last (a pen lifted has none).
struct Dragged {
    layer: u64,
    effect: u32,
    y: f32,
}

/// A curve while one of its points is held.
struct Curving {
    effect: u32,
    points: Vec<(f32, f32)>,
    held: usize,
}

#[derive(Default)]
pub struct EffectsList {
    /// The layers whose effects are listed.
    open: HashSet<u64>,
    /// The effect whose settings show.
    chosen: Option<(u64, u32)>,
    adding: Option<(u64, FilterList)>,
    picking: Option<Picking>,
    dragged: Option<Dragged>,
    channel: usize,
    curving: Option<Curving>,
    menu: Menu,
    menu_for: Option<(u64, Rect)>,
    copied: Vec<LayerEffect>,
    /// Where each effect's grip was last drawn, for the tests to take.
    #[cfg(test)]
    pub grips: std::collections::HashMap<u32, Rect>,
    /// An array to be set out on the canvas: which effect of the current layer, or 0 for a new one.
    pub on_canvas: Option<u32>,
    /// Something to tell of what was tapped.
    pub said: Option<&'static str>,
}

fn control_height(c: &EffectControl) -> f32 {
    match c {
        EffectControl::Slider { .. } => SLIDER,
        EffectControl::Color { .. }
        | EffectControl::Switch { .. }
        | EffectControl::Shuffle { .. }
        | EffectControl::OnCanvas
        | EffectControl::Tones { .. } => PLAIN,
        EffectControl::Curves { .. } => 34.0 + CURVE + 12.0,
    }
}

fn settings_height(e: &EffectInfo) -> f32 {
    e.controls.iter().map(control_height).sum::<f32>() + SLIDER + PLAIN
}

/// Where among `middles` (the rows', from the top; the dragged one's `from`th) a row let go at `y`
/// lands.
fn lands(middles: &[f32], from: usize, y: f32) -> usize {
    middles.iter().enumerate().filter(|&(i, &m)| i != from && m < y).count()
}

fn rgb(color: u32) -> Color32 {
    Color32::from_rgb((color >> 16) as u8, (color >> 8) as u8, color as u8)
}

/// A slider's value `v` as it reads.
fn reading(v: f32, times: f32, unit: &str) -> String {
    let n = (v * times).round();
    format!("{}{unit}", if n == 0.0 { 0.0 } else { n })
}

impl EffectsList {
    pub fn forget(&mut self) {
        let copied = std::mem::take(&mut self.copied);
        *self = EffectsList { copied, ..EffectsList::default() };
    }

    pub fn modal(&self) -> bool {
        self.adding.is_some() || self.picking.is_some() || self.menu.is_open()
    }

    pub fn can_paste(&self) -> bool {
        !self.copied.is_empty()
    }

    pub fn is_open(&self, layer: u64) -> bool {
        self.open.contains(&layer)
    }

    pub fn toggle(&mut self, layer: u64) {
        if !self.open.remove(&layer) {
            self.open.insert(layer);
        }
    }

    /// Effects asked for from layer `layer`'s options: what it has listed, or what there is to add.
    pub fn ask(&mut self, layer: u64, has: bool) {
        self.open.insert(layer);
        if !has {
            self.add(layer);
        }
    }

    fn add(&mut self, layer: u64) {
        let kinds = effect_kinds();
        let listed = kinds.iter().map(|k| PluginLayerFilter {
            id: k.id.to_owned(),
            label: tr(k.label).to_owned(),
            group: tr(k.group).to_owned(),
        });
        self.adding = Some((layer, FilterList::titled(tr("Add Effect"), listed.collect())));
    }

    pub fn paste(&mut self, session: &CanvasSession, layer: u64) {
        if session.paste_layer_effects(layer, &self.copied) {
            self.open.insert(layer);
        }
    }

    /// How tall layer `layer`'s effects are under its row.
    pub fn height(&self, layer: u64, effects: Option<&Vec<EffectInfo>>) -> f32 {
        let Some(effects) = effects.filter(|e| !e.is_empty() && self.open.contains(&layer)) else { return 0.0 };
        let settings: f32 = effects.iter().filter(|e| self.chosen == Some((layer, e.id))).map(settings_height).sum();
        (ROW + GAP) * (effects.len() + 1) as f32 + settings
    }

    /// The effects of layer `layer`, laid out where `ui` has got to.
    pub fn show(&mut self, ui: &mut Ui, look: &mut Look, session: &CanvasSession, layer: u64, effects: &[EffectInfo]) {
        let mut middles = Vec::with_capacity(effects.len());
        let mut tops = Vec::with_capacity(effects.len() + 1);
        for e in effects {
            let chosen = self.chosen == Some((layer, e.id));
            let height = ROW + if chosen { settings_height(e) } else { 0.0 };
            let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            ui.add_space(GAP);
            let all = all.with_min_x(all.left() + INDENT);
            ui.painter().rect_filled(all, 0, argb(if chosen { OPEN_FILL } else { FILL }));
            let row = all.with_max_y(all.top() + ROW);
            middles.push(row.center().y);
            tops.push(all.top());
            let mut inner = ui.new_child(UiBuilder::new().id_salt(("effect", layer, e.id)).max_rect(all));
            inner.set_clip_rect(all.intersect(ui.clip_rect()));
            self.row(&mut inner, look, session, layer, e, row);
            if chosen {
                self.settings(&mut inner, session, layer, e, all.with_min_y(row.bottom()));
            }
        }
        self.reorder(ui, session, layer, effects, &middles, &tops);
        self.last_row(ui, look, layer);
    }

    fn row(&mut self, ui: &mut Ui, look: &mut Look, session: &CanvasSession, layer: u64, e: &EffectInfo, row: Rect) {
        let held = self.dragged.as_ref().is_some_and(|d| (d.layer, d.effect) == (layer, e.id));
        let ink = if e.on && !held { argb(PANEL_TITLE) } else { argb(FAINT) };
        let whole = ui.interact(row, ui.scope_id().with("row"), Sense::click());
        if whole.clicked() {
            self.chosen = (self.chosen != Some((layer, e.id))).then_some((layer, e.id));
        }
        // the grip: two short lines
        let grip = Rect::from_min_size(row.min, vec2(34.0, row.height()));
        for dy in [-3.0, 3.0] {
            let y = grip.center().y + dy;
            let line = [pos2(grip.center().x - 7.0, y), pos2(grip.center().x + 7.0, y)];
            ui.painter().line_segment(line, Stroke::new(1.5, argb(FAINT)));
        }
        #[cfg(test)]
        self.grips.insert(e.id, panel::to_window(ui.ctx()).mul_rect(grip));
        let grabbed = ui.interact(grip, ui.scope_id().with("grip"), Sense::click_and_drag());
        if grabbed.hovered() || held {
            ui.ctx().set_cursor_icon(if held { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        }
        if grabbed.clicked() {
            self.chosen = (self.chosen != Some((layer, e.id))).then_some((layer, e.id));
        }
        if grabbed.dragged()
            && let Some(p) = grabbed.interact_pointer_pos()
        {
            self.dragged = Some(Dragged { layer, effect: e.id, y: p.y });
        }
        let check = Rect::from_center_size(pos2(row.right() - 30.0, row.center().y), vec2(44.0, row.height()));
        check_box(ui, look, check.center(), e.on, argb(CHECK));
        if ui.interact(check, ui.scope_id().with("on"), Sense::click()).clicked() {
            session.set_layer_effect_on(layer, e.id, !e.on);
        }
        let mut right = check.left() - 4.0;
        if e.opacity < 0.995 {
            let at = pos2(right, row.center().y);
            let shown = reading(e.opacity, 100.0, "%");
            right = text(ui.painter(), at, Align2::RIGHT_CENTER, &shown, 13.0, Weight::Regular, argb(FAINT)).left();
        }
        let at = pos2(grip.right() + 2.0, row.center().y);
        text_in(ui.painter(), at, Align2::LEFT_CENTER, tr(&e.label), 15.0, Weight::Regular, ink, right - at.x - 8.0);
    }

    /// The effect dragged by its grip: where it would land shown, and moved there as it is let go.
    fn reorder(
        &mut self,
        ui: &Ui,
        session: &CanvasSession,
        layer: u64,
        effects: &[EffectInfo],
        middles: &[f32],
        tops: &[f32],
    ) {
        let Some(d) = self.dragged.as_ref().filter(|d| d.layer == layer) else { return };
        let Some(from) = effects.iter().position(|e| e.id == d.effect) else {
            self.dragged = None;
            return;
        };
        let to = lands(middles, from, d.y);
        // (over the row there now, or under it where it comes down past it)
        let line = if to == from {
            None
        } else if to < from {
            tops.get(to).copied()
        } else {
            tops.get(to + 1).copied().or_else(|| Some(ui.cursor().top()))
        };
        if let Some(y) = line {
            let rect = ui.max_rect();
            let ends = [pos2(rect.left() + INDENT, y - GAP / 2.0), pos2(rect.right(), y - GAP / 2.0)];
            ui.painter().line_segment(ends, Stroke::new(2.5, argb(pc::ACCENT)));
        }
        if !ui.input(|i| i.pointer.any_down()) {
            session.move_layer_effect(layer, d.effect, to);
            self.dragged = None;
        }
        ui.ctx().request_repaint();
    }

    /// Under the effects: Add Effect, and the menu for them all.
    fn last_row(&mut self, ui: &mut Ui, look: &mut Look, layer: u64) {
        let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        ui.add_space(GAP);
        let row = all.with_min_x(all.left() + INDENT);
        ui.painter().rect_filled(row, 0, argb(FILL));
        let more = Rect::from_center_size(pos2(row.right() - 30.0, row.center().y), vec2(44.0, row.height()));
        for dx in [-6.0, 0.0, 6.0] {
            ui.painter().circle_filled(more.center() + vec2(dx, 0.0), 1.8, argb(CHECK));
        }
        let adds = row.with_max_x(more.left());
        look.icon(ui, &icons::PLUS_MEDIUM, pos2(adds.left() + 17.0, adds.center().y), 28.0, argb(pc::ACCENT));
        let at = pos2(adds.left() + 36.0, adds.center().y);
        text(ui.painter(), at, Align2::LEFT_CENTER, tr("Add Effect"), 15.0, Weight::Regular, argb(pc::ACCENT));
        if ui.interact(adds, ui.scope_id().with(("add effect", layer)), Sense::click()).clicked() {
            self.add(layer);
        }
        if ui.interact(more, ui.scope_id().with(("effects menu", layer)), Sense::click()).clicked() {
            self.menu_for = Some((layer, more));
            self.menu.open();
        }
    }

    fn settings(&mut self, ui: &mut Ui, session: &CanvasSession, layer: u64, e: &EffectInfo, rect: Rect) {
        let mut y = rect.top();
        let mut next = |height: f32| {
            let at = Rect::from_min_size(pos2(rect.left() + 4.0, y), vec2(rect.width() - 8.0, height));
            y += height;
            at
        };
        for c in &e.controls {
            let at = next(control_height(c));
            match c {
                EffectControl::OnCanvas => {
                    if button(ui, at, tr("Edit on Canvas"), argb(pc::ACCENT), "on canvas") {
                        self.on_canvas = Some(e.id);
                        if !session.layers().iter().any(|l| l.current && l.id == layer) {
                            session.select_layer(layer);
                        }
                    }
                }
                &EffectControl::Slider { key, label, least, most, value, times, unit, .. } => {
                    let span = (most - least).max(1e-6);
                    let shown = reading(value, times, unit);
                    // (sizes in pixels take more of the slider the smaller they are)
                    let fine = times == 1.0 && unit == " px" && least >= 0.0;
                    let part = ((value - least) / span).clamp(0.0, 1.0);
                    let part = if fine { part.sqrt() } else { part };
                    let Slid { at: slid, typed, let_go } = menu_slider_typed(ui, at, tr(label), part, &shown);
                    if slid.is_some() || let_go {
                        // a whole step of what it reads
                        let across = |k: f32| if fine { k * k } else { k };
                        let v = slid.map_or(value, |k| ((least + span * across(k)) * times).round() / times);
                        let v = typed.map_or(v, |n| n / times);
                        session.set_layer_effect_value(layer, e.id, key, v.clamp(least, most), let_go);
                    }
                }
                &EffectControl::Color { rgb: color } => {
                    named(ui, at, tr("Color"));
                    let swatch =
                        Rect::from_center_size(pos2(at.right() - 13.0 - 20.0, at.center().y), vec2(40.0, 24.0));
                    if tapped_swatch(ui, swatch, color, "color") {
                        self.pick(ui, layer, e.id, Slot::Color, color, swatch);
                    }
                }
                &EffectControl::Switch { key, label, on } => {
                    named(ui, at, tr(label));
                    switch(ui, pos2(at.right() - 13.0 - 63.0, at.center().y - 14.0), on, ("effect switch", key));
                    if ui.interact(at, ui.scope_id().with(key), Sense::click()).clicked() {
                        let v = if on { 0.0 } else { 1.0 };
                        session.set_layer_effect_value(layer, e.id, key, v, true);
                    }
                }
                &EffectControl::Shuffle { key, label } => {
                    if button(ui, at, tr(label), argb(pc::ACCENT), key) {
                        session.shuffle_layer_effect(layer, e.id, key);
                    }
                }
                EffectControl::Tones { colors } => {
                    let width = at.width() / 3.0;
                    let names = [tr("Shadows"), tr("Midtones"), tr("Highlights")];
                    for (n, (&color, name)) in colors.iter().zip(names).enumerate() {
                        let left = at.left() + 14.0 + width * n as f32;
                        let swatch = Rect::from_min_size(pos2(left, at.center().y - 11.0), vec2(26.0, 22.0));
                        let words = pos2(swatch.right() + 6.0, at.center().y);
                        let room = width - 14.0 - 32.0 + 8.0;
                        let ink = argb(PANEL_TITLE);
                        text_in(ui.painter(), words, Align2::LEFT_CENTER, name, 13.0, Weight::Regular, ink, room);
                        if tapped_swatch(ui, swatch, color, ("tone", n)) {
                            self.pick(ui, layer, e.id, Slot::Tone(n), color, swatch);
                        }
                    }
                }
                EffectControl::Curves { curves } => self.curves(ui, session, layer, e.id, curves, at),
            }
        }
        let at = next(SLIDER);
        let shown = reading(e.opacity, 100.0, "%");
        let (slid, let_go) = menu_slider_let_go(ui, at, tr("Opacity"), e.opacity, &shown);
        if slid.is_some() || let_go {
            session.set_layer_effect_opacity(layer, e.id, slid.unwrap_or(e.opacity), let_go);
        }
        let at = next(PLAIN);
        ui.painter().line_segment([at.left_top(), at.right_top()], Stroke::new(1.0, argb(LINE)));
        let third = at.width() / 3.0;
        let part = |n: f32| Rect::from_min_size(pos2(at.left() + third * n, at.top()), vec2(third, at.height()));
        let ink = argb(PANEL_TITLE);
        if button(ui, part(0.0), tr("Reset"), ink, "reset") {
            session.reset_layer_effect(layer, e.id);
        }
        if button(ui, part(1.0), tr("Duplicate"), ink, "duplicate")
            && let Some(copy) = session.duplicate_layer_effect(layer, e.id)
        {
            self.chosen = Some((layer, copy));
        }
        if button(ui, part(2.0), tr("Delete"), argb(DANGER), "delete") {
            session.remove_layer_effect(layer, e.id);
            self.chosen = None;
        }
    }

    /// The curves: a dot for each channel, and the one chosen, its points dragged about; a press on
    /// the line adds one, and one dragged off the box goes.
    fn curves(
        &mut self,
        ui: &mut Ui,
        session: &CanvasSession,
        layer: u64,
        effect: u32,
        curves: &[Vec<(f32, f32)>; 4],
        at: Rect,
    ) {
        for (n, &color) in CHANNELS.iter().enumerate() {
            let center = pos2(at.left() + 24.0 + 30.0 * n as f32, at.top() + 17.0);
            ui.painter().circle_filled(center, 7.0, argb(color));
            if self.channel == n {
                ui.painter().circle_stroke(center, 10.5, Stroke::new(1.5, argb(PANEL_TITLE)));
            }
            let place = Rect::from_center_size(center, vec2(30.0, 32.0));
            if ui.interact(place, ui.scope_id().with(("curve channel", n)), Sense::click()).clicked() {
                self.channel = n;
            }
        }
        let area = Rect::from_min_size(pos2(at.left() + 14.0, at.top() + 34.0), vec2(at.width() - 28.0, CURVE));
        let channel = self.channel.min(3);
        let kept = curves.get(channel).cloned().unwrap_or_default();
        let place = |(x, y): (f32, f32)| pos2(area.left() + area.width() * x, area.bottom() - area.height() * y);
        let back = |p: Pos2| ((p.x - area.left()) / area.width(), (area.bottom() - p.y) / area.height());

        let response = ui.interact(area.expand(8.0), ui.scope_id().with("curve"), Sense::click_and_drag());
        let pointer = response.interact_pointer_pos();
        if response.is_pointer_button_down_on() {
            if self.curving.as_ref().is_none_or(|c| c.effect != effect)
                && let Some(p) = pointer
            {
                let mut points = kept.clone();
                let near = points.iter().position(|&q| place(q).distance(p) <= NEAR);
                let held = near.unwrap_or_else(|| {
                    let (x, y) = back(p);
                    let i = points.iter().filter(|q| q.0 < x).count().clamp(1, points.len().max(1));
                    points.insert(i.min(points.len()), (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)));
                    i
                });
                self.curving = Some(Curving { effect, points, held });
            }
            if let (Some(c), Some(p)) = (self.curving.as_mut(), pointer) {
                let (x, y) = back(p);
                let i = c.held;
                let least = i.checked_sub(1).and_then(|k| c.points.get(k)).map_or(0.0, |q| q.0 + 0.01);
                let most = c.points.get(i + 1).map_or(1.0, |q| q.0 - 0.01);
                if let Some(q) = c.points.get_mut(i) {
                    *q = (x.clamp(least.min(most), most.max(least)), y.clamp(0.0, 1.0));
                }
                session.set_layer_effect_curve(layer, effect, channel, &c.points, false);
            }
        } else if let Some(mut c) = self.curving.take_if(|c| c.effect == effect) {
            let inside = c.held > 0 && c.held + 1 < c.points.len();
            if inside && pointer.is_some_and(|p| !area.expand(28.0).contains(p)) {
                c.points.remove(c.held);
            }
            session.set_layer_effect_curve(layer, effect, channel, &c.points, true);
        }
        let points = self.curving.as_ref().filter(|c| c.effect == effect).map_or(&kept, |c| &c.points);

        let painter = ui.painter();
        painter.rect_filled(area, 4, argb(FILL));
        for k in 1..4 {
            let k = k as f32 / 4.0;
            let line = Stroke::new(1.0, argb(LINE));
            painter.line_segment([place((k, 0.0)), place((k, 1.0))], line);
            painter.line_segment([place((0.0, k)), place((1.0, k))], line);
        }
        let table = procraft_engine::tone::curve_table(points);
        let line: Vec<Pos2> =
            table.iter().enumerate().map(|(i, &h)| place((i as f32 / 255.0, f32::from(h) / 255.0))).collect();
        let ink = argb(CHANNELS.get(channel).copied().unwrap_or(0xFFFF_FFFF));
        painter.add(egui::Shape::line(line, Stroke::new(2.0, ink)));
        for &q in points {
            painter.circle_filled(place(q), 5.0, Color32::WHITE);
            painter.circle_stroke(place(q), 5.0, Stroke::new(1.0, Color32::from_black_alpha(0x60)));
        }
    }

    fn pick(&mut self, ui: &Ui, layer: u64, effect: u32, slot: Slot, color: u32, swatch: Rect) {
        let at = panel::to_window(ui.ctx()).mul_rect(swatch);
        self.picking = Some(Picking { layer, effect, slot, colors: CompactColours::new(color, 0.0), at });
    }

    /// What opens over the panel: the effects to add, a colour's picker, the menu for them all.
    pub fn over(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        colours: &Colours,
        panel: Rect,
        backdrops: &mut Vec<f32>,
    ) {
        if let Some((layer, list)) = &mut self.adding {
            let layer = *layer;
            match list.show(ctx) {
                filter_list::Picked::Open => {}
                filter_list::Picked::Cancelled => self.adding = None,
                filter_list::Picked::Filter(kind) => {
                    self.adding = None;
                    // (an array is set out on the canvas, about what the layer has)
                    if kind == procraft_engine::array::EFFECT {
                        self.open.insert(layer);
                        if !session.layers().iter().any(|l| l.current && l.id == layer) {
                            session.select_layer(layer);
                        }
                        self.on_canvas = Some(0);
                        return;
                    }
                    match session.add_layer_effect(layer, &kind, to_hex(colours.rgb())) {
                        Some(new) => {
                            self.chosen = Some((layer, new));
                            self.open.insert(layer);
                        }
                        None => self.said = Some(tr("This layer can\u{2019}t take another effect")),
                    }
                }
            }
        }
        self.picker(ctx, look, session, colours, panel::to_window(ctx).mul_rect(panel));
        self.menu(ctx, look, session, backdrops);
    }

    fn picker(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        colours: &Colours,
        panel: Rect,
    ) {
        let Some(p) = &mut self.picking else { return };
        let screen = ctx.content_rect();
        let size = p.colors.size();
        // beside the panel, its middle by the swatch: over it, it would hide what it is for
        let beside =
            if panel.left() - screen.left() > size.x + 8.0 { panel.left() - 8.0 - size.x } else { panel.right() + 8.0 };
        let left = panel::within(beside, screen.left(), screen.right() - size.x);
        let top =
            panel::within(p.at.center().y - size.y / 2.0, screen.top() + pc::BAR_HEIGHT, screen.bottom() - size.y);
        let rect = Rect::from_min_size(pos2(left, top), size);
        let p3 = procraft_core::colours_in_p3(session.profile());
        let picked = p.colors.show(ctx, look, rect, NO_ARROW, &colours.palettes, colours.harmony, p3);
        let done = matches!(picked, Some(Picked::Closed));
        let color = match picked {
            Some(Picked::Colour(rgb)) => rgb,
            Some(Picked::Closed) => p.colors.rgb(),
            None => return,
        };
        match p.slot {
            Slot::Color => _ = session.set_layer_effect_color(p.layer, p.effect, color, done),
            Slot::Tone(n) => {
                let effects = session.layer_effects();
                let of = effects.get(&p.layer).and_then(|e| e.iter().find(|e| e.id == p.effect));
                let tones = of.and_then(|e| {
                    e.controls.iter().find_map(|c| match c {
                        EffectControl::Tones { colors } => Some(*colors),
                        _ => None,
                    })
                });
                if let Some(mut colors) = tones {
                    if let Some(c) = colors.get_mut(n) {
                        *c = color;
                    }
                    session.set_layer_effect_tones(p.layer, p.effect, colors, done);
                }
            }
        }
        if done {
            self.picking = None;
        }
    }

    fn menu(&mut self, ctx: &egui::Context, look: &mut Look, session: &CanvasSession, backdrops: &mut Vec<f32>) {
        let Some((layer, from)) = self.menu_for else { return };
        let ink = menu::INK;
        let mut entries = vec![Entry::Item(&icons::MENU_DUPLICATE, message!("Copy Effects"), ink)];
        if !self.copied.is_empty() {
            entries.push(Entry::Item(&icons::MENU_DUPLICATE, message!("Paste Effects"), ink));
        }
        entries.push(Entry::Item(&icons::MENU_MERGE, message!("Flatten Effects"), ink));
        entries.push(menu::DIVIDER);
        entries.push(Entry::Item(&icons::MENU_TRASH, message!("Delete All"), menu::DANGER));
        let size = vec2(menu::LIBRARY_WIDTH, menu::entries_height(&entries));
        let screen = panel::screen(ctx);
        let left = panel::within(from.right() - size.x, screen.left(), screen.right() - size.x);
        let top = panel::within(from.bottom(), screen.top(), screen.bottom() - size.y);
        let rect = Rect::from_min_size(pos2(left, top), size);
        let mut tapped = None;
        let from = pos2(from.center().x, rect.top());
        self.menu.show(ctx, "effects menu", rect, from, menu::OVER_A_PANEL, backdrops, |ui| {
            tapped = menu::entries(ui, look, rect, &entries);
        });
        let Some(Entry::Item(_, label, _)) = tapped.and_then(|i| entries.get(i)) else { return };
        self.menu.close();
        match *label {
            "Copy Effects" => self.copied = session.copy_layer_effects(layer),
            "Paste Effects" => self.paste(session, layer),
            "Flatten Effects" => _ = session.flatten_layer_effects(layer),
            _ => _ = session.clear_layer_effects(layer),
        }
    }
}

fn named(ui: &Ui, at: Rect, label: &str) {
    let ink = argb(PANEL_TITLE);
    let words = pos2(at.left() + 14.0, at.center().y);
    text_in(ui.painter(), words, Align2::LEFT_CENTER, label, 16.0, Weight::Regular, ink, at.width() - 100.0);
}

fn button(ui: &Ui, at: Rect, label: &str, ink: Color32, id: &str) -> bool {
    text(ui.painter(), at.center(), Align2::CENTER_CENTER, label, 15.0, Weight::Regular, ink);
    ui.interact(at, ui.scope_id().with(id), Sense::click()).clicked()
}

fn tapped_swatch(ui: &Ui, at: Rect, color: u32, id: impl std::hash::Hash + std::fmt::Debug) -> bool {
    ui.painter().rect_filled(at, 6, rgb(color));
    ui.painter().rect_stroke(at, 6, Stroke::new(1.0, argb(EDGE)), egui::StrokeKind::Inside);
    ui.interact(at.expand(6.0), ui.scope_id().with(("swatch", Id::unique(id))), Sense::click()).clicked()
}

/// The "fx" mark on the thumbnail `thumb` of a layer with effects; whether it was tapped, to list
/// them or put them away.
pub fn mark(ui: &Ui, layer: u64, thumb: Rect, open: bool) -> bool {
    let at = Rect::from_min_size(pos2(thumb.right() - 27.0, thumb.bottom() - 19.0), vec2(25.0, 17.0));
    let fill = if open { argb(pc::ACCENT) } else { Color32::from_black_alpha(0xB0) };
    ui.painter().rect_filled(at, CornerRadius::same(5), fill);
    let line = Stroke::new(1.0, Color32::from_white_alpha(0x50));
    ui.painter().rect_stroke(at, CornerRadius::same(5), line, egui::StrokeKind::Inside);
    text(ui.painter(), at.center(), Align2::CENTER_CENTER, "fx", 12.0, Weight::SemiBold, Color32::WHITE); // i18n: literal
    ui.interact(at.expand(6.0), ui.scope_id().with(("effects mark", layer)), Sense::click()).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_effect_lands_among_the_others_by_where_it_is_let_go() {
        let rows = [20.0, 60.0, 100.0];
        assert_eq!([0.0, 30.0, 70.0, 130.0].map(|y| lands(&rows, 0, y)), [0, 0, 1, 2]);
        assert_eq!([0.0, 30.0, 70.0, 130.0].map(|y| lands(&rows, 2, y)), [0, 1, 2, 2]);
    }

    #[test]
    fn a_setting_reads_as_a_whole_number_never_minus_nothing() {
        assert_eq!(reading(-0.001, 100.0, "%"), "0%");
        assert_eq!(reading(0.456, 100.0, "%"), "46%");
    }
}
