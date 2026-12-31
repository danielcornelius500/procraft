//! Artworks saved as files in a folder the person chose: each a .procraft file named after it, kept up
//! to date a while after it is changed and as it is left. The app's own gallery stays as it is: these
//! are the artworks where they can be seen, copied and backed up.
//!
//! Which file is which artwork's is noted beside the app's settings. A file the app didn't write, or
//! that something else changed since, is never written over: the artwork gets a file beside it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use procraft_core::CanvasSession;

const NOTES: &str = "saved-files";
/// How long the artwork is left alone before it is written, and how long between writes.
const SETTLED: Duration = Duration::from_secs(8);
const BETWEEN: Duration = Duration::from_secs(60);

/// A file as it was when the app last wrote it.
#[derive(Clone, Debug, PartialEq)]
struct Written {
    file: PathBuf,
    size: u64,
    modified_ms: u64,
}

fn stamp(file: &Path) -> Option<(u64, u64)> {
    let facts = std::fs::metadata(file).ok()?;
    let when = facts.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((facts.len(), u64::try_from(when.as_millis()).ok()?))
}

impl Written {
    fn of(file: PathBuf) -> Option<Written> {
        let (size, modified_ms) = stamp(&file)?;
        Some(Written { file, size, modified_ms })
    }

    /// It is there as the app left it.
    fn stands(&self) -> bool {
        stamp(&self.file) == Some((self.size, self.modified_ms))
    }
}

type Notes = BTreeMap<String, Written>;

/// The notes as kept: a line for each artwork, its folder, its file, that one's size and time.
fn notes_of(kept: &str) -> Notes {
    let line = |line: &str| {
        let mut parts = line.split('\t');
        let (artwork, file) = (parts.next()?.to_owned(), PathBuf::from(parts.next()?));
        let (size, modified_ms) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        Some((artwork, Written { file, size, modified_ms }))
    };
    kept.lines().filter_map(line).collect()
}

fn kept_as(notes: &Notes) -> String {
    let line = |(a, w): (&String, &Written)| format!("{a}\t{}\t{}\t{}\n", w.file.display(), w.size, w.modified_ms);
    notes.iter().map(line).collect()
}

fn read_notes() -> Notes {
    notes_of(&crate::kept_files::read(NOTES).unwrap_or_default())
}

/// Where in `folder` the artwork named `name` goes: the file it has there, if that is as it was
/// written (renamed with the artwork), else one of its own that nothing has.
fn place(folder: &Path, name: &str, had: Option<&Written>) -> PathBuf {
    let name = procraft_core::export_file_name(name.to_owned(), false);
    let mine = had.filter(|w| w.file.parent() == Some(folder) && w.stands());
    let named = |n: u32| {
        let number = if n > 1 { format!(" {n}") } else { String::new() };
        folder.join(format!("{name}{number}.procraft"))
    };
    (1..10_000).map(named).find(|p| mine.is_some_and(|w| w.file == *p) || !p.exists()).unwrap_or_else(|| named(10_000))
}

/// Writes the artwork kept in `artwork` into `folder`; false while something is under way on it.
/// With its time-lapse where it is `left`: reading that holds up its recording.
fn write(session: &CanvasSession, artwork: &str, folder: &Path, left: bool) -> Result<bool, String> {
    // (one at a time: the notes are one file)
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if !folder.is_dir() {
        return Err(format!("{} can't be reached", folder.display()));
    }
    let mut notes = read_notes();
    let had = notes.get(artwork).cloned();
    let to = place(folder, &session.name(), had.as_ref());
    let time_lapse = left.then(|| crate::timelapse::for_package(artwork));
    let path = to.to_string_lossy().into_owned();
    if session.model_info().is_some() {
        session.export_model_artwork(artwork.to_owned(), path).map_err(|e| e.to_string())?;
    } else if !session.write_quietly(path, crate::files::seed(), time_lapse).map_err(|e| e.to_string())? {
        return Ok(false);
    }
    // the file it had under the name it had, there as the app left it, goes with the old name
    if let Some(old) = had.filter(|w| w.file != to && w.file.parent() == Some(folder) && w.stands())
        && let Err(e) = std::fs::remove_file(&old.file)
    {
        log::warn!("{} couldn't be renamed: {e}", old.file.display());
    }
    if let Some(now) = Written::of(to) {
        notes.insert(artwork.to_owned(), now);
        crate::kept_files::keep(NOTES, &kept_as(&notes));
    }
    Ok(true)
}

