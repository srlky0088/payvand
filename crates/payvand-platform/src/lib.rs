//! Native platform ports: file pickers, clock, share targets.
//!
//! A desktop implementation (native dialogs via the optional `rfd`
//! backend) sits behind these traits; other platforms get the honest
//! [`UnavailableFilePicker`]. The stub distinguishes
//! "user cancelled" (`Ok(None)`) from "platform integration unavailable"
//! (`Err(Unavailable)`) so the UI never shows a fake success.

use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformError {
    Unavailable,
    /// User dismissed the picker.
    Cancelled,
    Failed(String),
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => f.write_str("native platform service unavailable in this build"),
            Self::Cancelled => f.write_str("cancelled by user"),
            Self::Failed(msg) => write!(f, "platform error: {msg}"),
        }
    }
}

impl std::error::Error for PlatformError {}

pub trait NativeFilePicker {
    /// # Errors
    /// [`PlatformError`] when no native picker is available or it fails.
    fn open_pdf(&self) -> Result<Option<PathBuf>, PlatformError>;
    /// # Errors
    /// [`PlatformError`] when no native picker is available or it fails.
    fn open_identity_file(&self) -> Result<Option<PathBuf>, PlatformError>;
    /// # Errors
    /// [`PlatformError`] when no native picker is available or it fails.
    fn save_pdf(
        &self,
        suggested_name: &str,
        source: &Path,
    ) -> Result<Option<PathBuf>, PlatformError>;
}

pub trait Clock {
    fn now_unix(&self) -> i64;
}

/// Wall clock from the operating system (seconds since the Unix epoch).
#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_unix(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| {
                i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
            })
    }
}

#[cfg(all(
    feature = "native-picker",
    not(any(target_os = "android", target_os = "ios"))
))]
mod rfd_picker;

#[cfg(all(
    feature = "native-picker",
    not(any(target_os = "android", target_os = "ios"))
))]
pub use rfd_picker::RfdFilePicker;

/// Mobile fallback: `rfd` ships no Android/iOS dialog backend, so
/// the picker surface exists but reports unavailable honestly. A real
/// unit struct (not a type alias) so value-position construction
/// `RfdFilePicker` works exactly like the desktop backend.
#[cfg(all(
    feature = "native-picker",
    any(target_os = "android", target_os = "ios")
))]
#[derive(Debug, Default)]
pub struct RfdFilePicker;

#[cfg(all(
    feature = "native-picker",
    any(target_os = "android", target_os = "ios")
))]
impl NativeFilePicker for RfdFilePicker {
    fn open_pdf(&self) -> Result<Option<PathBuf>, PlatformError> {
        UnavailableFilePicker.open_pdf()
    }

    fn open_identity_file(&self) -> Result<Option<PathBuf>, PlatformError> {
        UnavailableFilePicker.open_identity_file()
    }

    fn save_pdf(
        &self,
        _suggested_name: &str,
        _source: &Path,
    ) -> Result<Option<PathBuf>, PlatformError> {
        UnavailableFilePicker.save_pdf(_suggested_name, _source)
    }
}

/// Build without native dialogs wired in. Fails honestly instead of
/// pretending a picker opened.
#[derive(Debug, Default)]
pub struct UnavailableFilePicker;

impl NativeFilePicker for UnavailableFilePicker {
    fn open_pdf(&self) -> Result<Option<PathBuf>, PlatformError> {
        Err(PlatformError::Unavailable)
    }
    fn open_identity_file(&self) -> Result<Option<PathBuf>, PlatformError> {
        Err(PlatformError::Unavailable)
    }
    fn save_pdf(
        &self,
        _suggested_name: &str,
        _source: &Path,
    ) -> Result<Option<PathBuf>, PlatformError> {
        Err(PlatformError::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_picker_is_not_a_cancellation() {
        let picker = UnavailableFilePicker;
        assert_eq!(picker.open_pdf(), Err(PlatformError::Unavailable));
    }

    /// Picker double whose user always dismisses the dialog.
    struct CancellingPicker;

    impl NativeFilePicker for CancellingPicker {
        fn open_pdf(&self) -> Result<Option<PathBuf>, PlatformError> {
            Ok(None)
        }

        fn open_identity_file(&self) -> Result<Option<PathBuf>, PlatformError> {
            Ok(None)
        }

        fn save_pdf(
            &self,
            _suggested_name: &str,
            _source: &std::path::Path,
        ) -> Result<Option<PathBuf>, PlatformError> {
            Ok(None)
        }
    }

    #[test]
    fn cancellation_is_ok_none_through_trait_object() {
        // A dismissed dialog is Ok(None) at every port entry point,
        // distinct from Unavailable/Failed — callers must not treat
        // cancellation as an error (or fabricate a path).
        let picker: &dyn NativeFilePicker = &CancellingPicker;
        assert_eq!(picker.open_pdf(), Ok(None));
        assert_eq!(picker.open_identity_file(), Ok(None));
        assert_eq!(
            picker.save_pdf("signed.pdf", std::path::Path::new("input.pdf")),
            Ok(None)
        );
    }

    #[test]
    fn system_clock_is_plausible() {
        assert!(SystemClock.now_unix() > 1_000_000_000);
    }
}
