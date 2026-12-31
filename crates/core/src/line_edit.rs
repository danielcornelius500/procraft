//! Drawn lines edited by their points: the strokes on a line layer (the vector layers plugin's) taken as
//! lines ([`Line`]) and laid again as they are changed, with the brush they were drawn with; and lines
//! painted on any other layer found and made lines of a layer of their own. Rust alone sees this.

use std::sync::Arc;

use procraft_engine::brush::{Brush, Taper};
use procraft_engine::curve::Curve;
use procraft_engine::document::{LayerId, LayerKind};
use procraft_engine::geom::{Affine, Vec2};
use procraft_engine::input::Sample;
use procraft_engine::line::{Line, Weight};
use procraft_engine::stroke::{InputSettings, StrokeBuilder};

use crate::plugin_layers::{Change, Item, LIFTED, Record, field};
use crate::{CanvasSession, PointerKind, State, ToolKind};

/// The plugin line layers come from.
pub const PLUGIN: &str = "io.github.artcraftandroid.vector-layers";
/// Their kind.
const KIND: &str = "io.github.artcraftandroid.vector-layers.vector";
/// What QuickShape's curves are called in an item, as an edited line is.
const CURVE: u8 = 3;
/// How near two ends are one (canvas pixels).
const NEAR: f32 = 3.0;

/// What a layer is to the line tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineLayer {
    /// Its strokes are lines.
    Lines,
    /// It is one, but the plugin that keeps its lines is off.
    Off,
    /// Painted on: its lines can be found.
    Painted,
    /// Nothing is on it.
    Empty,
    /// None of these (locked, a group, text...).
    No,
}

/// A line on a line layer, as it is seen and picked.
#[derive(Clone, Debug, PartialEq)]
pub struct LineInfo {
    pub id: u32,
    /// Where it goes, and its copies where it was drawn with symmetry (canvas pixels).
    pub paths: Vec<Vec<Vec2>>,
    /// How wide it is where the pen pressed all the way.
    pub width: f32,
    pub opacity: f32,
    pub colour: [f32; 3],
}

/// What a line's look is changed to: what is none stays.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineLook {
    pub width: Option<f32>,
    pub opacity: Option<f32>,
    pub colour: Option<[f32; 3]>,
    /// Drawn with the brush in use for painting.
    pub brush: bool,
}

fn floats(values: impl IntoIterator<Item = f32>) -> Vec<u8> {
    values.into_iter().flat_map(f32::to_le_bytes).collect()
}

/// Where `item` lies: its own places taken to the canvas's, and back.
fn places(item: &Item) -> Option<(Affine, Affine)> {
    let t = item.transform.unwrap_or(Affine::IDENTITY);
    Some((t, t.inverse()?))
}

fn is_line(item: &Item) -> bool {
    item.tool == ToolKind::Paint && item.region.is_none() && item.samples.len() > 1
}

/// The fields that lay `item` along `line` (canvas pixels).
fn laid_along(item: &Item, line: &Line, brush: Option<Vec<u8>>) -> Option<Vec<u8>> {
    let (_, back) = places(item)?;
    let samples: Vec<Sample> = line.samples();
    let mut bytes = Vec::with_capacity(samples.len() * 32);
    for s in &samples {
        let p = back.apply(s.pos);
        bytes.extend(floats([p.x, p.y, s.pressure, s.tilt, s.azimuth, s.roll]));
        bytes.extend_from_slice(&s.time_ms.to_le_bytes());
    }
    let mut r = Record::default();
    r.field(field::SAMPLES, &bytes);
    let count = u32::try_from(samples.len()).ok()?;
    r.field(field::BATCHES, &(count | LIFTED).to_le_bytes());
    let mut shape = vec![CURVE];
    shape.extend(line.nodes().iter().map(|p| back.apply(*p)).flat_map(|p| floats([p.x, p.y])));
    r.field(field::SHAPE, &shape);
    r.field(field::EDITED, &[1]);
    // (its points are no longer the screen's)
    r.field(field::VIEW, &floats([item.rotation, item.seen_at, 0.0]));
    let varies = samples.iter().any(|s| (s.pressure - 1.0).abs() > 1e-3);
    if !item.pressing.0 && item.pointer != PointerKind::Stylus && varies {
        let mut pressing = vec![1];
        pressing.extend(floats(item.pressing.1));
        r.field(field::PRESSURE, &pressing);
    }
    if let Some(brush) = brush {
        r.field(field::BRUSH, &brush);
    }
    Some(r.bytes())
}