#[derive(Default)]
pub struct SaveFolder {
    folder: Option<PathBuf>,
    /// The artwork open, by its folder in the gallery, and its edits when they were last written,
    /// or it was opened.
    artwork: Option<String>,
    written: Option<u64>,
    seen: Option<(u64, Instant)>,
    last: Option<Instant>,
    writing: Option<(u64, Receiver<Result<bool, String>>)>,
    failed: bool,
}

impl SaveFolder {
    /// Artwork `artwork` is open, with `edits`: into `folder` it goes as it changes, or at once if it
    /// has no file there.
    pub fn open(folder: Option<PathBuf>, artwork: Option<String>, edits: u64) -> SaveFolder {
        let there = match (&folder, &artwork) {
            (Some(folder), Some(artwork)) => {
                read_notes().get(artwork).is_some_and(|w| w.file.parent() == Some(folder) && w.file.exists())
            }
            _ => false,
        };
        SaveFolder { folder, artwork, written: there.then_some(edits), ..SaveFolder::default() }
    }

    /// Follows the artwork for a frame; what went wrong, the first time since it last could be written.
    pub fn follow(&mut self, ctx: &egui::Context, session: &Arc<CanvasSession>) -> Option<String> {
        let (Some(folder), Some(artwork)) = (self.folder.clone(), self.artwork.clone()) else { return None };
        let now = Instant::now();
        let mut said = None;
        if let Some((edits, done)) = &self.writing {
            match done.try_recv() {
                Err(TryRecvError::Empty) => return None,
                Ok(Ok(true)) => (self.written, self.failed) = (Some(*edits), false),
                Ok(Ok(false)) => {}
                Ok(Err(why)) => {
                    log::warn!("the artwork couldn't be saved to its folder: {why}");
                    said = (!std::mem::replace(&mut self.failed, true)).then_some(why);
                }
                Err(TryRecvError::Disconnected) => {}
            }
            self.writing = None;
            self.last = Some(now);
        }
        let edits = session.edits();
        if self.seen.is_none_or(|(e, _)| e != edits) {
            self.seen = Some((edits, now));
        }
        if self.written == Some(edits) || ctx.input(|i| i.pointer.any_down()) {
            return said;
        }
        let from = self.seen.map_or(now, |(_, at)| at + SETTLED);
        let from = self.last.map_or(from, |at| from.max(at + BETWEEN));
        if now < from {
            ctx.request_repaint_after(from - now);
            return said;
        }
        self.writing = Some((edits, self.begin(session, folder, artwork, false)));
        said
    }

    fn begin(
        &self,
        session: &Arc<CanvasSession>,
        folder: PathBuf,
        artwork: String,
        left: bool,
    ) -> Receiver<Result<bool, String>> {
        let (send, done) = channel();
        let session = Arc::clone(session);
        crate::files::write_meanwhile(false, move || {
            let write = || write(&session, &artwork, &folder, left);
            let _ = send.send(if left { crate::files::once_idle(write) } else { write() });
        });
        done
    }

    /// The artwork is left: written as it is now, the app waiting for it only as it ends.
    pub fn leave(&mut self, session: &Arc<CanvasSession>) {
        // (it goes on being followed where the person stays with it after all)
        let (folder, artwork) = (self.folder.clone(), self.artwork.clone());
        let left = std::mem::replace(self, SaveFolder { folder, artwork, ..SaveFolder::default() });
        if let (Some(folder), Some(artwork)) = (&left.folder, &left.artwork)
            && left.written != Some(session.edits())
        {
            left.begin(session, folder.clone(), artwork.clone(), true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_artwork_keeps_its_own_file_and_never_takes_another_s() {
        let folder = std::env::temp_dir().join(format!("procraft-save-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let file = |n: &str| folder.join(n);
        assert_eq!(place(&folder, "Cat", None), file("Cat.procraft"));
        std::fs::write(file("Cat.procraft"), "one").unwrap();
        // someone else's by that name is left alone
        assert_eq!(place(&folder, "Cat", None), file("Cat 2.procraft"));
        // its own is written again, or under its new name
        let mine = Written::of(file("Cat.procraft")).unwrap();
        assert_eq!(place(&folder, "Cat", Some(&mine)), file("Cat.procraft"));
        assert_eq!(place(&folder, "Dog", Some(&mine)), file("Dog.procraft"));
        let notes = Notes::from([("art".to_owned(), mine.clone())]);
        assert_eq!(notes_of(&kept_as(&notes)), notes);
        // changed since by something else, it is no longer
        std::fs::write(file("Cat.procraft"), "longer").unwrap();
        assert_eq!(place(&folder, "Cat", Some(&mine)), file("Cat 2.procraft"));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
