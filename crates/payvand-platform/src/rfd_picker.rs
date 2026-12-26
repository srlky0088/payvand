//! Native file dialogs via the `rfd` crate (Phase 1 desktop picker).
//!
//! Dialog calls are blocking and must run on the UI thread; the GUI
//! invokes the picker from its event-loop callbacks, satisfying that
//! requirement on desktop backends. A dismissed dialog maps to
//! `Ok(None)` ("user cancelled"), never to a fabricated path.

use super::{NativeFilePicker, PlatformError};
use std::path::{Path, PathBuf};

/// File picker backed by native OS dialogs.
#[derive(Debug, Default)]
pub struct RfdFilePicker;

impl NativeFilePicker for RfdFilePicker {
    fn open_pdf(&self) -> Result<Option<PathBuf>, PlatformError> {
        Ok(rfd::FileDialog::new()
            .add_filter("PDF document", &["pdf"])
            .pick_file())
    }

    fn open_identity_file(&self) -> Result<Option<PathBuf>, PlatformError> {
        Ok(rfd::FileDialog::new()
            .add_filter("PKCS#12 identity", &["p12", "pfx"])
            .pick_file())
    }

    fn save_pdf(
        &self,
        suggested_name: &str,
        source: &Path,
    ) -> Result<Option<PathBuf>, PlatformError> {
        let Some(destination) = rfd::FileDialog::new()
            .set_file_name(suggested_name)
            .save_file()
        else {
            return Ok(None);
        };
        std::fs::copy(source, &destination).map_err(|err| {
            PlatformError::Failed(format!("cannot write signed PDF copy: {err}"))
        })?;
        Ok(Some(destination))
    }
}