impl State {
    /// Layer `layer`'s item `id`, if it is a line.
    fn line_item(&self, layer: LayerId, id: u32) -> Option<Item> {
        self.layer_items(layer)?.into_iter().find(|i| i.id == Some(id) && is_line(i))
    }

    /// `item`'s brush, its sizes as they were.
    fn brush_of(&self, item: &Item) -> Brush {
        let mut brush = self.brush_from_snapshot(&item.brush).unwrap_or_else(|| self.brush(ToolKind::Paint).clone());
        if let [least, most, ..] = item.sizes.as_slice() {
            (brush.min_size, brush.max_size) = (*least, *most);
        }
        brush
    }

    /// `item` as a line on the canvas.
    fn line_of(&self, item: &Item) -> Option<Line> {
        let (t, _) = places(item)?;
        let brush = self.brush_of(item);
        let kept = item.shape.as_deref().filter(|s| item.edited && s.0 == CURVE);
        let onto = |samples: &[Sample]| -> Vec<Sample> {
            samples.iter().map(|s| Sample { pos: t.apply(s.pos), ..*s }).collect()
        };
        let drawn = kept.and_then(|s| Line::kept(s.1.iter().map(|p| t.apply(*p)).collect(), &onto(&item.samples)));
        let mut line = match drawn {
            Some(line) => line,
            None => {
                let samples = if item.shape.is_some() {
                    item.samples.clone()
                } else {
                    // where its smoothing took it, not where the pen went
                    let mut brush = brush.clone();
                    brush.streamline = item.smoothing.unwrap_or(brush.streamline);
                    let width = brush.diameter(item.size) * item.scale;
                    let b = StrokeBuilder::with_seed(brush, width, item.pointer.into(), item.seed)
                        .scaled(item.scale)
                        .with_input(item.input.clone())
                        .on_view_turned(item.rotation)
                        .seen_at(item.seen_at);
                    let b = match item.whole_pixels {
                        Some(zoom) => b.read_in_whole_pixels(zoom),
                        None => b,
                    };
                    b.followed(&item.samples)
                };
                let width = item.width * t.scale_factor();
                Line::of(&onto(&samples), (width * 0.08).clamp(0.8, 3.0))?
            }
        };
        if !item.pressing.0 && item.pointer != PointerKind::Stylus {
            line.press_fully();
        }
        if brush.pressure_size.abs() < 0.05 && brush.pressure_opacity.abs() < 0.05 {
            line.set_even();
        }
        Some(line)
    }

    /// The change that lays `item` along `line`.
    fn along(&self, item: &Item, line: &Line) -> Option<Change> {
        // made thinner or thicker at a point: its brush follows the pen from now on
        let brush = (line.weight() == Weight::Given).then(|| self.brush_of(item)).map(|mut brush| {
            brush.pressure_size = 1.0;
            brush.pressure_curve = Curve::linear();
            brush.size_curve = Curve::linear();
            self.snapshot_of(&brush)
        });
        Some(Change { id: item.id?, delete: false, fields: laid_along(item, line, brush)? })
    }

    /// The canvas's last step, `step`, which changed a line, taken back to be made otherwise: as if it had
    /// not been made.
    fn line_step_back(&mut self, step: Option<u64>) {
        self.flush();
        let Some(canvas) = self.canvas.as_mut() else { return };
        let before = (canvas.undo_step(), canvas.redo_step());
        if step.is_none() || before.0 != step {
            return;
        }
        canvas.undo();
        self.flush();
        self.follow_layer_step(before);
    }

    /// `item`, laid along `line`, as an item more.
    fn another(&self, item: &Item, line: &Line) -> Option<Vec<u8>> {
        let mut record = Item { id: None, ..item.clone() }.record();
        // (of a field given twice, the last counts)
        record.extend(self.along(item, line)?.fields);
        Item::read(&record, &[]).map(|item| item.record())
    }
}

impl CanvasSession {
    /// `work` done on the layer's lines as one step, in place of step `over` if that was the last: the step
    /// made.
    fn on_lines(&self, over: Option<u64>, work: impl FnOnce(&mut State) -> bool) -> Option<u64> {
        self.keep_text_and_fill();
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle_but_beside();
        st.line_step_back(over);
        let done = work(st);
        st.flush();
        self.shared.frame(st);
        done.then(|| st.canvas.as_ref().and_then(|c| c.undo_step())).flatten()
    }

    /// The layer in use.
    pub fn layer_in_use(&self) -> u64 {
        self.shared.lock().doc.current().0
    }

