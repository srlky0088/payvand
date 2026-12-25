//! Synchronous use-cases called by the UI/composition root.

use crate::ports::{
    DocumentSigner, DocumentStore, PdfSignatureEngine, SignPdfRequest, SignedPdf, SigningError,
    VerifyError,
};
use payvand_domain::{Document, DomainError, OverallStatus, VerificationReport};
use std::fmt;
use std::path::Path;

/// Create and persist a general document (metadata only).
pub struct CreateDocument<'a> {
    pub store: &'a dyn DocumentStore,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateDocumentError {
    Domain(DomainError),
    Store(String),
}

impl fmt::Display for CreateDocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Domain(err) => write!(f, "{err}"),
            Self::Store(msg) => write!(f, "storage error: {msg}"),
        }
    }
}

impl std::error::Error for CreateDocumentError {}

impl CreateDocument<'_> {
    /// # Errors
    /// [`CreateDocumentError`] when validation or persistence fails.
    pub fn execute(&self, document: Document) -> Result<Document, CreateDocumentError> {
        // Domain invariants were enforced at construction; re-check the
        // title here so untrusted builders cannot smuggle empties through.
        if document.title.trim().is_empty() {
            return Err(CreateDocumentError::Domain(DomainError::EmptyTitle));
        }
        self.store
            .save_document(&document)
            .map_err(CreateDocumentError::Store)?;
        Ok(document)
    }
}

/// Explicit pre-sign confirmation of the exact revision and identity
/// (SPEC section 5). Signing is impossible without it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmSigning {
    /// Lowercase SHA-256 hex of the exact PDF revision shown to the user.
    pub confirmed_pdf_sha256_hex: String,
    pub confirmed_identity_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignDocumentError {
    /// The confirmed hash does not match the request's expected hash.
    RevisionMismatch,
    /// The confirmed identity differs from the signing identity.
    IdentityMismatch,
    /// Empty confirmation fields.
    MissingConfirmation,
    Signing(SigningError),
}

impl fmt::Display for SignDocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::RevisionMismatch => "confirmed revision does not match the document to sign",
            Self::IdentityMismatch => "confirmed identity does not match the signing identity",
            Self::MissingConfirmation => {
                "signing requires explicit revision and identity confirmation"
            }
            Self::Signing(err) => return write!(f, "{err}"),
        };
        f.write_str(msg)
    }
}

impl std::error::Error for SignDocumentError {}

impl From<SigningError> for SignDocumentError {
    fn from(err: SigningError) -> Self {
        Self::Signing(err)
    }
}

/// Sign a PDF through the engine port after enforcing confirmation.
pub struct SignDocument<'a> {
    pub engine: &'a dyn PdfSignatureEngine,
}

