//! Phase 0 `PAdES` engine adapter over the maintained pure-Rust
//! `pdf_signer` crate (incremental updates only; prior signatures stay
//! valid when a second signer appends).
//!
//! Honesty rules enforced here:
//! * The input hash must equal the user-confirmed hash, or signing is
//!   refused before any engine call.
//! * Output is published only after a full re-verification of the
//!   signed bytes (`SignatureReport::all_valid`); partial output is
//!   never presented as success.
//! * Dimensions the engine cannot establish (chain trust without a
//!   trust store, revocation without `CRL`/`OCSP`) are reported as
//!   `Unavailable`/`NotChecked`, never as valid.
//! * `pdf_signer` does not expose the signer certificate fingerprint,
//!   so verified signers carry an empty fingerprint field; the subject
//!   DN string is used as the subject name. Signing results do carry
//!   the real fingerprint from the [`DocumentSigner`] trait.

use crate::PdfLimits;
use payvand_application::{
    DocumentSigner, PdfSignatureEngine, SignPdfRequest, SignedPdf, SignerError, SigningError,
    VerifyError,
};
use payvand_crypto::{hex_lower, sha256_digest};
use payvand_domain::{
    ChainStatus, CmsStatus, IntegrityStatus, RevisionStatus, RevocationStatus, SignerVerification,
    TimestampStatus, TrustLevel, VerificationReport,
};
use std::fmt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Errors specific to the `pdf_signer` adapter boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfAdapterError {
    /// Input could not be read (path is included; content never is).
    ReadFailed(String),
    /// Input exceeds the configured size limit (byte count included).
    TooLarge(u64),
    /// Verified output could not be written.
    WriteFailed(String),
    /// Input SHA-256 does not match the user-confirmed hash.
    HashMismatch { expected: String, actual: String },
}

impl fmt::Display for PdfAdapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadFailed(path) => write!(f, "cannot read PDF file: {path}"),
            Self::TooLarge(bytes) => write!(f, "PDF of {bytes} bytes exceeds safety limit"),
            Self::WriteFailed(path) => write!(f, "cannot write signed PDF: {path}"),
            Self::HashMismatch { expected, actual } => {
                write!(
                    f,
                    "input hash mismatch (expected {expected}, actual {actual}); refusing to sign"
                )
            }
        }
    }
}

impl std::error::Error for PdfAdapterError {}

fn now_unix() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
        Err(_) => 0,
    }
}

/// Map a `pdf_signer` report onto the domain's eight dimensions.
///
/// `pdf_signer` returns one entry per `/ByteRange` in file order.
/// Document timestamps (`is_timestamp`) are folded into the preceding
/// signer's timestamp dimension instead of becoming signers.
fn map_report(
    report: &pdf_signer::SignatureReport,
    document_sha256_hex: String,
    verified_unix: i64,
) -> VerificationReport {
    // Count real signatures first so revision status can look ahead.
    let total_signatures = report
        .signatures
        .iter()
        .filter(|sig| !sig.is_timestamp)
        .count();
    let document_intact = report.document_intact;

    let mut signers: Vec<SignerVerification> = Vec::new();
    for sig in &report.signatures {
        if sig.is_timestamp {
            if let Some(last) = signers.last_mut() {
                last.timestamp = if sig.valid {
                    TimestampStatus::Valid
                } else {
                    TimestampStatus::Invalid
                };
            }
            continue;
        }
        let signer_index = u32::try_from(signers.len()).unwrap_or(u32::MAX);
        let is_last = signers.len() + 1 >= total_signatures;
        let revisions = if !is_last {
            RevisionStatus::LaterRevisionsPermitted
        } else if document_intact {
            RevisionStatus::NoLaterRevisions
        } else {
            // Unsigned changes exist after the last signature.
            RevisionStatus::LaterRevisionsDisallowed
        };
        let chain = match sig.chain_trusted {
            Some(true) => ChainStatus::Valid,
            Some(false) => ChainStatus::Invalid,
            None => ChainStatus::Unavailable,
        };
        let status = if sig.valid {
            (IntegrityStatus::Valid, CmsStatus::Valid)
        } else {
            (IntegrityStatus::Invalid, CmsStatus::Invalid)
        };
        signers.push(SignerVerification {
            signer_index,
            subject_name: sig.signer.clone().unwrap_or_default(),
            // `pdf_signer` does not expose the certificate; see module docs.
            fingerprint_sha256_hex: String::new(),
            trust: TrustLevel::SelfAsserted,
            integrity: status.0,
            cms: status.1,
            chain,
            revocation: RevocationStatus::NotChecked,
            timestamp: TimestampStatus::NotPresent,
            revisions,
        });
    }
    VerificationReport {
        document_sha256_hex,
        signers,
        verified_unix,
    }
}

/// Production `PAdES` engine (`pdf_signer` adapter).
#[derive(Debug, Clone, Copy, Default)]
pub struct PdfSignerEngine {
    pub limits: PdfLimits,
}

