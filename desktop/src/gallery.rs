//! The gallery, as the Android app's (ui/GalleryScreen.kt): every artwork as a thumbnail with its
//! name and size, a stack as its top artwork over two turned cards; over them the app's name (in a
//! stack, the way back and its name), Select, Import, Photo and +, which opens the New canvas list
//! (the window's size, then the presets). Select picks artworks and stacks to stack, preview,
//! share, duplicate or delete. The artworks are the core's store (gallery.rs), kept in the app's folder; the presets
//! are the core's too, kept as the Android app keeps them.

use procraft_core::{message, tr, trf};

use crate::scroll::ScrollArea;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, Id, Order, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, UiBuilder, Vec2, pos2, vec2};
use procraft_core::{
    ArtworkStore, CanvasPreset, DragRest, GalleryAction, GalleryArtwork, GalleryEntry, GalleryHeaderFit, GalleryPick,
    P3, gallery_columns, gallery_header_fit, gallery_pick_ending, preset_label, presets_from_json, profile_chip,
};

use crate::animated_export::Animated;
use crate::icons;
use crate::look::{Look, Themed, Weight, argb, text};
use crate::panel;

pub const BACKGROUND: Themed = Themed(0xFF212121, 0xFFF0F0F0);
/// A thumbnail's shadow, dropped below it, and the rim round it.
const THUMB_SHADOW: Themed = Themed(0x45000000, 0x1D000000);
const THUMB_RIM: Themed = Themed(0xFF424242, 0xFFBEBEBE);
const TITLE: Themed = Themed(0xFFF0F0F0, 0xFF3C3C3C);
const TEXT: Themed = Themed(0xFFAAAAAA, 0xFF595959);
const SIZE: Themed = Themed(0xFF666666, 0xFF6A6A6A);
const DATE: Themed = Themed(0xFF929296, 0xFF55555A);
const CAPSULE: Themed = Themed(0xFF1C1C1C, 0xF0F7F7F7);
const CAPSULE_EDGE: Themed = Themed(0xFF393939, 0x0F000000);
const HEADER: f32 = 55.0;
/// The search: how tall it is, how wide at most and at least in the title row, and the gap over it
/// and under it on a row of its own.
const SEARCH_HEIGHT: f32 = 37.0;
const SEARCH_WIDTH: f32 = 300.0;
const SEARCH_LEAST: f32 = 150.0;
const SEARCH_GAP: f32 = 6.0;
/// Select All, right of the search while selecting: how wide, and the gap between.
const ALL_WIDTH: f32 = 112.0;
const ALL_GAP: f32 = 8.0;
const RENAME_WIDTH: f32 = 92.0;
/// The New canvas list: light, hanging from +.
const NEW_WIDTH: f32 = 347.0;
const LIGHT_PANEL: u32 = 0xFFD5D5D5;
const LIGHT_TEXT: u32 = 0xFF393939;
const LIGHT_ROW_STRONG: u32 = 0xFFE1E1E1;
const LIGHT_ROW: u32 = 0xFFDEDEDE;
const LIGHT_SEPARATOR: u32 = 0xFFD2D2D2;
const LIGHT_CHIP: u32 = 0xFFD6D6D6;
/// "New canvas" (21 above it, 20 below), and the presets' most before they scroll.
const NEW_HEADER: f32 = 21.0 + 31.0 + 20.0;
/// How often the New canvas list looks at the system's clipboard again while it is open.
const CLIPBOARD_LOOKS: Duration = Duration::from_millis(1500);

/// How tall the New canvas list's presets show, `presets` of them (scrolling past [`PRESETS_MOST`]).
fn presets_height(presets: usize) -> f32 {
    (45.0 + 45.0 * presets.saturating_sub(1) as f32).min(PRESETS_MOST)
}

/// How tall the New canvas list is, its arrow in: Screen Size, the Clipboard row 1 under it (while
/// the clipboard holds a picture), the `presets`, and a row for each of the plugins' `kinds`.
fn new_canvas_height(presets: usize, kinds: usize, clipboard: bool) -> f32 {
    let clipboard_height = if clipboard { 1.0 + 38.0 } else { 0.0 };
    let kinds_height = kinds as f32 * (9.5 + 38.0);
    panel::ARROW_HEIGHT + NEW_HEADER + 38.0 + clipboard_height + 9.5 + presets_height(presets) + kinds_height + 30.0
}
const PRESETS_MOST: f32 = 376.0;
/// A preset row swiped left: how far it slides, and the Edit and Delete it shows.
const PRESET_REVEAL: f32 = 159.0;
const PRESET_BEHIND: u32 = 0xFFD6D6D6;
const PRESET_EDIT: u32 = 0xFFC6C6C6;
const PRESET_EDIT_INK: u32 = 0xFF575757;
const PRESET_DELETE: u32 = 0xFFFE604D;
/// Select: the round button that ends it, a picked artwork's mark, the More list.
const DONE_FILL: u32 = 0xFF0190FF;
const PICKED: u32 = 0xFF0F7EFD;
const UNPICKED_RING: u32 = 0xFFCCCCCC;
const POPOVER: Themed = Themed(0xFF212121, 0xFFE6E6E6);
const ACTIONS_GROUP: Themed = Themed(0x420C0C0C, 0xFFE8E8E8);
const ACTIONS_SEPARATOR: Themed = Themed(0x06FFFFFF, 0xFFE2E2E2);
const ACTIONS_DISABLED: Themed = Themed(0xFF5E5E5E, 0xFFABABAB);
const PANEL_TITLE: Themed = Themed(0xFFC7C7C7, 0xFF393939);
const PREVIEW_CLOSE: u32 = 0xFFD7D7D7;
/// Renaming: the gallery faded back, the artwork fitted in a 281 x 280 frame 20 from the top (12
/// in), the name's field 20 under it.
const RENAME_VEIL: u32 = 0xE6212121;
/// About: the veil over the gallery, the mark's field, the version's ink, the close button.
const ABOUT_VEIL: u32 = 0xD90B0B0B;
const ABOUT_FIELD: u32 = 0xFF0B0B0C;
const ABOUT_INK: u32 = 0xFFBDBDBD;
const ABOUT_CLOSE: u32 = 0xFFE3E3E3;
const ABOUT_CLOSE_INK: u32 = 0xFF1C1C1C;
/// About's button: 520 under the mark's top, 220 x 38.
const ABOUT_BUTTON: (f32, f32) = (220.0, 38.0);
const ABOUT_BUTTON_DOWN: f32 = 520.0;
const ABOUT_BUTTON_FILL: u32 = 0xFF1A1A1A;
const ABOUT_BUTTON_INK: u32 = 0xFFC4C4C4;
const RENAME_FRAME: (f32, f32) = (281.0, 280.0);
const RENAME_TOP: f32 = 20.0;
const RENAME_MARGIN: f32 = 12.0;
const RENAME_GAP: f32 = 20.0;
const RENAME_FIELD: (f32, f32) = (262.0, 38.0);
const RENAME_FIELD_FILL: u32 = 0x14FFFFFF;
/// Renaming's picture rising from its cell, and its fading away when done (seconds).
const RENAME_RISE_S: f32 = 0.3;
const RENAME_FADE_S: f32 = 0.15;
/// Several artworks shared as one PDF from the gallery itself (not a stack) are first named so.
const GROUP: &str = "Artworks";

/// What a swipe opened the actions of: an artwork, or a stack (its folder and name) and what is
/// in it.
struct Swiped {
    dir: String,
    name: String,
    artworks: Vec<GalleryArtwork>,
}

impl Swiped {
    fn artwork(a: &GalleryArtwork) -> Swiped {
        Swiped { dir: a.dir.clone(), name: a.name.clone(), artworks: vec![a.clone()] }
    }

    fn stack(dir: &str, name: &str, artworks: &[GalleryArtwork]) -> Swiped {
        Swiped { dir: dir.to_owned(), name: name.to_owned(), artworks: artworks.to_vec() }
    }
}

/// A swiped artwork's actions: three pills over its thumbnail, which fades back.
const SWIPE_PILL: (f32, f32) = (94.0, 56.0);
const SWIPE_PILL_FILL: Themed = Themed(0xDB1C1C1C, 0xFFF5F5F5);
const SWIPE_PILL_INK: Themed = Themed(0xFFA9A9A9, 0xFF575757);
const SWIPE_DELETE_FILL: u32 = 0xFFFE604D;
const SWIPED_FADE: f32 = 0.64;
/// A swiped artwork's actions growing in or going (seconds), on a spring.
const SWIPE_S: f32 = 0.3;

fn swipe_ease(t: f32) -> f32 {
    crate::look::spring(SWIPE_S, 0.75, 0.0, t)
}
/// Held this long, an artwork (or a stack) lifts to be dragged; while it is, its cell stays behind
/// faint, and what it would be stacked onto is washed blue.
const HOLD_S: f64 = 0.4;
const DRAGGED_FADE: f32 = 0.7;
const DROP_WASH: u32 = 0x800064DC;
const PREVIEW_ARROW: u32 = 0xFFB4B4B4;

/// One of Select's actions.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SelectAction {
    Stack,
    Preview,
    Share,
    Duplicate,
    Delete,
    More,
}

/// What a tap in the gallery asked for.
pub enum Asked {
    /// The artwork in this folder, to open.
    Open(String),
    /// A new artwork as the preset says, in this folder (the gallery's or a stack's).
    New(CanvasPreset, Option<String>),
    /// A new artwork the screen's size, in this folder.
    ScreenSize(Option<String>),
    /// A new artwork of a plugin's kind (`<id>.<key>`), the screen's size, in this folder.
    PluginKind(String, Option<String>),
    /// A new artwork of the picture on the system's clipboard (straight RGBA), its size, in this
    /// folder.
    Clipboard(Arc<procraft_core::ThumbnailImage>, Option<String>),
    Import(Option<String>),
    Photo(Option<String>),
    /// These artworks written as this format, where the user picks.
    Share(Vec<GalleryArtwork>, crate::files::Format),
    /// These artworks written as a PDF keeping their pictures at this JPEG quality: one alone as
    /// its own, several as one with a page each, first named as given.
    SharePdf(Vec<GalleryArtwork>, u8, String),
    /// The artwork opened to be shared as this animation, the gallery back after.
    ShareAnimated(GalleryArtwork, Animated),
    /// The artwork lifted and dragged out of the window: handed to the system as a file.
    DragOut(GalleryArtwork),
}

/// Share's formats (`size`, arrow left out) beside a swiped artwork's Share `pill`, pointing at it:
/// on the side with more room (the other if that one is too narrow), kept 2 inside `screen`.
/// Where it goes (arrow in), its arrow's tip from its top, and whether it is right of the pill.
fn formats_beside(pill: Rect, screen: Rect, size: egui::Vec2) -> (Rect, f32, bool) {
    let (width, height) = (size.x, size.y);
    let top = (pill.center().y - height / 2.0)
        .clamp(screen.top() + 2.0, (screen.bottom() - 2.0 - height).max(screen.top() + 2.0));
    let ends = panel::POPOVER_CORNER + panel::ARROW_HEIGHT;
    let arrow_y = (pill.center().y - top).clamp(ends, height - ends);
    let total = width + panel::ARROW_HEIGHT;
    let room_right = screen.right() - 2.0 - pill.right() - 2.0;
    let room_left = pill.left() - 2.0 - (screen.left() + 2.0);
    let right = if room_right >= room_left {
        room_right >= total || room_left < total
    } else {
        room_left < total && room_right >= total
    };
    let left = if right { pill.right() + 2.0 } else { (pill.left() - 2.0 - total).max(screen.left() + 2.0) };
    (Rect::from_min_size(pos2(left, top), vec2(total, height)), arrow_y, right)
}

/// A row of Share's formats: a still format, or an animated one (the artwork opened to make it).
#[derive(Clone, Copy)]
enum ShareRow {
    Still(crate::files::Format),
    Animated(Animated),
}

impl ShareRow {
    fn name(self) -> &'static str {
        match self {
            ShareRow::Still(format) => format.name(),
            ShareRow::Animated(format) => format.title(),
        }
    }
}

/// Share's formats, as their list shows them, the animated ones last.
const SHARE_ROWS: [ShareRow; 12] = [
    ShareRow::Still(crate::files::Format::Procraft),
    ShareRow::Still(crate::files::Format::Package),
    ShareRow::Still(crate::files::Format::Psd),
    ShareRow::Still(crate::files::Format::Pdf),
    ShareRow::Still(crate::files::Format::Jpeg),
    ShareRow::Still(crate::files::Format::Png),
    ShareRow::Still(crate::files::Format::Tiff),
    ShareRow::Still(crate::files::Format::Webp),
    ShareRow::Animated(Animated::Gif),
    ShareRow::Animated(Animated::Png),
    ShareRow::Animated(Animated::Mp4),
    ShareRow::Animated(Animated::Hevc),
];
const FORMATS_WIDTH: f32 = 260.0;

pub struct Gallery {
    pub store: Arc<ArtworkStore>,
    /// What a plugin brings in from its folder as the gallery opens, brought on a thread of its own.
    bringing: Option<std::thread::JoinHandle<procraft_core::FolderBroughtIn>>,
    /// What shows: `listed`, or while a search is typed what it finds.
    entries: Vec<GalleryEntry>,
    /// What is in the gallery (or the stack open).
    listed: Vec<GalleryEntry>,
    /// What is typed in the search, looked for in the artworks' and stacks' names.
    query: String,
    /// How far across the title goes, as last laid out.
    title_end: f32,
    /// The stack open: its folder and name.
    stack: Option<(String, String)>,
    /// Each artwork's thumbnail (by folder), and when the artwork was changed when it was read.
    thumbs: HashMap<String, (i64, Option<TextureHandle>)>,
    /// Thumbnails being read on a thread of their own (a gallery of many would hold up the
    /// window), and that thread.
    reading: std::collections::HashSet<(String, i64)>,
    reader: Option<ThumbnailReader>,
    /// Artworks being duplicated on threads of their own (a big one's files take a while): the
    /// gallery is read again as each batch is done.
    duplicating: Vec<std::sync::mpsc::Receiver<()>>,
    /// Artworks and stacks on their way into the system's trash; those it didn't take, and the alert
    /// asking whether to delete them for good (see `trash.rs`).
    deletes: crate::trash::Deletes,
    /// Where each ProCraft holds the artwork it has open (see `held_artwork.rs`).
    locks: std::path::PathBuf,
    refused: Vec<crate::trash::Doomed>,
    refused_alert: crate::alert::Alert,
    /// Those the question on that alert named: its answer is about them and no others.
    asked_for_good: Vec<crate::trash::Doomed>,
    /// Says that an artwork is open in another ProCraft. An alert of its own: its OK answers nothing.
    elsewhere_alert: crate::alert::Alert,
    /// Held by each thread reading an artwork's files for Preview: a delete waits for them.
    in_hand: Arc<()>,
    new_open: bool,
    /// While the New canvas list is open: the picture on the system's clipboard its Clipboard row
    /// makes an artwork of, the look at the clipboard under way, and when the last one began (it
    /// looks again now and then, as the clipboard may change).
    clipboard_picture: Option<Arc<procraft_core::ThumbnailImage>>,
    clipboard_look: Option<std::sync::mpsc::Receiver<Option<procraft_core::ThumbnailImage>>>,
    clipboard_looked: Option<Instant>,
    presets: Vec<CanvasPreset>,
    /// The canvas sizes as last read or kept: another window may have changed them since.
    presets_held: Vec<CanvasPreset>,
    /// The kinds of artwork the plugins on make: the New canvas list's last rows.
    pub kinds: Vec<procraft_core::PluginKind>,
    /// The screen's size, pixels: Screen Size's canvas.
    pub screen_px: (u32, u32),
    /// Select: on, the artworks and stacks picked (by folder), More's list open, the picked
    /// artworks shown one at a time (and which), and the alert asking before they are deleted.
    selecting: bool,
    picked: Vec<String>,
    /// The entry last picked by itself, which a Shift-click picks from.
    pick_from: Option<String>,
    /// A drag across the artworks, picking all it covers.
    band: Option<Band>,
    /// How many artworks are shown side by side; 0 as many as suit the window.
    pub columns: u32,
    /// How far the wheel has turned towards another size.
    wheeled: f32,
    /// The grid as it was last laid out: its columns, a cell's side, and how far down it is scrolled.
    laid: (usize, f32, f32),
    more_open: bool,
    preview: Option<(Vec<GalleryArtwork>, usize, bool, f32)>,
    /// The animation of the artwork shown in Preview, by its folder.
    played: Option<Played>,
    /// The artwork shown in Preview drawn whole, as large as it shows.
    sharp: Option<Sharp>,
    /// An artwork two fingers are spreading open into Preview.
    spreading: Option<Spread>,
    alert: crate::alert::Alert,
    /// Share's PDF asks how well it keeps its pictures first (for these artworks).
    pdf_alert: crate::alert::Alert,
    pdf_for: Option<(Vec<GalleryArtwork>, String)>,
    /// An artwork lifted and dragged out past the window's edge.
    dragged_out: Option<GalleryArtwork>,
    /// The artwork being renamed, its name as typed, and whether its field has had the focus.
    renaming: Option<(GalleryArtwork, String, bool)>,
    /// The stack being renamed instead (its folder), shown as its top artwork under its name.
    renaming_stack: Option<String>,
    /// When the renaming began (its picture rising from its cell), and one just done, fading
    /// away (its name as kept, since when).
    rename_since: Option<Instant>,
    rename_fading: Option<(GalleryArtwork, String, Instant)>,
    /// The artwork (by folder) whose actions a swipe left shows, and the one asked about deleting.
    swiped: Option<String>,
    deleting: Option<String>,
    /// The artwork (by folder) whose kept earlier version a right-click offered back, and the alert
    /// asking before it is put back (see `procraft_core`'s `previous.rs`).
    restoring: Option<String>,
    restore_alert: crate::alert::Alert,
    /// How far the drag on a cell has gone.
    dragged: egui::Vec2,
    /// Share's formats, open for these artworks, beside a swiped artwork's Share (or under
    /// Select's, where it last was).
    sharing: Option<(Vec<GalleryArtwork>, Option<Rect>, String)>,
    dates: crate::gallery_dates::DateCard,
    /// What is picked being named together: each one's folder, in the order they show.
    naming: Option<(Vec<String>, crate::rename_many::RenameMany)>,
    renames: crate::rename_many::Renames,
    /// The folders of the artworks Share last looked at, and whether one of them is a model's.
    share_models: (Vec<String>, bool),
    share_button: Rect,
    /// The title row as last laid out for the window (what More's list holds), and where More is.
    header_fit: Option<GalleryHeaderFit>,
    more_button: Rect,
    /// What a hold lifted (by folder) and where it was taken (window points), and where the way
    /// back out of a stack is, to drop it there.
    lifted: Option<(String, Pos2)>,
    back: Rect,
    /// What was lifted and where its picture last sat, for when the gallery changes under the
    /// drag (a stack opened by resting on it, or left by resting on the way back); and what the
    /// drag rests on.
    lifted_entry: Option<GalleryEntry>,
    lifted_picture: Rect,
    rest: DragRest,
    /// Custom Canvas, open on a new canvas or a preset.
    custom: Option<crate::custom_canvas::CustomCanvas>,
    /// The preset row swiped open, and the one being dragged (and how far it is).
    preset_open: Option<usize>,
    preset_drag: Option<(usize, f32)>,
    /// What the app is, over the gallery, and its mark's picture once read.
    about: bool,
    mark: Option<TextureHandle>,
    /// Where each artwork's picture (by folder) was last drawn: what the gallery zooms into and
    /// out of as an artwork opens and closes.
    pictures: HashMap<String, Rect>,
    /// The box each artwork's picture was last fitted in.
    boxes: HashMap<String, Rect>,
    /// Pictures shrinking under a press, growing as they lift, or going back (by folder).
    lifts: HashMap<String, Lift>,
    /// A stack opening, its artworks flying out of its cell (where it was, since when); or left,
    /// its artworks flying back into it over the gallery coming back.
    opening_stack: Option<(Rect, Instant)>,
    leaving_stack: Option<LeavingStack>,
    /// Where each stack's cell was last drawn (by folder), and the cells drawn last frame: what
    /// flies back into a stack as it is left.
    stack_cells: HashMap<String, Rect>,
    drawn_cells: Vec<(GalleryEntry, Rect)>,
}

/// A stack just left: its folder and name, its artworks and where each was, and since when.
struct LeavingStack {
    dir: String,
    name: String,
    cells: Vec<(GalleryEntry, Rect)>,
    since: Instant,
}

/// A stack's artworks flying out of its cell as it opens, and back into it (as the gallery grows
/// back from 0.8 of its size, fading in) as it is left (seconds, on springs); leaving, its name
/// fading out and the gallery's in.
const STACK_OPEN_S: f32 = 0.45;

/// Two fingers spread on an artwork: let go spread this much or more, it opens in Preview; it
/// shrinks no further than the least; let go, it settles in this long, seconds.
const SPREAD_OPEN: f32 = 1.35;
const SPREAD_LEAST: f32 = 0.6;
const SPREAD_SETTLE_S: f32 = 0.3;

/// An artwork two fingers are spreading open: its picture where it showed, how far the fingers
/// have spread and moved it, and once they let go, since when, from where, and whether it opens.
struct Spread {
    artwork: GalleryArtwork,
    from: Rect,
    scale: f32,
    moved: Vec2,
    let_go: Option<(Instant, Rect, bool)>,
}

impl Spread {
    /// Where the fingers have it: grown about its middle and moved with them.
    fn following(&self) -> Rect {
        Rect::from_center_size(self.from.center() + self.moved, self.from.size() * self.scale)
    }
}
/// Select's marks fading in and out (seconds).
const SELECT_FADE_S: f32 = 0.15;
const STACK_LEAVE_S: f32 = 0.3;
const STACK_GROW_FROM: f32 = 0.8;
const NAME_OUT_S: f32 = 0.07;
const TITLE_IN_S: f32 = 0.11;

/// A picture's size changing: from and to (times its size), since when, and how long (seconds).
struct Lift {
    from: f32,
    to: f32,
    since: Instant,
    secs: f32,
}

impl Lift {
    fn now(&self) -> f32 {
        let t = if self.secs > 0.0 { self.since.elapsed().as_secs_f32() / self.secs } else { 1.0 };
        self.from + (self.to - self.from) * crate::look::cubic_bezier(0.42, 0.0, 0.58, 1.0, t)
    }

    fn moving(&self) -> bool {
        self.since.elapsed().as_secs_f32() < self.secs
    }
}

/// Pressed, a picture waits a moment (so a scroll starting on it leaves it be), then shrinks;
/// held, it grows as it lifts; let go, it goes back (times its size, seconds).
const PRESS_DELAY_S: f64 = 0.1;
const PRESSED: (f32, f32) = (0.87, 0.15);
const LIFTED: (f32, f32) = (1.07, 0.25);
const DROPPED: (f32, f32) = (1.0, 0.25);

/// A drag that picks what it covers: where it began and where it is now (down and across all of the
/// grid, however far it is scrolled), and what was picked before it.
struct Band {
    from: egui::Vec2,
    to: egui::Vec2,
    before: Vec<String>,
}

/// How near the grid's top or foot a drag that picks scrolls it (points), and how fast at most
/// (points a second).
const EDGE: f32 = 90.0;
const EDGE_SPEED: f32 = 1500.0;
/// The most artworks side by side, and the narrowest one is shown.
const MOST_COLUMNS: u32 = 12;
const LEAST_CELL: f32 = 100.0;
/// The narrowest cell that has room for its artwork's date.
const DATED_CELL: f32 = 124.0;

