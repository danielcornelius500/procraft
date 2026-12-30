//! When the gallery's artworks were painted: the day and time under each one's name, and, the pointer
//! resting on one, a small card of when it was begun and last changed, its size and the time spent
//! on it (read from its folder then, once).

use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, Local, TimeZone, Timelike};
use egui::{Align2, Color32, Id, Order, Pos2, Rect, Stroke, pos2, vec2};
use procraft_core::{ArtworkInfo, GalleryArtwork, message, tr, trf};

use crate::look::{Themed, Weight, argb, text};

/// How long the pointer rests on an artwork before its card shows.
const REST: Duration = Duration::from_millis(650);
/// A cell narrower than this shows the day without the time.
const ROOMY: f32 = 172.0;
const CARD: Themed = Themed(0xF22A_2A2C, 0xF7FF_FFFF);
const EDGE: Themed = Themed(0xFF48_484A, 0x1F00_0000);
const FAINT: Themed = Themed(0xFF9A_9A9E, 0xFF6A_6A6E);
const INK: Themed = Themed(0xFFE8_E8EA, 0xFF1C_1C1E);
const ROW: f32 = 22.0;

const MONTHS: [&str; 12] = [
    message!("January"),
    message!("February"),
    message!("March"),
    message!("April"),
    message!("May"),
    message!("June"),
    message!("July"),
    message!("August"),
    message!("September"),
    message!("October"),
    message!("November"),
    message!("December"),
];

fn local(ms: i64) -> Option<DateTime<Local>> {
    (ms > 0).then(|| Local.timestamp_millis_opt(ms).single()).flatten()
}

fn clock(time: &DateTime<Local>) -> String {
    format!("{} {}", time.format("%-I:%M"), if time.hour() < 12 { tr("AM") } else { tr("PM") })
}

fn day(time: &DateTime<Local>, now: &DateTime<Local>) -> String {
    let ago = now.date_naive().signed_duration_since(time.date_naive()).num_days();
    match ago {
        0 => tr("Today").to_owned(),
        1 => tr("Yesterday").to_owned(),
        _ => {
            let month = MONTHS.get(time.month0() as usize).map_or("", |month| tr(month));
            trf("{0} {1}, {2}", &[("0", &month), ("1", &time.day()), ("2", &time.year())])
        }
    }
}

/// The moment `ms` as it stands under an artwork whose cell is `width` wide, `now` being now: "Today,
/// 3:15 PM", or the day alone where there's little room; none if it isn't known.
fn under(ms: i64, now: &DateTime<Local>, width: f32) -> Option<String> {
    let time = local(ms)?;
    let day = day(&time, now);
    Some(if width < ROOMY { day } else { format!("{day}, {}", clock(&time)) })
}

pub fn line(ms: i64, width: f32) -> Option<String> {
    under(ms, &Local::now(), width)
}

fn spent(ms: u64) -> String {
    let minutes = ms / 60_000;
    match (minutes / 60, minutes % 60) {
        (0, 0) => tr("Under a minute").to_owned(),
        (0, m) => trf("{0} min", &[("0", &m)]),
        (h, m) => trf("{0} h {1} min", &[("0", &h), ("1", &m)]),
    }
}

struct Rested {
    dir: String,
    since: Instant,
    at: Pos2,
    about: Option<Option<ArtworkInfo>>,
}

/// The card of the artwork the pointer rests on.
#[derive(Default)]
pub struct DateCard {
    on: Option<Rested>,
}