    /// What layer `id` is to the line tool.
    pub fn line_layer(&self, id: u64) -> LineLayer {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let layer = LayerId(id);
        let locked = st.doc.is_locked(layer);
        let Some(l) = st.doc.layer(layer) else { return LineLayer::No };
        if l.plugin.as_ref().is_some_and(|p| p.kind == KIND) {
            return match (st.plugin_layer_off(layer), locked) {
                (true, _) => LineLayer::Off,
                (false, true) => LineLayer::No,
                _ => LineLayer::Lines,
            };
        }
        if locked || l.plugin.is_some() || l.filter.is_some() || l.text.is_some() || l.kind != LayerKind::Paint {
            return LineLayer::No;
        }
        if st.painted_box(layer).is_none() { LineLayer::Empty } else { LineLayer::Painted }
    }

    /// Changes whenever layer `id`'s lines may have.
    pub fn lines_version(&self, id: u64) -> usize {
        let st = self.shared.lock();
        let data = st.doc.layer(LayerId(id)).and_then(|l| l.plugin.as_ref()).and_then(|p| p.data.as_ref());
        data.map_or(0, |d| Arc::as_ptr(d) as usize)
    }

    /// Layer `id`'s lines, those over others last.
    pub fn lines(&self, id: u64) -> Vec<LineInfo> {
        let items = self.shared.lock().layer_items(LayerId(id)).unwrap_or_default();
        items
            .iter()
            .filter(|i| is_line(i))
            .filter_map(|item| {
                Some(LineInfo {
                    id: item.id?,
                    paths: crate::plugin_layers::laid_paths(item).0,
                    width: item.width * item.transform.map_or(1.0, |t| t.scale_factor()),
                    opacity: item.opacity,
                    colour: item.colour,
                })
            })
            .collect()
    }

    /// Line `line` of layer `id`, to be edited.
    pub fn line(&self, id: u64, line: u32) -> Option<Line> {
        let st = self.shared.lock();
        let item = st.line_item(LayerId(id), line)?;
        st.line_of(&item)
    }

    /// Line `line` of layer `id` laid along `to`, as one step: in place of step `over`, if that is still the
    /// last. The step made.
    pub fn put_line(&self, id: u64, line: u32, to: &Line, over: Option<u64>) -> Option<u64> {
        self.put_lines(id, std::slice::from_ref(&(line, to.clone())), over)
    }

    /// [`CanvasSession::put_line`] of several at once.
    pub fn put_lines(&self, id: u64, lines: &[(u32, Line)], over: Option<u64>) -> Option<u64> {
        let layer = LayerId(id);
        self.on_lines(over, |st| {
            let items = st.layer_items(layer).unwrap_or_default();
            let changes: Vec<Change> = lines
                .iter()
                .filter_map(|(id, to)| {
                    let item = items.iter().find(|i| i.id == Some(*id) && is_line(i))?;
                    st.along(item, to)
                })
                .collect();
            st.change_items(layer, &changes, "Edit line")
        })
    }

    /// Line `line` of layer `id` looking as `look` says, as [`CanvasSession::put_line`] does it.
    pub fn style_line(&self, id: u64, line: u32, look: &LineLook, over: Option<u64>) -> Option<u64> {
        let layer = LayerId(id);
        self.on_lines(over, |st| {
            let Some(mut item) = st.line_item(layer, line) else { return false };
            let mut fields = Vec::new();
            if look.brush {
                // (as thick as it was)
                let changes = st.restyled(std::slice::from_ref(&item), false, true, true, false);
                let width = item.width;
                for change in changes {
                    let mut record = item.record();
                    record.extend(&change.fields);
                    let Some(new) = Item::read(&record, &[]) else { return false };
                    fields.extend(change.fields);
                    item = Item { id: item.id, ..new };
                }
                let mut r = Record::default();
                r.field(field::SCALE, &floats([(item.scale * width / item.width.max(1e-3)).clamp(0.01, 100.0)]));
                r.field(field::WIDTH, &floats([width]));
                fields.extend(r.bytes());
            }
            let mut r = Record::default();
            if let Some(width) = look.width {
                let now = item.width * item.transform.map_or(1.0, |t| t.scale_factor());
                let by = (width.max(0.1) / now.max(1e-3)).clamp(0.01 / item.scale, 100.0 / item.scale);
                r.field(field::SCALE, &floats([item.scale * by])).field(field::WIDTH, &floats([item.width * by]));
            }
            if let Some(opacity) = look.opacity {
                r.field(field::OPACITY, &floats([opacity.clamp(0.0, 1.0)]));
            }
            if let Some(colour) = look.colour {
                r.field(field::COLOUR, &floats(colour));
            }
            fields.extend(r.bytes());
            st.change_items(layer, &[Change { id: line, delete: false, fields }], "Edit line")
        })
    }