impl Gallery {
    /// The app's gallery. Artworks kept in it that it can't show (a newer version's, or damaged)
    /// are told once, from the window's thread; they are kept as they are.
    pub fn new() -> Gallery {
        let gallery = Gallery::with_store(ArtworkStore::open(
            crate::files::app_dir().join("artworks").to_string_lossy().into_owned(),
        ));
        if let Some(said) = gallery.store.take_unreadable_said() {
            crate::files::tell_later(procraft_core::tr("Not every artwork can be shown"), &said);
        }
        gallery
    }

    /// The gallery of the artworks kept in `store`.
    pub(crate) fn with_store(store: Arc<ArtworkStore>) -> Gallery {
        let presets = presets_from_json(crate::kept_files::read(PRESETS));
        let mut gallery = Gallery {
            store,
            bringing: None,
            entries: Vec::new(),
            listed: Vec::new(),
            query: String::new(),
            title_end: 0.0,
            stack: None,
            thumbs: HashMap::new(),
            reading: Default::default(),
            reader: None,
            duplicating: Vec::new(),
            // (no test goes near the system's own trash: each says what it answers)
            locks: crate::held_artwork::locks(),
            deletes: crate::trash::Deletes::new(Box::new(|path| {
                if cfg!(test) { Err(crate::trash::Refused::Kept) } else { crate::trash::to_trash(path) }
            })),
            refused: Vec::new(),
            refused_alert: crate::alert::Alert::default(),
            asked_for_good: Vec::new(),
            elsewhere_alert: crate::alert::Alert::default(),
            in_hand: Arc::new(()),
            new_open: false,
            clipboard_picture: None,
            clipboard_look: None,
            clipboard_looked: None,
            presets_held: presets.clone(),
            presets,
            kinds: Vec::new(),
            screen_px: (1920, 1080),
            selecting: false,
            pick_from: None,
            band: None,
            columns: 0,
            wheeled: 0.0,
            laid: (1, 1.0, 0.0),
            picked: Vec::new(),
            more_open: false,
            preview: None,
            played: None,
            sharp: None,
            spreading: None,
            alert: crate::alert::Alert::default(),
            pdf_alert: crate::alert::Alert::default(),
            pdf_for: None,
            dragged_out: None,
            renaming: None,
            renaming_stack: None,
            rename_since: None,
            rename_fading: None,
            swiped: None,
            deleting: None,
            restoring: None,
            restore_alert: crate::alert::Alert::default(),
            dragged: egui::Vec2::ZERO,
            sharing: None,
            dates: crate::gallery_dates::DateCard::default(),
            naming: None,
            renames: crate::rename_many::Renames::default(),
            share_models: (Vec::new(), false),
            share_button: Rect::NOTHING,
            header_fit: None,
            more_button: Rect::NOTHING,
            lifted: None,
            back: Rect::NOTHING,
            lifted_entry: None,
            lifted_picture: Rect::NOTHING,
            rest: DragRest::default(),
            custom: None,
            preset_open: None,
            preset_drag: None,
            about: false,
            mark: None,
            pictures: HashMap::new(),
            boxes: HashMap::new(),
            lifts: HashMap::new(),
            opening_stack: None,
            leaving_stack: None,
            stack_cells: HashMap::new(),
            drawn_cells: Vec::new(),
        };
        gallery.refresh();
        gallery
    }

    /// The gallery shows: what a plugin brings in from its folder comes in, on a thread of its own
    /// (one at a time). With no plugin bringing anything in, nothing happens.
    pub fn bring_in(&mut self, plugins: &Arc<procraft_core::Plugins>) {
        if self.bringing.is_some() {
            return;
        }
        let (plugins, store) = (Arc::clone(plugins), Arc::clone(&self.store));
        let started =
            std::thread::Builder::new().name("bringing in".into()).spawn(move || plugins.gallery_opened(store));
        match started {
            Ok(thread) => self.bringing = Some(thread),
            Err(e) => log::error!("bringing artworks in from a folder: {e}"),
        }
    }

    /// Whether artworks are being brought in from a plugin's folder (the gallery looks again soon).
    pub fn bringing_in(&self) -> bool {
        self.bringing.is_some()
    }

    /// Once what a plugin brought in from its folder is in: the gallery read again if anything came,
    /// and what to tell once (a folder out of reach).
    pub fn brought(&mut self) -> Option<String> {
        if !self.bringing.as_ref().is_some_and(std::thread::JoinHandle::is_finished) {
            return None;
        }
        let brought = self.bringing.take()?.join().ok()?;
        if brought.added + brought.updated + brought.copies > 0 {
            self.thumbs.clear();
            self.refresh();
        }
        brought.notice
    }

    /// Reads what is in the gallery (or the stack open) again.
    pub fn refresh(&mut self) {
        self.listed = self.store.list(self.stack.as_ref().map(|s| s.0.clone()));
        // the stack open is gone (its last artwork taken out): back to the gallery
        if self.stack.is_some() && self.listed.is_empty() {
            self.stack = None;
            self.listed = self.store.list(None);
        }
        self.find();
    }

    /// Whether a search is typed: only what it finds shows.
    fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// Shows what the search finds of what is listed, all of it with nothing typed.
    fn find(&mut self) {
        self.entries = if self.searching() { found(&self.listed, &self.query) } else { self.listed.clone() };
    }

    /// The search emptied: everything shows again.
    fn stop_searching(&mut self) {
        self.query.clear();
        self.find();
    }

    /// Keeps the canvas sizes, with what another window changed in them.
    fn keep_presets(&mut self) {
        let read = |text| presets_from_json(Some(text));
        crate::kept_files::keep_list(PRESETS, &mut self.presets_held, &self.presets, read, procraft_core::presets_json);
    }

    /// The folder new artworks go in: the stack open's, or the gallery's.
    pub fn folder(&self) -> Option<String> {
        self.stack.as_ref().map(|s| s.0.clone())
    }

    /// How big the picture of `dir` is now (times its size), going to `to` in `secs` when that
    /// is new.
    fn lift(&mut self, ctx: &egui::Context, dir: &str, (to, secs): (f32, f32)) -> f32 {
        let lift =
            self.lifts.entry(dir.to_owned()).or_insert(Lift { from: 1.0, to: 1.0, since: Instant::now(), secs: 0.0 });
        if lift.to != to {
            *lift = Lift { from: lift.now(), to, since: Instant::now(), secs };
        }
        let now = lift.now();
        if lift.moving() {
            ctx.request_repaint();
        } else if to == 1.0 {
            self.lifts.remove(dir);
        }
        now
    }

    /// Where the artwork in folder `dir` was last drawn, if it was.
    pub fn picture_of(&self, dir: &str) -> Option<Rect> {
        self.pictures.get(dir).copied()
    }

    /// The artwork whose cell is under window point `at`, as last drawn (a stack's: none): where
    /// layers held over the gallery open.
    pub fn artwork_at(&self, at: egui::Pos2) -> Option<String> {
        self.drawn_cells.iter().find(|(_, r)| r.contains(at)).and_then(|(e, _)| match e {
            GalleryEntry::Artwork { artwork } => Some(artwork.dir.clone()),
            GalleryEntry::Stack { .. } => None,
        })
    }

    /// Where the artwork in folder `dir` (its canvas `size` pixels) will be drawn once it shows
    /// turned `turns` quarter turns clockwise (as its canvas was left), if its cell was drawn.
    pub fn picture_as(&self, dir: &str, size: (u32, u32), turns: u32) -> Option<Rect> {
        let shown = GalleryArtwork {
            dir: dir.to_owned(),
            name: String::new(),
            width: size.0,
            height: size.1,
            modified_ms: 0,
            turns,
        };
        self.boxes.get(dir).map(|frame| Self::fitted(*frame, &shown)).or_else(|| self.picture_of(dir))
    }

    /// The gallery's own page (its header and grid), as the window's background.
    pub fn layer() -> egui::LayerId {
        egui::LayerId::new(Order::Background, Id::unique("gallery"))
    }

    /// The gallery's page over the canvas opening, moved by `transform` and shown `alpha`; nothing
    /// in it is touched.
    pub fn zooming(&mut self, ctx: &egui::Context, look: &mut Look, transform: egui::emath::TSTransform, alpha: f32) {
        ctx.set_transform_layer(egui::LayerId::new(Order::Foreground, Id::unique("gallery")), transform);
        self.page(ctx, look, Order::Foreground, alpha, true);
    }