impl SignDocument<'_> {
    /// # Errors
    /// [`SignDocumentError`] when confirmation mismatches or signing fails.
    pub fn execute(
        &self,
        request: &SignPdfRequest,
        confirmation: &ConfirmSigning,
        signer: &dyn DocumentSigner,
    ) -> Result<SignedPdf, SignDocumentError> {
        if confirmation.confirmed_pdf_sha256_hex.trim().is_empty()
            || confirmation.confirmed_identity_id.trim().is_empty()
        {
            return Err(SignDocumentError::MissingConfirmation);
        }
        if confirmation.confirmed_pdf_sha256_hex != request.expected_pdf_sha256_hex {
            return Err(SignDocumentError::RevisionMismatch);
        }
        if confirmation.confirmed_identity_id != request.signer_identity_id {
            return Err(SignDocumentError::IdentityMismatch);
        }
        let signed_pdf = self.engine.sign_pdf(request, signer)?;
        // After every append, all earlier signatures must still hold.
        // The engine returns the full re-validation report; refuse to
        // report success when any dimension is positively invalid.
        if signed_pdf.report_after_signing.overall_status() == OverallStatus::Failed {
            return Err(SignDocumentError::Signing(SigningError::Rejected(
                "re-validation failed after signing".to_owned(),
            )));
        }
        Ok(signed_pdf)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyDocumentError {
    Engine(VerifyError),
}

impl fmt::Display for VerifyDocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Engine(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for VerifyDocumentError {}

/// Verify a PDF and return the eight-dimension report.
pub struct VerifyDocument<'a> {
    pub engine: &'a dyn PdfSignatureEngine,
}

impl VerifyDocument<'_> {
    /// # Errors
    /// [`VerifyDocumentError`] when the engine cannot verify the PDF.
    pub fn execute(&self, path: &Path) -> Result<VerificationReport, VerifyDocumentError> {
        self.engine
            .verify_pdf(path)
            .map_err(VerifyDocumentError::Engine)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::{SignerError, SigningError, VerifyError};
    use payvand_domain::{
        ChainStatus, CmsStatus, IntegrityStatus, RevisionStatus, RevocationStatus,
        SignerVerification, TimestampStatus, TrustLevel,
    };
    use std::path::PathBuf;

    struct FakeSigner;
    impl DocumentSigner for FakeSigner {
        fn certificate_der(&self) -> Result<Vec<u8>, SignerError> {
            Ok(vec![0x30, 0x03])
        }
        fn fingerprint_sha256(&self) -> [u8; 32] {
            [9u8; 32]
        }
        fn sign_digest_sha256(&self, digest: &[u8; 32]) -> Result<Vec<u8>, SignerError> {
            Ok(digest.to_vec())
        }
    }

    fn good_report() -> VerificationReport {
        VerificationReport {
            document_sha256_hex: "cd".repeat(32),
            signers: vec![SignerVerification {
                signer_index: 0,
                subject_name: "تست".to_owned(),
                fingerprint_sha256_hex: "09".repeat(32),
                trust: TrustLevel::SelfAsserted,
                integrity: IntegrityStatus::Valid,
                cms: CmsStatus::Valid,
                chain: ChainStatus::Valid,
                revocation: RevocationStatus::Good,
                timestamp: TimestampStatus::NotPresent,
                revisions: RevisionStatus::NoLaterRevisions,
            }],
            verified_unix: 0,
        }
    }

    struct FakeEngine {
        report: VerificationReport,
    }
    impl PdfSignatureEngine for FakeEngine {
        fn sign_pdf(
            &self,
            request: &SignPdfRequest,
            _signer: &dyn DocumentSigner,
        ) -> Result<SignedPdf, SigningError> {
            Ok(SignedPdf {
                output_path: request.output_path.clone(),
                output_sha256_hex: "cd".repeat(32),
                signer_fingerprint_sha256_hex: "09".repeat(32),
                report_after_signing: self.report.clone(),
            })
        }
        fn verify_pdf(&self, _path: &Path) -> Result<VerificationReport, VerifyError> {
            Ok(self.report.clone())
        }
    }

    fn request() -> SignPdfRequest {
        SignPdfRequest {
            input_path: PathBuf::from("in.pdf"),
            output_path: PathBuf::from("out.pdf"),
            expected_pdf_sha256_hex: "ab".repeat(32),
            signer_identity_id: "identity-1".to_owned(),
            visible_appearance_text: None,
        }
    }

    fn confirmation() -> ConfirmSigning {
        ConfirmSigning {
            confirmed_pdf_sha256_hex: "ab".repeat(32),
            confirmed_identity_id: "identity-1".to_owned(),
        }
    }

    #[test]
    fn signing_requires_matching_confirmation() {
        let engine = FakeEngine {
            report: good_report(),
        };
        let use_case = SignDocument { engine: &engine };
        let signer = FakeSigner;

        let wrong_hash = ConfirmSigning {
            confirmed_pdf_sha256_hex: "00".repeat(32),
            ..confirmation()
        };
        assert_eq!(
            use_case.execute(&request(), &wrong_hash, &signer),
            Err(SignDocumentError::RevisionMismatch)
        );

        let wrong_identity = ConfirmSigning {
            confirmed_identity_id: "identity-2".to_owned(),
            ..confirmation()
        };
        assert_eq!(
            use_case.execute(&request(), &wrong_identity, &signer),
            Err(SignDocumentError::IdentityMismatch)
        );

        let empty = ConfirmSigning {
            confirmed_pdf_sha256_hex: String::new(),
            confirmed_identity_id: String::new(),
        };
        assert_eq!(
            use_case.execute(&request(), &empty, &signer),
            Err(SignDocumentError::MissingConfirmation)
        );

        assert!(
            use_case
                .execute(&request(), &confirmation(), &signer)
                .is_ok()
        );
    }

    #[test]
    fn signing_refuses_when_revalidation_fails() {
        let mut report = good_report();
        report.signers[0].cms = CmsStatus::Invalid;
        let engine = FakeEngine { report };
        let use_case = SignDocument { engine: &engine };
        assert!(matches!(
            use_case.execute(&request(), &confirmation(), &FakeSigner),
            Err(SignDocumentError::Signing(SigningError::Rejected(_)))
        ));
    }
}
