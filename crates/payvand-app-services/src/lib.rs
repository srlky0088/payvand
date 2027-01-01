//! UI-agnostic orchestration of Payvand use-cases.
//!
//! This crate is the single place where the existing application
//! use-cases, stores and ports are composed into product operations.
//! The native front ends (Linux GTK 4, Windows Win32, Android JNI)
//! call only this crate; they never touch the engine directly, and the
//! domain/core crates remain unaware of any UI toolkit or platform API.
//!
//! All secret material (PKCS#12 passwords, key bytes) stays at the
//! boundary: it is passed in, used for the operation, then dropped. No
//! password or plaintext private key is ever returned to a caller.

use payvand_application::{
    CreateDocument, DocumentStore as _, ExportEvidenceBundle, ImportExternalPdf, ListIdentities,
    ListTrustedContacts, RegisterIdentity, RemoveIdentity, ReviseDocument, SignDocument,
    TrustContactByFingerprint, VerifyDocument,
};
use payvand_domain::{
    Document, DocumentKind, FinancialTerms, Participant, ParticipantRole, RegisteredIdentity,
    TrustLevel, TrustedContact,
};
use payvand_localization as l10n;
use payvand_platform::{Clock as _, SystemClock};
use payvand_storage::{
    JsonFileDocumentStore, JsonFileIdentityRegistry, JsonFileTrustStore,
};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[cfg(feature = "signing")]
use payvand_application::{AppendSignature, ConfirmSigning, DocumentSigner, SignPdfRequest};
#[cfg(feature = "signing")]
use payvand_crypto::SecretPassword;

/// Sibling JSON file that records locally trusted contacts for a
/// `--db` path, exactly like the CLI (`<db>.trust.json`).
fn trust_path_for(db_path: &Path) -> PathBuf {
    let mut os = db_path.as_os_str().to_owned();
    os.push(".trust.json");
    PathBuf::from(os)
}

#[cfg(feature = "signing")]
mod chain;
#[cfg(feature = "signing")]
pub use chain::{PackageReportDto, PackageSignerDto, PublicIdentityDto, SignerChoiceDto};

/// Managed copies of imported PDFs: `<db>.documents/<sha256>.pdf`.
fn documents_dir_for(db_path: &Path) -> PathBuf {
    let mut os = db_path.as_os_str().to_owned();
    os.push(".documents");
    PathBuf::from(os)
}

/// Largest external PDF accepted for import (hostile-input bound, bytes).
pub const MAX_IMPORT_PDF_BYTES: u64 = 64 * 1024 * 1024;

/// Identity-registry file for a `--db` path. It must be a file of its own:
/// sharing the documents file made the registry overwrite the document list.
fn identity_registry_path_for(db_path: &Path) -> PathBuf {
    let mut os = db_path.as_os_str().to_owned();
    os.push(".identities.json");
    PathBuf::from(os)
}

/// A flat error type for orchestration failures. Every variant carries a
/// human-readable Persian/English message only — never a secret, key
/// bytes, or document body text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppError {
    Io(String),
    Domain(String),
    Store(String),
    Identity(String),
    Pdf(String),
    Signing(String),
    Verify(String),
    Trust(String),
    Evidence(String),
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppError::Io(m) => write!(f, "خطای ورودی/خروجی: {m}"),
            AppError::Domain(m) => write!(f, "خطای دامنه: {m}"),
            AppError::Store(m) => write!(f, "خطای ذخیره‌سازی: {m}"),
            AppError::Identity(m) => write!(f, "خطای هویت: {m}"),
            AppError::Pdf(m) => write!(f, "خطای پی‌دی‌اف: {m}"),
            AppError::Signing(m) => write!(f, "خطای امضا: {m}"),
            AppError::Verify(m) => write!(f, "خطای بازبینی: {m}"),
            AppError::Trust(m) => write!(f, "خطای اعتماد: {m}"),
            AppError::Evidence(m) => write!(f, "خطای بستهٔ شواهد: {m}"),
        }
    }
}

impl std::error::Error for AppError {}

impl AppError {
    /// Stable machine code for the Android bridge contract.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            AppError::Io(_) => "io",
            AppError::Domain(_) => "domain",
            AppError::Store(_) => "store",
            AppError::Identity(_) => "identity",
            AppError::Pdf(_) => "pdf",
            AppError::Signing(_) => "signing",
            AppError::Verify(_) => "verify",
            AppError::Trust(_) => "trust",
            AppError::Evidence(_) => "evidence",
        }
    }
}

// ---------------------------------------------------------------------------
// Data-transfer objects. These are the only shapes that cross the UI
// boundary. They mirror the domain model with presentation-ready labels.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ParticipantDto {
    pub id: String,
    pub name: String,
    pub role_label: String,
    /// Bound signing identity (fingerprint), when one is attached.
    pub identity_fingerprint: Option<String>,
}