    /// The gallery's page (its header and grid) over the whole window, `order` deep, shown
    /// `alpha`; `covered`, nothing in it is touched. What a tap in it asked for.
    fn page(&mut self, ctx: &egui::Context, look: &mut Look, order: Order, alpha: f32, covered: bool) -> Option<Asked> {
        let screen = ctx.content_rect();
        // shown at once, not faded in as a new area would be
        egui::Area::new(Id::unique("gallery"))
            .fixed_pos(screen.min)
            .order(order)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.multiply_opacity(alpha);
                ui.allocate_rect(screen, Sense::hover());
                ui.painter().rect_filled(screen, 0, argb(BACKGROUND));
                let tapped = self.header(ui, look, screen);
                let search = self.search_place(screen);
                self.search_field(ui, search);
                if self.selecting {
                    self.select_all(ui, search);
                }
                // (in a row of its own, the artworks start under it)
                let under = (search.top() >= screen.top() + HEADER).then_some(search.bottom() + SEARCH_GAP);
                let top = under.unwrap_or(screen.top() + HEADER);
                let grid = Rect::from_min_max(pos2(screen.left(), top), screen.max);
                let asked = if self.entries.is_empty() {
                    let said = if self.searching() { tr("No results") } else { tr("Tap + to start a new canvas") };
                    let at = grid.center();
                    text(ui.painter(), at, Align2::CENTER_CENTER, said, 17.0, Weight::Regular, argb(TEXT));
                    tapped
                } else {
                    // a stack just left: the gallery grows back into place under its artworks
                    match self.leaving_stack.as_ref().map(|l| l.since.elapsed().as_secs_f32() / STACK_LEAVE_S) {
                        Some(t) if t < 1.0 => {
                            let e = crate::look::spring(STACK_LEAVE_S, 0.8, 0.0, t);
                            let s = STACK_GROW_FROM + (1.0 - STACK_GROW_FROM) * e;
                            let c = grid.center().to_vec2();
                            let grow = egui::emath::TSTransform::new(c * (1.0 - s), s);
                            ui.with_visual_transform(grow, |ui| {
                                ui.multiply_opacity(e.clamp(0.0, 1.0));
                                self.grid(ui, grid)
                            })
                            .inner
                            .or(tapped)
                        }
                        _ => self.grid(ui, grid).or(tapped),
                    }
                };
                if covered {
                    // over everything in it: taken before any of it sees a press
                    ui.allocate_rect(screen, Sense::click_and_drag());
                    return None;
                }
                asked
            })
            .inner
    }

    /// Shows the gallery over the whole window; returns what a tap asked for.
    pub fn show(&mut self, ctx: &egui::Context, look: &mut Look, colours: &crate::colours::Colours) -> Option<Asked> {
        self.thumbnails_read(ctx);
        self.duplicated(ctx);
        self.deleted(ctx);
        let screen = ctx.content_rect();
        // (nothing is touched while artworks are on their way into the trash: a moment, if at all)
        let mut asked = self.page(ctx, look, Order::Background, 1.0, self.deletes.under_way());
        if !self.new_open && self.custom.is_none() && self.preview.is_none() && !self.about {
            self.size_slider(ctx, Rect::from_min_max(pos2(screen.left(), screen.top() + HEADER), screen.max));
        }
        self.stack_flights(ctx, look);
        self.follow_clipboard(ctx);
        if self.new_open && self.custom.is_none() {
            asked = self.new_canvas(ctx, look, screen).or(asked);
        }
        if let Some(custom) = self.custom.as_mut() {
            use crate::custom_canvas::Done;
            match custom.show(ctx, look, &colours.palettes, colours.harmony) {
                Some(Done::Cancel) => self.custom = None,
                // an edited preset is kept in its place; a new one goes at the end of the list
                // and is made into an artwork
                Some(Done::Made(p)) => {
                    let editing = custom.editing;
                    self.custom = None;
                    match editing.and_then(|i| self.presets.get_mut(i)) {
                        Some(kept) => *kept = p,
                        None => {
                            crate::custom_canvas::keep_last_made(&p);
                            self.presets.push(p.clone());
                            self.new_open = false;
                            asked = Some(Asked::New(p, self.folder()));
                        }
                    }
                    self.keep_presets();
                }
                None => {}
            }
        }
        if self.more_open {
            asked = self.more(ctx, look, screen).or(asked);
        }
        if self.about {
            self.about(ctx, screen);
        }
        if self.spreading.is_some() || ctx.input(|i| i.multi_touch().is_some()) {
            self.spread(ctx, screen);
        }
        if self.preview.is_some() {
            self.preview(ctx, look, screen);
        }
        if self.renaming.is_some() {
            self.rename(ctx, screen);
        }
        self.rename_fade(ctx, screen);
        self.naming(ctx);
        if self.preview.is_none()
            && self.renaming.is_none()
            && let Some(again) = self.renames.offer(ctx)
        {
            self.undo_names(ctx, again);
        }
        if self.sharing.is_some() {
            asked = self.formats(ctx, look, screen).or(asked);
        }
        match self.alert.show(ctx, look) {
            Some(crate::alert::Answer::Action) => {
                // into the system's trash, where it can be got back (see `trash.rs`)
                if let Some(dir) = self.deleting.take() {
                    self.delete(vec![dir]);
                } else {
                    // those picked still shown, a stack with its artworks
                    let dirs = self.pick().dirs;
                    self.delete(dirs);
                    self.end_selecting();
                }
            }
            Some(_) => self.deleting = None,
            None => {}
        }
        if let Some(answer) = self.refused_alert.show(ctx, look) {
            self.refused_answered(answer);
        }
        let _ = self.elsewhere_alert.show(ctx, look);
        match self.restore_alert.show(ctx, look) {
            Some(crate::alert::Answer::Action) => {
                if let Some(dir) = self.restoring.take() {
                    let free = !self.not_open_elsewhere(vec![dir.clone()], tr("ProCraft")).is_empty();
                    if free && !self.store.restore_previous_version(dir.clone()) {
                        log::warn!("the artwork's earlier version couldn't be put back");
                    }
                    self.thumbs.remove(&dir);
                    self.refresh();
                }
            }
            Some(_) => self.restoring = None,
            None => {}
        }
        if let Some(answer) = self.pdf_alert.show(ctx, look)
            && let Some((list, group)) = self.pdf_for.take()
            && let Some(quality) = crate::alert::pdf_jpeg(answer)
        {
            asked = Some(Asked::SharePdf(list, quality, group));
        }
        if let Some(artwork) = self.dragged_out.take() {
            asked = Some(Asked::DragOut(artwork));
        }
        // a new artwork shows whatever was searched for before it
        if let Some(
            Asked::New(..)
            | Asked::ScreenSize(_)
            | Asked::PluginKind(..)
            | Asked::Clipboard(..)
            | Asked::Import(_)
            | Asked::Photo(_),
        ) = asked
        {
            self.stop_searching();
        }
        asked
    }

    /// What Select's actions act on now (the core's rules): the entries picked in the order
    /// shown, the artworks they hold, whether they can be stacked, what Delete asks (ending where
    /// they go: the system's trash).
    fn pick(&self) -> GalleryPick {
        self.pick_of(self.picked.clone())
    }

    /// [`Self::pick`] of the folders `picked`.
    fn pick_of(&self, picked: Vec<String>) -> GalleryPick {
        // a search may find an artwork and the stack it is in: both picked, it goes with its stack
        let within = |dir: &String| {
            self.entries.iter().any(|e| match e {
                GalleryEntry::Stack { dir: stack, artworks, .. } => {
                    picked.contains(stack) && artworks.iter().any(|a| a.dir == *dir)
                }
                GalleryEntry::Artwork { .. } => false,
            })
        };
        let alone = picked.iter().filter(|dir| !within(dir)).cloned().collect();
        // (what a search finds is from anywhere: none of it is stacked)
        let in_stack = self.stack.is_some() || self.searching();
        gallery_pick_ending(self.entries.clone(), alone, in_stack, tr(crate::trash::DELETED_GO))
    }

    /// Selecting, a tap on the artwork or stack in `dir` picks it, or lets it go.
    fn toggle_pick(&mut self, dir: &str) {
        if let Some(at) = self.picked.iter().position(|d| d == dir) {
            self.picked.remove(at);
        } else {
            self.picked.push(dir.to_owned());
        }
    }

    /// The entry in `dir` tapped with `modifiers` held (or while selecting): Shift picks all from the
    /// one tapped before to it, else it is picked, or let go. With a key held, selecting starts.
    fn pick_tapped(&mut self, dir: &str, modifiers: egui::Modifiers) {
        self.selecting = true;
        self.swiped = None;
        let place = |of: &str| self.entries.iter().position(|e| entry_dir(e) == of);
        let from = self.pick_from.as_deref().and_then(place);
        if let (true, Some(a), Some(b)) = (modifiers.shift, from, place(dir)) {
            for e in self.entries.iter().skip(a.min(b)).take(a.abs_diff(b) + 1) {
                if !self.picked.iter().any(|d| d == entry_dir(e)) {
                    self.picked.push(entry_dir(e).to_owned());
                }
            }
            return;
        }
        self.toggle_pick(dir);
        self.pick_from = Some(dir.to_owned());
    }

    /// The columns the grid has in `rect`: as many as were asked for, as far as they fit.
    fn columns_in(&self, rect: Rect) -> usize {
        let own = gallery_columns(rect.width(), rect.width() > rect.height() + HEADER).max(1);
        if self.columns == 0 {
            return own as usize;
        }
        let most = ((rect.width() / LEAST_CELL) as u32).clamp(1, MOST_COLUMNS);
        self.columns.clamp(2.min(most), most) as usize
    }

    /// The drag that picks what it covers, over the grid in `rect`: near the top or the foot the grid
    /// scrolls on under it, for as long as it is held there. Returns where the grid is to scroll.
    fn band_moved(&mut self, ui: &Ui, rect: Rect) -> Option<f32> {
        let (_, _, scroll) = self.laid;
        let band = self.band.as_mut()?;
        let (at, down, dt) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down(), i.stable_dt.min(0.05)));
        let Some(at) = at.filter(|_| down) else {
            self.band = None;
            return None;
        };
        // the nearer the edge, the faster; past it, as fast as it goes
        let reach = EDGE.min(rect.height() / 4.0);
        let near = |from: f32| ((reach - from) / reach).clamp(0.0, 1.0);
        let speed = (near(rect.bottom() - at.y) - near(at.y - rect.top())) * EDGE_SPEED;
        ui.ctx().request_repaint();
        let to = (scroll + speed * dt).max(0.0);
        band.to = vec2(at.x - rect.left(), at.y.clamp(rect.top(), rect.bottom()) - rect.top() + to);
        (speed != 0.0).then_some(to)
    }

    /// Picks what the band covers of the grid (`columns` cells of `pitch` a row), and what was picked
    /// before it; where the band shows.
    fn band_picks(&mut self, columns: usize, pitch: f32) -> Option<Rect> {
        let band = self.band.as_ref()?;
        let over = Rect::from_two_pos(band.from.to_pos2(), band.to.to_pos2());
        let mut picked = band.before.clone();
        for (i, e) in self.entries.iter().enumerate() {
            let at = pos2((i % columns) as f32 * pitch, (i / columns) as f32 * pitch);
            let cell = Self::thumb_box(Rect::from_min_size(at, vec2(pitch, pitch)));
            if over.intersects(cell) && !picked.iter().any(|d| d == entry_dir(e)) {
                picked.push(entry_dir(e).to_owned());
            }
        }
        self.picked = picked;
        Some(over)
    }

    /// Keys over the gallery: Ctrl A picks everything shown, Escape ends selecting, and Ctrl with +,
    /// - or the wheel shows the artworks bigger or smaller; Ctrl Z takes names given together back.
    fn keys(&mut self, ui: &Ui, grid: Rect) {
        let free = !ui.ctx().egui_wants_keyboard_input()
            && !self.new_open
            && self.custom.is_none()
            && self.preview.is_none()
            && self.renaming.is_none()
            && self.sharing.is_none()
            && !self.alert.is_open();
        if !free {
            return;
        }
        let command = egui::Modifiers::COMMAND;
        let (all, escape, bigger, smaller, wheel) = ui.input_mut(|i| {
            let zoomed = i.zoom_delta();
            (
                i.consume_key(command, egui::Key::A),
                self.selecting && i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                i.consume_key(command, egui::Key::Plus) || i.consume_key(command, egui::Key::Equals),
                i.consume_key(command, egui::Key::Minus),
                if i.multi_touch().is_none() { zoomed } else { 1.0 },
            )
        });
        let shifted = command | egui::Modifiers::SHIFT;
        let (redo, undo) = ui.input_mut(|i| {
            let redo = i.consume_key(shifted, egui::Key::Z) || i.consume_key(command, egui::Key::Y);
            (redo, i.consume_key(command, egui::Key::Z))
        });
        if (redo || undo) && self.naming.is_none() {
            self.undo_names(ui.ctx(), redo);
        }
        if all && !self.entries.is_empty() {
            self.selecting = true;
            self.picked = self.entries.iter().map(|e| entry_dir(e).to_owned()).collect();
        }
        if escape {
            self.end_selecting();
        }
        // (a wheel's notch or a few of a trackpad's moves, one size)
        self.wheeled += wheel.ln();
        let turned = if self.wheeled.abs() > 0.12 { self.wheeled.signum() as i32 } else { 0 };
        if turned != 0 {
            self.wheeled = 0.0;
        }
        let by = i32::from(smaller) - i32::from(bigger) - turned;
        if by != 0 {
            let now = self.columns_in(grid) as u32;
            self.columns = now.saturating_add_signed(by).clamp(2, MOST_COLUMNS);
            self.columns = self.columns_in(grid) as u32;
        }
    }

    /// How big the artworks show, at the foot of the window on the right: a slider between small and
    /// big.
    fn size_slider(&mut self, ctx: &egui::Context, grid: Rect) {
        let most = ((grid.width() / LEAST_CELL) as u32).clamp(1, MOST_COLUMNS);
        if most <= 2 || self.entries.is_empty() {
            return;
        }
        let now = self.columns_in(grid) as u32;
        let size = vec2(196.0, 40.0);
        let at = Rect::from_min_size(grid.max - size - vec2(22.0, 18.0), size);
        egui::Area::new(Id::unique("gallery size")).fixed_pos(at.min).order(Order::Middle).show(ctx, |ui| {
            ui.allocate_rect(at, Sense::click_and_drag());
            let painter = ui.painter().clone();
            painter.rect_filled(at, 20.0, argb(CAPSULE));
            painter.rect_stroke(at, 20.0, Stroke::new(1.0, argb(CAPSULE_EDGE)), egui::StrokeKind::Inside);
            let ink = argb(SIZE);
            for (x, n, side) in [(at.left() + 22.0, 3, 3.4_f32), (at.right() - 22.0, 2, 6.0)] {
                let gap = 1.6;
                let whole = n as f32 * side + (n - 1) as f32 * gap;
                for k in 0..n * n {
                    let from = pos2(x - whole / 2.0, at.center().y - whole / 2.0)
                        + vec2((k % n) as f32, (k / n) as f32) * (side + gap);
                    painter.rect_filled(Rect::from_min_size(from, vec2(side, side)), 1.0, ink);
                }
            }
            let (x0, x1, y) = (at.left() + 44.0, at.right() - 44.0, at.center().y);
            let t = 1.0 - (now - 2) as f32 / (most - 2) as f32;
            painter.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(2.0, argb(CAPSULE_EDGE)));
            painter.circle_filled(pos2(x0 + (x1 - x0) * t, y), 7.5, Color32::WHITE);
            let track = Rect::from_min_max(pos2(x0 - 12.0, at.top()), pos2(x1 + 12.0, at.bottom()));
            let response = ui.interact(track, ui.scope_id().with("size"), Sense::click_and_drag());
            if response.is_pointer_button_down_on()
                && let Some(p) = response.interact_pointer_pos()
            {
                let t = ((p.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
                self.columns = 2 + ((1.0 - t) * (most - 2) as f32).round() as u32;
            }
        });
    }

    /// What is picked to be named together, in the order it shows; not one open in another window.
    fn name_picked(&mut self) {
        let picked: Vec<String> =
            self.entries.iter().map(|e| entry_dir(e).to_owned()).filter(|d| self.picked.contains(d)).collect();
        let all = picked.len();
        let dirs = self.not_open_elsewhere(picked, tr("Rename"));
        if dirs.len() < all || dirs.is_empty() {
            return;
        }
        let was = self.entries.iter().find(|e| Some(entry_dir(e)) == dirs.first().map(String::as_str));
        let was = was.map_or("", |e| match e {
            GalleryEntry::Artwork { artwork } => artwork.name.as_str(),
            GalleryEntry::Stack { name, .. } => name.as_str(),
        });
        self.naming = Some((dirs.clone(), crate::rename_many::RenameMany::new(dirs.len(), was)));
    }

    /// The card that names what is picked, while it is open.
    fn naming(&mut self, ctx: &egui::Context) {
        let Some((dirs, card)) = &mut self.naming else { return };
        match card.show(ctx) {
            crate::rename_many::Named::Open => {}
            crate::rename_many::Named::Cancelled => self.naming = None,
            crate::rename_many::Named::Names(names) => {
                let dirs = std::mem::take(dirs);
                self.naming = None;
                let now = ctx.input(|i| i.time);
                self.renames.name(&self.store, dirs.into_iter().zip(names).collect(), now);
                self.end_selecting();
            }
        }
    }

    /// The last names given together taken back, or given again: not while one of them is open in another
    /// window.
    fn undo_names(&mut self, ctx: &egui::Context, again: bool) {
        let mut renames = std::mem::take(&mut self.renames);
        let store = Arc::clone(&self.store);
        let now = ctx.input(|i| i.time);
        if renames.step(&store, again, now, |dirs| self.not_open_elsewhere(dirs, tr("Rename"))) > 0 {
            self.refresh();
        }
        self.renames = renames;
    }

    fn end_selecting(&mut self) {
        self.selecting = false;
        self.band = None;
        self.pick_from = None;
        self.picked.clear();
        self.more_open = false;
        self.refresh();
    }

    /// Whether `action` can act on what is picked now.
    fn can(&self, action: SelectAction) -> bool {
        match action {
            SelectAction::Stack => self.pick().can_stack,
            SelectAction::More => true,
            _ => !self.pick().dirs.is_empty(),
        }
    }

    fn act(&mut self, action: SelectAction) {
        if !self.can(action) {
            return;
        }
        let pick = self.pick();
        match action {
            // the first stack picked takes in the rest; with none, a new stack
            SelectAction::Stack => {
                // all of them or none: short of one, the rest would be a stack never asked for
                let all = pick.dirs.len();
                let dirs = self.not_open_elsewhere(pick.dirs, tr("ProCraft"));
                if dirs.len() < all {
                    return;
                }
                self.store.stack_picked(dirs);
                self.end_selecting();
            }
            SelectAction::Preview => {
                self.more_open = false;
                self.preview = Some((pick.artworks, 0, false, 0.0));
            }
            // a stack whole, beside itself
            SelectAction::Duplicate => {
                self.duplicate(pick.dirs);
                self.end_selecting();
            }
            SelectAction::Delete => {
                self.alert.open(&pick.delete_title, &pick.delete_message, tr("Delete"), Some(&icons::TRASH));
            }
            SelectAction::More => self.more_open = !self.more_open,
            // several go into one PDF, named after the stack they are in (or the one picked alone)
            SelectAction::Share => {
                let alone = match pick.dirs.as_slice() {
                    [one] => self.entries.iter().find_map(|e| match e {
                        GalleryEntry::Stack { dir, name, .. } if dir == one => Some(name.clone()),
                        _ => None,
                    }),
                    _ => None,
                };
                let group = alone.or_else(|| self.stack.as_ref().map(|(_, name)| name.clone()));
                self.sharing = Some((pick.artworks, None, group.unwrap_or_else(|| GROUP.to_owned())));
            }
        }
    }

    /// The title row laid out for the window (the core's rules): the buttons that fit, the rest
    /// under More, the title on one line shrunk to fit beside them.
    fn header_fit(&mut self, ui: &Ui, screen: Rect) -> GalleryHeaderFit {
        let title = self.stack.as_ref().map_or("ProCraft", |s| s.1.as_str()).to_owned();
        let own = crate::look::layout_no_wrap(ui.painter(), title, Weight::Bold.font(36.0), Color32::WHITE).size();
        // in a stack the name follows the way back; selecting, it stands alone
        let title_x = if self.stack.is_some() && !self.selecting { 60.0 } else { 32.0 };
        let fit = gallery_header_fit(
            screen.width(),
            title_x,
            own.x,
            self.selecting,
            screen.width() > screen.height(),
            self.stack.is_some(),
        );
        self.title_end = title_x + (own.x * fit.title_scale).min(fit.title_room);
        self.header_fit = Some(fit.clone());
        fit
    }

    /// Where the search is: in the title row, as near the middle as the title and the buttons leave
    /// it, or on a row of its own under them where they leave too little.
    fn search_place(&self, screen: Rect) -> Rect {
        let from = self.title_end + 24.0;
        let to = self.header_fit.as_ref().map_or(0.0, |fit| fit.capsule_left - 16.0);
        let top = screen.top() + 10.0 + (45.0 - SEARCH_HEIGHT) / 2.0;
        // (Select All beside it while selecting)
        let aside = if self.selecting { ALL_WIDTH + ALL_GAP + RENAME_WIDTH + ALL_GAP } else { 0.0 };
        if to - from < SEARCH_LEAST + aside {
            let row = pos2(screen.left() + 20.0, screen.top() + HEADER + SEARCH_GAP);
            return Rect::from_min_size(row, vec2(screen.width() - 40.0 - aside, SEARCH_HEIGHT));
        }
        let width = (to - from - aside).min(SEARCH_WIDTH);
        let left = ((screen.width() - width - aside) / 2.0).clamp(from, to - width - aside);
        Rect::from_min_size(pos2(screen.left() + left, top), vec2(width, SEARCH_HEIGHT))
    }

    /// Select All, right of the search in `field`: picks all that shows (what a search finds, while
    /// one is typed); all of it picked, Deselect All.
    fn select_all(&mut self, ui: &Ui, field: Rect) {
        let at = Rect::from_min_size(pos2(field.right() + ALL_GAP, field.top()), vec2(ALL_WIDTH, SEARCH_HEIGHT));
        let all =
            !self.entries.is_empty() && self.entries.iter().all(|e| self.picked.iter().any(|d| d == entry_dir(e)));
        ui.painter().rect_filled(at, SEARCH_HEIGHT / 2.0, argb(CAPSULE));
        ui.painter().rect_stroke(
            at,
            SEARCH_HEIGHT / 2.0,
            Stroke::new(1.0, argb(CAPSULE_EDGE)),
            egui::StrokeKind::Inside,
        );
        let said = if all { tr("Deselect All") } else { tr("Select All") };
        text(ui.painter(), at.center(), Align2::CENTER_CENTER, said, 15.0, Weight::Medium, argb(TITLE));
        // Rename beside it, for all that is picked
        let rename = Rect::from_min_size(pos2(at.right() + ALL_GAP, at.top()), vec2(RENAME_WIDTH, SEARCH_HEIGHT));
        let can = !self.picked.is_empty();
        ui.painter().rect_filled(rename, SEARCH_HEIGHT / 2.0, argb(CAPSULE));
        let edge = Stroke::new(1.0, argb(CAPSULE_EDGE));
        ui.painter().rect_stroke(rename, SEARCH_HEIGHT / 2.0, edge, egui::StrokeKind::Inside);
        let ink = if can { argb(TITLE) } else { argb(SIZE).gamma_multiply(0.7) };
        text(ui.painter(), rename.center(), Align2::CENTER_CENTER, tr("Rename"), 15.0, Weight::Medium, ink);
        if can && ui.interact(rename, ui.scope_id().with("rename picked"), Sense::click()).clicked() {
            self.name_picked();
        }
        if ui.interact(at, ui.scope_id().with("select all"), Sense::click()).clicked() {
            self.picked = if all { Vec::new() } else { self.entries.iter().map(|e| entry_dir(e).to_owned()).collect() };
        }
    }

    /// The search in `field`: a magnifier, what is typed (or "Search"), and once typed a button that
    /// clears it, as Escape does. Ctrl F (or ⌘ F) goes to it.
    fn search_field(&mut self, ui: &mut Ui, field: Rect) {
        let id = Id::unique("gallery search");
        let hint = argb(SIZE);
        let painter = ui.painter().clone();
        painter.rect_filled(field, SEARCH_HEIGHT / 2.0, argb(CAPSULE));
        painter.rect_stroke(field, SEARCH_HEIGHT / 2.0, Stroke::new(1.0, argb(CAPSULE_EDGE)), egui::StrokeKind::Inside);
        // a magnifier: a ring and its handle
        let c = pos2(field.left() + 19.0, field.center().y - 1.5);
        let d = 6.0 * std::f32::consts::FRAC_1_SQRT_2;
        painter.circle_stroke(c, 6.0, Stroke::new(1.8, hint));
        painter.line_segment([c + vec2(d, d), c + vec2(d + 4.5, d + 4.5)], Stroke::new(2.2, hint));
        let clear = Rect::from_center_size(pos2(field.right() - 18.0, field.center().y), vec2(28.0, SEARCH_HEIGHT));
        let words = Rect::from_min_max(pos2(field.left() + 36.0, field.top()), pos2(clear.left(), field.bottom()));
        if self.query.is_empty() {
            text(&painter, words.left_center(), Align2::LEFT_CENTER, tr("Search"), 16.0, Weight::Regular, hint);
        }
        // (a press anywhere on it, its magnifier too, goes to it)
        let pressed = ui.interact(field, id.with("field"), Sense::click()).clicked();
        let mut query = self.query.clone();
        let edit = egui::TextEdit::singleline(&mut query)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(Weight::Regular.font(16.0))
            .text_color(argb(TITLE))
            .margin(vec2(0.0, 0.0))
            .align(Align2::LEFT_CENTER)
            .min_size(words.size())
            .desired_width(words.width())
            .char_limit(128)
            .show(&mut ui.new_child(UiBuilder::new().max_rect(words)));
        let find = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::F);
        if pressed || ui.input_mut(|i| i.consume_shortcut(&find)) {
            edit.response.request_focus();
        }
        if edit.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            query.clear();
        }
        if !query.is_empty() {
            // a filled circle with a cross through it
            painter.circle_filled(clear.center(), 8.5, hint);
            let k = 3.2;
            for s in [1.0, -1.0] {
                let (a, b) = (clear.center() + vec2(-k, -k * s), clear.center() + vec2(k, k * s));
                painter.line_segment([a, b], Stroke::new(1.7, argb(CAPSULE)));
            }
            if ui.interact(clear, id.with("clear"), Sense::click()).clicked() {
                query.clear();
            }
        }
        if query != self.query {
            self.query = query;
            self.swiped = None;
            self.find();
            ui.ctx().request_repaint();
        }
    }

    /// A capsule button's face in `button`: its name, or (More alone in the capsule) its glyph.
    fn capsule_label(ui: &Ui, look: &mut Look, button: Rect, label: &str, alone: bool, ink: Color32) {
        if alone {
            look.icon(ui, &icons::MORE, button.center(), 24.0, ink);
        } else {
            text(ui.painter(), button.center(), Align2::CENTER_CENTER, label, 16.0, Weight::Regular, ink);
        }
    }

    /// Select's title row: the title, then (on a wide window) Stack, Preview, Share, Duplicate and
    /// Delete (in a stack no Stack), or Share, Delete and More, or in a narrow window More alone,
    /// each dimmed until it can act; then the blue round button that ends selecting.
    fn select_header(&mut self, ui: &Ui, look: &mut Look, screen: Rect) {
        let top = screen.top();
        let fit = self.header_fit(ui, screen);
        let title = self.stack.as_ref().map_or("ProCraft", |s| s.1.as_str()).to_owned();
        title_text(ui, pos2(screen.left() + 32.0, top + 11.0), Align2::LEFT_TOP, &title, argb(TITLE), &fit);
        let painter = ui.painter();
        let done = Rect::from_min_size(pos2(screen.right() - 20.0 - 44.0, top + 10.0), vec2(44.0, 45.0));
        let capsule =
            Rect::from_min_size(pos2(screen.left() + fit.capsule_left, top + 10.0), vec2(fit.capsule_width, 45.0));
        painter.rect_filled(capsule, 22.5, argb(CAPSULE));
        painter.rect_stroke(capsule, 22.5, Stroke::new(1.0, argb(CAPSULE_EDGE)), egui::StrokeKind::Inside);
        let mut x = capsule.left();
        let mut chosen = None;
        let alone = fit.buttons.len() == 1;
        let mut shared = false;
        for b in &fit.buttons {
            let action = select_action(b.action);
            let button = Rect::from_min_size(pos2(x, capsule.top()), vec2(b.width, 45.0));
            let ink = if self.can(action) { argb(TITLE) } else { argb(SIZE) };
            Self::capsule_label(ui, look, button, &b.label, alone, ink);
            match action {
                SelectAction::Share => {
                    self.share_button = button;
                    shared = true;
                }
                SelectAction::More => self.more_button = button,
                _ => {}
            }
            if ui.interact(button, ui.scope_id().with(("select", b.label.as_str())), Sense::click()).clicked() {
                chosen = Some(action);
            }
            x += b.width;
        }
        // Share in More's list: its formats hang from More
        if !shared {
            self.share_button = self.more_button;
        }
        let painter = ui.painter();
        painter.rect_filled(done, 22.0, argb(DONE_FILL));
        look.icon(ui, &icons::DONE_TICK, done.center(), 40.0, Color32::WHITE);
        if ui.interact(done, ui.scope_id().with("select done"), Sense::click()).clicked() {
            self.end_selecting();
        }
        if let Some(action) = chosen {
            self.act(action);
        }
    }

    /// More's list, under More, of what the title row has no room for: selecting, Preview, Stack
    /// (two or more; none in a stack) and Duplicate, and in a narrow window Share and Delete too;
    /// else Import and Photo, and in a narrow window Select too. What a tap on one asked for.
    fn more(&mut self, ctx: &egui::Context, look: &mut Look, screen: Rect) -> Option<Asked> {
        let rows: Vec<(GalleryAction, &str)> = match &self.header_fit {
            Some(fit) if !fit.more.is_empty() => fit.more.iter().map(|&a| (a, action_label(a))).collect(),
            _ => {
                self.more_open = false;
                return None;
            }
        };
        let width = 250.0;
        let more_x = self.more_button.center().x;
        let left = crate::panel::within(more_x - width / 2.0, screen.left() + 4.0, screen.right() - 4.0 - width);
        let n = rows.len() as f32;
        let height = panel::ARROW_HEIGHT + 14.0 + 29.0 + 12.0 + 44.0 * n + (n - 1.0) + 12.0;
        let rect = Rect::from_min_size(pos2(left, screen.top() + 57.0), vec2(width, height));
        let mut chosen = None;
        let mut close = false;
        egui::Area::new(Id::unique("more options")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            close = ui.allocate_rect(screen, Sense::click()).clicked();
            ui.interact(rect, ui.scope_id().with("panel"), Sense::click_and_drag());
            let body = panel::solid_frame(
                ui,
                look,
                "more options",
                rect,
                more_x - left,
                false,
                panel::POPOVER_CORNER,
                POPOVER,
            );
            let ink = argb(PANEL_TITLE);
            text(
                ui.painter(),
                pos2(body.left() + 24.0, body.top() + 14.0),
                Align2::LEFT_TOP,
                tr("More Options"),
                24.0,
                Weight::Bold,
                ink,
            );
            let group = Rect::from_min_size(
                pos2(body.left() + 10.0, body.top() + 14.0 + 29.0 + 12.0),
                vec2(width - 20.0, 44.0 * n + (n - 1.0)),
            );
            ui.painter().rect_filled(group, 18.0, argb(ACTIONS_GROUP));
            for (i, &(action, label)) in rows.iter().enumerate() {
                let select = select_action(action);
                let row =
                    Rect::from_min_size(pos2(group.left(), group.top() + 45.0 * i as f32), vec2(group.width(), 44.0));
                if i > 0 {
                    let line = Rect::from_min_size(pos2(row.left(), row.top() - 1.0), vec2(row.width(), 1.0));
                    ui.painter().rect_filled(line, 0, argb(ACTIONS_SEPARATOR));
                }
                let on = matches!(action, GalleryAction::Select | GalleryAction::Import | GalleryAction::Photo)
                    || self.can(select);
                let colour = if on { ink } else { argb(ACTIONS_DISABLED) };
                text(
                    ui.painter(),
                    pos2(row.left() + 16.0, row.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    17.0,
                    Weight::Regular,
                    colour,
                );
                if on && ui.interact(row, ui.scope_id().with(("more", i)), Sense::click()).clicked() {
                    chosen = Some(action);
                }
            }
        });
        if close {
            self.more_open = false;
        }
        let action = chosen?;
        self.more_open = false;
        match action {
            GalleryAction::Select => {
                self.selecting = true;
                self.new_open = false;
                None
            }
            GalleryAction::Import => Some(Asked::Import(self.folder())),
            GalleryAction::Photo => Some(Asked::Photo(self.folder())),
            other => {
                self.act(select_action(other));
                None
            }
        }
    }

    /// Renaming an artwork: it shows at the top middle, larger, over the gallery faded back, with
    /// its name in a field under it, all of it chosen. Enter, Escape or a tap away keeps the name
    /// (an empty one keeps the old).
    /// The artwork done renaming fading away (0.15 s), as it was left.
    fn rename_fade(&mut self, ctx: &egui::Context, screen: Rect) {
        let Some((a, name, since)) = self.rename_fading.clone() else { return };
        let t = since.elapsed().as_secs_f32() / RENAME_FADE_S;
        if t >= 1.0 {
            self.rename_fading = None;
            return;
        }
        ctx.request_repaint();
        let alpha = 1.0 - crate::look::cubic_bezier(0.42, 0.0, 0.58, 1.0, t);
        egui::Area::new(Id::unique("renamed artwork")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            ui.multiply_opacity(alpha);
            let (picture, field) = Self::rename_places(&a, screen);
            ui.painter().rect_filled(screen, 0, argb(RENAME_VEIL));
            self.thumbnail(ui, picture, &a, 0.0);
            ui.painter().rect_filled(field, 10.0, argb(RENAME_FIELD_FILL));
            text(ui.painter(), field.center(), Align2::CENTER_CENTER, &name, 17.0, Weight::Regular, Color32::WHITE);
        });
    }

    /// Where renaming shows an artwork's picture (fitted in its frame, centred across the top) and
    /// the field under it.
    fn rename_places(a: &GalleryArtwork, screen: Rect) -> (Rect, Rect) {
        let (fw, fh) = (RENAME_FRAME.0 - RENAME_MARGIN * 2.0, RENAME_FRAME.1 - RENAME_MARGIN * 2.0);
        let ratio = shown_ratio(a);
        let (aw, ah) = if ratio > fw / fh { (fw, fw / ratio) } else { (fh * ratio, fh) };
        let top = screen.top() + RENAME_TOP + (RENAME_FRAME.1 - ah) / 2.0;
        let picture = Rect::from_min_size(pos2(screen.center().x - aw / 2.0, top), vec2(aw, ah));
        let field_top = screen.top() + RENAME_TOP + RENAME_FRAME.1 + RENAME_GAP;
        let field = Rect::from_min_size(
            pos2(screen.center().x - RENAME_FIELD.0 / 2.0, field_top),
            vec2(RENAME_FIELD.0, RENAME_FIELD.1),
        );
        (picture, field)
    }

    fn rename(&mut self, ctx: &egui::Context, screen: Rect) {
        let Some((a, mut name, mut focused)) = self.renaming.take() else { return };
        let mut done = false;
        // the picture rises from its cell to the top (0.3 s), the field showing as it comes
        let since = *self.rename_since.get_or_insert_with(Instant::now);
        let t = since.elapsed().as_secs_f32() / RENAME_RISE_S;
        let rise = crate::look::cubic_bezier(0.42, 0.0, 0.58, 1.0, t);
        if t < 1.0 {
            ctx.request_repaint();
        }
        egui::Area::new(Id::unique("rename artwork")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            done = ui.allocate_rect(screen, Sense::click()).clicked();
            ui.painter().rect_filled(screen, 0, argb(RENAME_VEIL));
            let (picture, field) = Self::rename_places(&a, screen);
            let from = self.picture_of(&a.dir).unwrap_or(picture);
            let at = Rect::from_min_max(from.min.lerp(picture.min, rise), from.max.lerp(picture.max, rise));
            self.thumbnail(ui, at, &a, 0.0);
            ui.painter().rect_filled(field, 10.0, argb(RENAME_FIELD_FILL).gamma_multiply(rise));
            let inner = field.shrink2(vec2(12.0, 0.0));
            let mut output = egui::TextEdit::singleline(&mut name)
                .font(Weight::Regular.font(17.0))
                .text_color(Color32::WHITE)
                .frame(egui::Frame::NONE)
                .margin(vec2(0.0, 0.0))
                .align(Align2::CENTER_CENTER)
                .desired_width(inner.width())
                .char_limit(256)
                .show(&mut {
                    let mut child = ui.new_child(
                        UiBuilder::new().max_rect(Rect::from_center_size(inner.center(), vec2(inner.width(), 22.0))),
                    );
                    child.multiply_opacity(rise);
                    child
                });
            if !focused {
                output.response.request_focus();
                let all = egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(name.chars().count()),
                );
                output.state.cursor.set_char_range(Some(all));
                output.state.store(ui.ctx(), output.response.id);
                focused = true;
            } else if output.response.lost_focus() {
                done = true;
            }
        });
        if done {
            let kept = if name.trim().is_empty() { a.name.clone() } else { name.trim().to_owned() };
            self.rename_since = None;
            self.rename_fading = Some((a.clone(), kept.clone(), Instant::now()));
            match self.renaming_stack.take() {
                Some(stack) => self.store.rename_stack(stack, kept),
                None => self.store.rename(a.dir, kept),
            }
            self.refresh();
        } else {
            self.renaming = Some((a, name, focused));
        }
    }

    /// What the app is, over the gallery under a near-black veil: its mark 300 across in its
    /// field, its name and its version; the round button at the top right (or Escape) closes it.
    fn about(&mut self, ctx: &egui::Context, screen: Rect) {
        if self.mark.is_none() {
            let bytes = include_bytes!("../../android/app/src/main/res/drawable-nodpi/procraft_mark.png");
            let image = crate::files::png_rgba(bytes)
                .map(|(w, h, rgba)| egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba));
            self.mark = image.map(|i| ctx.load_texture("app mark", i, egui::TextureOptions::LINEAR));
        }
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Area::new(Id::unique("about")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            ui.allocate_rect(screen, Sense::click_and_drag());
            ui.painter().rect_filled(screen, 0, argb(ABOUT_VEIL));
            let field = Rect::from_min_size(pos2(screen.center().x - 150.0, screen.top() + 95.0), vec2(300.0, 300.0));
            ui.painter().rect_filled(field, 67.0, argb(ABOUT_FIELD));
            if let Some(t) = &self.mark {
                // the mark drawn 450 across, the field showing its middle 300
                let uv = Rect::from_min_max(pos2(75.0 / 450.0, 75.0 / 450.0), pos2(375.0 / 450.0, 375.0 / 450.0));
                ui.painter().add(egui::epaint::RectShape::filled(field, 67, Color32::WHITE).with_texture(t.id(), uv));
            }
            let name = text(
                ui.painter(),
                pos2(field.center().x, field.bottom() + 12.0),
                Align2::CENTER_TOP,
                tr("ProCraft"),
                64.0,
                Weight::Bold,
                Color32::WHITE,
            );
            let version = concat!("Version ", env!("PROCRAFT_VERSION"));
            text(
                ui.painter(),
                pos2(field.center().x, name.bottom() + 14.0),
                Align2::CENTER_TOP,
                version,
                13.0,
                Weight::Regular,
                argb(ABOUT_INK),
            );
            let at = pos2(field.center().x - ABOUT_BUTTON.0 / 2.0, field.top() + ABOUT_BUTTON_DOWN);
            let recovery = Rect::from_min_size(at, vec2(ABOUT_BUTTON.0, ABOUT_BUTTON.1));
            ui.painter().rect_filled(recovery, 8.0, argb(ABOUT_BUTTON_FILL));
            let ink = argb(ABOUT_BUTTON_INK);
            text(
                ui.painter(),
                recovery.center(),
                Align2::CENTER_CENTER,
                tr("Start Gallery Recovery"),
                15.0,
                Weight::Regular,
                ink,
            );
            // nothing is looked through while a file is still being written
            let tapped = ui.interact(recovery, ui.scope_id().with("about recovery"), Sense::click()).clicked();
            if tapped && !crate::files::still_writing() {
                self.store.recover_lost_artworks();
                self.refresh();
                close = true;
            }
            let button = Rect::from_min_size(pos2(screen.right() - 31.5 - 22.5, screen.top() + 31.0), vec2(22.5, 22.5));
            ui.painter().circle_filled(button.center(), 11.25, argb(ABOUT_CLOSE));
            let (c, d) = (button.center(), 4.0);
            let stroke = Stroke::new(1.8, argb(ABOUT_CLOSE_INK));
            ui.painter().line_segment([c - vec2(d, d), c + vec2(d, d)], stroke);
            ui.painter().line_segment([c + vec2(d, -d), c + vec2(-d, d)], stroke);
            close |= ui.interact(button.expand(10.0), ui.scope_id().with("about close"), Sense::click()).clicked();
        });
        if close {
            self.about = false;
        }
    }

    /// The picked artworks one at a time over the whole window, on black: a drag across goes to
    /// the next or the last, a tap shows (or hides) the close button and the arrows.
    /// Two fingers spread on an artwork (a touch screen's): its picture follows them out of its
    /// place as the gallery darkens; let go, it settles fitted over black and opens in Preview
    /// among the gallery's artworks or, spread too little, goes back into its place (as the
    /// tablet's).
    fn spread(&mut self, ctx: &egui::Context, screen: Rect) {
        let touch = ctx.input(|i| i.multi_touch());
        if self.spreading.is_none() {
            let Some(t) = touch.filter(|t| t.num_touches == 2) else { return };
            if self.selecting || self.preview.is_some() || self.lifted.is_some() {
                return;
            }
            let found = self.entries.iter().find_map(|e| match e {
                GalleryEntry::Artwork { artwork } => {
                    self.pictures.get(&artwork.dir).filter(|r| r.contains(t.start_pos)).map(|r| (artwork.clone(), *r))
                }
                _ => None,
            });
            let Some((artwork, from)) = found else { return };
            self.spreading = Some(Spread { artwork, from, scale: 1.0, moved: Vec2::ZERO, let_go: None });
        }
        let Some(s) = self.spreading.as_mut() else { return };
        match (touch, s.let_go) {
            (Some(t), None) => {
                s.scale = (s.scale * t.zoom_delta).max(SPREAD_LEAST);
                s.moved += t.translation_delta;
            }
            (None, None) => s.let_go = Some((Instant::now(), s.following(), s.scale >= SPREAD_OPEN)),
            _ => {}
        }
        // fitted to the screen, as Preview shows it
        let fitted = Self::fitted(screen, &s.artwork);
        let full = fitted.translate(vec2(0.0, screen.center().y - fitted.center().y));
        let (rect, settled) = match s.let_go {
            None => (s.following(), None),
            Some((since, held, opens)) => {
                let t = (since.elapsed().as_secs_f32() / SPREAD_SETTLE_S).min(1.0);
                let e = crate::look::cubic_bezier(0.0, 0.0, 0.58, 1.0, t);
                let to = if opens { full } else { s.from };
                (Rect::from_min_max(held.min.lerp(to.min, e), held.max.lerp(to.max, e)), (t >= 1.0).then_some(opens))
            }
        };
        let from = s.from;
        let artwork = s.artwork.clone();
        // how near the whole screen it is: the gallery darkens as far
        let near = ((rect.width() - from.width()) / (full.width() - from.width()).max(1.0)).clamp(0.0, 1.0);
        let texture = self.texture(&artwork);
        egui::Area::new(Id::unique("gallery spread")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            ui.painter().rect_filled(screen, 0, Color32::BLACK.gamma_multiply(near));
            if let Some(t) = texture {
                egui::Image::new(egui::load::SizedTexture::new(t, rect.size()))
                    .corner_radius(8.0 * (1.0 - near))
                    .paint_at(ui, rect);
            }
        });
        ctx.request_repaint();
        if let Some(opens) = settled {
            self.spreading = None;
            if opens {
                let all: Vec<GalleryArtwork> = self
                    .entries
                    .iter()
                    .filter_map(|e| match e {
                        GalleryEntry::Artwork { artwork } => Some(artwork.clone()),
                        _ => None,
                    })
                    .collect();
                let index = all.iter().position(|a| a.dir == artwork.dir).unwrap_or(0);
                self.preview = Some((all, index, false, 0.0));
            }
        }
    }

    fn preview(&mut self, ctx: &egui::Context, look: &mut Look, screen: Rect) {
        let Some((list, index, controls, moved)) = self.preview.take() else { return };
        let Some(a) = list.get(index).cloned() else { return };
        let (mut index, mut controls, mut moved, mut closed) = (index, controls, moved, false);
        egui::Area::new(Id::unique("preview")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            let response = ui.allocate_rect(screen, Sense::click_and_drag());
            ui.painter().rect_filled(screen, 0, Color32::BLACK);
            self.play(ctx, &a);
            let frame = self.played.as_ref().and_then(Played::frame);
            let sharp = self.sharp(ctx, &a, screen);
            if let Some(t) = frame.or(sharp).or_else(|| self.texture(&a)) {
                let picture = Self::fitted(screen, &a);
                let picture = picture.translate(vec2(0.0, screen.center().y - picture.center().y));
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                ui.painter().image(t, picture, uv, Color32::WHITE);
            }
            if response.drag_started() {
                moved = 0.0;
            }
            moved += response.drag_delta().x;
            if response.drag_stopped() {
                if moved < -60.0 && index + 1 < list.len() {
                    index += 1;
                } else if moved > 60.0 && index > 0 {
                    index -= 1;
                }
            } else if response.clicked() {
                controls = !controls;
            }
            if controls {
                // a light disc with a black cross, 41 in from the top right
                let close = Rect::from_center_size(pos2(screen.right() - 41.0, screen.top() + 22.0), vec2(44.0, 44.0));
                ui.painter().circle_filled(close.center(), 23.5 / 2.0, argb(PREVIEW_CLOSE));
                look.icon(ui, &icons::CROSS, close.center(), 15.0, Color32::BLACK);
                closed = ui.interact(close, ui.scope_id().with("preview close"), Sense::click()).clicked();
                for (left, step) in [(true, -1i64), (false, 1)] {
                    let x = if left { screen.left() + 18.0 + 22.0 } else { screen.right() - 18.0 - 22.0 };
                    let button = Rect::from_center_size(pos2(x, screen.center().y), vec2(44.0, 60.0));
                    let (w, h) = (13.5, 23.5);
                    let (tip, back) = if left { (x - w / 2.0, x + w / 2.0) } else { (x + w / 2.0, x - w / 2.0) };
                    let y = screen.center().y;
                    let stroke = Stroke::new(4.0, argb(PREVIEW_ARROW));
                    ui.painter().line_segment([pos2(back, y - h / 2.0), pos2(tip, y)], stroke);
                    ui.painter().line_segment([pos2(tip, y), pos2(back, y + h / 2.0)], stroke);
                    if ui.interact(button, ui.scope_id().with(("preview arrow", left)), Sense::click()).clicked() {
                        index = (index as i64 + step).clamp(0, list.len() as i64 - 1) as usize;
                    }
                }
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                closed = true;
            }
        });
        if closed {
            self.played = None;
            self.sharp = None;
        } else {
            self.preview = Some((list, index, controls, moved));
        }
    }

    /// Preview's artwork `a` drawn whole for `screen` (points) at a pixel of its own a screen
    /// pixel, where that shows more than its thumbnail: made on a thread of its own the first
    /// time (one at a time; again only for a larger window), the thumbnail shown till then.
    fn sharp(&mut self, ctx: &egui::Context, a: &GalleryArtwork, screen: Rect) -> Option<egui::TextureId> {
        let ppp = ctx.pixels_per_point();
        let (bw, bh) = ((screen.width() * ppp).round() as u32, (screen.height() * ppp).round() as u32);
        let (w, h) = if a.turns % 2 == 1 { (a.height, a.width) } else { (a.width, a.height) };
        let side = procraft_core::preview_side(w, h, bw, bh);
        if side <= THUMBNAIL_SIDE {
            return None;
        }
        let again = self
            .sharp
            .as_ref()
            .is_none_or(|s| s.dir != a.dir || s.modified_ms != a.modified_ms || (s.read.is_none() && side > s.side));
        if again {
            self.sharp = Some(Sharp::start(a, side, Arc::clone(&self.in_hand)));
        }
        self.sharp.as_mut()?.texture(ctx)
    }

    /// Preview's artwork `a`, if it is animated: its frames read on a thread, then played as its
    /// settings say (its thumbnail shows until then).
    fn play(&mut self, ctx: &egui::Context, a: &GalleryArtwork) {
        if self.played.as_ref().is_none_or(|p| p.dir != a.dir) {
            let side = self.screen_px.0.max(self.screen_px.1);
            self.played = Some(Played::start(a.dir.clone(), side, Arc::clone(&self.in_hand)));
        }
        if let Some(p) = self.played.as_mut() {
            p.go_on(ctx);
        }
    }

    /// The app's name (in a stack, the way back and its name), then Select, Import and Photo in a
    /// capsule, and +; in a narrow window some or all of them under More, the title shrunk to fit.
    fn header(&mut self, ui: &Ui, look: &mut Look, screen: Rect) -> Option<Asked> {
        if self.selecting {
            self.select_header(ui, look, screen);
            return None;
        }
        let fit = self.header_fit(ui, screen);
        let painter = ui.painter();
        let top = screen.top();
        if let Some((_, name)) = self.stack.clone() {
            let row = Rect::from_min_size(pos2(screen.left() + 20.0, top + 12.0), vec2(40.0, 41.0));
            self.back = row.union(row.translate(vec2(300.0, 0.0)));
            let response = ui.interact(self.back, ui.scope_id().with("back"), Sense::click());
            // blue while touched, or while something dragged is over it, to take it out
            let over =
                self.lifted.is_some() && ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| self.back.contains(p));
            let lit = response.is_pointer_button_down_on() || over;
            let ink = if lit { argb(crate::look::pc::ACCENT) } else { argb(TITLE) };
            look.icon(ui, &icons::CHEVRON_LEFT, row.center(), 28.0, ink);
            title_text(ui, pos2(row.right(), row.center().y), Align2::LEFT_CENTER, &name, ink, &fit);
            if response.clicked() {
                self.leave_stack();
            }
        } else {
            // a stack just left: its name fades out as the gallery's fades in
            let ease = |t: f32| crate::look::cubic_bezier(0.42, 0.0, 0.58, 1.0, t);
            let left = self.leaving_stack.as_ref().map(|l| (l.name.clone(), l.since.elapsed().as_secs_f32()));
            let title_in = left.as_ref().map_or(1.0, |(_, t)| ease(t / TITLE_IN_S));
            if let Some((name, t)) = &left
                && *t < NAME_OUT_S
            {
                let ink = argb(TITLE).gamma_multiply(1.0 - ease(t / NAME_OUT_S));
                let row = Rect::from_min_size(pos2(screen.left() + 20.0, top + 12.0), vec2(40.0, 41.0));
                look.icon(ui, &icons::CHEVRON_LEFT, row.center(), 28.0, ink);
                text(painter, pos2(row.right(), row.center().y), Align2::LEFT_CENTER, name, 36.0, Weight::Bold, ink);
            }
            let name = title_text(
                ui,
                pos2(screen.left() + 32.0, top + 11.0),
                Align2::LEFT_TOP,
                tr("ProCraft"),
                argb(TITLE).gamma_multiply(title_in),
                &fit,
            );
            // the app's name tapped: what it is and its version
            if ui.interact(name, ui.scope_id().with("about"), Sense::click()).clicked() {
                self.about = true;
            }
        }
        let plus = Rect::from_min_size(pos2(screen.right() - 20.0 - 44.0, top + 10.0), vec2(44.0, 45.0));
        let capsule =
            Rect::from_min_size(pos2(screen.left() + fit.capsule_left, top + 10.0), vec2(fit.capsule_width, 45.0));
        painter.rect_filled(capsule, 22.5, argb(CAPSULE));
        painter.rect_stroke(capsule, 22.5, Stroke::new(1.0, argb(CAPSULE_EDGE)), egui::StrokeKind::Inside);
        let mut x = capsule.left();
        let mut asked = None;
        let alone = fit.buttons.len() == 1;
        for b in &fit.buttons {
            let button = Rect::from_min_size(pos2(x, capsule.top()), vec2(b.width, 45.0));
            Self::capsule_label(ui, look, button, &b.label, alone, argb(TEXT));
            if b.action == GalleryAction::More {
                self.more_button = button;
            }
            if ui.interact(button, ui.scope_id().with(b.label.as_str()), Sense::click()).clicked() {
                asked = match b.action {
                    GalleryAction::Import => Some(Asked::Import(self.folder())),
                    GalleryAction::Photo => Some(Asked::Photo(self.folder())),
                    GalleryAction::More => {
                        self.more_open = !self.more_open;
                        None
                    }
                    _ => {
                        self.selecting = true;
                        self.new_open = false;
                        None
                    }
                };
            }
            x += b.width;
        }
        let painter = ui.painter();
        let disc = Rect::from_center_size(plus.center(), vec2(42.0, 42.0));
        painter.rect_filled(disc, 21.0, argb(CAPSULE));
        painter.rect_stroke(disc, 21.0, Stroke::new(1.0, argb(CAPSULE_EDGE)), egui::StrokeKind::Inside);
        look.icon(ui, &icons::ADD, plus.center(), 40.0, argb(TEXT));
        if ui.interact(plus, ui.scope_id().with("new canvas"), Sense::click()).clicked() {
            self.new_open = !self.new_open;
        }
        asked
    }

    /// The artworks and stacks, three across (four on a wide window, fewer and bigger on a narrow
    /// one), scrolling.
    fn grid(&mut self, ui: &mut Ui, rect: Rect) -> Option<Asked> {
        self.keys(ui, rect);
        let columns = self.columns_in(rect);
        let pitch = rect.width() / columns as f32;
        let rows = self.entries.len().div_ceil(columns);
        // another size: what was at the top stays there
        let (columns_were, pitch_was, scroll_was) = self.laid;
        let mut scroll_to = (columns_were != columns && self.band.is_none()).then(|| {
            let first = (scroll_was / pitch_was.max(1.0)).round() as usize * columns_were;
            (first / columns) as f32 * pitch
        });
        if let Some(to) = self.band_moved(ui, rect) {
            let foot = (rows as f32 * pitch + 24.0 - rect.height()).max(0.0);
            scroll_to = Some(to.min(foot));
        }
        let covered = self.band_picks(columns, pitch);
        let modifiers = ui.input(|i| i.modifiers);
        let keyed = modifiers.command || modifiers.shift;
        let mut began = None;
        let mut asked = None;
        let mut into_stack = false;
        let entries = self.entries.clone();
        // the cells laid out this frame, for where a drag would land
        let mut cells: Vec<(usize, Rect)> = Vec::new();
        let mut drawn = Vec::new();
        let mut over: Option<GalleryArtwork> = None;
        // a stack opening: its artworks fly out of its cell to their places
        let opening = self.opening_stack.and_then(|(from, since)| {
            let t = since.elapsed().as_secs_f32() / STACK_OPEN_S;
            (t < 1.0).then(|| (from, crate::look::spring(STACK_OPEN_S, 0.8, 0.0, t)))
        });
        if opening.is_some() {
            ui.ctx().request_repaint();
        } else {
            self.opening_stack = None;
        }
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            // (selecting, a drag picks: the wheel scrolls, and the drag itself at the edges)
            let picks = self.selecting || keyed || self.band.is_some();
            let mut grid = ScrollArea::vertical()
                .id_salt("gallery grid")
                .scroll_child_drags(self.lifted.is_none() && self.spreading.is_none() && !picks);
            if let Some(to) = scroll_to {
                grid = grid.vertical_scroll_offset(to);
            }
            grid.show(ui, |ui| {
                let (all, _) = ui.allocate_exact_size(vec2(rect.width(), rows as f32 * pitch + 24.0), Sense::hover());
                self.laid = (columns, pitch, rect.top() - all.top());
                for (i, entry) in entries.iter().enumerate() {
                    let (row, column) = (i / columns, i % columns);
                    let cell = Rect::from_min_size(
                        all.min + vec2(column as f32 * pitch, row as f32 * pitch),
                        vec2(pitch, pitch),
                    );
                    if !ui.is_rect_visible(cell) {
                        continue;
                    }
                    let cell = match opening {
                        Some((from, e)) => cell.translate((from.min - cell.min) * (1.0 - e)),
                        None => cell,
                    };
                    drawn.push((entry.clone(), cell));
                    if let GalleryEntry::Stack { dir, .. } = entry {
                        self.stack_cells.insert(dir.clone(), cell);
                    }
                    let response = ui.interact(cell, ui.scope_id().with(("gallery cell", i)), Sense::click_and_drag());
                    cells.push((i, cell));
                    if picks && response.drag_started() && self.lifted.is_none() && self.spreading.is_none() {
                        let from = ui.input(|i| i.pointer.press_origin());
                        began = from.map(|p| p - all.min);
                    }
                    // held still, it lifts; a lift let go where it was is no tap
                    // (what a search finds is in no order of its own to be moved in)
                    if self.lifted.is_none()
                        && self.spreading.is_none()
                        && !picks
                        && !self.searching()
                        && response.is_pointer_button_down_on()
                        && !response.dragged()
                    {
                        let held = ui.input(|inp| inp.pointer.press_start_time().map_or(0.0, |t| inp.time - t));
                        if held >= HOLD_S {
                            let at = response.interact_pointer_pos().unwrap_or_else(|| cell.center());
                            self.lifted = Some((entry_dir(entry).to_owned(), at));
                            self.lifted_entry = Some(entry.clone());
                            self.rest = DragRest::default();
                            self.swiped = None;
                        } else {
                            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(HOLD_S - held));
                        }
                    }
                    let mut tapped = response.clicked() && self.lifted.is_none();
                    // selecting, or with Ctrl or Shift held, a tap picks
                    if tapped && picks {
                        self.pick_tapped(entry_dir(entry), modifiers);
                        tapped = false;
                    }
                    // its picture shrinks under a press and grows as it lifts
                    let dir = entry_dir(entry);
                    let pressed = ui.input(|inp| inp.pointer.press_start_time().map_or(0.0, |t| inp.time - t));
                    let down = response.is_pointer_button_down_on() && !response.dragged();
                    let size = if self.lifted.as_ref().is_some_and(|(d, _)| d == dir) {
                        LIFTED
                    } else if down && pressed >= PRESS_DELAY_S {
                        PRESSED
                    } else {
                        if down {
                            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(PRESS_DELAY_S - pressed));
                        }
                        DROPPED
                    };
                    let scale = self.lift(ui.ctx(), dir, size);
                    match entry {
                        GalleryEntry::Artwork { artwork } => {
                            if response.hovered() && !self.selecting && self.swiped.is_none() {
                                over = Some(artwork.clone());
                            }
                            self.artwork_cell(ui, cell, artwork, scale);
                            // under its thumbnail (on its name and size), a tap renames it
                            let below = Self::thumb_box(cell).bottom() + 8.0;
                            let on_name = response.interact_pointer_pos().is_some_and(|p| p.y > below);
                            // dragged across, its actions show (left) or go (right)
                            if response.drag_started() {
                                self.dragged = egui::Vec2::ZERO;
                            }
                            self.dragged += response.drag_delta();
                            if response.drag_stopped()
                                && !picks
                                && self.lifted.is_none()
                                && self.dragged.x.abs() > self.dragged.y.abs()
                            {
                                self.swiped = (self.dragged.x < 0.0).then(|| artwork.dir.clone());
                            }
                            // swiped open, it fades back and its actions grow in over it
                            let swiped = self.swiped.as_ref() == Some(&artwork.dir);
                            let id = ui.scope_id().with(("swipe open", &artwork.dir));
                            let open = ui.ctx().animate_bool_with_time_and_easing(id, swiped, SWIPE_S, swipe_ease);
                            if open > 0.0 {
                                self.swipe_actions(ui, cell, &Swiped::artwork(artwork), open, swiped);
                            }
                            // a tap puts away actions showing
                            if tapped && self.swiped.is_some() {
                                self.swiped = None;
                            } else if tapped && on_name && !self.selecting {
                                self.renaming = Some((artwork.clone(), artwork.name.clone(), false));
                                self.renaming_stack = None;
                            } else if tapped {
                                asked = Some(Asked::Open(artwork.dir.clone()));
                            }
                            // right-clicked (a mouse's own way, beside what the gallery does), the
                            // version the save before kept is offered back, if one is
                            if response.secondary_clicked() && !self.selecting && self.lifted.is_none() {
                                self.offer_restore(artwork);
                            }
                        }
                        GalleryEntry::Stack { dir, name, artworks } => {
                            self.stack_cell(ui, cell, dir, name, artworks);
                            // on its name, a tap renames it, as an artwork's does
                            let below = Self::thumb_box(cell).bottom() + 8.0;
                            let on_name = response.interact_pointer_pos().is_some_and(|p| p.y > below);
                            // dragged across, its actions show (left) or go (right), as an artwork's
                            if response.drag_started() {
                                self.dragged = egui::Vec2::ZERO;
                            }
                            self.dragged += response.drag_delta();
                            if response.drag_stopped()
                                && !picks
                                && self.lifted.is_none()
                                && self.dragged.x.abs() > self.dragged.y.abs()
                            {
                                self.swiped = (self.dragged.x < 0.0).then(|| dir.clone());
                            }
                            let swiped = self.swiped.as_ref() == Some(dir);
                            let id = ui.scope_id().with(("swipe open", dir));
                            let open = ui.ctx().animate_bool_with_time_and_easing(id, swiped, SWIPE_S, swipe_ease);
                            if open > 0.0 {
                                let on = Swiped::stack(dir, name, artworks);
                                self.swipe_actions(ui, cell, &on, open, swiped);
                            }
                            if tapped && self.swiped.is_some() {
                                self.swiped = None;
                            } else if tapped
                                && on_name
                                && !self.selecting
                                && let Some(top) = artworks.first()
                            {
                                let shown = GalleryArtwork { name: name.clone(), ..top.clone() };
                                self.renaming = Some((shown, name.clone(), false));
                                self.renaming_stack = Some(dir.clone());
                            } else if tapped {
                                self.stack = Some((dir.clone(), name.clone()));
                                self.opening_stack = Some((cell, Instant::now()));
                                self.query.clear();
                                into_stack = true;
                            }
                        }
                    }
                }
            });
        });
        self.dates.follow(ui.ctx(), rect, over.as_ref().filter(|_| self.lifted.is_none() && self.spreading.is_none()));
        if let Some(from) = began {
            self.selecting = true;
            self.swiped = None;
            self.band = Some(Band { from, to: from, before: self.picked.clone() });
            ui.ctx().request_repaint();
        }
        if let Some(over) = covered {
            let shown = over.translate(vec2(rect.left(), rect.top() - self.laid.2));
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(shown, 4.0, argb(PICKED).gamma_multiply(0.18));
            painter.rect_stroke(shown, 4.0, Stroke::new(1.0, argb(PICKED)), egui::StrokeKind::Inside);
        }
        self.drag(ui, &entries, &cells);
        self.drawn_cells = drawn;
        if into_stack {
            self.refresh();
        }
        asked
    }

    /// A stack just left: its artworks flying back into its cell, over the gallery coming back.
    fn stack_flights(&mut self, ctx: &egui::Context, _look: &mut Look) {
        let Some(leaving) = self.leaving_stack.take() else { return };
        let t = leaving.since.elapsed().as_secs_f32() / STACK_LEAVE_S;
        if t >= 1.0 {
            return;
        }
        ctx.request_repaint();
        let e = crate::look::spring(STACK_LEAVE_S, 0.8, 0.0, t);
        let to = self.stack_cells.get(&leaving.dir).copied();
        let screen = ctx.content_rect();
        egui::Area::new(Id::unique("stack left"))
            .fixed_pos(screen.min)
            .order(Order::Foreground)
            .interactable(false)
            .fade_in(false)
            .show(ctx, |ui| {
                for (entry, cell) in &leaving.cells {
                    // to the stack's cell, its top left there (where it isn't known, they just go)
                    let at = match to {
                        Some(to) => cell.translate((to.min - cell.min) * e),
                        None => *cell,
                    };
                    let mut faded = ui.new_child(UiBuilder::new().max_rect(screen));
                    if to.is_none() {
                        faded.multiply_opacity(1.0 - e.clamp(0.0, 1.0));
                    }
                    match entry {
                        GalleryEntry::Artwork { artwork } => _ = self.artwork_cell(&faded, at, artwork, 1.0),
                        GalleryEntry::Stack { dir, name, artworks } => self.stack_cell(&faded, at, dir, name, artworks),
                    }
                }
            });
        self.leaving_stack = Some(leaving);
    }

    /// Where a point over the grid would put what is dragged: onto another's picture (an
    /// artwork's thumbnail as it sits in its box, or a stack's box), when it may be stacked; anywhere
    /// else the slot between cells it is nearest, before a cell's middle or after it.
    fn drop_at(
        entries: &[GalleryEntry],
        cells: &[(usize, Rect)],
        dragged: &str,
        p: Pos2,
        stacking: bool,
    ) -> Option<(Option<String>, usize)> {
        for &(i, cell) in cells {
            if !cell.contains(p) {
                continue;
            }
            let e = entries.get(i)?;
            let frame = Self::thumb_box(cell);
            let picture = match e {
                GalleryEntry::Artwork { artwork } => Self::fitted(frame, artwork),
                GalleryEntry::Stack { .. } => frame,
            };
            if stacking && entry_dir(e) != dragged && picture.contains(p) {
                return Some((Some(entry_dir(e).to_owned()), i));
            }
            return Some((None, if p.x < cell.center().x { i } else { i + 1 }));
        }
        // past the last cell: last
        let &(last, cell) = cells.last()?;
        let past = p.y >= cell.bottom() || (p.y >= cell.top() && p.x >= cell.right());
        (last + 1 == entries.len() && past).then_some((None, entries.len()))
    }

    /// Back from the stack open to the gallery, its artworks flying back into its cell.
    fn leave_stack(&mut self) {
        if let Some((dir, name)) = self.stack.take() {
            let cells = std::mem::take(&mut self.drawn_cells);
            self.leaving_stack = Some(LeavingStack { dir, name, cells, since: Instant::now() });
        }
        self.query.clear();
        self.refresh();
    }

    /// A lifted artwork (or stack) follows the pointer, its cell faint behind; let go, it goes where
    /// it was let go: onto another to stack with it, between cells to move there, or (in a stack)
    /// on the way back, out to the gallery's front. Resting a moment on a stack opens it, and on
    /// the way back opens the gallery, the drag going on: so an artwork is put in a stack, or
    /// taken out of one to wherever in the gallery it is let go.
    fn drag(&mut self, ui: &Ui, entries: &[GalleryEntry], cells: &[(usize, Rect)]) {
        let Some((dir, from)) = self.lifted.clone() else { return };
        // shown here, or carried in from where it was lifted (into a stack, or out of one)
        let here = entries.iter().position(|e| entry_dir(e) == dir);
        let Some(entry) = here.and_then(|i| entries.get(i).cloned()).or_else(|| self.lifted_entry.clone()) else {
            self.lifted = None;
            return;
        };
        let (pointer, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        // an artwork taken past the window's edge leaves it, as a file for wherever it is let go
        // (the pointer outside, or gone as the window lost it)
        if let GalleryEntry::Artwork { artwork } = &entry
            && down
            && cfg!(windows)
            && pointer.is_none_or(|p| !ui.ctx().content_rect().contains(p))
        {
            self.dragged_out = Some(artwork.clone());
            self.lifted = None;
            return;
        }
        let stacking = self.stack.is_none() && matches!(entry, GalleryEntry::Artwork { .. });
        let target = pointer.and_then(|p| Self::drop_at(entries, cells, &dir, p, stacking));
        let back = self.stack.is_some() && pointer.is_some_and(|p| self.back.contains(p));
        // what it rests on that opens: the way back, or a stack it would be put in
        let rests_on = if back {
            Some(String::new())
        } else {
            match &target {
                Some((Some(onto), _))
                    if entries.iter().any(|e| matches!(e, GalleryEntry::Stack { dir, .. } if dir == onto)) =>
                {
                    Some(onto.clone())
                }
                _ => None,
            }
        };
        let now_ms = (ui.input(|i| i.time) * 1000.0) as i64;
        if down && self.rest.over(rests_on.as_deref(), now_ms) {
            match rests_on.as_deref() {
                Some("") => self.leave_stack(),
                Some(stack) => {
                    let opened = cells.iter().find_map(|&(i, cell)| match entries.get(i) {
                        Some(GalleryEntry::Stack { dir, name, .. }) if dir == stack => {
                            Some((dir.clone(), name.clone(), cell))
                        }
                        _ => None,
                    });
                    if let Some((dir, name, cell)) = opened {
                        self.stack = Some((dir, name));
                        self.opening_stack = Some((cell, Instant::now()));
                        self.refresh();
                    }
                }
                None => {}
            }
        } else if down && let Some(wait) = self.rest.waiting(now_ms) {
            ui.ctx().request_repaint_after(Duration::from_millis(wait as u64));
        }
        for &(i, cell) in cells {
            if entries.get(i).is_some_and(|e| entry_dir(e) == dir) {
                ui.painter().rect_filled(cell, 0, argb(BACKGROUND).gamma_multiply(DRAGGED_FADE));
            }
            if let Some((Some(onto), _)) = &target
                && entries.get(i).is_some_and(|e| entry_dir(e) == onto)
            {
                let frame = Self::thumb_box(cell);
                let picture = match entries.get(i) {
                    Some(GalleryEntry::Artwork { artwork }) => Self::fitted(frame, artwork),
                    _ => frame,
                };
                ui.painter().rect_filled(picture, 8, argb(DROP_WASH));
            }
        }
        // the picture under the pointer, held where it was taken
        let shown = match &entry {
            GalleryEntry::Artwork { artwork } => Some(artwork.clone()),
            GalleryEntry::Stack { artworks, .. } => artworks.first().cloned(),
        };
        // where its picture sits in its cell (as it last did, the cell gone with the gallery changing)
        if let (Some(a), Some(&(_, cell))) =
            (&shown, cells.iter().find(|(i, _)| entries.get(*i).is_some_and(|e| entry_dir(e) == dir)))
        {
            self.lifted_picture = Self::fitted(Self::thumb_box(cell), a);
        }
        if let (Some(a), Some(p)) = (shown, pointer)
            && self.lifted_picture.is_positive()
        {
            // grown as it lifts, about where it is held
            let k = self.lifts.get(&dir).map_or(LIFTED.0, Lift::now);
            let picture = self.lifted_picture.translate(p - from);
            let picture = Rect::from_min_max(p + (picture.min - p) * k, p + (picture.max - p) * k);
            let texture = self.texture(&a);
            let painter = ui.ctx().layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique("lifted artwork")));
            let shadow =
                egui::epaint::Shadow { offset: [0, 4], blur: 24, spread: 0, color: Color32::from_black_alpha(0x80) };
            painter.add(shadow.as_shape(picture, 8));
            painter.rect_filled(picture, 8, Color32::WHITE);
            if let Some(t) = texture {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                painter.add(egui::epaint::RectShape::filled(picture, 8, Color32::WHITE).with_texture(t, uv));
            }
        }
        if down {
            ui.ctx().request_repaint();
            return;
        }
        self.lifted = None;
        self.lifted_entry = None;
        self.rest = DragRest::default();
        // (put elsewhere in the same folder, its folder stays as it is)
        let moves = back || matches!((&target, here), (Some((Some(_), _)), _) | (Some((None, _)), None));
        let mut moved = vec![dir.clone()];
        // (an artwork let go onto another goes with it into a new stack: that one's folder moves too)
        if !back
            && let Some((Some(onto), _)) = &target
            && entries.iter().any(|e| matches!(e, GalleryEntry::Artwork { artwork } if artwork.dir == *onto))
        {
            moved.push(onto.clone());
        }
        let all = moved.len();
        if moves && self.not_open_elsewhere(moved, tr("ProCraft")).len() < all {
            return;
        }
        if back {
            self.store.move_entry(dir, 0, Some(self.store.root()));
        } else {
            match (target, here) {
                (Some((Some(onto), _)), _) => self.store.put_onto(dir, onto),
                (Some((None, slot)), Some(at)) => {
                    let to = if slot > at { slot - 1 } else { slot };
                    if to != at {
                        self.store.move_entry(dir, to as i64, None);
                    }
                }
                // carried into a stack, or out of one into the gallery: there, at that place
                (Some((None, slot)), None) => {
                    let into = self.folder().unwrap_or_else(|| self.store.root());
                    self.store.move_entry(dir, slot as i64, Some(into));
                }
                (None, _) => {}
            }
        }
        self.refresh();
    }

    /// Asks whether to put back the version of `artwork` kept before (see [`restore_said`]), if
    /// one is kept.
    fn offer_restore(&mut self, artwork: &GalleryArtwork) {
        let Some(at) = self.store.previous_version_at(artwork.dir.clone()) else { return };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let (title, message) = restore_said(&artwork.name, u64::try_from(now).unwrap_or(u64::MAX).saturating_sub(at));
        self.swiped = None;
        self.restoring = Some(artwork.dir.clone());
        self.restore_alert.ask(crate::alert::Asking {
            title,
            message,
            action: procraft_core::tr("Restore").to_owned(),
            icon: None,
            destructive: false,
            extra: None,
            first: None,
            alone: false,
        });
    }

    /// A swiped artwork's (or stack's) actions: Share, Duplicate and Delete as pills across the
    /// middle of its thumbnail's box, the cell faded back under them, `open` of the way in (they
    /// grow from a fifth of their size about their right end, fading in, as the cell fades back);
    /// tappable once `shown`. A stack's act on all its artworks.
    fn swipe_actions(&mut self, ui: &Ui, cell: Rect, on: &Swiped, open: f32, shown: bool) {
        let alpha = open.clamp(0.0, 1.0);
        ui.painter().rect_filled(cell, 0, argb(BACKGROUND).gamma_multiply(SWIPED_FADE * alpha));
        let frame = Self::thumb_box(cell);
        let width = SWIPE_PILL.0 * 3.0 + 6.0;
        let (k, origin) = (0.2 + 0.8 * open, pos2(cell.center().x + width / 2.0, frame.center().y));
        let grown = |r: Rect| Rect::from_min_max(origin + (r.min - origin) * k, origin + (r.max - origin) * k);
        let mut x = cell.center().x - width / 2.0;
        for (label, delete) in [(message!("Share"), false), (message!("Duplicate"), false), (message!("Delete"), true)]
        {
            let pill =
                Rect::from_min_size(pos2(x, frame.center().y - SWIPE_PILL.1 / 2.0), vec2(SWIPE_PILL.0, SWIPE_PILL.1));
            x += SWIPE_PILL.0 + 3.0;
            let drawn = grown(pill);
            let fill = if delete { argb(SWIPE_DELETE_FILL) } else { argb(SWIPE_PILL_FILL) };
            ui.painter().rect_filled(drawn, 12.0 * k, fill.gamma_multiply(alpha));
            let ink = if delete { Color32::WHITE } else { argb(SWIPE_PILL_INK) };
            let words = (15.0 * k).max(1.0);
            text(
                ui.painter(),
                drawn.center(),
                Align2::CENTER_CENTER,
                tr(label),
                words,
                Weight::SemiBold,
                ink.gamma_multiply(alpha),
            );
            if !shown {
                continue;
            }
            if ui.interact(pill, ui.scope_id().with(("swiped", label)), Sense::click()).clicked() {
                match label {
                    "Duplicate" => {
                        self.swiped = None;
                        self.duplicate(vec![on.dir.clone()]);
                    }
                    "Delete" => {
                        self.swiped = None;
                        self.deleting = Some(on.dir.clone());
                        let title = trf("Delete \u{201c}{0}\u{201d}?", &[("0", &on.name)]);
                        // what goes with it, and where (the system's trash), as Select's Delete says
                        let message = self.pick_of(vec![on.dir.clone()]).delete_message;
                        self.alert.open(&title, &message, tr("Delete"), Some(&icons::TRASH));
                    }
                    _ => {
                        self.swiped = None;
                        self.sharing = Some((on.artworks.clone(), Some(pill), on.name.clone()));
                    }
                }
            }
        }
    }

    /// Share's formats: beside a swiped artwork's Share, pointing at it, on the side with more
    /// room (the other if that one is too narrow), kept 2 inside the window; or under Select's
    /// Share, centred on it, kept 4 inside. A tap on one shares in it, a tap off closes.
    fn formats(&mut self, ctx: &egui::Context, look: &mut Look, screen: Rect) -> Option<Asked> {
        let (list, from, group) = self.sharing.clone()?;
        let (width, n) = (FORMATS_WIDTH, SHARE_ROWS.len() as f32);
        // (the other package holds no model: greyed, as Share is with one open)
        let ids = list.iter().map(|a| a.dir.as_str()).collect::<Vec<_>>();
        if self.share_models.0 != ids {
            let any = list.iter().any(|a| procraft_core::holds_model(a.dir.clone()));
            self.share_models = (ids.into_iter().map(str::to_owned).collect(), any);
        }
        let models = self.share_models.1;
        let height = 55.0 + 40.0 * n + (n - 1.0) + 10.0;
        let (rect, arrow) = match from {
            Some(pill) => {
                let (rect, arrow_y, right) = formats_beside(pill, screen, vec2(width, height));
                (rect, Some((arrow_y, right)))
            }
            None => {
                let centre = self.share_button.center().x;
                let left =
                    crate::panel::within(centre - width / 2.0, screen.left() + 4.0, screen.right() - 4.0 - width);
                (Rect::from_min_size(pos2(left, screen.top() + 69.0), vec2(width, height)), None)
            }
        };
        let (mut chosen, mut close) = (None, false);
        egui::Area::new(Id::unique("share formats")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            close = ui.allocate_rect(screen, Sense::click()).clicked();
            ui.interact(rect, ui.scope_id().with("panel"), Sense::click_and_drag());
            let rect = match arrow {
                // its arrow on its left when it is right of the pill
                Some((arrow_y, right)) => panel::solid_side_frame(
                    ui,
                    look,
                    "share formats",
                    rect,
                    arrow_y,
                    right,
                    panel::POPOVER_CORNER,
                    POPOVER,
                ),
                None => {
                    let shadow = egui::epaint::Shadow {
                        offset: [0, 0],
                        blur: 51,
                        spread: 0,
                        color: argb(panel::POPOVER_SHADOW),
                    };
                    ui.painter().add(shadow.as_shape(rect, panel::POPOVER_CORNER));
                    ui.painter().rect_filled(rect, panel::POPOVER_CORNER, argb(POPOVER));
                    rect
                }
            };
            let ink = argb(PANEL_TITLE);
            text(
                ui.painter(),
                pos2(rect.left() + 22.0, rect.top() + 27.5),
                Align2::LEFT_CENTER,
                tr("Image Format"),
                24.0,
                Weight::Bold,
                ink,
            );
            let group = Rect::from_min_size(
                pos2(rect.left() + 10.0, rect.top() + 55.0),
                vec2(width - 20.0, 40.0 * n + n - 1.0),
            );
            ui.painter().rect_filled(group, 18.0, argb(ACTIONS_GROUP));
            for (i, format) in SHARE_ROWS.into_iter().enumerate() {
                let row =
                    Rect::from_min_size(pos2(group.left(), group.top() + 41.0 * i as f32), vec2(group.width(), 40.0));
                let off = models && matches!(format, ShareRow::Still(crate::files::Format::Package));
                if i > 0 {
                    let line = Rect::from_min_size(pos2(row.left(), row.top() - 1.0), vec2(row.width(), 1.0));
                    ui.painter().rect_filled(line, 0, argb(ACTIONS_SEPARATOR));
                }
                text(
                    ui.painter(),
                    pos2(row.left() + 16.0, row.center().y),
                    Align2::LEFT_CENTER,
                    format.name(),
                    17.0,
                    Weight::Regular,
                    if off { argb(ACTIONS_DISABLED) } else { ink },
                );
                if ui.interact(row, ui.scope_id().with(("format", i)), Sense::click()).clicked() && !off {
                    chosen = Some(format);
                }
            }
        });
        if close || chosen.is_some() {
            self.sharing = None;
        }
        match chosen? {
            // how well a PDF keeps its pictures, asked first
            ShareRow::Still(crate::files::Format::Pdf) => {
                self.pdf_for = Some((list, group));
                self.pdf_alert.ask(crate::alert::pdf_quality());
                None
            }
            ShareRow::Still(format) => Some(Asked::Share(list, format)),
            // an animation is made from the first of them
            ShareRow::Animated(format) => {
                let first = list.into_iter().next()?;
                self.end_selecting();
                Some(Asked::ShareAnimated(first, format))
            }
        }
    }

    /// The box a cell's thumbnail fits in: the cell's width less 40, its height less 95, 39 down.
    fn thumb_box(cell: Rect) -> Rect {
        // (shown small, less room is left round it)
        let k = ((cell.width() - 60.0) / 90.0).clamp(0.4, 1.0);
        // (and under it, its date too, where that shows)
        let dated = if cell.width() >= DATED_CELL { 13.0 } else { 0.0 };
        let (w, h) = (cell.width() - 40.0 * k, cell.height() - 43.0 - dated - 39.0 * k);
        Rect::from_min_size(pos2(cell.center().x - w / 2.0, cell.top() + 39.0 * k), vec2(w, h))
    }

    /// The artwork's picture as large as fits in `frame`, at its bottom middle.
    fn fitted(frame: Rect, a: &GalleryArtwork) -> Rect {
        let ratio = shown_ratio(a);
        let size = if ratio <= frame.width() / frame.height() {
            vec2(frame.height() * ratio, frame.height())
        } else {
            vec2(frame.width(), frame.width() / ratio)
        };
        Rect::from_min_size(pos2(frame.center().x - size.x / 2.0, frame.bottom() - size.y), size)
    }

    /// An artwork's thumbnail: read on the reader's thread the first time (and after it
    /// changes), the one before (or none) shown meanwhile.
    fn texture(&mut self, a: &GalleryArtwork) -> Option<egui::TextureId> {
        let fresh = self.thumbs.get(&a.dir).is_none_or(|(when, _)| *when != a.modified_ms);
        let asked = (a.dir.clone(), a.modified_ms);
        // (not while a delete waits for the artworks' files to be let go of)
        if fresh && !self.reading.contains(&asked) && !self.deletes.under_way() {
            let path = std::path::Path::new(&a.dir).join("thumbnail.png");
            let reader = self.reader.get_or_insert_with(ThumbnailReader::start);
            if reader.asks.send((asked.0.clone(), asked.1, path)).is_ok() {
                self.reading.insert(asked);
            }
        }
        self.thumbs.get(&a.dir).and_then(|(_, t)| t.as_ref().map(TextureHandle::id))
    }

    /// The artworks in `dirs` duplicated, each beside itself, on a thread of their own (one batch
    /// at a time, so each finds the order the last left); the copies show once made.
    fn duplicate(&mut self, dirs: Vec<String>) {
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let (store, (done, duplicating)) = (Arc::clone(&self.store), std::sync::mpsc::channel());
        std::thread::spawn(move || {
            let _one = ONE_AT_A_TIME.lock();
            for dir in dirs {
                store.duplicate(dir);
            }
            let _ = done.send(());
        });
        self.duplicating.push(duplicating);
    }

    /// Duplicates made since the last frame shown (the gallery read again); looked at again soon
    /// while more are being made.
    fn duplicated(&mut self, ctx: &egui::Context) {
        let before = self.duplicating.len();
        self.duplicating.retain(|d| matches!(d.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
        if self.duplicating.len() < before {
            self.refresh();
        }
        if !self.duplicating.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    /// Those of `dirs` that no other ProCraft has open (nor, of a stack, an artwork in it): that one
    /// goes on saving into the folder. If any is, that is said under `title`.
    fn not_open_elsewhere(&mut self, dirs: Vec<String>, title: &str) -> Vec<String> {
        let (open, free): (Vec<_>, Vec<_>) =
            dirs.into_iter().partition(|dir| crate::held_artwork::open_elsewhere(dir, &self.locks));
        if !open.is_empty() {
            let said = tr("It is open in another ProCraft window. Close it there first.");
            self.elsewhere_alert.tell(title, said, None);
        }
        free
    }

    /// Deletes the artworks and stacks in `dirs` into the system's trash, letting go of what the app
    /// has of them first: Preview, and the thumbnails still to be read (asked again as they show).
    fn delete(&mut self, dirs: Vec<String>) {
        let dirs = self.not_open_elsewhere(dirs, tr("Couldn't be deleted"));
        self.reader = None;
        self.reading.clear();
        if self.preview.is_none() {
            (self.played, self.sharp) = (None, None);
        }
        let doomed = dirs.into_iter().map(|dir| {
            let name = self.entries.iter().find(|e| entry_dir(e) == dir).map(|e| match e {
                GalleryEntry::Artwork { artwork } => artwork.name.clone(),
                GalleryEntry::Stack { name, .. } => name.clone(),
            });
            crate::trash::Doomed { dir, name: name.unwrap_or_default() }
        });
        let doomed = doomed.collect();
        self.deletes.start(doomed, Instant::now());
        self.refresh();
    }

    /// The deletes under way gone on with; what the trash won't take is asked about, all together,
    /// once no other question is up.
    fn deleted(&mut self, ctx: &egui::Context) {
        if self.deletes.under_way() {
            let held = !self.duplicating.is_empty()
                || self.bringing.as_ref().is_some_and(|b| !b.is_finished())
                || crate::files::still_writing()
                || Arc::strong_count(&self.in_hand) > 1;
            let refused = self.deletes.go_on(Instant::now(), held);
            if self.deletes.under_way() {
                ctx.request_repaint_after(Duration::from_millis(50));
            } else {
                self.refresh();
            }
            self.refused.extend(refused);
        }
        let asking = [&self.alert, &self.restore_alert, &self.pdf_alert, &self.refused_alert, &self.elsewhere_alert];
        if !self.refused.is_empty() && !asking.iter().any(|a| a.is_open()) {
            self.asked_for_good = std::mem::take(&mut self.refused);
            let (title, message) = crate::trash::for_good(&self.asked_for_good);
            self.refused_alert.open(&title, &message, tr("Delete"), Some(&icons::TRASH));
        }
    }

    /// The question about those the trash didn't take answered: those it named erased for good, or
    /// kept. One that couldn't be erased either (a file of it in use, or opened in another ProCraft
    /// meanwhile) is told.
    fn refused_answered(&mut self, answer: crate::alert::Answer) {
        let refused = std::mem::take(&mut self.asked_for_good);
        if answer != crate::alert::Answer::Action || refused.is_empty() {
            return;
        }
        let mut left = false;
        for d in refused {
            left |=
                crate::held_artwork::open_elsewhere(&d.dir, &self.locks) || !crate::trash::erase(&self.store, &d.dir);
        }
        self.refresh();
        if left {
            self.refused_alert.tell(
                tr("Couldn't be deleted"),
                tr("Some files are still in use. Try again in a moment."),
                None,
            );
        }
    }

    /// The thumbnails read since the last frame made textures; looked at again soon while more
    /// are coming.
    fn thumbnails_read(&mut self, ctx: &egui::Context) {
        let Some(reader) = &self.reader else { return };
        loop {
            match reader.read.try_recv() {
                Ok((dir, when, image)) => {
                    self.reading.remove(&(dir.clone(), when));
                    // enlarged, each of its pixels a square of its own colour, as the canvas shows them
                    let crisp = egui::TextureOptions {
                        magnification: egui::TextureFilter::Nearest,
                        ..egui::TextureOptions::LINEAR
                    };
                    let texture = image.map(|pixels| ctx.load_texture(format!("thumbnail {dir}"), pixels, crisp));
                    self.thumbs.insert(dir, (when, texture));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                // its thread stopped: started again for those still wanted
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.reader = None;
                    self.reading.clear();
                    break;
                }
            }
        }
        if !self.reading.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    /// An artwork's thumbnail in `rect`, turned `turn` degrees: white under its picture, rounded
    /// 8 (but turned), with a soft shadow.
    fn thumbnail(&mut self, ui: &Ui, rect: Rect, a: &GalleryArtwork, turn: f32) {
        let texture = self.texture(a);
        let painter = ui.painter();
        if turn == 0.0 {
            let shadow = egui::epaint::Shadow { offset: [0, 5], blur: 8, spread: 0, color: argb(THUMB_SHADOW) };
            painter.add(shadow.as_shape(rect, 8));
            // a picture with its background hidden shows the gallery through it (white while it loads)
            painter.rect_filled(rect, 8, if texture.is_some() { argb(BACKGROUND) } else { Color32::WHITE });
            if let Some(t) = texture {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                painter.add(egui::epaint::RectShape::filled(rect, 8, Color32::WHITE).with_texture(t, uv));
            }
            painter.rect_stroke(rect, 8, Stroke::new(1.0, argb(THUMB_RIM)), egui::StrokeKind::Inside);
            return;
        }
        let (sin, cos) = turn.to_radians().sin_cos();
        let c = rect.center();
        let turned = |p: Pos2| {
            let d = p - c;
            c + vec2(d.x * cos - d.y * sin, d.x * sin + d.y * cos)
        };
        let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()].map(turned);
        let uvs = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
        let quad = |texture: egui::TextureId| {
            let mut mesh = egui::Mesh::with_texture(texture);
            for (p, uv) in corners.iter().zip(uvs) {
                mesh.vertices.push(egui::epaint::Vertex { pos: *p, uv, color: Color32::WHITE });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            mesh
        };
        painter.add(egui::Shape::convex_polygon(
            corners.to_vec(),
            Color32::WHITE,
            Stroke::new(1.0, Color32::from_black_alpha(0x30)),
        ));
        if let Some(t) = texture {
            painter.add(egui::Shape::mesh(quad(t)));
        }
    }

    /// Draws an artwork's cell; returns where its name is.
    fn artwork_cell(&mut self, ui: &Ui, cell: Rect, a: &GalleryArtwork, scale: f32) -> Rect {
        let frame = Self::thumb_box(cell);
        let picture = Self::fitted(frame, a);
        self.pictures.insert(a.dir.clone(), picture);
        self.boxes.insert(a.dir.clone(), frame);
        // shrunk or grown about its middle as it is pressed or lifted; spread open, it is drawn
        // where the fingers have it instead
        let picture = Rect::from_center_size(picture.center(), picture.size() * scale);
        if self.spreading.as_ref().is_none_or(|s| s.artwork.dir != a.dir) {
            self.thumbnail(ui, picture, a, 0.0);
        }
        let chosen = self.picked.contains(&a.dir);
        self.select_mark(ui, picture, chosen);
        let ink = if self.selecting && chosen { Color32::WHITE } else { argb(TEXT) };
        let name = one_line(ui, &a.name, 13.0, Weight::SemiBold, ink, frame.width());
        let at = pos2(cell.center().x - name.size().x / 2.0, frame.bottom() + 12.0);
        crate::look::draw_layout(ui.painter(), at, name.clone(), Color32::WHITE);
        let size = format!("{} \u{d7} {}px", a.width, a.height);
        text(
            ui.painter(),
            pos2(cell.center().x, at.y + name.size().y),
            Align2::CENTER_TOP,
            &size,
            10.0,
            Weight::Regular,
            argb(SIZE),
        );
        let line = crate::gallery_dates::line(a.modified_ms, cell.width());
        if let Some(line) = line.filter(|_| cell.width() >= DATED_CELL) {
            let at = pos2(cell.center().x, at.y + name.size().y + 13.0);
            text(ui.painter(), at, Align2::CENTER_TOP, &line, 11.0, Weight::Regular, argb(DATE));
        }
        Rect::from_min_size(at, name.size())
    }

    /// Selecting, the mark at the top right of a `picture` (an artwork's, or a stack's top card):
    /// filled blue with a tick when `chosen`, else a thin light ring; the marks fade in as Select
    /// starts, and out as it ends.
    fn select_mark(&self, ui: &Ui, picture: Rect, chosen: bool) {
        let marks = ui.ctx().animate_bool_with_time_and_easing(
            Id::unique("select marks"),
            self.selecting,
            SELECT_FADE_S,
            |t| crate::look::cubic_bezier(0.42, 0.0, 0.58, 1.0, t),
        );
        if marks > 0.0 {
            let mark = pos2(picture.right() - 12.0 - 7.0, picture.top() + 12.0 + 7.0);
            if chosen {
                ui.painter().circle_filled(mark, 7.0, argb(PICKED).gamma_multiply(marks));
            } else {
                let ring = Stroke::new(1.0, argb(UNPICKED_RING).gamma_multiply(marks));
                ui.painter().circle_stroke(mark, 6.5, ring);
            }
        }
        if chosen {
            tick(ui.painter(), pos2(picture.right() - 19.0, picture.top() + 19.0));
        }
    }

    fn stack_cell(&mut self, ui: &Ui, cell: Rect, dir: &str, name: &str, artworks: &[GalleryArtwork]) {
        let Some(top) = artworks.first() else { return };
        let frame = Self::thumb_box(cell);
        let picture = Self::fitted(frame, top);
        // the top artwork again on two cards under it, a little turned (none for one)
        if artworks.len() > 1 {
            for turn in [5.0, -4.0] {
                self.thumbnail(ui, picture, top, turn);
            }
        }
        self.thumbnail(ui, picture, top, 0.0);
        // selecting, it is picked as an artwork is: the mark on its top card, its name white
        let chosen = self.picked.iter().any(|d| d == dir);
        self.select_mark(ui, picture, chosen);
        let ink = if self.selecting && chosen { Color32::WHITE } else { argb(TEXT) };
        let label = one_line(ui, name, 13.0, Weight::SemiBold, ink, frame.width());
        let at = pos2(cell.center().x - label.size().x / 2.0, frame.bottom() + 12.0);
        crate::look::draw_layout(ui.painter(), at, label.clone(), Color32::WHITE);
        let count = trf("{0} artworks", &[("0", &artworks.len())]);
        text(
            ui.painter(),
            pos2(cell.center().x, at.y + label.size().y),
            Align2::CENTER_TOP,
            &count,
            10.0,
            Weight::Regular,
            argb(SIZE),
        );
        let line = crate::gallery_dates::line(artworks.iter().map(|a| a.modified_ms).max().unwrap_or(0), cell.width());
        if let Some(line) = line.filter(|_| cell.width() >= DATED_CELL) {
            let at = pos2(cell.center().x, at.y + label.size().y + 13.0);
            text(ui.painter(), at, Align2::CENTER_TOP, &line, 11.0, Weight::Regular, argb(DATE));
        }
    }

    /// While the New canvas list is open, what the system's clipboard holds for its Clipboard row:
    /// looked at as it opens and every [`CLIPBOARD_LOOKS`] after, on a thread; closed, nothing.
    fn follow_clipboard(&mut self, ctx: &egui::Context) {
        if !self.new_open {
            self.clipboard_picture = None;
            self.clipboard_look = None;
            self.clipboard_looked = None;
            return;
        }
        if let Some(look) = &self.clipboard_look {
            match look.try_recv() {
                Ok(picture) => {
                    self.clipboard_picture = picture.map(Arc::new);
                    self.clipboard_look = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50));
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.clipboard_look = None,
            }
        }
        if self.clipboard_looked.is_none_or(|at| at.elapsed() >= CLIPBOARD_LOOKS) {
            self.clipboard_look = Some(crate::system_clipboard::look_for_picture());
            self.clipboard_looked = Some(Instant::now());
        }
        ctx.request_repaint_after(CLIPBOARD_LOOKS);
    }

    /// The New canvas list hanging from +: the window's size first, and 1 under it, while the
    /// system's clipboard holds a picture, Clipboard (an artwork of that picture, its size); then
    /// the presets (scrolling past 376), each with its colour profile and size. A tap off it closes
    /// it.
    fn new_canvas(&mut self, ctx: &egui::Context, look: &mut Look, screen: Rect) -> Option<Asked> {
        let left = screen.right() - 2.0 - NEW_WIDTH;
        let arrow = screen.right() - 49.0 - left;
        let list_height = presets_height(self.presets.len());
        let clipboard = self.clipboard_picture.clone();
        let height = new_canvas_height(self.presets.len(), self.kinds.len(), clipboard.is_some());
        let rect = Rect::from_min_size(pos2(left, screen.top() + 56.5), vec2(NEW_WIDTH, height));
        let mut asked = None;
        let mut close = false;
        egui::Area::new(Id::unique("new canvas")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            close = ui.allocate_rect(screen, Sense::click()).clicked();
            ui.interact(rect, ui.scope_id().with("panel"), Sense::click_and_drag());
            let body = panel::solid_frame(ui, look, "new canvas", rect, arrow, false, 32.0, LIGHT_PANEL);
            let ink = argb(LIGHT_TEXT);
            text(
                ui.painter(),
                pos2(body.left() + 23.0, body.top() + 21.0),
                Align2::LEFT_TOP,
                tr("New canvas"),
                26.0,
                Weight::Bold,
                ink,
            );
            // the button that makes a custom canvas: a dark card with a plus
            let custom = Rect::from_min_size(pos2(body.right() - 13.0 - 44.0, body.top() + 18.0), vec2(44.0, 34.0));
            let card = Rect::from_center_size(custom.center(), vec2(27.0, 16.0));
            ui.painter().rect_filled(card, 4.0, ink);
            let plus = pos2(card.left() + 8.0, card.center().y);
            let stroke = Stroke::new(1.6, argb(LIGHT_PANEL));
            ui.painter().line_segment([plus - vec2(3.6, 0.0), plus + vec2(3.6, 0.0)], stroke);
            ui.painter().line_segment([plus - vec2(0.0, 3.6), plus + vec2(0.0, 3.6)], stroke);
            if ui.interact(custom, ui.scope_id().with("custom canvas"), Sense::click()).clicked() {
                self.custom = Some(crate::custom_canvas::CustomCanvas::new(None));
            }
            // the screen's size, a canvas in Display P3
            let (sw, sh) = self.screen_px;
            let row =
                Rect::from_min_size(pos2(body.left() + 9.0, body.top() + NEW_HEADER), vec2(NEW_WIDTH - 18.0, 38.0));
            ui.painter().rect_filled(row, 19.0, argb(LIGHT_ROW_STRONG));
            preset_row(ui, row, tr("Screen Size"), &format!("{sw} \u{d7} {sh}px"), P3);
            if ui.interact(row, ui.scope_id().with("screen size"), Sense::click()).clicked() {
                asked = Some(Asked::ScreenSize(self.folder()));
            }
            // the picture on the system's clipboard, its size, 1 under it
            let row = match &clipboard {
                Some(picture) => {
                    let line = row.translate(vec2(0.0, 38.0 + 1.0));
                    ui.painter().rect_filled(line, 19.0, argb(LIGHT_ROW_STRONG));
                    let size = format!("{} \u{d7} {}px", picture.width, picture.height);
                    preset_row(ui, line, procraft_core::tr("Clipboard"), &size, procraft_core::SRGB);
                    if ui.interact(line, ui.scope_id().with("clipboard"), Sense::click()).clicked() {
                        asked = Some(Asked::Clipboard(picture.clone(), self.folder()));
                    }
                    line
                }
                None => row,
            };
            let list = Rect::from_min_size(pos2(row.left(), row.bottom() + 9.5), vec2(row.width(), list_height));
            ui.painter().rect_filled(list, 24.0, argb(LIGHT_ROW));
            // the plugins' kinds of artwork under the presets, each the screen's size
            for (k, kind) in self.kinds.iter().enumerate() {
                let at = list.bottom() + 9.5 + k as f32 * (9.5 + 38.0);
                let line = Rect::from_min_size(pos2(row.left(), at), vec2(row.width(), 38.0));
                ui.painter().rect_filled(line, 19.0, argb(LIGHT_ROW_STRONG));
                preset_row(ui, line, &kind.label, &format!("{sw} \u{d7} {sh}px"), P3);
                if ui.interact(line, ui.scope_id().with(("plugin kind", k)), Sense::click()).clicked() {
                    asked = Some(Asked::PluginKind(kind.key.clone(), self.folder()));
                }
            }
            let presets = self.presets.clone();
            ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
                ui.set_clip_rect(list);
                ScrollArea::vertical().id_salt("presets").scroll_child_drags(true).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    for (i, p) in presets.iter().enumerate() {
                        let (line, response) =
                            ui.allocate_exact_size(vec2(list.width(), 45.0), Sense::click_and_drag());
                        // slid left under a drag, it shows Edit and Delete behind it
                        let x = match self.preset_drag {
                            Some((d, x)) if d == i => x,
                            _ if self.preset_open == Some(i) => -PRESET_REVEAL,
                            _ => 0.0,
                        };
                        if response.drag_started() {
                            self.preset_drag = Some((i, x));
                        }
                        if let Some((d, x)) = self.preset_drag.as_mut()
                            && *d == i
                        {
                            *x = (*x + response.drag_delta().x).clamp(-PRESET_REVEAL, 0.0);
                        }
                        if response.drag_stopped() {
                            self.preset_open = (x < -PRESET_REVEAL / 2.0).then_some(i);
                            self.preset_drag = None;
                        }
                        if x < 0.0 {
                            ui.painter().rect_filled(line, 0, argb(PRESET_BEHIND));
                            let delete = Rect::from_min_size(
                                pos2(line.right() - 13.0 - 69.0, line.center().y - 16.5),
                                vec2(69.0, 33.0),
                            );
                            let edit = delete.translate(vec2(-72.0, 0.0));
                            for (button, label, fill, ink) in [
                                (edit, "Edit", PRESET_EDIT, argb(PRESET_EDIT_INK)),
                                (delete, "Delete", PRESET_DELETE, Color32::WHITE),
                            ] {
                                ui.painter().rect_filled(button, 7.0, argb(fill));
                                text(
                                    ui.painter(),
                                    button.center(),
                                    Align2::CENTER_CENTER,
                                    label,
                                    15.0,
                                    Weight::SemiBold,
                                    ink,
                                );
                                if ui
                                    .interact(button, ui.scope_id().with(("preset", label, i)), Sense::click())
                                    .clicked()
                                {
                                    self.preset_open = None;
                                    if label == "Edit" {
                                        self.custom =
                                            Some(crate::custom_canvas::CustomCanvas::new(Some((i, p.clone()))));
                                    } else if i < self.presets.len() {
                                        self.presets.remove(i);
                                        self.keep_presets();
                                    }
                                }
                            }
                        }
                        let shown = line.translate(vec2(x, 0.0));
                        if x < 0.0 {
                            ui.painter().rect_filled(shown, 0, argb(LIGHT_ROW));
                        }
                        if i > 0 {
                            let edge = Rect::from_min_size(
                                pos2(shown.left() + 16.0, shown.top()),
                                vec2(shown.width() - 16.0, 1.0),
                            );
                            ui.painter().rect_filled(edge, 0, argb(LIGHT_SEPARATOR));
                        }
                        preset_row(ui, shown, &p.name, &preset_label(p.clone()), &p.profile);
                        // a tap picks it, or puts away a row swiped open
                        if response.clicked() {
                            if self.preset_open.is_some() {
                                self.preset_open = None;
                            } else {
                                asked = Some(Asked::New(p.clone(), self.folder()));
                            }
                        }
                    }
                });
            });
        });
        if asked.is_some() || close {
            self.new_open = false;
        }
        asked
    }
}

