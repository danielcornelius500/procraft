//! The artwork kept as a picture file another app watches (Blender's materials, by the add-on in
//! `tools/blender`): written again as the artwork changes, quietly, and only while nothing is under
//! way that writing it would end. (The desktop's; not in the apps' bindings.)

use std::fs;
use std::path::Path;

use crate::project::{proof_table, straighten, write_atomically, write_png};
use crate::{CanvasSession, MobileError};

impl CanvasSession {
    /// The artwork as a layered package at `path` (as [`Self::export_package`]), quietly: false, nothing
    /// written, while something it would end is under way.
    pub fn write_quietly(
        &self,
        path: String,
        seed: u64,
        time_lapse: Option<crate::PackageTimeLapse>,
    ) -> Result<bool, MobileError> {
        self.export_package_when(path, seed, time_lapse, true)
    }

    /// Writes the picture as it shows, full size with its transparency, to `path` as a PNG, whole or
    /// not at all; on a model, each texture set's maps into folder `path`. False, nothing written,
    /// while a stroke or something else is under way. Off the window's thread: it is held only while
    /// the picture is read back.
    pub fn write_live_picture(&self, path: &Path) -> Result<bool, MobileError> {
        let model = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            if !st.idle() {
                return Ok(false);
            }
            if st.scene.is_none() {
                st.settle();
                let (w, h) = (st.doc.width(), st.doc.height());
                let (icc, proof) = (st.doc.picture_icc(), proof_table(&st.doc));
                let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else { return Ok(false) };
                canvas.render_finished(gpu, &mut st.doc);
                let read = canvas.read_composite(gpu);
                Some((w, h, icc, proof, read))
            } else {
                None
            }
        };
        let Some((w, h, icc, proof, read)) = model else {
            return self.export_model_textures(path.to_string_lossy().into_owned()).map(|_| true);
        };
        let mut picture = read.map_err(|e| crate::project::file_error(crate::message!("reading the picture"), e))?;
        straighten(&mut picture);
        if let Some(table) = proof {
            table.apply_rgba(&mut picture, false);
        }
        if let Some(dir) = path.parent() {
            // (gone with a memory stick, say: said, not made anew somewhere else)
            fs::metadata(dir).map_err(|e| crate::project::file_error(crate::message!("saving"), e))?;
        }
        write_atomically(path, |p| write_png(p, w, h, &picture, &icc))?;
        Ok(true)
    }
}
