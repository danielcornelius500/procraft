//! A layer's own effects in the layers panel: put away under its "fx" mark, on its thumbnail, which
//! lists them, one layer's at a time: a short row for each, the last its paint goes through on top, as
//! layers lie. A tap on one opens its settings under it, its box shows or hides it, its grip drags it up
//! or down, and slid to either side it shows what else can be done with it; over a layer with others
//! clipped to it, an icon has the effect go under them, leave them alone or lie over them too. The mark
//! held, or pressed with the other button, has a menu for them all. They are added from the Adjustments
//! menu.

use egui::{Align2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use procraft_core::layer_effects::{EffectControl, EffectInfo, clip_ways};
use procraft_core::{CanvasSession, message, tr};
use procraft_engine::document::{EffectClip, LayerEffect};

use crate::colours::Colours;
use crate::compact_colours::{CompactColours, Picked};
use crate::icons::{self, Icon, Part};
use crate::layers::check_box;
use crate::look::{Look, Themed, Weight, argb, pc, text, text_in};
use crate::menu::{self, Entry, Menu};
use crate::panel::{self, PANEL_TITLE};
use crate::sweep::Sweep;
use crate::transform::{Slid, menu_slider_let_go, menu_slider_typed, switch};
use procraft_core::layers::Shown;

const ROW: f32 = 34.0;
/// The buttons beside a row slid aside, and how far it goes for them.
const AWAY: f32 = 64.0;
const REACH: f32 = AWAY * 4.0 + 2.0;
/// A press that has moved this far sideways slides its row; let go this far on, it stays there.
const SLIDES: f32 = 6.0;
const STAYS: f32 = 26.0;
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
const AWAY_FILL: Themed = Themed(0xFF3F_3F42, 0xFFC9_C9CC);

/// How an effect goes with what is clipped to its layer: under it, beside it, over it. The clipped
/// layer is the smaller square, the effect the larger.
const CLIP_UNDER: Icon = Icon {
    name: "clip over effect",
    width: 24.0,
    height: 24.0,
    parts: &[
        Part { d: "M4 4L15 4L15 15L4 15Z", stroke: 1.4, fill: false, even_odd: false },
        Part { d: "M9 9L20 9L20 20L9 20Z", stroke: 0.0, fill: true, even_odd: false },
    ],
};
const CLIP_ASIDE: Icon = Icon {
    name: "clip skips effect",
    width: 24.0,
    height: 24.0,
    parts: &[
        Part {
            d: "M12 4C16.4 4 20 7.6 20 12C20 16.4 16.4 20 12 20C7.6 20 4 16.4 4 12C4 7.6 7.6 4 12 4Z",
            stroke: 1.6,
            fill: false,
            even_odd: false,
        },
        Part { d: "M6.5 6.5L17.5 17.5", stroke: 1.6, fill: false, even_odd: false },
    ],
};
const CLIP_OVER: Icon = Icon {
    name: "effect over clip",
    width: 24.0,
    height: 24.0,
    parts: &[
        Part { d: "M4 4L15 4L15 15L4 15Z", stroke: 0.0, fill: true, even_odd: false },
        Part { d: "M17.5 9L20 9L20 20L9 20L9 17.5", stroke: 1.4, fill: false, even_odd: false },
    ],
};

/// Where a picker beside the panel has its arrow: off it.
const NO_ARROW: f32 = -10_000.0;
const SLIDER: f32 = 59.0;
const PLAIN: f32 = 42.0;
const CURVE: f32 = 150.0;
const CHOICE: f32 = 46.0;
const CHANNELS: [u32; 4] = [0xFFC7_C7C7, 0xFFFF_5A52, 0xFF3C_C864, 0xFF4A_90FF];
/// A press this near a curve's point takes it.
const NEAR: f32 = 16.0;

/// What a colour being picked is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Color,
    LastColor,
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

/// An effect's row being slid aside: how far it was as it was taken, and how far it has gone.
struct Sliding {
    layer: u64,
    effect: u32,
    from: f32,
    by: f32,
}

/// A curve while one of its points is held.
struct Curving {
    effect: u32,
    points: Vec<(f32, f32)>,
    held: usize,
}

#[derive(Default)]
pub struct EffectsList {
    /// The layer whose effects are listed.
    open: Option<u64>,
    /// The effect whose settings show.
    chosen: Option<(u64, u32)>,
    picking: Option<Picking>,
    dragged: Option<Dragged>,
    sliding: Option<Sliding>,
    /// The effect slid aside, and whether to the right.
    aside: Option<(u64, u32, bool)>,
    /// The interface's pass the list was last looked at in: put away once the panel has been closed.
    pass: u64,
    /// It was told that rows slide.
    told: bool,
    channel: usize,
    curving: Option<Curving>,
    menu: Menu,
    menu_for: Option<(u64, Rect)>,
    copied: Vec<LayerEffect>,
    /// Where each effect's grip was last drawn, for the tests to take.
    #[cfg(test)]
    pub grips: std::collections::HashMap<u32, Rect>,
    /// An array or a gradient to be set out on the canvas: which effect of the current layer.
    pub on_canvas: Option<u32>,
    /// An adjustment to be set in its own panel: its layer and which effect.
    pub in_panel: Option<(u64, u32)>,
    /// The effect chosen is to be brought into view.
    reveal: bool,
    /// Something to tell of what was tapped.
    pub said: Option<&'static str>,
}

fn control_height(c: &EffectControl) -> f32 {
    match c {
        EffectControl::Slider { .. } => SLIDER,
        EffectControl::Color { .. }
        | EffectControl::LastColor { .. }
        | EffectControl::Switch { .. }
        | EffectControl::Shuffle { .. }
        | EffectControl::OnCanvas
        | EffectControl::InPanel
        | EffectControl::Tones { .. } => PLAIN,
        EffectControl::Choice { .. } => CHOICE,
        EffectControl::Curves { .. } => 34.0 + CURVE + 12.0,
    }
}

fn settings_height(e: &EffectInfo) -> f32 {
    e.controls.iter().map(control_height).sum::<f32>() + SLIDER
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
        *self = EffectsList { copied, told: self.told, ..EffectsList::default() };
    }

    /// The panel shows: the list is as it was left only while it has been open since.
    pub fn looked_at(&mut self, ctx: &egui::Context) {
        let pass = ctx.cumulative_pass_nr();
        if pass > self.pass + 2 && !self.reveal {
            (self.open, self.chosen, self.aside) = (None, None, None);
        }
        self.pass = pass;
    }

    pub fn modal(&self) -> bool {
        self.picking.is_some() || self.menu.is_open()
    }

    pub fn can_paste(&self) -> bool {
        !self.copied.is_empty()
    }

    pub fn is_open(&self, layer: u64) -> bool {
        self.open == Some(layer)
    }

    pub fn toggle(&mut self, layer: u64) {
        self.open = (self.open != Some(layer)).then_some(layer);
        (self.chosen, self.aside) = (None, None);
        if self.open.is_some() && !std::mem::replace(&mut self.told, true) {
            self.said = Some(tr("Swipe an effect for more"));
        }
    }

    /// Lists layer `layer`'s effects with the settings of `effect` open, brought into view.
    pub fn show_settings(&mut self, layer: u64, effect: u32) {
        self.open = Some(layer);
        self.chosen = Some((layer, effect));
        self.aside = None;
        self.reveal = true;
    }

    /// Opens the menu for all of layer `layer`'s effects, under `from`.
    pub fn open_menu(&mut self, layer: u64, from: Rect) {
        self.menu_for = Some((layer, from));
        self.menu.open();
    }

    fn paste(&mut self, session: &CanvasSession, layer: u64) {
        session.paste_layer_effects(layer, &self.copied);
    }

    /// How tall layer `layer`'s effects are under its row.
    pub fn height(&self, layer: u64, effects: Option<&Vec<EffectInfo>>) -> f32 {
        let Some(effects) = effects.filter(|e| !e.is_empty() && self.open == Some(layer)) else { return 0.0 };
        let settings: f32 = effects.iter().filter(|e| self.chosen == Some((layer, e.id))).map(settings_height).sum();
        (ROW + GAP) * effects.len() as f32 + settings
    }

    /// The effects of layer `layer`, laid out where `ui` has got to; whether others are clipped to it.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        layer: u64,
        effects: &[EffectInfo],
        clipped_to: bool,
        sweep: &mut Sweep,
    ) {
        let mut middles = Vec::with_capacity(effects.len());
        let mut tops = Vec::with_capacity(effects.len() + 1);
        for e in effects {
            let chosen = self.chosen == Some((layer, e.id));
            let height = ROW + if chosen { settings_height(e) } else { 0.0 };
            let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            ui.add_space(GAP);
            let all = all.with_min_x(all.left() + INDENT);
            let row = all.with_max_y(all.top() + ROW);
            middles.push(row.center().y);
            tops.push(all.top());
            let mut inner = ui.new_child(UiBuilder::new().id_salt(("effect", layer, e.id)).max_rect(all));
            inner.set_clip_rect(all.intersect(ui.clip_rect()));
            let slide = self.slide(&inner, session, layer, e, row);
            let moved = row.translate(vec2(slide, 0.0));
            inner.painter().rect_filled(moved, 0, argb(if chosen { OPEN_FILL } else { FILL }));
            inner.painter().rect_filled(all.with_min_y(row.bottom()), 0, argb(OPEN_FILL));
            self.row(&mut inner, look, session, layer, e, moved, clipped_to, sweep);
            if chosen {
                if std::mem::take(&mut self.reveal) {
                    ui.scroll_to_rect(all, None);
                }
                self.settings(&mut inner, session, layer, e, all.with_min_y(row.bottom()));
            }
        }
        self.reorder(ui, session, layer, effects, &middles, &tops);
    }

    /// How far effect `e`'s row is slid aside, the buttons it slides off drawn where they show and what is
    /// tapped of them done.
    fn slide(&mut self, ui: &Ui, session: &CanvasSession, layer: u64, e: &EffectInfo, row: Rect) -> f32 {
        let me = |s: &Sliding| (s.layer, s.effect) == (layer, e.id);
        let rest = match self.aside {
            Some((l, id, right)) if (l, id) == (layer, e.id) => {
                if right {
                    REACH
                } else {
                    -REACH
                }
            }
            _ => 0.0,
        };
        let held = self.sliding.as_ref().filter(|s| me(s)).map(|s| (s.from + s.by).clamp(-REACH, REACH));
        let id = ui.scope_id().with("slide");
        let slide = match held {
            Some(to) => ui.ctx().animate_value_with_time(id, to, 0.0),
            None => ui.ctx().animate_value_with_time(id, rest, 0.16),
        };
        if held.is_some() && !ui.input(|i| i.pointer.any_down()) {
            // on the way it went, if it went far enough; else back as it was
            if let Some(s) = self.sliding.take() {
                self.aside = match () {
                    () if s.from != 0.0 && s.by.abs() > 4.0 => None,
                    () if s.by.abs() > STAYS => Some((layer, e.id, s.by > 0.0)),
                    () => self.aside,
                };
            }
            ui.ctx().request_repaint();
        }
        if slide.abs() < 0.5 {
            return 0.0;
        }
        let shown = if slide > 0.0 { row.with_max_x(row.left() + slide) } else { row.with_min_x(row.right() + slide) };
        let left = if slide > 0.0 { row.left() } else { row.right() - REACH + 2.0 };
        let painter = ui.painter().with_clip_rect(shown.intersect(ui.clip_rect()));
        let does = [message!("Reset"), message!("Duplicate"), message!("Apply"), message!("Delete")];
        for (n, label) in does.into_iter().enumerate() {
            let at = Rect::from_min_size(pos2(left + AWAY * n as f32, row.top()), vec2(AWAY - 2.0, row.height()));
            let danger = label == "Delete";
            painter.rect_filled(at, 6, if danger { argb(DANGER) } else { argb(AWAY_FILL) });
            let ink = if danger { Color32::WHITE } else { argb(PANEL_TITLE) };
            text_in(&painter, at.center(), Align2::CENTER_CENTER, tr(label), 13.0, Weight::Medium, ink, AWAY - 8.0);
            let seen = at.intersect(shown);
            if held.is_some()
                || !seen.is_positive()
                || !ui.interact(seen, ui.scope_id().with(("aside", label)), Sense::click()).clicked()
            {
                continue;
            }
            self.aside = None;
            match label {
                "Reset" => _ = session.reset_layer_effect(layer, e.id),
                "Duplicate" => _ = session.duplicate_layer_effect(layer, e.id),
                "Apply" => {
                    // made part of the paint for good; what comes before it then goes over it
                    let reordered = session.applies_out_of_order(layer, e.id);
                    if session.apply_layer_effect(layer, e.id) {
                        self.chosen = None;
                        self.said = reordered.then(|| tr("Applied under the layer\u{2019}s other effects"));
                    }
                }
                _ => {
                    session.remove_layer_effect(layer, e.id);
                    self.chosen = None;
                }
            }
        }
        slide
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        layer: u64,
        e: &EffectInfo,
        row: Rect,
        clipped_to: bool,
        sweep: &mut Sweep,
    ) {
        let held = self.dragged.as_ref().is_some_and(|d| (d.layer, d.effect) == (layer, e.id));
        let ink = if e.on && !held { argb(PANEL_TITLE) } else { argb(FAINT) };
        let whole = ui.interact(row, ui.scope_id().with("row"), Sense::click_and_drag());
        let check = Rect::from_center_size(pos2(row.right() - 30.0, row.center().y), vec2(44.0, row.height()));
        let touch = ui.interact(check, ui.scope_id().with("on"), Sense::click_and_drag());
        // (drawn sideways from its box, the row goes aside as from anywhere on it)
        let drawn = if touch.dragged() { &touch } else { &whole };
        let aside = self.aside.is_some_and(|(l, id, _)| (l, id) == (layer, e.id));
        if whole.secondary_clicked() {
            self.aside = if aside { None } else { Some((layer, e.id, false)) };
        } else if drawn.dragged() && self.sliding.is_none() && !sweep.goes_on() {
            let far = drawn.total_drag_delta().unwrap_or_default();
            if far.x.abs() > SLIDES && far.x.abs() > far.y.abs() {
                let from = match self.aside {
                    Some((.., right)) if aside => {
                        if right {
                            REACH
                        } else {
                            -REACH
                        }
                    }
                    _ => 0.0,
                };
                self.sliding = Some(Sliding { layer, effect: e.id, from, by: far.x });
            }
        } else if let Some(s) = self.sliding.as_mut().filter(|s| (s.layer, s.effect) == (layer, e.id)) {
            s.by = drawn.total_drag_delta().map_or(s.by, |far| far.x);
        }
        if whole.clicked() && aside {
            self.aside = None;
        } else if whole.clicked() {
            self.aside = None;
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
        check_box(ui, look, check.center(), e.on, argb(CHECK));
        let swept = self.sliding.is_none() && sweep.touch(ui, &touch, Shown::Effect(layer, e.id), check, e.on);
        if !swept && touch.clicked() {
            session.set_layer_effect_on(layer, e.id, !e.on);
        }
        let mut right = check.left() - 4.0;
        if clipped_to {
            let place = Rect::from_center_size(pos2(right - 12.0, row.center().y), vec2(28.0, row.height()));
            let (icon, _) = clip_look(e.clip);
            look.icon(ui, icon, place.center(), 22.0, argb(CHECK));
            let tapped = ui.interact(place, ui.scope_id().with("clip"), Sense::click());
            if tapped.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if tapped.clicked() {
                let next = next_way(e);
                session.set_layer_effect_clip(layer, e.id, next);
                self.said = Some(clip_look(next).1);
            }
            right = place.left() - 2.0;
        }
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
                EffectControl::InPanel => {
                    if button(ui, at, tr("Edit in Its Panel"), argb(pc::ACCENT), "in panel") {
                        self.in_panel = Some((layer, e.id));
                    }
                }
                EffectControl::Choice { names, at: chosen } => {
                    if let Some(k) = choice(ui, at, names, *chosen) {
                        session.set_layer_effect_choice(layer, e.id, k);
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
                &(EffectControl::Color { rgb: color } | EffectControl::LastColor { rgb: color }) => {
                    let (name, slot, salt) = match c {
                        EffectControl::LastColor { .. } => (tr("Last color"), Slot::LastColor, "last color"),
                        _ => (tr("Color"), Slot::Color, "color"),
                    };
                    named(ui, at, name);
                    let swatch =
                        Rect::from_center_size(pos2(at.right() - 13.0 - 20.0, at.center().y), vec2(40.0, 24.0));
                    if tapped_swatch(ui, swatch, color, salt) {
                        self.pick(ui, layer, e.id, slot, color, swatch);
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

    /// What opens over the panel: a colour's picker, the menu for them all.
    pub fn over(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        colours: &Colours,
        panel: Rect,
        backdrops: &mut Vec<f32>,
    ) {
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
            Slot::LastColor => _ = session.set_layer_effect_last_color(p.layer, p.effect, color, done),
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
        let has = session.layer_effects().contains_key(&layer);
        let mut entries = Vec::new();
        if has {
            entries.push(Entry::Item(&icons::MENU_DUPLICATE, message!("Copy Effects"), ink));
        }
        if !self.copied.is_empty() {
            entries.push(Entry::Item(&icons::MENU_DUPLICATE, message!("Paste Effects"), ink));
        }
        if has {
            entries.push(Entry::Item(&icons::MENU_MERGE, message!("Apply All"), ink));
            entries.push(menu::DIVIDER);
            entries.push(Entry::Item(&icons::MENU_TRASH, message!("Delete All"), menu::DANGER));
        }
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
            "Apply All" => _ = session.flatten_layer_effects(layer),
            _ => _ = session.clear_layer_effects(layer),
        }
    }
}

/// How an effect going `clip` with the layers clipped to its layer is marked, and what is said of it.
fn clip_look(clip: EffectClip) -> (&'static Icon, &'static str) {
    match clip {
        EffectClip::Aside => (&CLIP_ASIDE, tr("Clipped layers skip this effect")),
        EffectClip::Over => (&CLIP_OVER, tr("This effect lies over the clipped layers")),
        EffectClip::Under | EffectClip::Usual => (&CLIP_UNDER, tr("Clipped layers cover this effect")),
    }
}

/// The way after the one effect `e` goes now, of those it can.
fn next_way(e: &EffectInfo) -> EffectClip {
    let inside = e.controls.iter().any(|c| matches!(c, EffectControl::Switch { key: "inside", on: true, .. }));
    let ways = clip_ways(&e.kind, inside);
    let now = ways.iter().position(|w| *w == e.clip).unwrap_or(0);
    ways.get((now + 1) % ways.len().max(1)).copied().unwrap_or(EffectClip::Under)
}

/// A few kinds side by side, the one at `chosen` lit; the one tapped.
fn choice(ui: &Ui, at: Rect, names: &[&'static str], chosen: usize) -> Option<usize> {
    let track = Rect::from_center_size(at.center(), vec2(at.width() - 20.0, 30.0));
    ui.painter().rect_filled(track, 9, argb(FILL));
    let wide = track.width() / names.len().max(1) as f32;
    let mut tapped = None;
    for (n, name) in names.iter().enumerate() {
        let cell = Rect::from_min_size(pos2(track.left() + wide * n as f32, track.top()), vec2(wide, track.height()));
        let on = n == chosen;
        if on {
            ui.painter().rect_filled(cell.shrink(2.0), 7, argb(pc::ACCENT));
        }
        let ink = if on { Color32::WHITE } else { argb(PANEL_TITLE) };
        let words = tr(name);
        text_in(ui.painter(), cell.center(), Align2::CENTER_CENTER, words, 13.0, Weight::Regular, ink, wide - 8.0);
        if ui.interact(cell, ui.scope_id().with(("choice", n)), Sense::click()).clicked() && !on {
            tapped = Some(n);
        }
    }
    tapped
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

/// What was done to an "fx" mark: tapped, or its menu asked for.
pub enum Marked {
    Tapped,
    Menu(Rect),
}

/// The "fx" mark on the thumbnail `thumb` of a layer with `count` effects, which says how many: tapped, to
/// list them or put them away; held, or pressed with the other button, for the menu of them all.
pub fn mark(ui: &Ui, layer: u64, thumb: Rect, open: bool, count: usize) -> Option<Marked> {
    let said = if count > 1 { format!("fx {count}") } else { "fx".to_owned() }; // i18n: literal
    let wide = crate::look::text_width(ui.painter(), &said, 12.0, Weight::SemiBold).max(13.0) + 12.0;
    let at = Rect::from_min_max(thumb.max - vec2(wide + 2.0, 19.0), thumb.max - vec2(2.0, 2.0));
    let fill = if open { argb(pc::ACCENT) } else { Color32::from_black_alpha(0xB0) };
    ui.painter().rect_filled(at, CornerRadius::same(5), fill);
    let line = Stroke::new(1.0, Color32::from_white_alpha(0x50));
    ui.painter().rect_stroke(at, CornerRadius::same(5), line, egui::StrokeKind::Inside);
    text(ui.painter(), at.center(), Align2::CENTER_CENTER, &said, 12.0, Weight::SemiBold, Color32::WHITE);
    let touch = ui.interact(at.expand(6.0), ui.scope_id().with(("effects mark", layer)), Sense::click());
    if touch.secondary_clicked() || touch.long_touched() {
        return Some(Marked::Menu(at));
    }
    touch.clicked().then_some(Marked::Tapped)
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
