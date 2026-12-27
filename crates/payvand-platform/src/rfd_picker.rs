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
        copy_signed_pdf(source, &destination)?;
        Ok(Some(destination))
    }
}

/// Copy the signed PDF to the user-chosen destination.
///
/// # Errors
/// [`PlatformError::Failed`] when the copy cannot be completed.
fn copy_signed_pdf(source: &Path, destination: &Path) -> Result<(), PlatformError> {
    std::fs::copy(source, destination)
        .map_err(|err| PlatformError::Failed(format!("cannot write signed PDF copy: {err}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_signed_pdf_writes_destination() {
        let dir = std::env::temp_dir().join(format!("payvand-picker-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("signed.pdf");
        let destination = dir.join("picked.pdf");
        std::fs::write(&source, b"%PDF-fake").unwrap();
        copy_signed_pdf(&source, &destination).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"%PDF-fake");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_signed_pdf_missing_source_is_failed() {
        let missing = std::env::temp_dir().join("payvand-picker-missing-source.pdf");
        let destination = std::env::temp_dir().join("payvand-picker-never-written.pdf");
        let result = copy_signed_pdf(&missing, &destination);
        assert!(matches!(result, Err(PlatformError::Failed(_))));
    }
}
