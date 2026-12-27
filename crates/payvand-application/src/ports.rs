//! Ports implemented by infrastructure adapters.
//!
//! The PDF engine receives a [`DocumentSigner`] abstraction and a
//! certificate — never a raw key path or UI password (ARCHITECTURE §4).

use payvand_domain::{Document, RegisteredIdentity, TrustedContact, VerificationReport};
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignerError {
    /// No matching identity is unlocked/available.
    Unavailable,
    /// Signer refused or failed to produce a signature.
    SigningFailed,
}

impl fmt::Display for SignerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::Unavailable => "signer identity is not available",
            Self::SigningFailed => "signing failed",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for SignerError {}

/// A signing capability. Implementations hold the private key behind
/// this trait; key bytes must never reach the PDF engine or logs.
pub trait DocumentSigner {
    /// DER encoding of the signer's X.509 certificate.
    ///
    /// # Errors
    /// [`SignerError::Unavailable`] when no certificate is loaded.
    fn certificate_der(&self) -> Result<Vec<u8>, SignerError>;

    /// SHA-256 fingerprint digest of the certificate.
    fn fingerprint_sha256(&self) -> [u8; 32];

    /// Sign a pre-computed SHA-256 digest with the private key.
    /// Implementations must sign it as a pre-hash (no re-hashing), as
    /// required for CMS/PAdES signed attributes.
    ///
    /// # Errors
    /// [`SignerError`] when the key is locked or signing fails.
    fn sign_digest_sha256(&self, digest: &[u8; 32]) -> Result<Vec<u8>, SignerError>;

    /// PKCS#12 keystore bytes, for `PAdES` engines that consume a
    /// keystore directly (the Phase 0 `pdf_signer` adapter).
    ///
    /// The bytes and the password must never be logged, persisted, or
    /// copied unnecessarily. Default `None`: signers that cannot expose
    /// a keystore simply cannot drive keystore-based engines.
    fn keystore_p12(&self) -> Option<&[u8]> {
        None
    }

    /// Keystore password as text, paired with [`Self::keystore_p12`].
    /// Same secrecy rules: never log or persist the returned value.
    fn keystore_password(&self) -> Option<&str> {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SigningError {
    /// The chosen PDF/CMS adapter is not wired into this build yet.
    EngineUnavailable,
    /// Input PDF exceeded the configured safety limits.
    LimitsExceeded,
    /// Input, output, or structure was rejected by the engine.
    Rejected(String),
    /// The signer could not sign.
    Signer(SignerError),
}

impl fmt::Display for SigningError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EngineUnavailable => f.write_str("PDF signing engine unavailable in this build"),
            Self::LimitsExceeded => f.write_str("PDF exceeds safety limits"),
            Self::Rejected(reason) => write!(f, "PDF rejected: {reason}"),
            Self::Signer(err) => write!(f, "signer error: {err}"),
        }
    }
}

impl std::error::Error for SigningError {}

impl From<SignerError> for SigningError {
    fn from(err: SignerError) -> Self {
        Self::Signer(err)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyError {
    EngineUnavailable,
    LimitsExceeded,
    Rejected(String),
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EngineUnavailable => {
                f.write_str("PDF verification engine unavailable in this build")
            }
            Self::LimitsExceeded => f.write_str("PDF exceeds safety limits"),
            Self::Rejected(reason) => write!(f, "PDF rejected: {reason}"),
        }
    }
}

impl std::error::Error for VerifyError {}

/// Request to append one `PAdES` signature by incremental update.
///
/// `expected_pdf_sha256_hex` pins the exact revision the user confirmed;
/// an engine must refuse to sign when the input no longer matches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignPdfRequest {
    pub input_path: PathBuf,
    pub output_path: PathBuf,
    pub expected_pdf_sha256_hex: String,
    pub signer_identity_id: String,
    /// Visible signature appearance text (never contains secrets).
    pub visible_appearance_text: Option<String>,
    /// Optional human `/Name` recorded in the signature dictionary.
    pub signer_name: Option<String>,
    /// Optional `/Location` recorded in the signature dictionary.
    pub sign_location: Option<String>,
    /// Draw a visible signature appearance box on page 1.
    pub visible_appearance: bool,
    /// Optional `RFC 3161` Time-Stamping Authority `URL`. When set, the
    /// signature carries a timestamp token (`PAdES` `B-T`); when empty,
    /// the signature is `PAdES` `B-B`.
    pub timestamp_url: Option<String>,
}