    pub fn delete_line(&self, id: u64, line: u32) -> bool {
        let change = Change { id: line, delete: true, fields: Vec::new() };
        self.on_lines(None, |st| st.change_items(LayerId(id), &[change], "Delete line")).is_some()
    }

    /// Line `line` of layer `id` laid along each of `to`: along the first itself, along the rest new ones
    /// like it, `gone` deleted. The ids of all of them.
    pub fn lines_from(&self, id: u64, line: u32, to: &[Line], gone: Option<u32>, name: &str) -> Vec<u32> {
        let layer = LayerId(id);
        let mut had: Vec<u32> = Vec::new();
        let done = self.on_lines(None, |st| {
            had = st.layer_items(layer).unwrap_or_default().iter().filter_map(|i| i.id).collect();
            let Some(item) = st.line_item(layer, line) else { return false };
            let Some(first) = to.first().and_then(|l| st.along(&item, l)) else { return false };
            let more: Vec<Vec<u8>> = to.iter().skip(1).filter_map(|l| st.another(&item, l)).collect();
            let mut changes = vec![first];
            changes.extend(gone.map(|id| Change { id, delete: true, fields: Vec::new() }));
            st.items_added(layer, &changes, &more, name)
        });
        if done.is_none() {
            return Vec::new();
        }
        let now = self.shared.lock().layer_items(layer).unwrap_or_default();
        std::iter::once(line).chain(now.iter().filter_map(|i| i.id).filter(|i| !had.contains(i))).collect()
    }

    /// Line `line` of layer `id` as it is and another like it along `to`; the new one's id.
    pub fn copy_line(&self, id: u64, line: u32, to: &Line) -> Option<u32> {
        let layer = LayerId(id);
        let done = self.on_lines(None, |st| {
            let more = st.line_item(layer, line).and_then(|item| st.another(&item, to));
            more.is_some_and(|m| st.items_added(layer, &[], &[m], "Duplicate line"))
        });
        done?;
        self.shared.lock().layer_items(layer)?.last()?.id
    }

    /// Lines `a` and `b` of layer `id` as one, drawn as `a` is.
    pub fn join_lines(&self, id: u64, a: u32, b: u32) -> bool {
        let (Some(one), Some(two)) = (self.line(id, a), self.line(id, b)) else { return false };
        !self.lines_from(id, a, &[one.joined(&two, NEAR)], Some(b), "Join lines").is_empty()
    }

    /// Whether line layers can be made: their plugin is on, and has started.
    pub fn takes_line_layers(&self) -> bool {
        self.shared.lock().hooks.as_ref().is_some_and(|hooks| hooks.layer_kind_label(KIND).is_some())
    }

    /// A new line layer, over the current one and made current; 0 if there is no room or its plugin is off.
    pub fn new_line_layer(&self) -> u64 {
        self.add_plugin_layer(KIND.to_owned())
    }

    /// The lines painted on layer `id` as lines on a new line layer over it, the layer itself hidden: the
    /// new layer, and how many. None if none were found (nothing is changed then).
    pub fn lines_from_paint(&self, id: u64) -> Option<(u64, usize)> {
        self.keep_text_and_fill();
        let (rgba, width, opacity) = {
            let mut st = self.shared.lock();
            let opacity = st.doc.layer(LayerId(id))?.opacity;
            (st.layer_pixels(LayerId(id))?, st.doc.width(), opacity)
        };
        let found = procraft_engine::trace::lines(rgba.as_chunks::<4>().0, width);
        drop(rgba);
        if found.is_empty() {
            return None;
        }
        let items: Vec<Vec<u8>> = {
            let st = self.shared.lock();
            let brush = traced_brush();
            let snapshot = Arc::new(st.snapshot_of(&brush));
            found.iter().filter_map(|l| traced_item(l, &brush, &snapshot)).map(|i| i.record()).collect()
        };
        if items.is_empty() || !self.select_layer(id) {
            return None;
        }
        let made = self.new_line_layer();
        if made == 0 {
            return None;
        }
        let layer = LayerId(made);
        let laid = self.on_lines(None, |st| st.items_added(layer, &[], &items, "Trace lines"));
        if laid.is_none() {
            self.undo();
            return None;
        }
        self.change(crate::message!("Trace lines"), |d| {
            d.set_visible(LayerId(id), false);
            d.set_opacity(layer, opacity);
            Some(())
        });
        self.select_layer(made);
        Some((made, items.len()))
    }