/// The folder of what a gallery entry shows.
/// What the alert offering back the earlier version of the artwork named `name`, kept `ago_ms`
/// milliseconds ago, says: its title and message.
fn restore_said(name: &str, ago_ms: u64) -> (String, String) {
    let minutes = ago_ms / 60_000;
    let ago = match minutes {
        0 => tr("just now").to_owned(),
        1 => tr("a minute ago").to_owned(),
        2..60 => trf("{0} minutes ago", &[("0", &minutes)]),
        60..120 => tr("an hour ago").to_owned(),
        120..2880 => trf("{0} hours ago", &[("0", &(minutes / 60))]),
        _ => trf("{0} days ago", &[("0", &(minutes / 1440))]),
    };
    (
        trf("Restore the earlier version of \u{201c}{0}\u{201d}?", &[("0", &name)]),
        trf(
            "It was kept {0}, before the artwork was last opened or cropped. The version you have now is kept in its \
             place, so restoring again brings it back.",
            &[("0", &ago)],
        ),
    )
}

fn entry_dir(e: &GalleryEntry) -> &str {
    match e {
        GalleryEntry::Artwork { artwork } => &artwork.dir,
        GalleryEntry::Stack { dir, .. } => dir,
    }
}

/// A white tick centred at `c`, in a picked artwork's mark.
fn tick(painter: &egui::Painter, c: Pos2) {
    let stroke = Stroke::new(1.5, Color32::WHITE);
    painter.line_segment([c + vec2(-3.0, 0.0), c + vec2(-1.0, 2.5)], stroke);
    painter.line_segment([c + vec2(-1.0, 2.5), c + vec2(3.5, -2.5)], stroke);
}

