//! PDF adapter boundary for Payvand.
//!
//! Imported PDFs are hostile input (SECURITY §5): every engine built on
//! this crate must enforce [`PdfLimits`], never execute PDF JavaScript,
//! never fetch external resources automatically, and never destructively
//! rewrite a signed PDF.
//!
//! Phase 0 status: the production adapter (`pdf_signer` candidate) is not
//! vendored in the offline sandbox because crates.io is unreachable there.
//! [`UnavailablePdfEngine`] therefore fails closed with
//! `EngineUnavailable` instead of fabricating a signature. The Phase 0
//! gate in CI must replace it, prove single- and multi-signer incremental
//! `PAdES` signing, and validate independently (EU DSS) before any signing
//! is claimed to work. See `docs/PHASE0_REPORT.md`.

#[cfg(feature = "pdf-signer")]
pub mod adapter;

use payvand_application::{
    DocumentSigner, PdfSignatureEngine, SignPdfRequest, SignedPdf, SigningError, VerifyError,
};
use payvand_domain::VerificationReport;
use std::path::Path;

/// Hard limits applied to imported PDFs before parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfLimits {
    pub max_file_bytes: u64,
    pub max_pages: u32,
    pub max_objects: u32,
    /// Cap on total decompressed stream bytes (decompression bombs).
    pub max_decompressed_bytes: u64,
    /// Maximum nesting depth for indirect objects/arrays/dictionaries.
    pub max_nesting_depth: u32,
    /// Maximum image dimension in pixels on either axis.
    pub max_image_dimension: u32,
    /// Processing time budget in milliseconds.
    pub max_processing_ms: u64,
}

impl Default for PdfLimits {
    fn default() -> Self {
        Self {
            max_file_bytes: 25 * 1024 * 1024,
            max_pages: 500,
            max_objects: 100_000,
            max_decompressed_bytes: 100 * 1024 * 1024,
            max_nesting_depth: 32,
            max_image_dimension: 10_000,
            max_processing_ms: 30_000,
        }
    }
}

impl PdfLimits {
    /// Quick size gate usable before a full parse.
    #[must_use]
    pub fn file_size_allowed(&self, size_bytes: u64) -> bool {
        size_bytes <= self.max_file_bytes
    }
}

/// Phase 0 placeholder engine. Fails closed; never signs, never verifies.
#[derive(Debug, Default)]
pub struct UnavailablePdfEngine;

impl PdfSignatureEngine for UnavailablePdfEngine {
    fn sign_pdf(
        &self,
        _request: &SignPdfRequest,
        _signer: &dyn DocumentSigner,
    ) -> Result<SignedPdf, SigningError> {
        Err(SigningError::EngineUnavailable)
    }

    fn verify_pdf(&self, _path: &Path) -> Result<VerificationReport, VerifyError> {
        Err(VerifyError::EngineUnavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_limits_are_finite_and_ordered() {
        let limits = PdfLimits::default();
        assert!(limits.max_file_bytes > 0);
        assert!(limits.file_size_allowed(1024));
        assert!(!limits.file_size_allowed(limits.max_file_bytes + 1));
        assert!(limits.max_decompressed_bytes >= limits.max_file_bytes);
    }

    #[test]
    fn unavailable_engine_fails_closed() {
        let engine = UnavailablePdfEngine;
        assert_eq!(
            engine.verify_pdf(Path::new("x.pdf")),
            Err(VerifyError::EngineUnavailable)
        );
    }
}