    /// The canvas's last step: what steps since are counted from.
    pub fn last_step(&self) -> Option<u64> {
        self.shared.lock().canvas.as_ref().and_then(|c| c.undo_step())
    }

    /// Whether there is a step to undo made since `since` was the last, and one to redo.
    pub fn steps_since(&self, since: Option<u64>) -> (bool, bool) {
        let st = self.shared.lock();
        st.canvas.as_ref().map_or((false, false), |c| (c.undo_step() > since, c.redo_step() > since))
    }
}

/// The brush lines found in paint are drawn with: a round tip as wide as the pen presses.
fn traced_brush() -> Brush {
    Brush {
        name: "Traced line".to_owned(),
        spacing: 0.05,
        streamline: 0.0,
        hardness: 0.95,
        pressure_size: 1.0,
        pen_taper: Taper::NONE,
        touch_taper: Taper::NONE,
        ..Brush::round_pen()
    }
}

/// The item for a line found in paint.
fn traced_item(found: &procraft_engine::trace::Traced, brush: &Brush, snapshot: &Arc<Vec<u8>>) -> Option<Item> {
    let half = found.points.iter().map(|p| p.1).fold(0.5, f32::max);
    let samples: Vec<Sample> = found
        .points
        .iter()
        .enumerate()
        .map(|(i, (pos, r))| Sample {
            pos: *pos,
            pressure: (r / half).clamp(0.02, 1.0),
            tilt: 0.0,
            azimuth: 0.0,
            roll: 0.0,
            time_ms: i as f64 * 2.0,
        })
        .collect();
    let line = Line::of(&samples, (half * 0.12).clamp(0.6, 2.0))?;
    let width = half * 2.0;
    let mut item = Item {
        tool: ToolKind::Paint,
        samples: line.samples(),
        started: 0.0,
        batches: Vec::new(),
        colour: found.colour,
        secondary: [1.0; 3],
        size: 1.0,
        opacity: 1.0,
        width,
        brush: Arc::clone(snapshot),
        sizes: vec![0.5, width],
        brush_name: brush.name.clone(),
        seed: 1,
        pointer: PointerKind::Stylus,
        scale: 1.0,
        rotation: 0.0,
        seen_at: 1.0,
        whole_pixels: None,
        alpha_lock: false,
        input: InputSettings::default(),
        symmetry: None,
        id: None,
        transform: None,
        smoothing: None,
        clip: None,
        region: None,
        shape: Some(Arc::new((CURVE, line.nodes().to_vec()))),
        pressing: (false, [0.0; 2]),
        edited: true,
    };
    item.batches = vec![u32::try_from(item.samples.len()).ok()? | LIFTED];
    Some(item)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{alpha_in, layer_rgba, most_apart, stroke_across, vector_session};

    const SIDE: u32 = 200;

    #[test]
    fn a_drawn_line_is_moved_by_its_points_as_it_was_drawn_and_each_drag_is_one_step() {
        let Some((s, _plugins, dir)) = vector_session(SIDE, "line-edit") else { return };
        assert_eq!(s.line_layer(s.layer_in_use()), LineLayer::Empty);
        let id = s.new_line_layer();
        s.set_brush_size(0.3);
        stroke_across(&s, 60.0, 30.0, 170.0);
        stroke_across(&s, 150.0, 30.0, 170.0);
        assert_eq!(s.line_layer(id), LineLayer::Lines);
        let lines = s.lines(id);
        assert_eq!(lines.len(), 2);
        let drawn = layer_rgba(&s, id);
        let line = s.line(id, lines[0].id).unwrap();
        // laid along itself it looks as it did
        let since = s.last_step();
        s.put_line(id, lines[0].id, &line, None).unwrap();
        let again = layer_rgba(&s, id);
        let off = drawn.iter().zip(&again).filter(|(a, b)| a.abs_diff(**b) > 60).count();
        assert!(off < 160, "{off} bytes far off");
        // dragged through many places, it ends at the last, one step back to where it was
        let version = s.lines_version(id);
        let mut over = None;
        let mut bent = line.clone();
        for y in [70.0, 90.0, 110.0] {
            bent = line.clone();
            bent.bend(0, 0.5, Vec2::new(0.0, y - 60.0));
            over = s.put_line(id, lines[0].id, &bent, over);
            assert!(over.is_some());
        }
        assert_ne!(s.lines_version(id), version);
        let there = layer_rgba(&s, id);
        let on = bent.path();
        let mid = on.iter().filter(|p| p.1 == 0).map(|p| p.0).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        assert!(alpha_in(&there, SIDE, mid.x as u32, mid.y as u32) > 200 && mid.y > 80.0, "{mid:?}");
        assert_eq!(s.line(id, lines[0].id).unwrap().anchors(), bent.anchors());
        assert_eq!(s.steps_since(since), (true, false));
        s.undo();
        assert!(most_apart(&layer_rgba(&s, id), &again) < 3, "one step for the whole drag");
        s.undo();
        assert!(most_apart(&layer_rgba(&s, id), &drawn) < 3);
        assert_eq!(s.steps_since(since), (false, true));
        s.redo();
        s.redo();
        assert!(most_apart(&layer_rgba(&s, id), &there) < 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_is_split_copied_joined_styled_and_deleted() {
        let Some((s, _plugins, dir)) = vector_session(SIDE, "line-parts") else { return };
        let id = s.new_line_layer();
        s.set_brush_size(0.3);
        stroke_across(&s, 60.0, 30.0, 170.0);
        let a = s.lines(id)[0].id;
        let width = s.lines(id)[0].width;
        s.style_line(
            id,
            a,
            &LineLook { width: Some(width * 2.0), colour: Some([1.0, 0.0, 0.0]), ..LineLook::default() },
            None,
        )
        .unwrap();
        let info = &s.lines(id)[0];
        assert!((info.width - width * 2.0).abs() < 0.1 && info.colour == [1.0, 0.0, 0.0], "{info:?}");
        s.style_line(id, a, &LineLook { brush: true, ..LineLook::default() }, None).unwrap();
        assert!((s.lines(id)[0].width - width * 2.0).abs() < 0.1, "as thick with another brush");
        let mut line = s.line(id, a).unwrap();
        let at = line.add_anchor(0, 0.5).unwrap();
        let (one, two) = line.split(at).unwrap();
        let ids = s.lines_from(id, a, &[one, two], None, "Split line");
        assert_eq!((ids.len(), ids[0], s.lines(id).len()), (2, a, 2));
        assert!((s.lines(id)[1].width - width * 2.0).abs() < 0.1);
        assert!(s.join_lines(id, a, ids[1]));
        assert_eq!(s.lines(id).len(), 1);
        let whole = s.line(id, a).unwrap();
        assert!(whole.bounds().1.x - whole.bounds().0.x > 130.0);
        let copy = s.copy_line(id, a, &whole.placed(Vec2::ZERO, 1.0, 0.0, Vec2::new(0.0, 60.0))).unwrap();
        assert_eq!((s.lines(id).len(), s.lines(id)[1].id), (2, copy));
        // thinner at a point, by the pen
        let mut thin = whole.clone();
        thin.set_pressure(0, 0.1);
        s.put_line(id, a, &thin, None).unwrap();
        assert!(s.line(id, a).unwrap().pressure(0) < 0.15);
        assert!(s.delete_line(id, copy) && s.lines(id).len() == 1);
        s.undo();
        assert_eq!(s.lines(id).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn painted_lines_become_lines_that_look_as_they_did() {
        let Some((s, _plugins, dir)) = vector_session(SIDE, "line-trace") else { return };
        let id = s.add_layer();
        assert_eq!(s.lines_from_paint(id), None);
        s.set_color(0.0, 0.0, 1.0);
        s.set_brush_size(0.35);
        stroke_across(&s, 60.0, 30.0, 170.0);
        stroke_across(&s, 150.0, 30.0, 170.0);
        assert_eq!(s.line_layer(id), LineLayer::Painted);
        let painted = layer_rgba(&s, id);
        let (made, count) = s.lines_from_paint(id).unwrap();
        assert_eq!((count, s.layer_in_use()), (2, made));
        assert!(!s.layers().iter().find(|l| l.id == id).unwrap().visible);
        let traced = layer_rgba(&s, made);
        let covered = |px: &[u8]| px.as_chunks::<4>().0.iter().filter(|p| p[3] > 127).count() as f32;
        assert!(
            (covered(&painted) / covered(&traced) - 1.0).abs() < 0.12,
            "{} {}",
            covered(&painted),
            covered(&traced)
        );
        assert!(s.lines(made)[0].colour[2] > 0.95);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