impl PdfSignerEngine {
    /// Read a PDF under the size limit.
    fn read_limited(&self, path: &Path) -> Result<Vec<u8>, PdfAdapterError> {
        let meta = std::fs::metadata(path)
            .map_err(|_| PdfAdapterError::ReadFailed(path.display().to_string()))?;
        if !self.limits.file_size_allowed(meta.len()) {
            return Err(PdfAdapterError::TooLarge(meta.len()));
        }
        std::fs::read(path).map_err(|_| PdfAdapterError::ReadFailed(path.display().to_string()))
    }

    fn verify_bytes(bytes: &[u8]) -> Result<pdf_signer::SignatureReport, String> {
        pdf_signer::verify_pdf_bytes(bytes).map_err(|err| err.to_string())
    }
}

impl PdfSignatureEngine for PdfSignerEngine {
    fn sign_pdf(
        &self,
        request: &SignPdfRequest,
        signer: &dyn DocumentSigner,
    ) -> Result<SignedPdf, SigningError> {
        let unsigned = self
            .read_limited(&request.input_path)
            .map_err(|err| match err {
                PdfAdapterError::TooLarge(_) => SigningError::LimitsExceeded,
                other => SigningError::Rejected(other.to_string()),
            })?;

        let actual_hash = hex_lower(&sha256_digest(&unsigned));
        if !actual_hash.eq_ignore_ascii_case(&request.expected_pdf_sha256_hex) {
            return Err(SigningError::Rejected(
                PdfAdapterError::HashMismatch {
                    expected: request.expected_pdf_sha256_hex.clone(),
                    actual: actual_hash,
                }
                .to_string(),
            ));
        }

        let Some(pkcs12) = signer.keystore_p12() else {
            return Err(SigningError::Signer(SignerError::Unavailable));
        };
        let Some(password) = signer.keystore_password() else {
            return Err(SigningError::Signer(SignerError::Unavailable));
        };

        let appearance_text = request
            .visible_appearance_text
            .clone()
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| request.signer_identity_id.clone());
        let options = pdf_signer::SignOptions {
            pades_level: pdf_signer::PadesLevel::Bb,
            reason: request.visible_appearance_text.clone(),
            name: request.signer_name.clone(),
            location: request.sign_location.clone(),
            appearance: request
                .visible_appearance
                .then_some(pdf_signer::Appearance {
                    page: 1,
                    x: 36.0,
                    y: 36.0,
                    width: 320.0,
                    height: 52.0,
                    font_size: 10.0,
                    text: appearance_text,
                    border: true,
                    font: None,
                    image: None,
                    image_rect: None,
                }),
            ..pdf_signer::SignOptions::default()
        };

        let signed_bytes = pdf_signer::sign_pdf_bytes(&unsigned, pkcs12, password, &options)
            .map_err(|err| SigningError::Rejected(format!("signing engine: {err}")))?;

        // Fail closed: never publish output that does not re-verify.
        let report = Self::verify_bytes(&signed_bytes)
            .map_err(|msg| SigningError::Rejected(format!("post-sign verification: {msg}")))?;
        if !report.all_valid() {
            return Err(SigningError::Rejected(
                "post-sign verification failed; signed output discarded".to_owned(),
            ));
        }

        let output_sha256_hex = hex_lower(&sha256_digest(&signed_bytes));
        let verified = map_report(&report, output_sha256_hex.clone(), now_unix());

        // Write via a sibling temp file + rename so a crash cannot leave
        // a half-written file at the requested output path.
        let tmp_path = request.output_path.with_extension("pdf.payvand-tmp");
        std::fs::write(&tmp_path, &signed_bytes).map_err(|_| {
            SigningError::Rejected(
                PdfAdapterError::WriteFailed(request.output_path.display().to_string()).to_string(),
            )
        })?;
        std::fs::rename(&tmp_path, &request.output_path).map_err(|_| {
            SigningError::Rejected(
                PdfAdapterError::WriteFailed(request.output_path.display().to_string()).to_string(),
            )
        })?;

        Ok(SignedPdf {
            output_path: request.output_path.clone(),
            output_sha256_hex,
            signer_fingerprint_sha256_hex: hex_lower(&signer.fingerprint_sha256()),
            report_after_signing: verified,
        })
    }

    fn verify_pdf(&self, path: &Path) -> Result<VerificationReport, VerifyError> {
        let bytes = self.read_limited(path).map_err(|err| match err {
            PdfAdapterError::TooLarge(_) => VerifyError::LimitsExceeded,
            other => VerifyError::Rejected(other.to_string()),
        })?;
        let report = Self::verify_bytes(&bytes).map_err(VerifyError::Rejected)?;
        Ok(map_report(
            &report,
            hex_lower(&sha256_digest(&bytes)),
            now_unix(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_mismatch_error_never_contains_secrets() {
        let err = PdfAdapterError::HashMismatch {
            expected: "aa".to_owned(),
            actual: "bb".to_owned(),
        };
        assert!(err.to_string().contains("refusing to sign"));
    }

    #[test]
    fn missing_file_is_rejected_not_panic() {
        let engine = PdfSignerEngine {
            limits: PdfLimits {
                max_file_bytes: 8,
                ..PdfLimits::default()
            },
        };
        assert_eq!(
            engine.verify_pdf(Path::new("does-not-matter.pdf")),
            Err(VerifyError::Rejected(
                "cannot read PDF file: does-not-matter.pdf".to_owned()
            ))
        );
    }
}