/// A preset's row: its name, then chips for its colour profile and size.
fn preset_row(ui: &Ui, row: Rect, name: &str, size: &str, profile: &str) {
    let ink = argb(LIGHT_TEXT);
    let mut x = row.right() - 16.0;
    for label in [size.to_owned(), profile_chip(profile.to_owned())] {
        let galley = one_line(ui, &label, 13.0, Weight::Regular, ink, f32::INFINITY);
        let chip =
            Rect::from_min_max(pos2(x - galley.size().x - 16.0, row.center().y - 9.0), pos2(x, row.center().y + 9.0));
        ui.painter().rect_filled(chip, 9.0, argb(LIGHT_CHIP));
        crate::look::draw_layout(
            ui.painter(),
            pos2(chip.left() + 8.0, chip.center().y - galley.size().y / 2.0),
            galley,
            ink,
        );
        x = chip.left() - 4.0;
    }
    let galley = one_line(ui, name, 17.0, Weight::Regular, ink, x - 8.0 - (row.left() + 17.0));
    crate::look::draw_layout(
        ui.painter(),
        pos2(row.left() + 17.0, row.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
}

/// `text` on one line at most `max_width` wide, ending in "…" when cut.
fn one_line(
    ui: &Ui,
    text: &str,
    size: f32,
    weight: Weight,
    colour: Color32,
    max_width: f32,
) -> crate::look::TextLayout {
    let mut job = LayoutJob::default();
    let format = TextFormat { font_id: weight.font(size), color: colour, ..Default::default() };
    job.append(text, 0.0, format);
    job.wrap = TextWrapping { max_width, max_rows: 1, break_anywhere: true, overflow_character: Some('\u{2026}') };
    crate::look::layout_job(ui.painter(), job)
}

/// The app's file the canvas sizes of New Canvas are kept in.
const PRESETS: &str = "presets.json";

/// The most memory (bytes) an animation's frames take in Preview: past it they are smaller.
const PLAYED_MOST: f64 = 256e6;

/// The gallery thumbnail's longest side (the core's project.rs): an artwork Preview shows no
/// larger has its thumbnail to show.
const THUMBNAIL_SIDE: u32 = 512;

/// The artwork shown in Preview drawn whole at `side` pixels on its longest side (as large as it
/// shows), as its thumbnail is made: on a thread of its own, the thumbnail shown till then. None
/// is made for one that plays (its frames show) or whose opening ended the app before.
struct Sharp {
    dir: String,
    modified_ms: i64,
    side: u32,
    read: Option<std::sync::mpsc::Receiver<Option<egui::ColorImage>>>,
    texture: Option<TextureHandle>,
}

impl Sharp {
    /// Starts making it; `in_hand` is let go of once the artwork's files are.
    fn start(a: &GalleryArtwork, side: u32, in_hand: Arc<()>) -> Sharp {
        let (done, read) = std::sync::mpsc::channel();
        let dir = a.dir.clone();
        let _ = std::thread::Builder::new().name("preview".into()).spawn(move || {
            let left = procraft_core::artwork_plays(dir.clone()) || procraft_core::opening_ended_app(dir.clone());
            let made = if left { None } else { procraft_core::artwork_preview_png(dir, side) };
            let image = made
                .and_then(|png| crate::files::png_rgba(&png))
                .filter(|(w, h, rgba)| rgba.len() == *w as usize * *h as usize * 4)
                .map(|(w, h, rgba)| egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba));
            drop(in_hand);
            let _ = done.send(image);
        });
        Sharp { dir: a.dir.clone(), modified_ms: a.modified_ms, side, read: Some(read), texture: None }
    }

    /// The picture once made (looked for again soon until then).
    fn texture(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        if let Some(read) = &self.read {
            match read.try_recv() {
                Ok(image) => {
                    self.read = None;
                    self.texture = image.map(|i| ctx.load_texture("preview", i, egui::TextureOptions::LINEAR));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.read = None,
            }
        }
        self.texture.as_ref().map(TextureHandle::id)
    }
}

/// An artwork's frames as read for Preview, and how they play.
struct PlayedFrames {
    pictures: Vec<procraft_core::ThumbnailImage>,
    order: Vec<u32>,
    fps: u32,
    playback: procraft_core::AnimationPlayback,
}

/// An animated artwork in Preview: being read, then played.
struct Played {
    dir: String,
    read: Option<std::sync::mpsc::Receiver<Option<PlayedFrames>>>,
    frames: Vec<TextureHandle>,
    order: Vec<u32>,
    fps: u32,
    playback: procraft_core::AnimationPlayback,
    at: u32,
    step: i32,
    due: Option<Instant>,
}

impl Played {
    /// Starts reading the artwork in `dir`, if it plays, at no more than `side` pixels; `in_hand` is
    /// let go of once its files are.
    fn start(dir: String, side: u32, in_hand: Arc<()>) -> Played {
        let (done, read) = std::sync::mpsc::channel();
        let (from, plays) = (dir.clone(), procraft_core::artwork_plays(dir.clone()));
        if plays {
            std::thread::spawn(move || {
                let frames = read_frames(from, side);
                drop(in_hand);
                let _ = done.send(frames);
            });
        }
        Played {
            dir,
            read: plays.then_some(read),
            frames: Vec::new(),
            order: Vec::new(),
            fps: 1,
            playback: procraft_core::AnimationPlayback::Loop,
            at: 0,
            step: 1,
            due: None,
        }
    }

    /// Takes in what was read, and moves on when the time has come.
    fn go_on(&mut self, ctx: &egui::Context) {
        if let Some(read) = &self.read {
            match read.try_recv() {
                Ok(frames) => {
                    self.read = None;
                    if let Some(f) = frames {
                        self.frames = f
                            .pictures
                            .iter()
                            .enumerate()
                            .map(|(i, t)| {
                                let size = [t.width as usize, t.height as usize];
                                let image = egui::ColorImage::from_rgba_unmultiplied(size, &t.rgba);
                                ctx.load_texture(format!("played {i}"), image, egui::TextureOptions::LINEAR)
                            })
                            .collect();
                        (self.order, self.fps, self.playback) = (f.order, f.fps.max(1), f.playback);
                        self.due = Some(Instant::now());
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.read = None,
            }
        }
        let Some(due) = self.due else { return };
        let frame = Duration::from_secs_f64(1.0 / f64::from(self.fps));
        let now = Instant::now();
        if now < due {
            ctx.request_repaint_after(due - now);
            return;
        }
        let len = u32::try_from(self.order.len()).unwrap_or(0);
        match procraft_core::animation_next_step(self.playback, len, self.at, self.step) {
            Some(next) => {
                (self.at, self.step) = (next.at, next.step);
                self.due = Some(now + frame);
                ctx.request_repaint_after(frame);
            }
            // a single pass stays on its last frame
            None => self.due = None,
        }
    }

    /// The frame showing, once there are frames.
    fn frame(&self) -> Option<egui::TextureId> {
        let index = *self.order.get(self.at as usize)? as usize;
        self.frames.get(index).map(TextureHandle::id)
    }
}

/// The frames of the artwork in `dir`, at no more than `side` pixels and [`PLAYED_MOST`] together.
fn read_frames(dir: String, side: u32) -> Option<PlayedFrames> {
    let session = procraft_core::CanvasSession::open(dir).ok()?;
    // a model goes round
    if session.model_info().is_some() {
        if !session.draw_without_window() {
            return None;
        }
        let count = session.model_preview_frames();
        let fit = (PLAYED_MOST / 4.0 / f64::from(count.max(1))).sqrt() as u32;
        let pictures: Vec<_> = (0..count).filter_map(|i| session.model_preview_picture(i, side.min(fit))).collect();
        let order = (0..pictures.len() as u32).collect();
        let (fps, playback) = (session.model_preview_fps(), procraft_core::AnimationPlayback::Loop);
        return Some(PlayedFrames { pictures, order, fps, playback });
    }
    let settings = session.animation_settings().filter(|s| !s.pages)?;
    if !session.draw_without_window() {
        return None;
    }
    let count = session.animation_frame_count();
    let fit = (PLAYED_MOST / 4.0 / f64::from(count.max(1))).sqrt() as u32;
    let pictures: Vec<_> = (0..count).filter_map(|i| session.animation_frame(i, false, side.min(fit))).collect();
    Some(PlayedFrames {
        pictures,
        order: session.animation_play_order(),
        fps: settings.fps,
        playback: settings.playback,
    })
}

/// A thread reading the gallery's thumbnails one after another: an artwork's folder, when it was
/// changed and its picture's file asked; the folder, the time and the picture (none if it can't
/// be read) sent back.
struct ThumbnailReader {
    asks: std::sync::mpsc::Sender<(String, i64, std::path::PathBuf)>,
    read: std::sync::mpsc::Receiver<(String, i64, Option<egui::ColorImage>)>,
}

impl ThumbnailReader {
    fn start() -> ThumbnailReader {
        let (asks, asked) = std::sync::mpsc::channel::<(String, i64, std::path::PathBuf)>();
        let (send, read) = std::sync::mpsc::channel();
        // it ends when the gallery lets go of it
        let _ = std::thread::Builder::new().name("thumbnails".into()).spawn(move || {
            for (dir, when, path) in asked {
                let image = crate::files::read_png(&path)
                    .ok()
                    .filter(|image| image.rgba.len() == image.width as usize * image.height as usize * 4)
                    .map(|image| {
                        let size = [image.width as usize, image.height as usize];
                        egui::ColorImage::from_rgba_unmultiplied(size, &image.rgba)
                    });
                if send.send((dir, when, image)).is_err() {
                    return;
                }
            }
        });
        ThumbnailReader { asks, read }
    }
}

/// Select's action for a button of the title row.
fn select_action(action: GalleryAction) -> SelectAction {
    match action {
        GalleryAction::Stack => SelectAction::Stack,
        GalleryAction::Preview => SelectAction::Preview,
        GalleryAction::Share => SelectAction::Share,
        GalleryAction::Duplicate => SelectAction::Duplicate,
        GalleryAction::Delete => SelectAction::Delete,
        GalleryAction::Select | GalleryAction::Import | GalleryAction::Photo | GalleryAction::More => {
            SelectAction::More
        }
    }
}

/// A title-row button's name, as More's list shows it.
fn action_label(action: GalleryAction) -> &'static str {
    match action {
        GalleryAction::Select => tr("Select"),
        GalleryAction::Import => tr("Import"),
        GalleryAction::Photo => tr("Photo"),
        GalleryAction::Stack => tr("Stack"),
        GalleryAction::Preview => tr("Preview"),
        GalleryAction::Share => tr("Share"),
        GalleryAction::Duplicate => tr("Duplicate"),
        GalleryAction::Delete => tr("Delete"),
        GalleryAction::More => tr("More"),
    }
}

/// The title row's `name` placed at `at` by `align` as at its own size (36, bold): at that size
/// as it always was where it fits; else shrunk as `fit` says, about the same middle, on one line
/// cut short past the room it gets. Where it is.
fn title_text(ui: &Ui, at: Pos2, align: Align2, name: &str, ink: Color32, fit: &GalleryHeaderFit) -> Rect {
    let own = crate::look::layout_no_wrap(ui.painter(), name.to_owned(), Weight::Bold.font(36.0), ink).size();
    if fit.title_scale >= 1.0 && own.x <= fit.title_room + 0.5 {
        return text(ui.painter(), at, align, name, 36.0, Weight::Bold, ink);
    }
    let middle = match align.y() {
        egui::Align::Min => at.y + own.y / 2.0,
        egui::Align::Center => at.y,
        egui::Align::Max => at.y - own.y / 2.0,
    };
    let galley = one_line(ui, name, 36.0 * fit.title_scale, Weight::Bold, ink, fit.title_room.max(1.0));
    let rect = Align2::LEFT_CENTER.anchor_size(pos2(at.x, middle), galley.size());
    crate::look::draw_layout(ui.painter(), rect.min, galley, ink);
    rect
}

/// What of `listed` a search for `query` finds, in the order it is listed: the artworks, those in
/// stacks too, and the stacks whose names hold every word of it, anywhere in them, capitals or not.
fn found(listed: &[GalleryEntry], query: &str) -> Vec<GalleryEntry> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let holds = |name: &str| {
        let name = name.to_lowercase();
        words.iter().all(|word| name.contains(word))
    };
    let mut all = Vec::new();
    for entry in listed {
        match entry {
            GalleryEntry::Artwork { artwork } if holds(&artwork.name) => all.push(entry.clone()),
            GalleryEntry::Artwork { .. } => {}
            GalleryEntry::Stack { name, artworks, .. } => {
                if holds(name) {
                    all.push(entry.clone());
                }
                let within = artworks.iter().filter(|a| holds(&a.name));
                all.extend(within.map(|artwork| GalleryEntry::Artwork { artwork: artwork.clone() }));
            }
        }
    }
    all
}

/// An artwork's width over its height as the gallery shows it (on its side, the other way).
fn shown_ratio(a: &GalleryArtwork) -> f32 {
    let upright = if a.width > 0 && a.height > 0 { a.width as f32 / a.height as f32 } else { 0.75 };
    if a.turns % 2 == 1 { 1.0 / upright } else { upright }
}

#[cfg(test)]
mod tests {
    /// Right-clicking an artwork offers back its earlier version saying how long ago it was kept,
    /// and that the version there now is kept in its place.
    #[test]
    fn the_earlier_version_is_offered_with_how_long_ago_it_was_kept() {
        let said = |ms| super::restore_said("Sketch", ms);
        assert_eq!(said(5_000).0, "Restore the earlier version of \u{201c}Sketch\u{201d}?");
        for (ms, ago) in [
            (5_000, "just now"),
            (61_000, "a minute ago"),
            (25 * 60_000, "25 minutes ago"),
            (70 * 60_000, "an hour ago"),
            (5 * 3_600_000, "5 hours ago"),
            (3 * 86_400_000, "3 days ago"),
        ] {
            let message = said(ms).1;
            assert!(message.starts_with(&format!("It was kept {ago},")), "{ms}: {message}");
            assert!(message.contains("restoring again brings it back"), "{message}");
        }
    }

    use egui::{Event, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    use super::*;

    /// The Clipboard row adds itself 1 under Screen Size, as tall (38): the list grows by 39 while
    /// the system's clipboard holds a picture, and by nothing else.
    #[test]
    fn the_clipboard_row_adds_its_height_to_the_new_canvas_list() {
        for (presets, kinds) in [(0, 0), (5, 0), (12, 2)] {
            let without = new_canvas_height(presets, kinds, false);
            let with = new_canvas_height(presets, kinds, true);
            assert!((with - without - 39.0).abs() < 1e-4, "{presets} presets, {kinds} kinds: {without} then {with}");
        }
    }

    /// The gallery's grid (and Share's formats once open) shown a frame at a time.
    struct Shown {
        ctx: egui::Context,
        look: Look,
        gallery: Gallery,
        time: f64,
        /// The window's size.
        size: egui::Vec2,
    }

    impl Shown {
        fn frame(&mut self, events: Vec<Event>) -> Option<Asked> {
            self.time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let Shown { ctx, look, gallery, .. } = self;
            let mut asked = None;
            let mut output = ctx.clone().run_ui(raw, |ui| {
                let screen = ui.ctx().content_rect();
                asked = gallery.grid(ui, Rect::from_min_max(pos2(0.0, HEADER), screen.max));
                if gallery.sharing.is_some() {
                    asked = gallery.formats(ui.ctx(), look, screen).or(asked.take());
                }
            });
            output.textures_delta.clear();
            asked
        }

        /// The gallery as the window shows it: deletes under way gone on with and what is asked or told
        /// over it too.
        fn whole(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let colours = crate::colours::Colours::default();
            let Shown { ctx, look, gallery, .. } = self;
            let mut output = ctx.clone().run_ui(raw, |ui| {
                let _ = gallery.show(ui.ctx(), look, &colours);
            });
            output.textures_delta.clear();
        }

        /// A frame of the whole page, its header too.
        fn page(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let Shown { ctx, look, gallery, .. } = self;
            let mut output = ctx.clone().run_ui(raw, |ui| {
                gallery.page(ui.ctx(), look, Order::Background, 1.0, false);
            });
            output.textures_delta.clear();
        }

        /// Pages shown for `secs` with the pointer at `at` (held down or not).
        fn wait_at(&mut self, at: Pos2, secs: f64) {
            for _ in 0..(secs * 60.0).ceil() as usize {
                self.page(vec![Event::PointerMoved(at)]);
            }
        }

        fn button(at: Pos2, pressed: bool) -> Event {
            Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
        }

        fn click(&mut self, at: Pos2) {
            self.frame(vec![Event::PointerMoved(at), Shown::button(at, true)]);
            self.frame(vec![Shown::button(at, false)]);
        }

        /// A quick drag `by` from `from`.
        fn drag(&mut self, from: Pos2, by: egui::Vec2) {
            self.frame(vec![Event::PointerMoved(from), Shown::button(from, true)]);
            for k in 1..=6 {
                self.frame(vec![Event::PointerMoved(from + by * (k as f32 / 6.0))]);
            }
            self.frame(vec![Shown::button(from + by, false)]);
        }

        fn settle(&mut self) {
            for _ in 0..40 {
                self.frame(Vec::new());
            }
        }
    }

    /// A gallery of its own holding a stack, "Pair", of two artworks; the stack's folder.
    fn with_a_stack(name: &str) -> (Shown, String, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("procraft-desk-gallery-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let artwork = |name: &str| {
            let dir = store.new_folder(None);
            let json = format!(r#"{{"name":"{name}","document":{{"width":64,"height":32}}}}"#);
            std::fs::write(std::path::Path::new(&dir).join("artwork.json"), json).unwrap();
            dir
        };
        let (a, b) = (artwork("A"), artwork("B"));
        // in a known order (made in the same moment, they may share a time)
        store.move_entry(a.clone(), 0, None);
        store.move_entry(b.clone(), 1, None);
        let stack = store.stack(vec![a, b]);
        store.rename_stack(stack.clone(), "Pair".into());
        let shown = Shown {
            ctx: egui::Context::default(),
            look: Look::default(),
            gallery: Gallery::with_store(store),
            time: 0.0,
            size: vec2(1200.0, 900.0),
        };
        (shown, stack, root)
    }

    fn names(gallery: &Gallery) -> Vec<String> {
        let name = |e: &GalleryEntry| match e {
            GalleryEntry::Artwork { artwork } => artwork.name.clone(),
            GalleryEntry::Stack { name, .. } => format!("[{name}]"),
        };
        gallery.entries.iter().map(name).collect()
    }

    /// Artworks and a stack named together get their own names back, one moved since too; not one
    /// named otherwise since. Ctrl Z and the button at the foot do it, and it can be done again.
    #[test]
    fn names_given_together_are_taken_back_and_given_again() {
        let (mut shown, stack, root) = with_a_stack("undo-names");
        let mut made = Vec::new();
        for name in ["One", "Two", "Three"] {
            let dir = shown.gallery.store.new_folder(None);
            let json = format!(r#"{{"name":"{name}","document":{{"width":64,"height":32}}}}"#);
            std::fs::write(std::path::Path::new(&dir).join("artwork.json"), json).unwrap();
            made.push(dir);
        }
        let store = Arc::clone(&shown.gallery.store);
        let all = |shown: &mut Shown| {
            shown.gallery.refresh();
            let mut names = names(&shown.gallery);
            names.sort();
            names
        };
        let first = all(&mut shown);
        assert_eq!(first, ["One", "Three", "Two", "[Pair]"]);
        let dirs = made.iter().cloned().chain([stack.clone()]);
        let given = dirs.zip(["Sky 1", "Sky 2", "Sky 3", "Sky 4"].map(str::to_owned)).collect();
        shown.gallery.renames.name(&store, given, shown.time);
        assert_eq!(all(&mut shown), ["Sky 1", "Sky 2", "Sky 3", "[Sky 4]"]);
        // the button at the foot, in the middle
        shown.whole(Vec::new());
        shown.whole(Vec::new());
        let at = pos2(shown.size.x / 2.0 + 55.0, shown.size.y - 38.0);
        shown.whole(vec![Event::PointerMoved(at), Shown::button(at, true)]);
        shown.whole(vec![Shown::button(at, false)]);
        assert_eq!(all(&mut shown), first, "its Undo");
        // the keys: again, and back
        let key = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        shown.whole(vec![key(egui::Key::Y, egui::Modifiers::COMMAND)]);
        assert_eq!(all(&mut shown), ["Sky 1", "Sky 2", "Sky 3", "[Sky 4]"]);
        // one moved into the stack, one named by itself since
        store.put_onto(made[0].clone(), stack);
        store.rename(made[1].clone(), "Mine".into());
        shown.gallery.refresh();
        shown.whole(vec![key(egui::Key::Z, egui::Modifiers::COMMAND)]);
        assert_eq!(all(&mut shown), ["Mine", "Three", "[Pair]"]);
        let inside = store.list(None).into_iter().find_map(|e| match e {
            GalleryEntry::Stack { artworks, .. } => Some(artworks.into_iter().map(|a| a.name).collect::<Vec<_>>()),
            GalleryEntry::Artwork { .. } => None,
        });
        assert!(inside.is_some_and(|names| names.contains(&"One".to_owned())), "the one moved too");
        // nothing more to take back
        shown.whole(vec![key(egui::Key::Z, egui::Modifiers::COMMAND)]);
        assert_eq!(all(&mut shown), ["Mine", "Three", "[Pair]"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The way back shown after artworks are named together takes no press but its own: an artwork far
    /// from it opens at once.
    #[test]
    fn artworks_open_right_after_they_are_named_together() {
        let (mut shown, _, root) = with_a_stack("named-opens");
        let made: Vec<String> = ["One", "Two", "Three"]
            .map(|name| {
                let dir = shown.gallery.store.new_folder(None);
                let json = format!(r#"{{"name":"{name}","document":{{"width":64,"height":32}}}}"#);
                std::fs::write(std::path::Path::new(&dir).join("artwork.json"), json).unwrap();
                dir
            })
            .into();
        let store = Arc::clone(&shown.gallery.store);
        let names = ["Sky 1", "Sky 2", "Sky 3"].map(str::to_owned);
        shown.gallery.renames.name(&store, made.into_iter().zip(names).collect(), shown.time);
        shown.gallery.refresh();
        for _ in 0..3 {
            shown.whole(Vec::new());
        }
        let foot = pos2(shown.size.x / 2.0, shown.size.y - 38.0);
        let layer = |shown: &Shown, at| shown.ctx.layer_id_at(at).map(|l| l.order);
        assert_eq!(layer(&shown, foot), Some(Order::Middle), "the way back");
        for at in [pos2(150.0, 200.0), pos2(400.0, 400.0), pos2(590.0, 700.0)] {
            let there = shown.ctx.layer_id_at(at);
            let rect = there.and_then(|l| shown.ctx.memory(|m| m.area_rect(l.id)));
            assert_ne!(layer(&shown, at), Some(Order::Middle), "{at:?} isn't its: {there:?} {rect:?}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Typed into the search, letters from anywhere in a name find the artworks and stacks that have
    /// them, in a stack or not, capitals or not; emptied (its cross, or Escape) everything shows.
    /// Found, an artwork can be picked and is lifted nowhere; its stack picked too, it goes once.
    #[test]
    fn the_search_finds_artworks_and_stacks_by_any_part_of_their_names() {
        let (mut shown, stack, root) = with_a_stack("search");
        let add = |name: &str| {
            let dir = shown.gallery.store.new_folder(None);
            let json = format!(r#"{{"name":"{name}","document":{{"width":64,"height":32}}}}"#);
            std::fs::write(std::path::Path::new(&dir).join("artwork.json"), json).unwrap();
            dir
        };
        let (sunset, _) = (add("Sunset over B"), add("Żółw 12"));
        let pair: Vec<String> =
            shown.gallery.store.list(Some(stack.clone())).iter().map(entry_dir).map(str::to_owned).collect();
        shown.gallery.refresh();
        assert_eq!(shown.gallery.entries.len(), 3);
        for _ in 0..3 {
            shown.page(Vec::new());
        }
        // a click on it, then typing
        let field = shown.gallery.search_place(Rect::from_min_size(Pos2::ZERO, shown.size));
        assert!(field.bottom() < HEADER, "in the title row: {field:?}");
        let at = field.center();
        shown.page(vec![Event::PointerMoved(at), Shown::button(at, true)]);
        shown.page(vec![Shown::button(at, false)]);
        shown.page(vec![Event::Text("b".into())]);
        shown.page(Vec::new());
        let mut now = names(&shown.gallery);
        now.sort();
        assert_eq!(now, ["B", "Sunset over B"], "one of them in the stack");
        // held, it isn't lifted
        let cell = shown.gallery.drawn_cells.first().map(|(_, cell)| cell.center()).unwrap();
        shown.page(vec![Event::PointerMoved(cell), Shown::button(cell, true)]);
        shown.wait_at(cell, HOLD_S + 0.3);
        assert!(shown.gallery.lifted.is_none());
        shown.page(vec![Shown::button(cell, false)]);
        let mut find = |query: &str| {
            shown.gallery.query = query.to_owned();
            shown.gallery.find();
            names(&shown.gallery)
        };
        assert_eq!(find("SET"), ["Sunset over B"]);
        assert_eq!(find("  b  sun "), ["Sunset over B"], "its words in any order");
        assert_eq!(find("żÓ"), ["Żółw 12"]);
        assert_eq!(find("12"), ["Żółw 12"]);
        assert!(find("nothing").is_empty());
        assert_eq!(find("  ").len(), 3);
        assert_eq!(find("a"), ["[Pair]", "A"]);
        // both picked, the artwork goes with its stack; and nothing found is stacked
        let pick = shown.gallery.pick_of(vec![stack.clone(), pair[0].clone()]);
        assert_eq!(pick.dirs, [stack.clone()]);
        assert!(!shown.gallery.pick_of(vec![sunset, pair[0].clone()]).can_stack);
        // its cross
        shown.page(Vec::new());
        let cross = pos2(field.right() - 18.0, field.center().y);
        shown.page(vec![Event::PointerMoved(cross), Shown::button(cross, true)]);
        shown.page(vec![Shown::button(cross, false)]);
        assert_eq!((shown.gallery.query.as_str(), shown.gallery.entries.len()), ("", 3));
        // on a narrow window it has a row of its own, the artworks under it
        shown.size = vec2(420.0, 900.0);
        shown.page(Vec::new());
        shown.page(Vec::new());
        let field = shown.gallery.search_place(Rect::from_min_size(Pos2::ZERO, shown.size));
        let first = shown.gallery.drawn_cells.first().map(|(_, cell)| cell.top()).unwrap();
        assert!(field.top() >= HEADER && first >= field.bottom(), "{field:?}, the first at {first}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_stack_swiped_left_shares_all_its_artworks_named_after_it() {
        let (mut shown, stack, root) = with_a_stack("share");
        shown.frame(Vec::new());
        let cell = shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == stack).map(|(_, c)| *c).unwrap();
        // dragged left: its actions open
        shown.drag(cell.center(), vec2(-120.0, 0.0));
        assert_eq!(shown.gallery.swiped.as_deref(), Some(stack.as_str()));
        shown.settle();
        // Share, the first pill across the thumbnail's middle
        let frame = Gallery::thumb_box(cell);
        let left = cell.center().x - (SWIPE_PILL.0 * 3.0 + 6.0) / 2.0;
        shown.click(pos2(left + SWIPE_PILL.0 / 2.0, frame.center().y));
        let (list, from, group) = shown.gallery.sharing.clone().expect("Share's formats open");
        let names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["A", "B"]);
        assert!(from.is_some());
        assert_eq!(group, "Pair");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_stack_swiped_left_is_deleted_whole_after_asking() {
        let (mut shown, stack, root) = with_a_stack("delete");
        shown.frame(Vec::new());
        let cell = shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == stack).map(|(_, c)| *c).unwrap();
        shown.drag(cell.center(), vec2(-120.0, 0.0));
        shown.settle();
        let frame = Gallery::thumb_box(cell);
        let left = cell.center().x - (SWIPE_PILL.0 * 3.0 + 6.0) / 2.0;
        // Delete, the third
        shown.click(pos2(left + (SWIPE_PILL.0 + 3.0) * 2.0 + SWIPE_PILL.0 / 2.0, frame.center().y));
        assert_eq!(shown.gallery.deleting.as_deref(), Some(stack.as_str()));
        assert!(shown.gallery.alert.is_open());
        // it says what goes with it, and where: the system's trash (see `trash.rs`)
        let asked = shown.gallery.alert.asking().expect("Delete asks");
        assert_eq!(asked.title, "Delete \u{201c}Pair\u{201d}?");
        assert_eq!(asked.message, format!("Its 2 artworks go with it. {}", crate::trash::DELETED_GO));
        assert!(std::path::Path::new(&stack).exists(), "nothing goes before the answer");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// An artwork another ProCraft has open is neither deleted nor put into a stack, by itself or with
    /// the stack it is in, and that is said; let go of there, it goes.
    #[test]
    fn an_artwork_open_in_another_procraft_is_not_deleted() {
        let (mut shown, stack, root) = with_a_stack("held");
        shown.gallery.locks = std::path::Path::new(&root).join("open");
        let inside =
            shown.gallery.store.list(Some(stack.clone())).first().map(|e| entry_dir(e).to_owned()).expect("an artwork");
        let mut other = crate::held_artwork::Held::default();
        assert!(other.take(&inside, &shown.gallery.locks));
        shown.gallery.delete(vec![stack.clone()]);
        assert!(!shown.gallery.deletes.under_way() && std::path::Path::new(&inside).exists());
        assert!(shown.gallery.elsewhere_alert.is_open(), "nothing is said");
        other.keep_only(&[]);
        assert_eq!(shown.gallery.not_open_elsewhere(vec![stack.clone()], "").len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// An artwork open in another ProCraft stays where it is, which that one saves into: neither one let
    /// go onto it nor Select's Stack puts it into a stack. Let go of there, both do.
    #[test]
    fn an_artwork_open_in_another_procraft_is_put_in_no_stack() {
        let (mut shown, _stack, root) = with_a_stack("onto");
        shown.gallery.locks = std::path::Path::new(&root).join("open");
        let store = Arc::clone(&shown.gallery.store);
        let more = |name: &str| {
            let dir = store.new_folder(None);
            let json = format!(r#"{{"name":"{name}","document":{{"width":64,"height":32}}}}"#);
            std::fs::write(std::path::Path::new(&dir).join("artwork.json"), json).unwrap();
            dir
        };
        let (c, d, e) = (more("C"), more("D"), more("E"));
        shown.gallery.refresh();
        let there = |dir: &str| std::path::Path::new(dir).join("artwork.json").exists();
        let mut other = crate::held_artwork::Held::default();
        assert!(other.take(&c, &shown.gallery.locks));
        shown.page(Vec::new());
        shown.page(Vec::new());
        let d_onto_c = |shown: &mut Shown| {
            let cell = |shown: &Shown, dir: &str| {
                let cells = &shown.gallery.drawn_cells;
                Gallery::thumb_box(cells.iter().find(|(e, _)| entry_dir(e) == dir).expect("shown").1).center()
            };
            let (from, onto) = (cell(shown, &d), cell(shown, &c));
            shown.page(vec![Event::PointerMoved(from), Shown::button(from, true)]);
            shown.wait_at(from, HOLD_S + 0.1);
            assert!(shown.gallery.lifted.is_some());
            shown.wait_at(onto, 0.1);
            shown.page(vec![Shown::button(onto, false)]);
        };
        let pick = |shown: &mut Shown| {
            shown.gallery.selecting = true;
            shown.gallery.picked = vec![c.clone(), e.clone()];
            shown.gallery.act(SelectAction::Stack);
        };
        d_onto_c(&mut shown);
        assert!(there(&c) && there(&d), "stacked under the other window");
        assert!(shown.gallery.elsewhere_alert.is_open(), "nothing is said");
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        pick(&mut shown);
        assert!(there(&c) && there(&e), "a stack made of the rest");
        assert!(shown.gallery.elsewhere_alert.is_open(), "nothing is said");
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        shown.gallery.end_selecting();
        other.keep_only(&[]);
        shown.page(Vec::new());
        d_onto_c(&mut shown);
        assert!(!there(&c) && !there(&d), "not stacked, though no longer open");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Of two deleted together one is open in another ProCraft and the trash refuses the other: OK to
    /// the first being told erases neither. The other is asked about by name, and only that answer
    /// erases it, and it alone; one refused while the question is up waits for its own.
    #[test]
    fn ok_to_an_artwork_open_elsewhere_never_erases_the_one_deleted_with_it() {
        let (mut shown, stack, root) = with_a_stack("ok");
        shown.gallery.locks = std::path::Path::new(&root).join("open");
        let store = Arc::clone(&shown.gallery.store);
        let more = |name: &str| {
            let dir = store.new_folder(None);
            let json = format!(r#"{{"name":"{name}","document":{{"width":64,"height":32}}}}"#);
            std::fs::write(std::path::Path::new(&dir).join("artwork.json"), json).unwrap();
            dir
        };
        let (c, d) = (more("C"), more("D"));
        shown.gallery.refresh();
        let there = |dir: &str| std::path::Path::new(dir).join("artwork.json").exists();
        let mut other = crate::held_artwork::Held::default();
        assert!(other.take(&c, &shown.gallery.locks));
        shown.gallery.deletes =
            crate::trash::Deletes::new(Box::new(|_| Err(crate::trash::Refused::CantTake("a test".into()))));
        shown.gallery.delete(vec![c.clone(), d.clone()]);
        let until = Instant::now() + Duration::from_secs(60);
        while shown.gallery.deletes.under_way() {
            assert!(Instant::now() < until, "never refused");
            std::thread::sleep(Duration::from_millis(20));
            shown.whole(Vec::new());
        }
        // OK clicked, wherever under the middle it is
        assert!(shown.gallery.elsewhere_alert.is_open(), "nothing is said");
        let middle = shown.size / 2.0;
        for y in 0..40 {
            let at = pos2(middle.x, middle.y + y as f32 * 6.0);
            if shown.gallery.elsewhere_alert.is_open() {
                shown.whole(vec![Event::PointerMoved(at), Shown::button(at, true)]);
                shown.whole(vec![Shown::button(at, false)]);
            }
        }
        assert!(!shown.gallery.elsewhere_alert.is_open(), "OK wasn't found");
        assert!(there(&c) && there(&d), "OK erased one");
        // asked about by name
        shown.whole(Vec::new());
        let asked = shown.gallery.refused_alert.asking().expect("asked about").message.clone();
        assert!(asked.starts_with("\u{201c}D\u{201d} couldn't"), "{asked}");
        assert!(there(&d));
        // (another refused with the question up)
        shown.gallery.refused.push(crate::trash::Doomed { dir: stack.clone(), name: "Pair".into() });
        shown.gallery.refused_answered(crate::alert::Answer::Action);
        assert!(!there(&d) && there(&c) && std::path::Path::new(&stack).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Deletes go to the system's trash (see `trash.rs`), so Select's Delete says that, not that it
    /// can't be undone as a tablet's does: for an artwork, and for an artwork with a stack.
    #[test]
    fn delete_says_deleted_artworks_go_to_the_system_s_trash() {
        let (mut shown, stack, root) = with_a_stack("told");
        let store = Arc::clone(&shown.gallery.store);
        let c = store.new_folder(None);
        std::fs::write(
            std::path::Path::new(&c).join("artwork.json"),
            r#"{"name":"C","document":{"width":64,"height":32}}"#,
        )
        .unwrap();
        shown.gallery.refresh();
        shown.gallery.selecting = true;
        shown.frame(Vec::new());
        let asked = |shown: &mut Shown, picked: &[&String]| {
            shown.gallery.picked = picked.iter().map(|d| (*d).clone()).collect();
            shown.gallery.act(SelectAction::Delete);
            let asked = shown.gallery.alert.asking().expect("Delete asks").clone();
            shown.gallery.alert = crate::alert::Alert::default();
            (asked.title, asked.message)
        };
        let words = crate::trash::DELETED_GO;
        assert_eq!(asked(&mut shown, &[&c]), ("Delete 1 artwork?".to_owned(), words.to_owned()));
        assert_eq!(
            asked(&mut shown, &[&stack, &c]),
            ("Delete 2 items?".to_owned(), format!("The stacks' artworks go with them, 3 artworks in all. {words}"))
        );
        assert!(!words.contains("undone"));
        #[cfg(windows)]
        assert!(words.contains("Recycle Bin"), "{words}");
        #[cfg(target_os = "macos")]
        assert!(words.contains("the Trash"), "{words}");
        assert!(std::path::Path::new(&c).exists(), "nothing goes before the answer");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// What the trash doesn't take stays, and once it was tried for a moment the app's own alert asks
    /// about all of it: Cancel (or a tap beside, or Escape) keeps it, Delete erases it for good.
    #[test]
    fn what_the_trash_does_not_take_is_kept_until_deleting_it_for_good_is_chosen() {
        use crate::alert::Answer;
        let (mut shown, stack, root) = with_a_stack("refused");
        let store = Arc::clone(&shown.gallery.store);
        let c = store.new_folder(None);
        let json = r#"{"name":"C","document":{"width":64,"height":32}}"#;
        std::fs::write(std::path::Path::new(&c).join("artwork.json"), json).unwrap();
        shown.gallery.refresh();
        let there = |dir: &str| std::path::Path::new(dir).join("artwork.json").exists();
        shown.gallery.deletes =
            crate::trash::Deletes::new(Box::new(|_| Err(crate::trash::Refused::CantTake("a test".into()))));
        let deleted = |shown: &mut Shown, dirs: &[&String]| {
            let ctx = shown.ctx.clone();
            shown.gallery.delete(dirs.iter().map(|d| (*d).clone()).collect());
            let until = Instant::now() + Duration::from_secs(60);
            while !shown.gallery.refused_alert.is_open() {
                assert!(Instant::now() < until, "never asked");
                std::thread::sleep(Duration::from_millis(20));
                shown.gallery.deleted(&ctx);
            }
            assert!(!shown.gallery.deletes.under_way());
            let asked = shown.gallery.refused_alert.asking().expect("asked about").message.clone();
            // as answering closes it
            shown.gallery.refused_alert = crate::alert::Alert::default();
            asked
        };
        let asked = deleted(&mut shown, &[&stack, &c]);
        assert!(asked.starts_with("2 items couldn't"), "{asked}");
        assert!(there(&c) && std::path::Path::new(&stack).exists(), "nothing goes before the answer");
        shown.gallery.refused_answered(Answer::Cancel);
        shown.gallery.deleted(&shown.ctx.clone());
        assert!(!shown.gallery.refused_alert.is_open(), "kept, and not asked again");
        assert!(there(&c) && shown.gallery.entries.len() == 2);
        // chosen: gone for good, only that one
        let asked = deleted(&mut shown, &[&c]);
        assert!(asked.starts_with("\u{201c}C\u{201d} couldn't"), "{asked}");
        shown.gallery.refused_answered(Answer::Action);
        assert!(!there(&c) && std::path::Path::new(&stack).exists());
        assert_eq!(shown.gallery.entries.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Selecting, a drag picks what it covers, and held near the foot it scrolls on and picks what
    /// comes, until it is let go; Shift picks from the last tapped, Ctrl one more or fewer; another
    /// size shows more or fewer side by side.
    #[test]
    fn a_drag_picks_all_it_covers_and_scrolls_on_held_at_the_foot() {
        let (mut shown, _, root) = with_a_stack("band");
        let store = Arc::clone(&shown.gallery.store);
        for i in 0..40 {
            let dir = store.new_folder(None);
            let kept = format!(r#"{{"name":"Test {i}","document":{{"width":64,"height":64}}}}"#);
            std::fs::write(std::path::Path::new(&dir).join("artwork.json"), kept).unwrap();
        }
        shown.gallery.refresh();
        shown.gallery.selecting = true;
        shown.frame(Vec::new());
        let all = shown.gallery.entries.len();
        let first = shown.gallery.drawn_cells[0].1.center();
        let foot = pos2(shown.size.x - 20.0, shown.size.y - 10.0);
        let seen = shown.gallery.drawn_cells.len();
        assert!(seen < all);
        // over the first two alone
        let second = shown.gallery.drawn_cells[1].1.center();
        shown.frame(vec![Event::PointerMoved(first), Shown::button(first, true)]);
        shown.frame(vec![Event::PointerMoved(first.lerp(second, 0.5))]);
        shown.frame(vec![Event::PointerMoved(second)]);
        shown.frame(vec![Event::PointerMoved(second)]);
        assert_eq!(shown.gallery.picked.len(), 2);
        // held at the foot: it goes on to the last
        shown.frame(vec![Event::PointerMoved(foot)]);
        shown.frame(Vec::new());
        let at_once = shown.gallery.picked.len();
        assert!(at_once < all);
        for _ in 0..600 {
            shown.frame(Vec::new());
        }
        assert_eq!(shown.gallery.picked.len(), all, "all of them, from {at_once}");
        // (a pen's pointer goes as it lifts)
        shown.frame(vec![Shown::button(foot, false), Event::PointerGone]);
        shown.frame(Vec::new());
        assert!(shown.gallery.band.is_none() && shown.gallery.picked.len() == all);
        shown.gallery.end_selecting();
        let dir = |shown: &Shown, i: usize| entry_dir(&shown.gallery.entries[i]).to_owned();
        let (ctrl, shift) = (egui::Modifiers::COMMAND, egui::Modifiers::SHIFT);
        let (three, seven, one) = (dir(&shown, 3), dir(&shown, 7), dir(&shown, 1));
        shown.gallery.pick_tapped(&three, ctrl);
        assert!(shown.gallery.selecting);
        shown.gallery.pick_tapped(&seven, shift);
        assert_eq!(shown.gallery.picked.len(), 5);
        shown.gallery.pick_tapped(&one, ctrl);
        shown.gallery.pick_tapped(&seven, ctrl);
        assert_eq!(shown.gallery.picked.len(), 5);
        shown.gallery.columns = 8;
        shown.frame(Vec::new());
        assert_eq!(shown.gallery.laid.0, 8);
        shown.gallery.columns = 2;
        shown.frame(Vec::new());
        assert_eq!(shown.gallery.laid.0, 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn selecting_picks_a_stack_with_artworks_and_stacks_them_all_in_it() {
        let (mut shown, stack, root) = with_a_stack("pick");
        // a loose artwork after the stack
        let store = Arc::clone(&shown.gallery.store);
        let c = store.new_folder(None);
        std::fs::write(
            std::path::Path::new(&c).join("artwork.json"),
            r#"{"name":"C","document":{"width":64,"height":32}}"#,
        )
        .unwrap();
        store.move_entry(c.clone(), 1, None);
        shown.gallery.refresh();
        shown.gallery.selecting = true;
        shown.frame(Vec::new());
        let cell_of = |shown: &Shown, dir: &str| {
            shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).map(|(_, c)| *c).unwrap()
        };
        // a tap on the stack picks it, as a tap on an artwork does
        shown.click(cell_of(&shown, &stack).center());
        shown.click(cell_of(&shown, &c).center());
        assert_eq!(shown.gallery.picked, [stack.clone(), c.clone()]);
        assert!(shown.gallery.can(SelectAction::Stack));
        assert!(shown.gallery.can(SelectAction::Delete));
        // Preview and Share take the stack's artworks with the loose one
        let names: Vec<String> = shown.gallery.pick().artworks.into_iter().map(|a| a.name).collect();
        assert_eq!(names, ["A", "B", "C"]);
        // Stack: the stack takes the artwork in, keeping its name
        shown.gallery.act(SelectAction::Stack);
        let shown_now: Vec<String> = store
            .list(None)
            .iter()
            .map(|e| match e {
                GalleryEntry::Artwork { artwork } => artwork.name.clone(),
                GalleryEntry::Stack { name, artworks, .. } => format!("{name}{}", artworks.len()),
            })
            .collect();
        assert_eq!(shown_now, ["Pair3"]);
        assert!(!shown.gallery.selecting);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_artwork_rested_on_the_way_back_is_carried_out_of_its_stack_into_the_gallery() {
        let (mut shown, stack, root) = with_a_stack("out");
        // a third artwork, loose in the gallery after the stack
        let store = Arc::clone(&shown.gallery.store);
        let c = store.new_folder(None);
        std::fs::write(
            std::path::Path::new(&c).join("artwork.json"),
            r#"{"name":"C","document":{"width":64,"height":32}}"#,
        )
        .unwrap();
        store.move_entry(c.clone(), 1, None);
        shown.gallery.refresh();
        // into the stack
        shown.gallery.stack = Some((stack.clone(), "Pair".into()));
        shown.gallery.refresh();
        // a new area shows from its second frame
        shown.page(Vec::new());
        shown.page(Vec::new());
        let (b, cell) = shown
            .gallery
            .drawn_cells
            .iter()
            .find_map(|(e, c)| match e {
                GalleryEntry::Artwork { artwork } if artwork.name == "B" => Some((artwork.dir.clone(), *c)),
                _ => None,
            })
            .unwrap();
        // held still, it lifts
        let at = cell.center();
        shown.page(vec![Event::PointerMoved(at), Shown::button(at, true)]);
        shown.wait_at(at, HOLD_S + 0.1);
        assert_eq!(shown.gallery.lifted.as_ref().map(|l| l.0.as_str()), Some(b.as_str()));
        // onto the way back (the stack's title): lit, and still in the stack until it has rested
        let way_back = pos2(120.0, 32.0);
        shown.wait_at(way_back, 0.3);
        assert!(shown.gallery.stack.is_some());
        assert_eq!(shown.gallery.rest.resting_on(), Some(""));
        // rested long enough: the gallery, the artwork still held
        shown.wait_at(way_back, 0.4);
        assert!(shown.gallery.stack.is_none(), "the gallery opens");
        assert!(shown.gallery.lifted.is_some(), "the drag goes on");
        // let go after C (the gallery's last cell, on its right half): out of the stack, there
        shown.wait_at(way_back, 0.5);
        let last = shown
            .gallery
            .drawn_cells
            .iter()
            .find_map(|(e, c)| matches!(e, GalleryEntry::Artwork { artwork } if artwork.name == "C").then_some(*c))
            .unwrap();
        let drop = pos2(last.right() - 10.0, last.bottom() - 10.0);
        shown.wait_at(drop, 0.2);
        shown.page(vec![Shown::button(drop, false)]);
        let names: Vec<String> = store
            .list(None)
            .iter()
            .map(|e| match e {
                GalleryEntry::Artwork { artwork } => artwork.name.clone(),
                GalleryEntry::Stack { name, artworks, .. } => format!("{name}{}", artworks.len()),
            })
            .collect();
        assert_eq!(names, ["Pair1", "C", "B"]);
        assert!(!std::path::Path::new(&b).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_artwork_let_go_on_the_way_back_goes_to_the_front_of_the_gallery() {
        let (mut shown, stack, root) = with_a_stack("back");
        shown.gallery.stack = Some((stack.clone(), "Pair".into()));
        shown.gallery.refresh();
        // a new area shows from its second frame
        shown.page(Vec::new());
        shown.page(Vec::new());
        let cell = shown.gallery.drawn_cells.last().map(|(_, c)| *c).unwrap();
        let at = cell.center();
        shown.page(vec![Event::PointerMoved(at), Shown::button(at, true)]);
        shown.wait_at(at, HOLD_S + 0.1);
        assert!(shown.gallery.lifted.is_some());
        // let go at once on the way back
        let way_back = pos2(120.0, 32.0);
        shown.wait_at(way_back, 0.1);
        shown.page(vec![Shown::button(way_back, false)]);
        let store = Arc::clone(&shown.gallery.store);
        let first = store.list(None).into_iter().next();
        assert!(matches!(first, Some(GalleryEntry::Artwork { artwork }) if artwork.name == "B"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_narrow_window_puts_the_buttons_under_more_beside_a_whole_title() {
        let (mut shown, _stack, root) = with_a_stack("narrow");
        // as wide as a phone upright
        shown.size = vec2(400.0, 800.0);
        shown.page(Vec::new());
        shown.page(Vec::new());
        let fit = shown.gallery.header_fit.clone().unwrap();
        assert_eq!(fit.buttons.iter().map(|b| b.action).collect::<Vec<_>>(), [GalleryAction::More]);
        assert_eq!(fit.more, [GalleryAction::Select, GalleryAction::Import, GalleryAction::Photo]);
        assert_eq!(fit.title_scale, 1.0, "the name fits whole beside More and +");
        // More opens its list, inside the window
        let more = shown.gallery.more_button;
        assert!(more.left() > 0.0 && more.right() < 400.0 - 20.0 - 44.0);
        shown.page(vec![Event::PointerMoved(more.center()), Shown::button(more.center(), true)]);
        shown.page(vec![Shown::button(more.center(), false)]);
        assert!(shown.gallery.more_open);
        // as wide as a tablet: Select, Import and Photo, as always
        shown.gallery.more_open = false;
        shown.size = vec2(1200.0, 900.0);
        shown.page(Vec::new());
        let fit = shown.gallery.header_fit.clone().unwrap();
        assert_eq!(fit.buttons.len(), 3);
        assert!(fit.more.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn share_formats_go_where_there_is_room_and_point_at_the_pill() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0));
        let size = vec2(260.0, 515.0);
        // a pill on the left: the list on its right, its arrow at the pill's middle
        let pill = Rect::from_min_size(pos2(40.0, 300.0), vec2(94.0, 56.0));
        let (rect, arrow_y, right) = formats_beside(pill, screen, size);
        assert!(right);
        assert_eq!(rect.left(), pill.right() + 2.0);
        assert!((rect.top() + arrow_y - pill.center().y).abs() < 0.01);
        // a pill near the right edge: on its left, its right end 2 off the pill
        let pill = Rect::from_min_size(pos2(1300.0, 300.0), vec2(94.0, 56.0));
        let (rect, _, right) = formats_beside(pill, screen, size);
        assert!(!right);
        assert!((rect.right() - (pill.left() - 2.0)).abs() < 0.01);
        // a pill at the very top: kept 2 inside, the arrow no nearer its end than the corner allows
        let pill = Rect::from_min_size(pos2(40.0, 0.0), vec2(94.0, 20.0));
        let (rect, arrow_y, _) = formats_beside(pill, screen, size);
        assert_eq!(rect.top(), 2.0);
        assert!(arrow_y >= crate::panel::POPOVER_CORNER + crate::panel::ARROW_HEIGHT);
    }
}