impl DateCard {
    /// The pointer is on artwork `over` this frame, or on none (or doing something else).
    pub fn follow(&mut self, ctx: &egui::Context, screen: Rect, over: Option<&GalleryArtwork>) {
        let pointer = ctx.input(|i| i.pointer.hover_pos().filter(|_| !i.pointer.any_down() && !i.any_touches()));
        let (Some(a), Some(at)) = (over, pointer) else {
            self.on = None;
            return;
        };
        // (moved, it has not rested yet; shown already, it stays until the artwork is left)
        let still = |r: &Rested| r.dir == a.dir && (r.about.is_some() || r.at.distance(at) < 4.0);
        if !self.on.as_ref().is_some_and(still) {
            self.on = Some(Rested { dir: a.dir.clone(), since: Instant::now(), at, about: None });
        }
        let Some(rested) = &mut self.on else { return };
        let waited = rested.since.elapsed();
        if waited < REST {
            ctx.request_repaint_after(REST - waited);
            return;
        }
        let about = rested.about.get_or_insert_with(|| procraft_core::artwork_about(&a.dir)).clone();
        let whole = |ms: i64| {
            local(ms).map_or_else(|| "\u{2014}".to_owned(), |t| format!("{}, {}", day(&t, &Local::now()), clock(&t)))
        };
        let made = about.as_ref().and_then(|i| i64::try_from(i.created_ms).ok()).filter(|&ms| ms > 0);
        let mut rows = vec![
            (tr("Modified"), whole(a.modified_ms)),
            (tr("Created"), whole(made.unwrap_or(0))),
            (tr("Size"), format!("{} \u{d7} {}px", a.width, a.height)),
        ];
        if let Some(info) = about.filter(|i| i.tracked_ms > 0) {
            rows.push((tr("Time spent"), spent(info.tracked_ms)));
        }
        let size = vec2(262.0, 18.0 + ROW * rows.len() as f32);
        let from = rested.at + vec2(14.0, 18.0);
        let left = crate::panel::within(from.x, screen.left() + 6.0, screen.right() - 6.0 - size.x);
        let top = if from.y + size.y > screen.bottom() - 6.0 { rested.at.y - 10.0 - size.y } else { from.y };
        let rect = Rect::from_min_size(pos2(left, top), size);
        let area = egui::Area::new(Id::unique("gallery dates")).order(Order::Tooltip).interactable(false);
        area.fixed_pos(rect.min).show(ctx, |ui| {
            ui.set_min_size(size);
            let painter = ui.painter();
            painter.rect_filled(rect.translate(vec2(0.0, 2.0)).expand(1.0), 13, Color32::from_black_alpha(0x40));
            painter.rect_filled(rect, 12, argb(CARD));
            painter.rect_stroke(rect, 12, Stroke::new(1.0, argb(EDGE)), egui::StrokeKind::Inside);
            for (i, (name, value)) in rows.iter().enumerate() {
                let y = rect.top() + 9.0 + ROW * (i as f32 + 0.5);
                let (l, r) = (pos2(rect.left() + 14.0, y), pos2(rect.right() - 14.0, y));
                text(painter, l, Align2::LEFT_CENTER, name, 12.0, Weight::Regular, argb(FAINT));
                text(painter, r, Align2::RIGHT_CENTER, value, 12.0, Weight::Medium, argb(INK));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_reads_as_today_yesterday_or_its_day_with_the_time_where_it_fits() {
        let at = |d, h, m| Local.with_ymd_and_hms(2026, 12, d, h, m, 0).single().unwrap();
        let now = at(30, 9, 0);
        let line = |t: DateTime<Local>, width| under(t.timestamp_millis(), &now, width).unwrap();
        assert_eq!(line(at(30, 0, 5), 300.0), "Today, 12:05 AM");
        assert_eq!(line(at(29, 23, 59), 300.0), "Yesterday, 11:59 PM");
        assert_eq!(line(at(3, 15, 7), 300.0), "December 3, 2026, 3:07 PM");
        assert_eq!(line(at(3, 15, 7), 120.0), "December 3, 2026");
        assert_eq!(under(0, &now, 300.0), None);
        assert_eq!((spent(20_000), spent(59 * 60_000)), ("Under a minute".to_owned(), "59 min".to_owned()));
        assert_eq!(spent(125 * 60_000), "2 h 5 min");
    }
}
