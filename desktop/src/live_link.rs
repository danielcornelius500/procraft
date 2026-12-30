//! Live link: the artwork's picture kept in a file as it is painted, for another app to show (a
//! material in Blender, by the add-on in `tools/blender`). Each artwork's file is kept with the
//! preferences. A little after a change, once the pointer is up, the picture is written on a thread
//! of its own; nothing is done for an artwork without one.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use procraft_core::CanvasSession;

/// How long after the last change the picture is written.
const SETTLED: Duration = Duration::from_millis(350);
/// How long until it is tried again, while something was under way.
const AGAIN: Duration = Duration::from_millis(400);

#[derive(Default)]
pub struct LiveLink {
    path: Option<PathBuf>,
    /// The edits last seen, and since when; those the file has.
    seen: Option<(u64, Instant)>,
    written: Option<u64>,
    writing: Option<(u64, Receiver<Result<bool, String>>)>,
    not_before: Option<Instant>,
    /// It couldn't be written: said once.
    failed: bool,
}

/// What came of following the artwork this frame.
#[derive(Debug, PartialEq, Eq)]
pub enum Followed {
    Nothing,
    /// It couldn't be written, the first time since it last could.
    Failed(String),
}

impl LiveLink {
    pub fn on(path: Option<PathBuf>) -> LiveLink {
        LiveLink { path, ..LiveLink::default() }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Whether the picture of `edits` is to be written now, `pressed` while the pointer is down; or
    /// how long until it may be.
    fn due(&mut self, edits: u64, pressed: bool, now: Instant) -> Result<(), Option<Duration>> {
        if self.path.is_none() {
            return Err(None);
        }
        if self.seen.is_none_or(|(e, _)| e != edits) {
            self.seen = Some((edits, now));
        }
        if self.written == Some(edits) || self.writing.is_some() {
            return Err(None);
        }
        let since = self.seen.map_or(now, |(_, at)| at);
        // (one linked just now is written at once)
        let at = if self.written.is_none() { since } else { since + SETTLED };
        let at = self.not_before.map_or(at, |t| t.max(at));
        if pressed {
            return Err(Some(SETTLED));
        }
        if now < at { Err(Some(at - now)) } else { Ok(()) }
    }

    /// The artwork is left: what its file hasn't yet is written, the app going on meanwhile.
    pub fn leave(&mut self, session: &Arc<CanvasSession>) {
        // (it goes on being followed where the person stays with it after all)
        let left = std::mem::replace(self, LiveLink::on(self.path.clone()));
        let (Some(path), edits) = (left.path, session.edits()) else { return };
        if left.written == Some(edits) {
            return;
        }
        let session = Arc::clone(session);
        crate::files::write_meanwhile(false, move || {
            // (one being written now goes first)
            if left.writing.is_some_and(|(of, done)| done.recv() == Ok(Ok(true)) && of == edits) {
                return;
            }
            if let Err(e) = crate::files::once_idle(|| session.write_live_picture(&path)) {
                log::warn!("the live link's last picture couldn't be written: {e}");
            }
        });
    }

    /// Follows `session` for a frame.
    pub fn follow(&mut self, ctx: &egui::Context, session: &Arc<CanvasSession>) -> Followed {
        let Some(path) = self.path.clone() else { return Followed::Nothing };
        let now = Instant::now();
        let mut said = Followed::Nothing;
        if let Some((edits, done)) = &self.writing {
            let came = match done.try_recv() {
                Ok(came) => Some(came),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("it stopped".to_owned())),
            };
            match came {
                None => {}
                Some(Ok(true)) => {
                    self.written = Some(*edits);
                    (self.writing, self.failed, self.not_before) = (None, false, None);
                }
                Some(Ok(false)) => (self.writing, self.not_before) = (None, Some(now + AGAIN)),
                Some(Err(why)) => {
                    log::warn!("the live link's picture couldn't be written: {why}");
                    if !std::mem::replace(&mut self.failed, true) {
                        said = Followed::Failed(why);
                    }
                    // (tried again at the next change)
                    self.written = Some(*edits);
                    self.writing = None;
                }
            }
        }
        let pressed = ctx.input(|i| i.pointer.any_down() || i.any_touches());
        let edits = session.edits();
        match self.due(edits, pressed, now) {
            Ok(()) => {
                let (send, done) = channel();
                let (session, ctx) = (Arc::clone(session), ctx.clone());
                let started = std::thread::Builder::new().name("live link".into()).spawn(move || {
                    let _ = send.send(session.write_live_picture(&path).map_err(|e| e.to_string()));
                    ctx.request_repaint();
                });
                if started.is_ok() {
                    self.writing = Some((edits, done));
                }
            }
            Err(Some(wait)) => ctx.request_repaint_after(wait),
            Err(None) => {}
        }
        said
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_written_once_a_change_has_settled_and_not_again_until_the_next() {
        let mut link = LiveLink::on(Some(PathBuf::from("a.png")));
        let start = Instant::now();
        assert_eq!(link.due(1, false, start), Ok(()), "as it is linked");
        link.written = Some(1);
        assert_eq!(link.due(1, false, start + SETTLED * 9), Err(None));
        let changed = start + SETTLED * 10;
        assert_eq!(link.due(2, false, changed), Err(Some(SETTLED)));
        assert!(link.due(2, true, changed + SETTLED * 2).is_err(), "not while pressed");
        assert_eq!(link.due(3, false, changed + SETTLED / 2), Err(Some(SETTLED)), "still changing");
        assert_eq!(link.due(3, false, changed + SETTLED * 2), Ok(()));
        assert_eq!(LiveLink::on(None).due(5, false, start), Err(None), "none for no file");
    }
}