/// One participant as entered in a form. A signer is bound to an identity by
/// its fingerprint; the name is display text only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParticipantSpec {
    pub name: String,
    pub role_key: String,
    pub identity_fingerprint: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FinancialDto {
    pub amount: String,
    pub currency: String,
    pub terms: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocumentDto {
    pub id: String,
    pub title: String,
    pub subject: String,
    pub kind_key: String,
    pub kind_label: String,
    pub language: String,
    pub body: String,
    pub revision: u32,
    pub created_unix: i64,
    pub status_key: String,
    pub status_label: String,
    pub participants: Vec<ParticipantDto>,
    pub financial: Option<FinancialDto>,
    pub source_path: Option<String>,
    pub content_sha256: Option<String>,
}

impl DocumentDto {
    fn from_document(document: &Document) -> Self {
        Self {
            id: document.id.clone(),
            title: document.title.clone(),
            subject: document.subject.clone(),
            kind_key: document.kind.key().to_owned(),
            kind_label: l10n::kind_label(&document.kind),
            language: document.language.clone(),
            body: document.body.clone(),
            revision: document.revision,
            created_unix: document.created_unix,
            status_key: document.status.key().to_owned(),
            status_label: l10n::status_label(document.status).to_owned(),
            participants: document
                .participants
                .iter()
                .map(|participant| ParticipantDto {
                    id: participant.id.clone(),
                    name: participant.display_name.clone(),
                    role_label: l10n::role_label(&participant.role),
                    identity_fingerprint: participant.identity_fingerprint.clone(),
                })
                .collect(),
            financial: document.financial.as_ref().map(|financial| FinancialDto {
                amount: financial.amount.clone(),
                currency: financial.currency.clone(),
                terms: financial.terms.clone(),
            }),
            source_path: document.source_path.clone(),
            content_sha256: document.content_sha256.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TemplateDto {
    pub id: String,
    pub kind_key: String,
    pub kind_label: String,
    pub title: String,
    pub subject: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct IdentityDto {
    pub id: String,
    pub subject_name: String,
    pub fingerprint_sha256_hex: String,
    pub p12_path: String,
    pub created_unix: i64,
}

impl IdentityDto {
    fn from_registered(identity: &RegisteredIdentity) -> Self {
        Self {
            id: identity.id.clone(),
            subject_name: identity.subject_name.clone(),
            fingerprint_sha256_hex: identity.fingerprint_sha256_hex.clone(),
            p12_path: identity.p12_path.clone(),
            created_unix: identity.created_unix,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TrustedContactDto {
    pub fingerprint_sha256_hex: String,
    pub subject_name: String,
    pub trust_key: String,
    pub trust_label: String,
    pub note: String,
    pub created_unix: i64,
}

impl TrustedContactDto {
    fn from_contact(contact: &TrustedContact) -> Self {
        Self {
            fingerprint_sha256_hex: contact.fingerprint_sha256_hex.clone(),
            subject_name: contact.subject_name.clone(),
            trust_key: contact.trust.key().to_owned(),
            trust_label: l10n::trust_label(contact.trust).to_owned(),
            note: contact.note.clone(),
            created_unix: contact.created_unix,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct VerifySignerDto {
    pub signer_index: u32,
    pub subject_name: String,
    pub fingerprint_sha256_hex: String,
    pub trust_key: String,
    pub trust_label: String,
    pub integrity_label: String,
    pub cms_label: String,
    pub chain_label: String,
    pub revocation_label: String,
    pub timestamp_label: String,
    pub revisions_label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VerifyReportDto {
    pub document_sha256_hex: String,
    pub overall_label: String,
    pub signers: Vec<VerifySignerDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SignResultDto {
    pub output_sha256_hex: String,
    pub signer_fingerprint_sha256_hex: String,
    pub overall_label: String,
    pub existing_signers: usize,
    pub document_status_label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EvidenceDto {
    pub out_path: String,
    pub bytes: usize,
}

// ---------------------------------------------------------------------------
// Session: one user library / database directory.
// ---------------------------------------------------------------------------

/// A single Payvand library rooted at `db_path`. All stores are derived
/// from this path, mirroring the CLI's `--db` semantics so a library
/// created by one front end opens identically in another.
#[derive(Clone)]
pub struct Session {
    db_path: PathBuf,
}

impl Session {
    /// Open (creating the parent directory if needed) a library at `db_path`.
    ///
    /// # Errors
    /// [`AppError::Io`] when the parent directory cannot be created.
    pub fn open(db_path: impl Into<PathBuf>) -> Result<Self, AppError> {
        let db_path = db_path.into();
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|err| {
                    AppError::Io(format!("{}: {err}", parent.display()))
                })?;
            }
        }
        Ok(Self { db_path })
    }

    #[must_use]
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    fn document_store(&self) -> JsonFileDocumentStore {
        JsonFileDocumentStore::new(&self.db_path)
    }

    fn trust_store(&self) -> JsonFileTrustStore {
        JsonFileTrustStore::new(trust_path_for(&self.db_path))
    }

    fn identity_registry(&self) -> JsonFileIdentityRegistry {
        JsonFileIdentityRegistry::new(identity_registry_path_for(&self.db_path))
    }

    /// A private directory beside the database that holds generated
    /// identity keystores (`<db>.identities/<id>.p12`). The `.p12`
    /// files are password-encrypted; this directory is never shared.
    fn identities_dir(&self) -> PathBuf {
        let mut path = self.db_path.clone();
        path.set_extension("identities");
        path
    }

    fn allocate_identity_p12_path(&self, id: &str) -> Result<PathBuf, AppError> {
        let dir = self.identities_dir();
        std::fs::create_dir_all(&dir)
            .map_err(|err| AppError::Io(format!("{}: {err}", dir.display())))?;
        // Sanitize the id so it cannot escape the directory.
        let safe: String = id
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        Ok(dir.join(format!("{safe}.p12")))
    }
}

// ---------------------------------------------------------------------------
// Document and trust operations (always available).
// ---------------------------------------------------------------------------

impl Session {
    /// List documents, newest first.
    ///
    /// # Errors
    /// [`AppError::Store`] on a read failure.
    pub fn list_documents(&self) -> Result<Vec<DocumentDto>, AppError> {
        let store = self.document_store();
        let mut documents = store
            .list_documents()
            .map_err(|msg| AppError::Store(msg))?;
        documents.sort_by(|a, b| b.created_unix.cmp(&a.created_unix));
        Ok(documents.iter().map(DocumentDto::from_document).collect())
    }

    /// List built-in Persian document templates.
    #[must_use]
    pub fn templates(&self) -> Vec<TemplateDto> {
        builtin_template_dtos()
    }

    /// Create a document from structured inputs.
    ///
    /// # Errors
    /// [`AppError::Domain`] on invalid inputs; [`AppError::Store`] on write
    /// failure.
    pub fn create_document(
        &self,
        id: &str,
        title: &str,
        subject: &str,
        kind_key: &str,
        body: &str,
        participants: &[(String, String)],
        financial: Option<(String, String, String)>,
    ) -> Result<DocumentDto, AppError> {
        let specs: Vec<ParticipantSpec> = participants
            .iter()
            .map(|(name, role_key)| ParticipantSpec {
                name: name.clone(),
                role_key: role_key.clone(),
                identity_fingerprint: None,
            })
            .collect();
        self.create_document_with_participants(id, title, subject, kind_key, body, &specs, financial)
    }

    /// Create a document whose participants may be bound to signing identities.
    ///
    /// # Errors
    /// [`AppError::Domain`] for an unknown kind/role, an empty name, or a
    /// malformed fingerprint; [`AppError::Store`] when saving fails.
    #[allow(clippy::too_many_arguments)]
    pub fn create_document_with_participants(
        &self,
        id: &str,
        title: &str,
        subject: &str,
        kind_key: &str,
        body: &str,
        participants: &[ParticipantSpec],
        financial: Option<(String, String, String)>,
    ) -> Result<DocumentDto, AppError> {
        let kind = kind_from_key(kind_key).map_err(AppError::Domain)?;
        let mut built = Vec::with_capacity(participants.len());
        for (index, spec) in participants.iter().enumerate() {
            let role = role_from_key(&spec.role_key).map_err(AppError::Domain)?;
            let mut participant = Participant::new(format!("p{index}"), spec.name.clone(), role)
                .map_err(|err| AppError::Domain(err.to_string()))?;
            if let Some(fingerprint) = &spec.identity_fingerprint {
                participant = participant
                    .with_identity_fingerprint(fingerprint)
                    .map_err(|err| AppError::Domain(err.to_string()))?;
            }
            built.push(participant);
        }
        let financial = match financial {
            Some((amount, currency, terms)) => {
                if amount.trim().is_empty()
                    && currency.trim().is_empty()
                    && terms.trim().is_empty()
                {
                    None
                } else {
                    Some(
                        FinancialTerms::new(amount, currency, terms)
                            .map_err(|err| AppError::Domain(err.to_string()))?,
                    )
                }
            }
            None => None,
        };
        let mut document = Document::new(
            id,
            title,
            subject,
            kind,
            body,
            built,
            SystemClock.now_unix(),
        )
        .map_err(|err| AppError::Domain(err.to_string()))?;
        document.financial = financial;
        let store = self.document_store();
        CreateDocument { store: &store }
            .execute(document.clone())
            .map_err(|err| AppError::Store(err.to_string()))?;
        Ok(DocumentDto::from_document(&document))
    }

    /// Revise a document into a new revision.
    ///
    /// # Errors
    /// [`AppError::Domain`] / [`AppError::Store`] on failure.
    pub fn revise_document(
        &self,
        id: &str,
        title: &str,
        subject: &str,
        body: &str,
        financial: Option<(String, String, String)>,
    ) -> Result<DocumentDto, AppError> {
        let financial = match financial {
            Some((amount, currency, terms)) => {
                if amount.trim().is_empty()
                    && currency.trim().is_empty()
                    && terms.trim().is_empty()
                {
                    None
                } else {
                    Some(
                        FinancialTerms::new(amount, currency, terms)
                            .map_err(|err| AppError::Domain(err.to_string()))?,
                    )
                }
            }
            None => None,
        };
        let store = self.document_store();
        let revised = ReviseDocument { store: &store }
            .execute(
                id,
                title,
                subject,
                body,
                financial,
                SystemClock.now_unix(),
            )
            .map_err(|err| AppError::Store(err.to_string()))?;
        Ok(DocumentDto::from_document(&revised))
    }

    /// List registered identities.
    ///
    /// # Errors
    /// [`AppError::Store`] on a read failure.
    pub fn list_identities(&self) -> Result<Vec<IdentityDto>, AppError> {
        let registry = self.identity_registry();
        let identities = ListIdentities { store: &registry }
            .execute()
            .map_err(|err| AppError::Store(err.to_string()))?;
        Ok(identities.iter().map(IdentityDto::from_registered).collect())
    }

    /// List locally trusted contacts, ordered by fingerprint.
    ///
    /// # Errors
    /// [`AppError::Trust`] on a read failure.
    pub fn list_trusted_contacts(&self) -> Result<Vec<TrustedContactDto>, AppError> {
        let store = self.trust_store();
        let contacts = ListTrustedContacts { store: &store }
            .execute()
            .map_err(|err| AppError::Trust(err.to_string()))?;
        Ok(contacts.iter().map(TrustedContactDto::from_contact).collect())
    }

    /// Record a locally trusted identity by certificate fingerprint.
    ///
    /// # Errors
    /// [`AppError::Trust`] on a malformed fingerprint or write failure.
    pub fn add_trusted_contact(
        &self,
        fingerprint_sha256_hex: &str,
        name: &str,
        note: &str,
    ) -> Result<TrustedContactDto, AppError> {
        let contact = TrustContactByFingerprint { store: &self.trust_store() }
            .execute(
                fingerprint_sha256_hex,
                name,
                TrustLevel::FingerprintMatched,
                note,
                SystemClock.now_unix(),
            )
            .map_err(|err| AppError::Trust(err.to_string()))?;
        Ok(TrustedContactDto::from_contact(&contact))
    }

    /// Remove a locally trusted contact.
    ///
    /// # Errors
    /// [`AppError::Trust`] on a malformed fingerprint or write failure.
    pub fn revoke_trusted_contact(&self, fingerprint_sha256_hex: &str) -> Result<(), AppError> {
        payvand_application::RevokeTrustedContact { store: &self.trust_store() }
            .execute(fingerprint_sha256_hex)
            .map_err(|err| AppError::Trust(err.to_string()))
    }
}

// ---------------------------------------------------------------------------
// Signing / verification / identity (only with the `signing` feature).
// ---------------------------------------------------------------------------

#[cfg(feature = "signing")]
impl Session {
    /// Create a new self-signed identity, write its encrypted keystore to
    /// the library's private identities directory, and register it. The
    /// password is consumed for the operation and dropped; it is never
    /// persisted.
    ///
    /// # Errors
    /// [`AppError::Identity`] on a policy/creation failure;
    /// [`AppError::Io`] when the keystore cannot be written.
    pub fn create_identity(
        &self,
        id: &str,
        name: &str,
        password: &str,
    ) -> Result<IdentityDto, AppError> {
        // One local identity per installation (ADR-0003, decision 1).
        if !self.list_identities()?.is_empty() {
            return Err(AppError::Identity(
                "این نصب یک هویت محلی دارد. برای ساخت هویت جدید ابتدا هویت فعلی را بازنشانی کنید."
                    .to_owned(),
            ));
        }
        let secret = SecretPassword::from_text(password);
        let created = payvand_identity::adapter::create_identity(
            id,
            name,
            &secret,
            SystemClock.now_unix(),
        )
        .map_err(|err| AppError::Identity(err.to_string()))?;
        let der = created
            .signer
            .keystore_p12()
            .ok_or_else(|| AppError::Identity("کلید خصوصی در دسترس نیست".to_owned()))?;
        let p12_path = self.allocate_identity_p12_path(id)?;
        write_private_file(&p12_path, der)?;
        self.remember_self(&created.signer, &created.summary.subject_name)?;
        let registered = RegisterIdentity { store: &self.identity_registry() }
            .execute(
                id,
                &created.summary.subject_name,
                &payvand_crypto::hex_lower(created.signer.fingerprint()),
                &p12_path.to_string_lossy(),
                SystemClock.now_unix(),
            )
            .map_err(|err| AppError::Identity(err.to_string()))?;
        Ok(IdentityDto::from_registered(&registered))
    }

    /// Register an existing identity from a PKCS#12 file (must be
    /// modern `PBES2`). The path is recorded; the keystore stays where
    /// the user placed it.
    ///
    /// # Errors
    /// [`AppError::Identity`] on import/registration failure.
    pub fn register_identity(
        &self,
        id: &str,
        p12_path: &Path,
    ) -> Result<IdentityDto, AppError> {
        let der = std::fs::read(p12_path)
            .map_err(|err| AppError::Io(format!("{}: {err}", p12_path.display())))?;
        // A throwaway empty secret; import_pkcs12 refuses empty passwords.
        // We only need the public fingerprint for registration, so the
        // password is never reused for signing here.
        let secret = SecretPassword::from_text("PAYVAND-UNUSED-REGISTER-ONLY");
        let imported = payvand_identity::adapter::import_pkcs12(
            id,
            &der,
            &secret,
            SystemClock.now_unix(),
        )
        .map_err(|err| AppError::Identity(err.to_string()))?;
        let registered = RegisterIdentity { store: &self.identity_registry() }
            .execute(
                id,
                &imported.summary.subject_name,
                &payvand_crypto::hex_lower(imported.signer.fingerprint()),
                &p12_path.to_string_lossy(),
                SystemClock.now_unix(),
            )
            .map_err(|err| AppError::Identity(err.to_string()))?;
        Ok(IdentityDto::from_registered(&registered))
    }

    /// Forget a registered identity. The referenced `.p12` is untouched.
    ///
    /// # Errors
    /// [`AppError::Store`] on a write failure.
    pub fn unregister_identity(&self, id: &str) -> Result<(), AppError> {
        RemoveIdentity { store: &self.identity_registry() }
            .execute(id)
            .map_err(|err| AppError::Store(err.to_string()))
    }

    /// Register an existing PDF file in the library (never modified).
    ///
    /// # Errors
    /// [`AppError::Pdf`] / [`AppError::Store`] on failure.
    pub fn import_pdf(&self, path: &Path, id: &str) -> Result<DocumentDto, AppError> {
        // The hash is taken over the exact bytes that are then stored, so the
        // recorded digest always describes the managed copy.
        let bytes = read_bounded_pdf(path)?;
        let sha256 = payvand_crypto::hex_lower(&payvand_crypto::sha256_digest(&bytes));
        let managed = self.store_managed_pdf(&sha256, &bytes)?;
        let store = self.document_store();
        let engine = payvand_pdf::adapter::PdfSignerEngine::default();
        let mut document = ImportExternalPdf { store: &store, engine: &engine }
            .execute(&managed, id.to_owned(), SystemClock.now_unix())
            .map_err(|err| AppError::Pdf(err.to_string()))?;
        document.content_sha256 = Some(sha256);
        store.save_document(&document).map_err(AppError::Store)?;
        Ok(DocumentDto::from_document(&document))
    }

    /// Store the imported bytes under their hash. An existing copy must
    /// match the hash, otherwise it has been altered and the import is refused.
    fn store_managed_pdf(&self, sha256: &str, bytes: &[u8]) -> Result<PathBuf, AppError> {
        let dir = documents_dir_for(&self.db_path);
        std::fs::create_dir_all(&dir)
            .map_err(|err| AppError::Io(format!("{}: {err}", dir.display())))?;
        let target = dir.join(format!("{sha256}.pdf"));
        if target.exists() {
            let existing = read_bounded_pdf(&target)?;
            let existing_sha = payvand_crypto::hex_lower(&payvand_crypto::sha256_digest(&existing));
            if existing_sha != sha256 {
                return Err(AppError::Io(
                    "managed PDF copy does not match its hash; import refused".to_owned(),
                ));
            }
            return Ok(target);
        }
        let temp = dir.join(format!("{sha256}.pdf.tmp-{}", std::process::id()));
        std::fs::write(&temp, bytes)
            .map_err(|err| AppError::Io(format!("{}: {err}", temp.display())))?;
        std::fs::rename(&temp, &target)
            .map_err(|err| AppError::Io(format!("{}: {err}", target.display())))?;
        Ok(target)
    }

    /// Verify a PDF, promoting local trust when `use_trust` is set.
    ///
    /// # Errors
    /// [`AppError::Verify`] on an engine or trust-store failure.
    pub fn verify_pdf(&self, path: &Path, use_trust: bool) -> Result<VerifyReportDto, AppError> {
        self.verify_pdf_with_roots(path, use_trust, None)
    }

    /// Verify a PDF, optionally validating certificate chains against a
    /// PEM trust-roots bundle (`--roots` in the CLI).
    ///
    /// # Errors
    /// [`AppError::Io`] when the roots file cannot be read,
    /// [`AppError::Verify`] on an engine or trust-store failure.
    pub fn verify_pdf_with_roots(
        &self,
        path: &Path,
        use_trust: bool,
        roots_pem: Option<&Path>,
    ) -> Result<VerifyReportDto, AppError> {
        let engine = match roots_pem {
            Some(roots) => {
                let pem = std::fs::read(roots)
                    .map_err(|err| AppError::Io(format!("{}: {err}", roots.display())))?;
                payvand_pdf::adapter::PdfSignerEngine::with_pem_roots(&pem)
                    .map_err(|err| AppError::Verify(err.to_string()))?
            }
            None => payvand_pdf::adapter::PdfSignerEngine::default(),
        };
        let trust = if use_trust {
            Some(&self.trust_store() as &dyn payvand_application::TrustStore)
        } else {
            None
        };
        let report = VerifyDocument {
            engine: &engine,
            trust_store: trust,
        }
        .execute(path)
        .map_err(|err| AppError::Verify(err.to_string()))?;
        Ok(report_to_dto(&report))
    }

    /// Append a signature. `expected_pdf_sha256_hex` must be the exact
    /// revision the user confirmed. When `document_id` is set, the signing
    /// is sequential and the managed document's status is updated.
    ///
    /// # Errors
    /// [`AppError::Signing`] on any refusal; the original PDF is left
    /// unchanged and no partial output is reported as success.
    #[allow(clippy::too_many_arguments)]
    pub fn sign_pdf(
        &self,
        input_path: &Path,
        output_path: &Path,
        identity_id: &str,
        p12_path: &Path,
        password: &str,
        expected_pdf_sha256_hex: &str,
        reason: Option<&str>,
        signer_name: Option<&str>,
        location: Option<&str>,
        visible: bool,
        timestamp_url: Option<&str>,
        document_id: Option<&str>,
    ) -> Result<SignResultDto, AppError> {
        let secret = SecretPassword::from_text(password);
        let der = std::fs::read(p12_path)
            .map_err(|err| AppError::Io(format!("{}: {err}", p12_path.display())))?;
        let imported = payvand_identity::adapter::import_pkcs12(
            identity_id,
            &der,
            &secret,
            SystemClock.now_unix(),
        )
        .map_err(|err| AppError::Identity(err.to_string()))?;

        let request = SignPdfRequest {
            input_path: input_path.to_owned(),
            output_path: output_path.to_owned(),
            expected_pdf_sha256_hex: expected_pdf_sha256_hex.to_owned(),
            signer_identity_id: identity_id.to_owned(),
            visible_appearance_text: reason.map(str::to_owned),
            signer_name: signer_name.map(str::to_owned),
            sign_location: location.map(str::to_owned),
            visible_appearance: visible,
            timestamp_url: timestamp_url.map(str::to_owned),
        };
        let confirmation = ConfirmSigning {
            confirmed_pdf_sha256_hex: expected_pdf_sha256_hex.to_owned(),
            confirmed_identity_id: identity_id.to_owned(),
        };

        let engine = payvand_pdf::adapter::PdfSignerEngine::default();
        if let Some(doc_id) = document_id {
            let store = self.document_store();
            let outcome = AppendSignature {
                engine: &engine,
                store: Some(&store),
            }
            .execute(
                Some(doc_id),
                true,
                &request,
                &confirmation,
                &imported.signer,
            )
            .map_err(|err| AppError::Signing(err.to_string()))?;
            Ok(SignResultDto {
                output_sha256_hex: outcome.signed.output_sha256_hex.clone(),
                signer_fingerprint_sha256_hex: outcome
                    .signed
                    .signer_fingerprint_sha256_hex
                    .clone(),
                overall_label: l10n::overall_label(
                    outcome.signed.report_after_signing.overall_status(),
                )
                .to_owned(),
                existing_signers: outcome.existing_signers,
                document_status_label: outcome
                    .document_status
                    .map(l10n::status_label)
                    .map(str::to_owned),
            })
        } else {
            let signed = SignDocument { engine: &engine }
                .execute(&request, &confirmation, &imported.signer)
                .map_err(|err| AppError::Signing(err.to_string()))?;
            Ok(SignResultDto {
                output_sha256_hex: signed.output_sha256_hex.clone(),
                signer_fingerprint_sha256_hex: signed.signer_fingerprint_sha256_hex.clone(),
                overall_label: l10n::overall_label(signed.report_after_signing.overall_status())
                    .to_owned(),
                existing_signers: 0,
                document_status_label: None,
            })
        }
    }

    /// Export a public evidence bundle (no private keys or passwords).
    ///
    /// # Errors
    /// [`AppError::Evidence`] on a read/verify/export failure.
    pub fn export_evidence(
        &self,
        pdf_path: &Path,
        out_path: &Path,
        document_id: Option<&str>,
    ) -> Result<EvidenceDto, AppError> {
        let engine = payvand_pdf::adapter::PdfSignerEngine::default();
        let document = match document_id {
            Some(id) => self
                .document_store()
                .load_document(id)
                .map_err(|err| AppError::Store(err))?,
            None => None,
        };
        let bytes = ExportEvidenceBundle {
            engine: &engine,
            trust_store: Some(&self.trust_store() as &dyn payvand_application::TrustStore),
        }
        .execute(pdf_path, document.as_ref(), SystemClock.now_unix())
        .map_err(|err| AppError::Evidence(err.to_string()))?;
        std::fs::write(out_path, &bytes)
            .map_err(|err| AppError::Io(format!("{}: {err}", out_path.display())))?;
        Ok(EvidenceDto {
            out_path: out_path.to_string_lossy().into_owned(),
            bytes: bytes.len(),
        })
    }
}

// ---------------------------------------------------------------------------
// Helpers.
// ---------------------------------------------------------------------------

#[cfg(feature = "signing")]
fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    use std::io::Write as _;
    // create_new: a keystore is never silently overwritten, and on Unix
    // it is born owner-only (no window where a pre-existing world-readable
    // file could be reused).
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::AlreadyExists {
            AppError::Io(format!("از بازنویسی فایل کلید موجود خودداری شد: {}", path.display()))
        } else {
            AppError::Io(format!("{}: {err}", path.display()))
        }
    })?;
    file.write_all(bytes)
        .map_err(|err| AppError::Io(format!("{}: {err}", path.display())))?;
    Ok(())
}

fn report_to_dto(report: &payvand_domain::VerificationReport) -> VerifyReportDto {
    VerifyReportDto {
        document_sha256_hex: report.document_sha256_hex.clone(),
        overall_label: l10n::overall_label(report.overall_status()).to_owned(),
        signers: report
            .signers
            .iter()
            .map(|signer| VerifySignerDto {
                signer_index: signer.signer_index,
                subject_name: signer.subject_name.clone(),
                fingerprint_sha256_hex: signer.fingerprint_sha256_hex.clone(),
                trust_key: signer.trust.key().to_owned(),
                trust_label: l10n::trust_label(signer.trust).to_owned(),
                integrity_label: l10n::integrity_label(signer.integrity).to_owned(),
                cms_label: l10n::cms_label(signer.cms).to_owned(),
                chain_label: l10n::chain_label(signer.chain).to_owned(),
                revocation_label: l10n::revocation_label(signer.revocation).to_owned(),
                timestamp_label: l10n::timestamp_label(signer.timestamp).to_owned(),
                revisions_label: l10n::revision_label(signer.revisions).to_owned(),
            })
            .collect(),
    }
}

fn kind_from_key(key: &str) -> Result<DocumentKind, String> {
    match key {
        "agreement" => Ok(DocumentKind::Agreement),
        "commitment" => Ok(DocumentKind::Commitment),
        "request" => Ok(DocumentKind::Request),
        "consent" => Ok(DocumentKind::Consent),
        "declaration" => Ok(DocumentKind::Declaration),
        "notice" => Ok(DocumentKind::Notice),
        "minutes" => Ok(DocumentKind::Minutes),
        other => other
            .strip_prefix("custom:")
            .filter(|name| !name.trim().is_empty())
            .map(|name| DocumentKind::Custom(name.to_owned()))
            .ok_or_else(|| format!("نوع سند نامعتبر: {other}")),
    }
}

fn role_from_key(key: &str) -> Result<ParticipantRole, String> {
    match key {
        "author" => Ok(ParticipantRole::Author),
        "signer" => Ok(ParticipantRole::Signer),
        "witness" => Ok(ParticipantRole::Witness),
        "recipient" => Ok(ParticipantRole::Recipient),
        other => other
            .strip_prefix("custom:")
            .filter(|name| !name.trim().is_empty())
            .map(|name| ParticipantRole::Custom(name.to_owned()))
            .ok_or_else(|| format!("نقش نامعتبر: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_pdf_is_managed_copy_with_recorded_hash() {
        let db = tmp_db();
        let session = Session::open(&db).unwrap();
        let src = db.with_extension("source.pdf");
        let bytes = b"%PDF-1.4\nimported body\n%%EOF\n";
        std::fs::write(&src, bytes).unwrap();
        let dto = session.import_pdf(&src, "imp-1").unwrap();
        let expected = payvand_crypto::hex_lower(&payvand_crypto::sha256_digest(bytes));
        assert_eq!(dto.content_sha256.as_deref(), Some(expected.as_str()));
        let managed = PathBuf::from(dto.source_path.clone().unwrap());
        assert_ne!(managed, src);
        // The user's original may change or disappear; the managed copy stays.
        std::fs::write(&src, b"changed after import").unwrap();
        assert_eq!(std::fs::read(&managed).unwrap(), bytes);
        let reloaded = session
            .list_documents()
            .unwrap()
            .into_iter()
            .find(|document| document.id == "imp-1")
            .unwrap();
        assert_eq!(reloaded.content_sha256.as_deref(), Some(expected.as_str()));
    }

    #[test]
    fn tampered_managed_copy_refuses_reimport() {
        let db = tmp_db();
        let session = Session::open(&db).unwrap();
        let src = db.with_extension("source.pdf");
        std::fs::write(&src, b"%PDF-1.4\nsecond\n%%EOF\n").unwrap();
        let dto = session.import_pdf(&src, "imp-2").unwrap();
        let managed = PathBuf::from(dto.source_path.unwrap());
        std::fs::write(&managed, b"tampered").unwrap();
        assert!(session.import_pdf(&src, "imp-3").is_err());
    }

    #[test]
    fn oversized_pdf_is_refused_before_reading() {
        let db = tmp_db();
        let session = Session::open(&db).unwrap();
        let src = db.with_extension("huge.pdf");
        let file = std::fs::File::create(&src).unwrap();
        file.set_len(crate::MAX_IMPORT_PDF_BYTES + 1).unwrap();
        assert!(session.import_pdf(&src, "huge").is_err());
    }

    fn tmp_db() -> PathBuf {
        // Unique per call: tests run in parallel threads of one process, so
        // a shared path let one test delete another test's store.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "payvand-svc-test-{}-{n}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&dir);
        dir
    }

    #[cfg(feature = "signing")]
    #[test]
    fn identity_and_document_share_one_library() {
        let db = tmp_db();
        let session = Session::open(&db).expect("open");
        session
            .create_identity("id-test-1", "Test Signer", "pw-test-123")
            .expect("create identity");
        session
            .create_document(
                "doc-after-identity",
                "After identity",
                "",
                "agreement",
                "body",
                &[("Test Signer".to_owned(), "signer".to_owned())],
                None,
            )
            .expect("document must still be storable after an identity exists");
        assert_eq!(session.list_identities().expect("identities").len(), 1);
        assert_eq!(session.list_documents().expect("documents").len(), 1);
    }

    #[test]
    fn document_lifecycle_without_signing() {
        let db = tmp_db();
        let session = Session::open(&db).unwrap();
        let doc = session
            .create_document(
                "d1",
                "قرارداد همکاری",
                "موضوع",
                "agreement",
                "متن",
                &[("علی".to_owned(), "author".to_owned())],
                None,
            )
            .unwrap();
        assert_eq!(doc.title, "قرارداد همکاری");
        assert_eq!(doc.participants.len(), 1);
        assert_eq!(doc.status_key, "draft");

        let list = session.list_documents().unwrap();
        assert_eq!(list.len(), 1);

        let revised = session
            .revise_document("d1", "قرارداد تازه", "موضوع تازه", "متن تازه", None)
            .unwrap();
        assert_eq!(revised.revision, 2);
        assert_eq!(revised.id, "d1");

        let _ = std::fs::remove_file(&db);
    }

    #[test]
    fn trust_contact_lifecycle() {
        let db = tmp_db();
        let session = Session::open(&db).unwrap();
        let contact = session
            .add_trusted_contact(&"ab".repeat(32), "علی رضایی", "بررسی حضوری")
            .unwrap();
        assert_eq!(contact.trust_key, "fingerprint_matched");
        assert_eq!(session.list_trusted_contacts().unwrap().len(), 1);
        session.revoke_trusted_contact(&"AB".repeat(32)).unwrap();
        assert_eq!(session.list_trusted_contacts().unwrap().len(), 0);
        let _ = std::fs::remove_file(&db);
    }

    #[test]
    fn kind_and_role_parsing() {
        assert_eq!(kind_from_key("consent").unwrap(), DocumentKind::Consent);
        assert_eq!(
            kind_from_key("custom:تفاهم‌نامه").unwrap(),
            DocumentKind::Custom("تفاهم‌نامه".to_owned())
        );
        assert!(kind_from_key("bogus").is_err());
        assert_eq!(role_from_key("signer").unwrap(), ParticipantRole::Signer);
    }
}

/// Built-in Persian document templates as transfer objects (no session
/// required). Shared by the front ends and the Android bridge.
#[must_use]
pub fn builtin_template_dtos() -> Vec<TemplateDto> {
    payvand_domain::builtin_templates()
        .iter()
        .map(|template| TemplateDto {
            id: template.id.to_owned(),
            kind_key: template.kind.key().to_owned(),
            kind_label: l10n::kind_label(&template.kind),
            title: template.title.to_owned(),
            subject: template.subject.to_owned(),
            body: template.body.to_owned(),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Document export, identity import/share (signing build).
// ---------------------------------------------------------------------------

/// Result of rendering a managed document to PDF.
#[cfg(feature = "signing")]
#[derive(Debug, Clone, Serialize)]
pub struct PdfExportDto {
    pub out_path: String,
    pub sha256_hex: String,
    pub bytes: usize,
}

/// Public identity share payload (never contains private key material).
#[cfg(feature = "signing")]
#[derive(Debug, Clone, Serialize)]
pub struct IdentityShareDto {
    pub subject_name: String,
    pub fingerprint_sha256_hex: String,
    pub share_payload: String,
}

/// SHA-256 (lowercase hex) of a file. Signing confirms this exact hash.
///
/// # Errors
/// [`AppError::Io`] when the file cannot be read.
#[cfg(feature = "signing")]
/// Read a PDF file, refusing anything above [`MAX_IMPORT_PDF_BYTES`].
fn read_bounded_pdf(path: &Path) -> Result<Vec<u8>, AppError> {
    let metadata = std::fs::metadata(path)
        .map_err(|err| AppError::Io(format!("{}: {err}", path.display())))?;
    if !metadata.is_file() {
        return Err(AppError::Io(format!("not a regular file: {}", path.display())));
    }
    if metadata.len() > MAX_IMPORT_PDF_BYTES {
        return Err(AppError::Io("PDF is larger than the import limit".to_owned()));
    }
    let bytes = std::fs::read(path)
        .map_err(|err| AppError::Io(format!("{}: {err}", path.display())))?;
    if bytes.len() as u64 > MAX_IMPORT_PDF_BYTES {
        return Err(AppError::Io("PDF is larger than the import limit".to_owned()));
    }
    Ok(bytes)
}

pub fn file_sha256_hex(path: &Path) -> Result<String, AppError> {
    let bytes = std::fs::read(path)
        .map_err(|err| AppError::Io(format!("{}: {err}", path.display())))?;
    Ok(payvand_crypto::hex_lower(&payvand_crypto::sha256_digest(&bytes)))
}

#[cfg(feature = "signing")]
impl Session {
    /// Render a managed document to PDF and write it to `out_path`. This
    /// is the input that signing consumes; the document record itself is
    /// unchanged.
    ///
    /// # Errors
    /// [`AppError::Store`] when the document is missing, [`AppError::Pdf`]
    /// on rendering failure, [`AppError::Io`] on write failure.
    pub fn export_document_pdf(
        &self,
        document_id: &str,
        out_path: &Path,
    ) -> Result<PdfExportDto, AppError> {
        let store = self.document_store();
        let document = store
            .load_document(document_id)
            .map_err(AppError::Store)?
            .ok_or_else(|| AppError::Store(format!("سند یافت نشد: {document_id}")))?;
        let bytes = payvand_pdf_create::adapter::render_pdf(&document)
            .map_err(|err| AppError::Pdf(err.to_string()))?;
        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|err| AppError::Io(format!("{}: {err}", parent.display())))?;
            }
        }
        std::fs::write(out_path, &bytes)
            .map_err(|err| AppError::Io(format!("{}: {err}", out_path.display())))?;
        Ok(PdfExportDto {
            out_path: out_path.display().to_string(),
            sha256_hex: payvand_crypto::hex_lower(&payvand_crypto::sha256_digest(&bytes)),
            bytes: bytes.len(),
        })
    }

    /// Import a PKCS#12 identity after the consent policy gate, then
    /// register its public metadata. The password is used for this call
    /// only.
    ///
    /// # Errors
    /// [`AppError::Io`] when the file cannot be read, [`AppError::Identity`]
    /// when policy refuses or parsing fails, [`AppError::Store`] on
    /// registry failure.
    pub fn import_identity(
        &self,
        id: &str,
        p12_path: &Path,
        password: &str,
        consent_legacy: bool,
    ) -> Result<IdentityDto, AppError> {
        let der = std::fs::read(p12_path)
            .map_err(|err| AppError::Io(format!("{}: {err}", p12_path.display())))?;
        let class = payvand_identity::adapter::classify_p12(&der);
        if payvand_identity::import_decision(class, !password.is_empty(), consent_legacy)
            == payvand_identity::ImportDecision::Deny
        {
            return Err(AppError::Identity(format!(
                "واردسازی توسط سیاست رد شد (کلاس رمزنگاری: {class:?}); بایگانی‌های قدیمی یا ناشناخته نیاز به تأیید صریح دارند"
            )));
        }
        let secret = SecretPassword::from_text(password);
        let imported = payvand_identity::adapter::import_pkcs12_with_consent(
            id,
            &der,
            &secret,
            SystemClock.now_unix(),
            consent_legacy,
        )
        .map_err(|err| AppError::Identity(err.to_string()))?;
        let fingerprint_hex = payvand_crypto::hex_lower(imported.signer.fingerprint());
        let registered = RegisterIdentity {
            store: &self.identity_registry(),
        }
        .execute(
            id,
            &imported.summary.subject_name,
            &fingerprint_hex,
            &p12_path.to_string_lossy(),
            SystemClock.now_unix(),
        )
        .map_err(|err| AppError::Store(err.to_string()))?;
        Ok(IdentityDto::from_registered(&registered))
    }

    /// Produce the public share payload for an identity, so the other party
    /// can add its fingerprint to their trust list.
    ///
    /// # Errors
    /// [`AppError::Identity`] when the archive cannot be opened.
    pub fn identity_share(
        &self,
        id: &str,
        p12_path: &Path,
        password: &str,
    ) -> Result<IdentityShareDto, AppError> {
        let der = std::fs::read(p12_path)
            .map_err(|err| AppError::Io(format!("{}: {err}", p12_path.display())))?;
        let secret = SecretPassword::from_text(password);
        let imported =
            payvand_identity::adapter::import_pkcs12(id, &der, &secret, SystemClock.now_unix())
                .map_err(|err| AppError::Identity(err.to_string()))?;
        let fingerprint_hex = payvand_crypto::hex_lower(imported.signer.fingerprint());
        let share_payload = payvand_identity::share::identity_share_payload(&fingerprint_hex)
            .ok_or_else(|| AppError::Identity("اثر انگشت نامعتبر است".to_owned()))?;
        Ok(IdentityShareDto {
            subject_name: imported.summary.subject_name,
            fingerprint_sha256_hex: fingerprint_hex,
            share_payload,
        })
    }
}
