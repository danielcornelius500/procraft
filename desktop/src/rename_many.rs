//! The artworks picked in the gallery named together: a name, how the first of them will be called, and
//! which end they are numbered from; and those names taken back, or given again.

use egui::{Align2, Color32, Id, Key, Order, Rect, Sense, UiBuilder, pos2, vec2};
use procraft_core::{ArtworkStore, GalleryEntry, numbered_names, tr, trf};

use crate::look::{Themed, Weight, argb, pc, text, text_in, text_width};

const CARD: Themed = Themed(0xFF2C2C2E, 0xFFF2F2F2);
const FIELD: Themed = Themed(0xFF1C1C1E, 0xFFFFFFFF);
const INK: Themed = Themed(0xFFE6E6E6, 0xFF222222);
const DIM: Themed = Themed(0xFF9A9A9A, 0xFF6E6E6E);
const WIDTH: f32 = 320.0;
const HEIGHT: f32 = 224.0;

/// How long the way back shows at the foot of the gallery (seconds); the keys go on working after.
const OFFERED_S: f64 = 30.0;

/// One artwork or stack named with others: its folder's own name (kept where it is moved), and what it
/// was called before and after.
struct Renamed {
    folder: String,
    before: String,
    after: String,
}

/// What was named together since the gallery opened, to be taken back or done again.
#[derive(Default)]
pub struct Renames {
    done: Vec<Vec<Renamed>>,
    undone: Vec<Vec<Renamed>>,
    /// When the last was named or taken back: the way back shows a while from then.
    since: Option<f64>,
    taken_back: bool,
}

fn folder_of(dir: &str) -> String {
    std::path::Path::new(dir).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Everything in the gallery, in a stack or not: each one's folder, its name, and whether it is a stack.
fn all_in(store: &ArtworkStore) -> Vec<(String, String, bool)> {
    let mut all = Vec::new();
    for entry in store.list(None) {
        match entry {
            GalleryEntry::Artwork { artwork } => all.push((artwork.dir, artwork.name, false)),
            GalleryEntry::Stack { dir, name, artworks, .. } => {
                all.push((dir, name, true));
                all.extend(artworks.into_iter().map(|a| (a.dir, a.name, false)));
            }
        }
    }
    all
}

fn give(store: &ArtworkStore, dir: String, name: String, stack: bool) {
    if stack { store.rename_stack(dir, name) } else { store.rename(dir, name) }
}

impl Renames {
    /// Names each of `names`' folders so, as one step.
    pub fn name(&mut self, store: &ArtworkStore, names: Vec<(String, String)>, now: f64) {
        let all = all_in(store);
        let mut step = Vec::new();
        for (dir, name) in names {
            let Some((_, before, stack)) = all.iter().find(|(d, ..)| *d == dir) else { continue };
            step.push(Renamed { folder: folder_of(&dir), before: before.clone(), after: name.trim().to_owned() });
            give(store, dir, name, *stack);
        }
        if !step.is_empty() {
            self.done.push(step);
            self.undone.clear();
            (self.since, self.taken_back) = (Some(now), false);
        }
    }

    /// Takes the last names given back, or (`again`) gives those taken back again; how many. One named
    /// otherwise since, or gone, is left as it is. `free` says which folders can be changed now: with one
    /// that can't be, none is.
    pub fn step(
        &mut self,
        store: &ArtworkStore,
        again: bool,
        now: f64,
        free: impl FnOnce(Vec<String>) -> Vec<String>,
    ) -> usize {
        let from = if again { &self.undone } else { &self.done };
        let Some(step) = from.last() else { return 0 };
        let all = all_in(store);
        let mut names = Vec::new();
        for one in step {
            let (is, to) = if again { (&one.before, &one.after) } else { (&one.after, &one.before) };
            if let Some((dir, _, stack)) = all.iter().find(|(d, n, _)| folder_of(d) == one.folder && n == is) {
                names.push((dir.clone(), to.clone(), *stack));
            }
        }
        if free(names.iter().map(|(dir, ..)| dir.clone()).collect()).len() < names.len() {
            return 0;
        }
        let count = names.len();
        for (dir, name, stack) in names {
            give(store, dir, name, stack);
        }
        let step = if again { self.undone.pop() } else { self.done.pop() };
        if again {
            self.done.extend(step)
        } else {
            self.undone.extend(step)
        }
        (self.since, self.taken_back) = (Some(now), !again);
        count
    }

    /// The way back at the foot of the gallery, a while after a change: true once it is tapped, for
    /// [`Self::step`], and whether it does it again.
    pub fn offer(&mut self, ctx: &egui::Context) -> Option<bool> {
        let left = OFFERED_S - (ctx.input(|i| i.time) - self.since?);
        let step = if self.taken_back { self.undone.last() } else { self.done.last() };
        let Some(count) = step.map(Vec::len).filter(|_| left > 0.0) else {
            self.since = None;
            return None;
        };
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        let screen = ctx.content_rect();
        let said = if self.taken_back {
            tr("Names put back").to_owned()
        } else {
            trf("{0} renamed", &[("0", &count.to_string())])
        };
        let does = if self.taken_back { tr("Redo") } else { tr("Undo") };
        let mut tapped = false;
        let area = Id::unique("renamed artworks"); // i18n: literal
        let wide = |s: &str, weight| text_width(&ctx.layer_painter(egui::LayerId::background()), s, 15.0, weight);
        let (words, button) = (wide(&said, Weight::Regular), wide(does, Weight::SemiBold));
        let size = vec2(20.0 + words + 24.0 + button + 20.0, 40.0);
        let at = Rect::from_min_size(pos2(screen.center().x - size.x / 2.0, screen.bottom() - 58.0), size);
        // (an area takes the presses from its corner to all it holds: from the window's, it had those on the
        // artworks up and to the left of this)
        egui::Area::new(area).fixed_pos(at.min).constrain(false).order(Order::Middle).show(ctx, |ui| {
            ui.allocate_rect(at, Sense::click());
            ui.painter().rect_filled(at, 20, argb(CARD));
            let y = at.center().y;
            let (ink, blue) = (argb(INK), argb(pc::ACCENT));
            text(ui.painter(), pos2(at.left() + 20.0, y), Align2::LEFT_CENTER, &said, 15.0, Weight::Regular, ink);
            let end = pos2(at.right() - 20.0, y);
            text(ui.painter(), end, Align2::RIGHT_CENTER, does, 15.0, Weight::SemiBold, blue);
            let place = at.with_min_x(at.right() - 20.0 - button - 12.0);
            tapped = ui.interact(place, ui.scope_id().with("undo names"), Sense::click()).clicked();
        });
        tapped.then_some(self.taken_back)
    }
}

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