/// Result of a successful signature append.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedPdf {
    pub output_path: PathBuf,
    /// SHA-256 hex of the signed output bytes.
    pub output_sha256_hex: String,
    pub signer_fingerprint_sha256_hex: String,
    /// Full report re-validating every signature after the append.
    pub report_after_signing: VerificationReport,
}

/// PDF signing and verification port. Implementations must use a standard
/// maintained PAdES/CMS library, incremental updates only, and must
/// re-validate all earlier signatures after appending a new one.
pub trait PdfSignatureEngine {
    /// # Errors
    /// [`SigningError`] on any refusal; callers must leave the original
    /// document unchanged and must not present partial output as success.
    fn sign_pdf(
        &self,
        request: &SignPdfRequest,
        signer: &dyn DocumentSigner,
    ) -> Result<SignedPdf, SigningError>;

    /// Verify every signature in the PDF at `path`, reporting the eight
    /// dimensions separately.
    ///
    /// # Errors
    /// [`VerifyError`] when the file cannot be safely processed at all.
    /// A malformed or hostile PDF must produce an error, never panic.
    fn verify_pdf(&self, path: &Path) -> Result<VerificationReport, VerifyError>;
}

/// SHA-256 port. The production adapter wraps a maintained implementation
/// (`RustCrypto` `sha2`); it is never implemented from scratch here.
pub trait Sha256Hasher {
    fn sha256(&self, data: &[u8]) -> [u8; 32];
}

/// Metadata persistence port. PDFs and P12 files stay user-controlled
/// files; only metadata is stored through this port.
pub trait DocumentStore {
    /// # Errors
    /// Implementation-defined message; must not contain secrets or
    /// document body text.
    fn save_document(&self, document: &Document) -> Result<(), String>;

    /// # Errors
    /// Implementation-defined message.
    fn load_document(&self, id: &str) -> Result<Option<Document>, String>;

    /// # Errors
    /// Implementation-defined message.
    fn list_documents(&self) -> Result<Vec<Document>, String>;
}

/// Locally trusted identities, keyed by certificate fingerprint
/// (SPEC sections 3 and 6.2). Implementations persist metadata only;
/// a contact never carries key material.
pub trait TrustStore {
    /// Insert or replace the contact for its fingerprint.
    ///
    /// # Errors
    /// Implementation-defined message; must not contain secrets.
    fn save_contact(&self, contact: &TrustedContact) -> Result<(), String>;

    /// # Errors
    /// Implementation-defined message.
    fn load_contact(&self, fingerprint_sha256_hex: &str) -> Result<Option<TrustedContact>, String>;

    /// # Errors
    /// Implementation-defined message.
    fn list_contacts(&self) -> Result<Vec<TrustedContact>, String>;

    /// Remove the contact for `fingerprint_sha256_hex`, if present.
    ///
    /// # Errors
    /// Implementation-defined message.
    fn delete_contact(&self, fingerprint_sha256_hex: &str) -> Result<(), String>;
}

/// Local identity registry (SPEC section 6.1): public metadata for
/// multiple locally registered identities. Implementations persist
/// metadata only; referenced `.p12` files stay user-controlled and
/// no key material or password is ever stored through this port.
pub trait IdentityRegistryStore {
    /// Insert or replace the identity with the same id.
    ///
    /// # Errors
    /// Implementation-defined message; must not contain secrets.
    fn save_identity(&self, identity: &RegisteredIdentity) -> Result<(), String>;

    /// # Errors
    /// Implementation-defined message.
    fn load_identity(&self, id: &str) -> Result<Option<RegisteredIdentity>, String>;

    /// # Errors
    /// Implementation-defined message.
    fn list_identities(&self) -> Result<Vec<RegisteredIdentity>, String>;

    /// Remove the registry entry for `id`, if present. Never
    /// touches the referenced `.p12` file.
    ///
    /// # Errors
    /// Implementation-defined message.
    fn delete_identity(&self, id: &str) -> Result<(), String>;
}
