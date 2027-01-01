//! Synchronous use-cases called by the UI/composition root.

use crate::ports::{
    DocumentSigner, DocumentStore, IdentityRegistryStore, PdfSignatureEngine, SignPdfRequest,
    SignedPdf, SigningError, TrustStore, VerifyError,
};
use payvand_domain::{
    Document, DocumentKind, DocumentStatus, DomainError, FinancialTerms, OverallStatus,
    RegisteredIdentity, TrustLevel, TrustedContact, VerificationReport, is_sha256_hex,
};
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviseDocumentError {
    NotFound(String),
    Domain(DomainError),
    Store(String),
}

impl fmt::Display for ReviseDocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "document not found: {id}"),
            Self::Domain(err) => write!(f, "{err}"),
            Self::Store(msg) => write!(f, "storage error: {msg}"),
        }
    }
}

impl std::error::Error for ReviseDocumentError {}

/// Edit a document's content (SPEC section 4). Every edit creates a
/// new revision: an unsigned document is edited in place with its
/// revision bumped (and returned to draft), while editing a signed
/// revision keeps that revision's record untouched apart from the
/// `Superseded` status and stores the edit as a new draft revision.
/// Signed PDF bytes are never rewritten.
pub struct ReviseDocument<'a> {
    pub store: &'a dyn DocumentStore,
}

impl ReviseDocument<'_> {
    /// # Errors
    /// [`ReviseDocumentError`] when the document does not exist, the
    /// new title is blank, or persistence fails.
    pub fn execute(
        &self,
        id: &str,
        title: &str,
        subject: &str,
        body: &str,
        financial: Option<FinancialTerms>,
        now_unix: i64,
    ) -> Result<Document, ReviseDocumentError> {
        let mut document = self
            .store
            .load_document(id)
            .map_err(ReviseDocumentError::Store)?
            .ok_or_else(|| ReviseDocumentError::NotFound(id.to_owned()))?;
        if title.trim().is_empty() {
            return Err(ReviseDocumentError::Domain(DomainError::EmptyTitle));
        }
        let was_signed = document.status.is_signed();
        let previous_revision = document.revision;
        let new_revision = previous_revision.saturating_add(1);
        let mut previous = document.clone();
        document.title.clear();
        document.title.push_str(title);
        document.subject.clear();
        document.subject.push_str(subject);
        document.body.clear();
        document.body.push_str(body);
        document.financial = financial;
        document.revision = new_revision;
        document.status = DocumentStatus::Draft;
        if was_signed {
            previous.status = DocumentStatus::Superseded;
            self.store
                .save_document(&previous)
                .map_err(ReviseDocumentError::Store)?;
            document.id = format!("{}-r{new_revision}", previous.id);
            document.created_unix = now_unix;
            document.source_path = None;
        }
        self.store
            .save_document(&document)
            .map_err(ReviseDocumentError::Store)?;
        Ok(document)
    }
}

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
    Store(String),
}

impl fmt::Display for VerifyDocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Engine(err) => write!(f, "{err}"),
            Self::Store(msg) => write!(f, "trust store error: {msg}"),
        }
    }
}

impl std::error::Error for VerifyDocumentError {}

/// Promote each signer's local trust level from the trust store:
/// a fingerprint match upgrades (never downgrades) the reported
/// trust. The recorded level is a local user assertion, reported
/// as such — it does not change any cryptographic dimension.
fn apply_trust(report: &mut VerificationReport, store: &dyn TrustStore) -> Result<(), String> {
    for signer in &mut report.signers {
        let Some(contact) = store.load_contact(&signer.fingerprint_sha256_hex)? else {
            continue;
        };
        if contact.trust > signer.trust {
            signer.trust = contact.trust;
        }
    }
    Ok(())
}

/// Verify a PDF and return the eight-dimension report.
pub struct VerifyDocument<'a> {
    pub engine: &'a dyn PdfSignatureEngine,
    /// Optional local trust store; matching signer fingerprints get
    /// their recorded trust level promoted into the report.
    pub trust_store: Option<&'a dyn TrustStore>,
}

impl VerifyDocument<'_> {
    /// # Errors
    /// [`VerifyDocumentError`] when the engine cannot verify the PDF
    /// or the trust store cannot be read.
    pub fn execute(&self, path: &Path) -> Result<VerificationReport, VerifyDocumentError> {
        let mut report = self
            .engine
            .verify_pdf(path)
            .map_err(VerifyDocumentError::Engine)?;
        if let Some(store) = self.trust_store {
            apply_trust(&mut report, store).map_err(VerifyDocumentError::Store)?;
        }
        Ok(report)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustStoreError {
    Domain(DomainError),
    Store(String),
}

impl fmt::Display for TrustStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Domain(err) => write!(f, "{err}"),
            Self::Store(msg) => write!(f, "trust store error: {msg}"),
        }
    }
}

impl std::error::Error for TrustStoreError {}

/// Record a locally trusted identity by certificate fingerprint
/// (SPEC section 6.2). The caller asserts the out-of-band check
/// happened; `trust` is the level being recorded.
pub struct TrustContactByFingerprint<'a> {
    pub store: &'a dyn TrustStore,
}

impl TrustContactByFingerprint<'_> {
    /// # Errors
    /// [`TrustStoreError`] on a malformed fingerprint/name or a
    /// storage failure.
    pub fn execute(
        &self,
        fingerprint_sha256_hex: &str,
        subject_name: &str,
        trust: TrustLevel,
        note: &str,
        created_unix: i64,
    ) -> Result<TrustedContact, TrustStoreError> {
        let contact = TrustedContact::new(
            fingerprint_sha256_hex,
            subject_name,
            trust,
            note,
            created_unix,
        )
        .map_err(TrustStoreError::Domain)?;
        self.store
            .save_contact(&contact)
            .map_err(TrustStoreError::Store)?;
        Ok(contact)
    }
}

/// Remove a locally trusted identity (revoke local trust; this is
/// not certificate revocation and never affects cryptographic facts).
pub struct RevokeTrustedContact<'a> {
    pub store: &'a dyn TrustStore,
}

impl RevokeTrustedContact<'_> {
    /// # Errors
    /// [`TrustStoreError`] on a malformed fingerprint or a storage
    /// failure.
    pub fn execute(&self, fingerprint_sha256_hex: &str) -> Result<(), TrustStoreError> {
        let normalized = fingerprint_sha256_hex.to_ascii_lowercase();
        if !is_sha256_hex(&normalized) {
            return Err(TrustStoreError::Domain(DomainError::InvalidFingerprint));
        }
        self.store
            .delete_contact(&normalized)
            .map_err(TrustStoreError::Store)
    }
}

/// How many planned signers a verification report already satisfies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SigningProgress {
    /// Planned signers matched by a signature in the report.
    pub matched: usize,
    /// Total planned signers.
    pub planned: usize,
}

/// Match planned signer identities against a report's signers, in plan
/// order, each report signer satisfying at most one plan entry. Only the
/// certificate fingerprint counts; names and subject strings never match.
/// A plan slot with no fingerprint is never satisfied.
#[must_use]
pub fn signing_progress(plan: &[Option<String>], report: &VerificationReport) -> SigningProgress {
    let mut used = vec![false; report.signers.len()];
    let mut matched = 0usize;
    for expected in plan {
        let Some(expected) = expected else {
            continue;
        };
        for (index, signer) in report.signers.iter().enumerate() {
            if !used[index] && signer.fingerprint_sha256_hex.eq_ignore_ascii_case(expected) {
                used[index] = true;
                matched += 1;
                break;
            }
        }
    }
    SigningProgress {
        matched,
        planned: plan.len(),
    }
}

/// Enforce the sequential order (SPEC section 8, ADR-0003): when a document
/// has a signing plan, the signer must be a bound slot and every earlier
/// slot must already be satisfied by a verified signature. An unbound earlier
/// slot can never be satisfied, so it blocks the sequence until it is bound.
///
/// # Errors
/// [`AppendSignatureError::NotPlannedSigner`] or
/// [`AppendSignatureError::OutOfTurn`].
pub fn check_signing_turn(
    plan: &[Option<String>],
    before: &VerificationReport,
    signer_fingerprint_hex: &str,
) -> Result<(), AppendSignatureError> {
    if plan.is_empty() {
        return Ok(());
    }
    let Some(position) = plan.iter().position(|slot| {
        slot.as_deref()
            .is_some_and(|fp| fp.eq_ignore_ascii_case(signer_fingerprint_hex))
    }) else {
        return Err(AppendSignatureError::NotPlannedSigner);
    };
    let mut used = vec![false; before.signers.len()];
    for slot in &plan[..position] {
        let Some(expected) = slot else {
            return Err(AppendSignatureError::OutOfTurn);
        };
        let found = before.signers.iter().enumerate().position(|(index, signer)| {
            !used[index] && signer.fingerprint_sha256_hex.eq_ignore_ascii_case(expected)
        });
        match found {
            Some(index) => used[index] = true,
            None => return Err(AppendSignatureError::OutOfTurn),
        }
    }
    Ok(())
}

/// Derive a managed document's workflow status from its signing
/// plan and a verification report: `FullySigned` once every planned
/// signer is present, `PartiallySigned` while signatures exist but
/// the plan is incomplete, otherwise `Draft`.
#[must_use]
pub fn assess_document_status(
    plan: &[Option<String>],
    report: &VerificationReport,
) -> DocumentStatus {
    if plan.is_empty() {
        return if report.signers.is_empty() {
            DocumentStatus::Draft
        } else {
            DocumentStatus::PartiallySigned
        };
    }
    let progress = signing_progress(plan, report);
    if progress.matched >= progress.planned {
        DocumentStatus::FullySigned
    } else if progress.matched > 0 || !report.signers.is_empty() {
        DocumentStatus::PartiallySigned
    } else {
        DocumentStatus::Draft
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppendSignatureError {
    /// The signing identity already signed this document.
    DuplicateSigner,
    /// Pre-sign verification of the input file failed.
    Verify(VerifyError),
    /// The signing itself (or its confirmation) was refused.
    Signing(SignDocumentError),
    /// The linked document id does not exist.
    DocumentNotFound(String),
    /// The signer is not one of the document's bound signers.
    NotPlannedSigner,
    /// An earlier signer in the sequence has not signed yet (or has no
    /// identity bound), so this signer is not next.
    OutOfTurn,
    Store(String),
}

impl fmt::Display for AppendSignatureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateSigner => {
                write!(f, "this identity has already signed this document")
            }
            Self::NotPlannedSigner => {
                write!(f, "this identity is not a bound signer of the document")
            }
            Self::OutOfTurn => write!(f, "an earlier signer has not signed yet"),
            Self::Verify(err) => write!(f, "{err}"),
            Self::Signing(err) => write!(f, "{err}"),
            Self::DocumentNotFound(id) => write!(f, "document not found: {id}"),
            Self::Store(msg) => write!(f, "storage error: {msg}"),
        }
    }
}

impl std::error::Error for AppendSignatureError {}

impl From<VerifyError> for AppendSignatureError {
    fn from(err: VerifyError) -> Self {
        Self::Verify(err)
    }
}

impl From<SignDocumentError> for AppendSignatureError {
    fn from(err: SignDocumentError) -> Self {
        Self::Signing(err)
    }
}

/// Outcome of appending one signature in a sequential workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppendSignatureOutcome {
    /// The signed output and its full re-verification report.
    pub signed: SignedPdf,
    /// Signatures already present before this append.
    pub existing_signers: usize,
    /// Assessed managed-document status, when a document was linked.
    pub document_status: Option<DocumentStatus>,
}

/// Append the next signature to a PDF (SPEC section 5): verify the
/// current revision first, refuse a signer whose certificate
/// fingerprint already appears (no identity signs twice), then sign
/// through [`SignDocument`] (incremental update; earlier signatures
/// are re-validated after every append). When a managed document is
/// linked, its status is assessed against the signing plan and —
/// with `persist_status` — stored.
pub struct AppendSignature<'a> {
    pub engine: &'a dyn PdfSignatureEngine,
    pub store: Option<&'a dyn DocumentStore>,
}

impl AppendSignature<'_> {
    /// # Errors
    /// [`AppendSignatureError`] when the input cannot be verified,
    /// the signer already signed, confirmation mismatches, the
    /// re-verification report is failed, or persistence fails.
    pub fn execute(
        &self,
        document_id: Option<&str>,
        persist_status: bool,
        request: &SignPdfRequest,
        confirmation: &ConfirmSigning,
        signer: &dyn DocumentSigner,
    ) -> Result<AppendSignatureOutcome, AppendSignatureError> {
        let before = self.engine.verify_pdf(&request.input_path)?;
        let fingerprint_hex = payvand_crypto::hex_lower(&signer.fingerprint_sha256());
        if before.signers.iter().any(|existing| {
            existing
                .fingerprint_sha256_hex
                .eq_ignore_ascii_case(&fingerprint_hex)
        }) {
            return Err(AppendSignatureError::DuplicateSigner);
        }
        let store = match document_id {
            Some(_) => Some(self.store.ok_or_else(|| {
                AppendSignatureError::Store(
                    "document store required when a document is linked".to_owned(),
                )
            })?),
            None => None,
        };
        let mut document = None;
        if let (Some(store), Some(id)) = (store, document_id) {
            document = Some(
                store
                    .load_document(id)
                    .map_err(AppendSignatureError::Store)?
                    .ok_or_else(|| AppendSignatureError::DocumentNotFound(id.to_owned()))?,
            );
        }
        if let Some(linked) = &document {
            check_signing_turn(
                &linked.signing_plan_fingerprints(),
                &before,
                &fingerprint_hex,
            )?;
        }
        let signed_pdf = SignDocument {
            engine: self.engine,
        }
        .execute(request, confirmation, signer)?;
        let mut document_status = None;
        if let Some(linked) = &mut document {
            let status =
                assess_document_status(&linked.signing_plan_fingerprints(), &signed_pdf.report_after_signing);
            document_status = Some(status);
            if persist_status {
                linked.status = status;
                // `store` is `Some` whenever a document was loaded.
                if let Some(store) = store {
                    store
                        .save_document(linked)
                        .map_err(AppendSignatureError::Store)?;
                }
            }
        }
        Ok(AppendSignatureOutcome {
            signed: signed_pdf,
            existing_signers: before.signers.len(),
            document_status,
        })
    }
}

/// Record signing progress for a managed document after its signed
/// file was saved elsewhere (e.g. a GUI save dialog): recompute the
/// status from the plan and the post-signing report, persist it,
/// and return it.
pub struct RecordSigningProgress<'a> {
    pub store: &'a dyn DocumentStore,
}

impl RecordSigningProgress<'_> {
    /// # Errors
    /// [`AppendSignatureError`] when the document is missing or
    /// persistence fails.
    pub fn execute(
        &self,
        document_id: &str,
        report: &VerificationReport,
    ) -> Result<DocumentStatus, AppendSignatureError> {
        let mut document = self
            .store
            .load_document(document_id)
            .map_err(AppendSignatureError::Store)?
            .ok_or_else(|| AppendSignatureError::DocumentNotFound(document_id.to_owned()))?;
        let status = assess_document_status(&document.signing_plan_fingerprints(), report);
        document.status = status;
        self.store
            .save_document(&document)
            .map_err(AppendSignatureError::Store)?;
        Ok(status)
    }
}

/// List locally trusted identities, ordered by fingerprint.
pub struct ListTrustedContacts<'a> {
    pub store: &'a dyn TrustStore,
}

impl ListTrustedContacts<'_> {
    /// # Errors
    /// [`TrustStoreError`] on a storage failure.
    pub fn execute(&self) -> Result<Vec<TrustedContact>, TrustStoreError> {
        let mut contacts = self.store.list_contacts().map_err(TrustStoreError::Store)?;
        contacts.sort_by(|a, b| a.fingerprint_sha256_hex.cmp(&b.fingerprint_sha256_hex));
        Ok(contacts)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityRegistryError {
    Domain(DomainError),
    Store(String),
}

impl fmt::Display for IdentityRegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Domain(err) => write!(f, "{err}"),
            Self::Store(msg) => write!(f, "storage error: {msg}"),
        }
    }
}

impl std::error::Error for IdentityRegistryError {}

/// Register a locally held identity by its public metadata
/// (SPEC section 6.1). The `.p12` file itself stays user-controlled;
/// only its path and public fingerprint are recorded.
pub struct RegisterIdentity<'a> {
    pub store: &'a dyn IdentityRegistryStore,
}

impl RegisterIdentity<'_> {
    /// # Errors
    /// [`IdentityRegistryError`] on malformed registration data or
    /// a storage failure.
    pub fn execute(
        &self,
        id: &str,
        subject_name: &str,
        fingerprint_sha256_hex: &str,
        p12_path: &str,
        created_unix: i64,
    ) -> Result<RegisteredIdentity, IdentityRegistryError> {
        let identity = RegisteredIdentity::new(
            id,
            subject_name,
            fingerprint_sha256_hex,
            p12_path,
            created_unix,
        )
        .map_err(IdentityRegistryError::Domain)?;
        self.store
            .save_identity(&identity)
            .map_err(IdentityRegistryError::Store)?;
        Ok(identity)
    }
}

/// List registered identities, ordered by id.
pub struct ListIdentities<'a> {
    pub store: &'a dyn IdentityRegistryStore,
}

impl ListIdentities<'_> {
    /// # Errors
    /// [`IdentityRegistryError`] when the registry cannot be read.
    pub fn execute(&self) -> Result<Vec<RegisteredIdentity>, IdentityRegistryError> {
        let mut identities = self
            .store
            .list_identities()
            .map_err(IdentityRegistryError::Store)?;
        identities.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(identities)
    }
}

/// Remove a registry entry. The referenced `.p12` file is never
/// touched; this only forgets the local registration.
pub struct RemoveIdentity<'a> {
    pub store: &'a dyn IdentityRegistryStore,
}

impl RemoveIdentity<'_> {
    /// # Errors
    /// [`IdentityRegistryError`] when the registry cannot be written.
    pub fn execute(&self, id: &str) -> Result<(), IdentityRegistryError> {
        self.store
            .delete_identity(id)
            .map_err(IdentityRegistryError::Store)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportExternalPdfError {
    Read(String),
    Domain(DomainError),
    Store(String),
}

impl fmt::Display for ImportExternalPdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(msg) => write!(f, "{msg}"),
            Self::Domain(err) => write!(f, "{err}"),
            Self::Store(msg) => write!(f, "storage error: {msg}"),
        }
    }
}

impl std::error::Error for ImportExternalPdfError {}

/// Register an existing PDF file in the local document library
/// (SPEC scenario B). The file is never modified; the initial
/// workflow status reflects whether verification finds signatures.
pub struct ImportExternalPdf<'a> {
    pub store: &'a dyn DocumentStore,
    pub engine: &'a dyn PdfSignatureEngine,
}

impl ImportExternalPdf<'_> {
    /// # Errors
    /// [`ImportExternalPdfError`] when the file cannot be read, the
    /// derived document is invalid, or persistence fails.
    pub fn execute(
        &self,
        path: &Path,
        id: impl Into<String>,
        created_unix: i64,
    ) -> Result<Document, ImportExternalPdfError> {
        // Existence/shape check only: the bytes are verified (under
        // the engine's size limits) by `verify_pdf` below. Reading
        // the whole file here just to discard it would load an
        // unbounded file into memory before any limit applies.
        let metadata = std::fs::metadata(path)
            .map_err(|err| ImportExternalPdfError::Read(format!("cannot read PDF: {err}")))?;
        if !metadata.is_file() {
            return Err(ImportExternalPdfError::Read(format!(
                "not a regular file: {}",
                path.display()
            )));
        }
        let title = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .filter(|stem| !stem.trim().is_empty())
            .unwrap_or_else(|| "سند واردشده".to_owned());
        let mut document = Document::new(
            id,
            title,
            "",
            DocumentKind::Custom("واردشده".to_owned()),
            "",
            Vec::new(),
            created_unix,
        )
        .map_err(ImportExternalPdfError::Domain)?;
        document.source_path = Some(path.to_string_lossy().into_owned());
        document.status = match self.engine.verify_pdf(path) {
            Ok(report) if !report.signers.is_empty() => DocumentStatus::PartiallySigned,
            _ => DocumentStatus::ReadyForSignature,
        };
        self.store
            .save_document(&document)
            .map_err(ImportExternalPdfError::Store)?;
        Ok(document)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportEvidenceError {
    Read(String),
    Verify(VerifyDocumentError),
    Evidence(String),
}

impl fmt::Display for ExportEvidenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(msg) => write!(f, "{msg}"),
            Self::Verify(err) => write!(f, "{err}"),
            Self::Evidence(msg) => write!(f, "evidence bundle error: {msg}"),
        }
    }
}

impl std::error::Error for ExportEvidenceError {}

impl From<VerifyDocumentError> for ExportEvidenceError {
    fn from(err: VerifyDocumentError) -> Self {
        Self::Verify(err)
    }
}

/// Hard cap for reading a PDF into memory during evidence export;
/// mirrors the engine adapter's default file-size limit so an
/// oversized file is refused before verification work starts.
const MAX_EVIDENCE_PDF_BYTES: u64 = 25 * 1024 * 1024;

/// Read a regular file under [`MAX_EVIDENCE_PDF_BYTES`].
fn read_pdf_capped(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let file = std::fs::File::open(path).map_err(|err| err.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_EVIDENCE_PDF_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| err.to_string())?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_EVIDENCE_PDF_BYTES {
        return Err(format!(
            "PDF exceeds the {MAX_EVIDENCE_PDF_BYTES}-byte evidence limit"
        ));
    }
    Ok(bytes)
}

/// Export a public evidence bundle (SPEC section 7): the signed PDF,
/// canonical manifest, full verification report, and per-signer
/// public summaries, packed as a deterministic ZIP. The bundle
/// structurally cannot contain private keys or passwords.
pub struct ExportEvidenceBundle<'a> {
    pub engine: &'a dyn PdfSignatureEngine,
    pub trust_store: Option<&'a dyn TrustStore>,
}

impl ExportEvidenceBundle<'_> {
    /// # Errors
    /// [`ExportEvidenceError`] when the PDF cannot be read/verified
    /// or the manifest cannot be built.
    pub fn execute(
        &self,
        pdf_path: &Path,
        document: Option<&Document>,
        created_unix: i64,
    ) -> Result<Vec<u8>, ExportEvidenceError> {
        let pdf_bytes = read_pdf_capped(pdf_path)
            .map_err(|err| ExportEvidenceError::Read(format!("cannot read PDF: {err}")))?;
        let report = VerifyDocument {
            engine: self.engine,
            trust_store: self.trust_store,
        }
        .execute(pdf_path)?;
        // The bundle embeds the bytes read above; refuse to ship a
        // bundle whose document.pdf does not match the verified
        // report (the file changed between the two reads).
        let bundled_hash = payvand_crypto::hex_lower(&payvand_crypto::sha256_digest(&pdf_bytes));
        if bundled_hash != report.document_sha256_hex {
            return Err(ExportEvidenceError::Read(
                "PDF changed while the evidence bundle was being built".to_owned(),
            ));
        }
        let manifest = if let Some(document) = document {
            payvand_evidence::EvidenceManifest::from_document_and_report(
                document,
                &report,
                created_unix,
            )
        } else {
            let fingerprints: Vec<String> = report
                .signers
                .iter()
                .map(|signer| signer.fingerprint_sha256_hex.clone())
                .collect();
            let has_timestamp = report
                .signers
                .iter()
                .any(|signer| signer.timestamp == payvand_domain::TimestampStatus::Valid);
            let short_hash = report
                .document_sha256_hex
                .get(..12)
                .unwrap_or(&report.document_sha256_hex);
            let stem = pdf_path
                .file_stem()
                .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
            payvand_evidence::EvidenceManifest::new(
                format!("external-{short_hash}"),
                stem,
                report.document_sha256_hex.clone(),
                &fingerprints,
                has_timestamp,
                created_unix,
            )
            .map(|manifest| manifest.with_overall_status(report.overall_status()))
        }
        .map_err(|err| ExportEvidenceError::Evidence(err.to_string()))?;
        let mut entries = vec![
            ("document.pdf".to_owned(), pdf_bytes),
            (
                "manifest.json".to_owned(),
                manifest.to_canonical_json().into_bytes(),
            ),
            (
                "report.json".to_owned(),
                payvand_evidence::report_to_json(&report).into_bytes(),
            ),
            (
                "signers.json".to_owned(),
                payvand_evidence::signers_to_json(&report).into_bytes(),
            ),
        ];
        // Embed each signer's public certificate (SPEC section 7):
        // the bundle must be verifiable standalone, without the
        // signer's keystore. Hex that does not decode is skipped;
        // the fingerprint in signers.json remains the reference.
        for signer in &report.signers {
            if signer.certificate_der_hex.is_empty() {
                continue;
            }
            if let Some(der) = payvand_crypto::hex_decode(&signer.certificate_der_hex) {
                entries.push((
                    format!("certificates/signer-{}.der", signer.signer_index),
                    der,
                ));
            }
        }
        Ok(payvand_evidence::bundle_to_zip(&entries))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::{SignerError, SigningError, VerifyError};
    use payvand_domain::{
        ChainStatus, CmsStatus, IntegrityStatus, Participant, ParticipantRole, RevisionStatus,
        RevocationStatus, SignerVerification, TimestampStatus, TrustLevel,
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
                certificate_der_hex: String::new(),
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
        fn verify_pdf(&self, path: &Path) -> Result<VerificationReport, VerifyError> {
            // Report the hash of the actual file bytes, like the
            // real engine, so evidence-export hash checks run
            // against realistic data.
            let mut report = self.report.clone();
            if let Ok(bytes) = std::fs::read(path) {
                report.document_sha256_hex =
                    payvand_crypto::hex_lower(&payvand_crypto::sha256_digest(&bytes));
            }
            Ok(report)
        }
    }

    fn request() -> SignPdfRequest {
        SignPdfRequest {
            input_path: PathBuf::from("in.pdf"),
            output_path: PathBuf::from("out.pdf"),
            expected_pdf_sha256_hex: "ab".repeat(32),
            signer_identity_id: "identity-1".to_owned(),
            visible_appearance_text: None,
            signer_name: None,
            sign_location: None,
            visible_appearance: false,
            timestamp_url: None,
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

    struct FakeTrustStore {
        contacts: std::cell::RefCell<Vec<payvand_domain::TrustedContact>>,
    }

    impl crate::ports::TrustStore for FakeTrustStore {
        fn save_contact(&self, contact: &payvand_domain::TrustedContact) -> Result<(), String> {
            self.contacts.borrow_mut().push(contact.clone());
            Ok(())
        }

        fn load_contact(
            &self,
            fingerprint_sha256_hex: &str,
        ) -> Result<Option<payvand_domain::TrustedContact>, String> {
            Ok(self
                .contacts
                .borrow()
                .iter()
                .find(|c| c.fingerprint_sha256_hex == fingerprint_sha256_hex)
                .cloned())
        }

        fn list_contacts(&self) -> Result<Vec<payvand_domain::TrustedContact>, String> {
            Ok(self.contacts.borrow().clone())
        }

        fn delete_contact(&self, fingerprint_sha256_hex: &str) -> Result<(), String> {
            self.contacts
                .borrow_mut()
                .retain(|c| c.fingerprint_sha256_hex != fingerprint_sha256_hex);
            Ok(())
        }
    }

    #[test]
    fn verify_promotes_trust_from_store_only_on_fingerprint_match() {
        let engine = FakeEngine {
            report: good_report(),
        };
        let store = FakeTrustStore {
            contacts: std::cell::RefCell::new(Vec::new()),
        };
        TrustContactByFingerprint { store: &store }
            .execute(
                &"09".repeat(32),
                "تست",
                TrustLevel::FingerprintMatched,
                "",
                1_700_000_000,
            )
            .unwrap();
        let verify = VerifyDocument {
            engine: &engine,
            trust_store: Some(&store),
        };
        let report = verify.execute(Path::new("x.pdf")).unwrap();
        assert_eq!(report.signers[0].trust, TrustLevel::FingerprintMatched);

        // Unknown fingerprint stays self-asserted.
        let empty = FakeTrustStore {
            contacts: std::cell::RefCell::new(Vec::new()),
        };
        let verify = VerifyDocument {
            engine: &engine,
            trust_store: Some(&empty),
        };
        let report = verify.execute(Path::new("x.pdf")).unwrap();
        assert_eq!(report.signers[0].trust, TrustLevel::SelfAsserted);
    }

    #[test]
    fn trust_contact_lifecycle_and_validation() {
        let store = FakeTrustStore {
            contacts: std::cell::RefCell::new(Vec::new()),
        };
        let add = TrustContactByFingerprint { store: &store };
        assert!(matches!(
            add.execute("xyz", "x", TrustLevel::FingerprintMatched, "", 0),
            Err(TrustStoreError::Domain(DomainError::InvalidFingerprint))
        ));
        add.execute(
            &"ab".repeat(32),
            "علی",
            TrustLevel::CaValidated,
            "بررسی حضوری",
            1_700_000_001,
        )
        .unwrap();
        let list = ListTrustedContacts { store: &store }.execute().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].trust, TrustLevel::CaValidated);
        RevokeTrustedContact { store: &store }
            .execute(&"AB".repeat(32))
            .unwrap();
        let remaining = ListTrustedContacts { store: &store }.execute().unwrap();
        assert_eq!(remaining, Vec::new());
    }

    struct FakeDocumentStore {
        documents: std::cell::RefCell<Vec<Document>>,
    }

    impl DocumentStore for FakeDocumentStore {
        fn save_document(&self, document: &Document) -> Result<(), String> {
            let mut documents = self.documents.borrow_mut();
            if let Some(existing) = documents.iter_mut().find(|d| d.id == document.id) {
                *existing = document.clone();
            } else {
                documents.push(document.clone());
            }
            Ok(())
        }

        fn load_document(&self, id: &str) -> Result<Option<Document>, String> {
            Ok(self.documents.borrow().iter().find(|d| d.id == id).cloned())
        }

        fn list_documents(&self) -> Result<Vec<Document>, String> {
            Ok(self.documents.borrow().clone())
        }
    }

    fn temp_pdf(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "payvand-usecase-test-{}-{name}",
            std::process::id()
        ));
        std::fs::write(&path, b"%PDF-fake").unwrap();
        path
    }

    #[test]
    fn import_external_pdf_derives_status_from_signatures() {
        let engine = FakeEngine {
            report: good_report(),
        };
        let store = FakeDocumentStore {
            documents: std::cell::RefCell::new(Vec::new()),
        };
        let path = temp_pdf("signed.pdf");
        let document = ImportExternalPdf {
            store: &store,
            engine: &engine,
        }
        .execute(&path, "imported-1", 1_700_000_002)
        .unwrap();
        assert_eq!(document.status, DocumentStatus::PartiallySigned);
        assert_eq!(
            document.title,
            format!("payvand-usecase-test-{}-signed", std::process::id())
        );
        assert_eq!(
            document.source_path.as_deref(),
            Some(path.to_string_lossy().as_ref())
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn evidence_bundle_is_deterministic_zip_with_public_entries() {
        let engine = FakeEngine {
            report: good_report(),
        };
        let path = temp_pdf("bundle.pdf");
        let export = ExportEvidenceBundle {
            engine: &engine,
            trust_store: None,
        };
        let zip = export.execute(&path, None, 1_700_000_003).unwrap();
        assert_eq!(&zip[0..4], b"PK\x03\x04");
        // Manifest records the overall conclusion even unlinked
        // (good_report has every dimension established: verified).
        assert!(
            zip.windows(b"\"verified\"".len())
                .any(|w| w == b"\"verified\""),
            "manifest/report must carry the overall status"
        );
        for needle in [
            &b"document.pdf"[..],
            &b"manifest.json"[..],
            &b"report.json"[..],
        ] {
            assert!(
                zip.windows(needle.len()).any(|w| w == needle),
                "zip missing entry"
            );
        }
        let again = export.execute(&path, None, 1_700_000_003).unwrap();
        assert_eq!(zip, again);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn evidence_bundle_refuses_when_bundled_bytes_mismatch_report() {
        // An engine whose report hash does not match the file bytes
        // (file changed between reads) must not produce a bundle.
        struct FixedHashEngine;
        impl PdfSignatureEngine for FixedHashEngine {
            fn sign_pdf(
                &self,
                _request: &SignPdfRequest,
                _signer: &dyn DocumentSigner,
            ) -> Result<SignedPdf, SigningError> {
                Err(SigningError::Rejected("unused".to_owned()))
            }
            fn verify_pdf(&self, _path: &Path) -> Result<VerificationReport, VerifyError> {
                Ok(good_report())
            }
        }
        let engine = FixedHashEngine;
        let path = temp_pdf("bundle-mismatch.pdf");
        let export = ExportEvidenceBundle {
            engine: &engine,
            trust_store: None,
        };
        assert!(matches!(
            export.execute(&path, None, 1_700_000_004),
            Err(ExportEvidenceError::Read(_))
        ));
        let _ = std::fs::remove_file(&path);
    }

    /// Engine with scripted before/after reports for sequential
    /// signing tests.
    struct ScriptedEngine {
        before: VerificationReport,
        after: VerificationReport,
    }

    impl PdfSignatureEngine for ScriptedEngine {
        fn sign_pdf(
            &self,
            request: &SignPdfRequest,
            _signer: &dyn DocumentSigner,
        ) -> Result<SignedPdf, SigningError> {
            Ok(SignedPdf {
                output_path: request.output_path.clone(),
                output_sha256_hex: "cd".repeat(32),
                signer_fingerprint_sha256_hex: "09".repeat(32),
                report_after_signing: self.after.clone(),
            })
        }

        fn verify_pdf(&self, _path: &Path) -> Result<VerificationReport, VerifyError> {
            Ok(self.before.clone())
        }
    }

    fn report_with_signers(entries: &[(&str, &str)]) -> VerificationReport {
        VerificationReport {
            document_sha256_hex: "ab".repeat(32),
            signers: entries
                .iter()
                .enumerate()
                .map(|(index, (subject, fingerprint))| SignerVerification {
                    signer_index: u32::try_from(index).unwrap_or(u32::MAX),
                    subject_name: (*subject).to_owned(),
                    fingerprint_sha256_hex: (*fingerprint).to_owned(),
                    certificate_der_hex: String::new(),
                    trust: TrustLevel::SelfAsserted,
                    integrity: IntegrityStatus::Valid,
                    cms: CmsStatus::Valid,
                    chain: ChainStatus::Unavailable,
                    revocation: RevocationStatus::NotChecked,
                    timestamp: TimestampStatus::NotPresent,
                    revisions: RevisionStatus::NoLaterRevisions,
                })
                .collect(),
            verified_unix: 0,
        }
    }

    fn planned_document() -> Document {
        let mut document = sample_stored_document(DocumentStatus::Draft, 1);
        document.participants = vec![
            Participant::new("p1", "تست", ParticipantRole::Signer)
                .unwrap()
                .with_identity_fingerprint(&"ab".repeat(32))
                .unwrap(),
            Participant::new("p2", "دوم", ParticipantRole::Signer)
                .unwrap()
                .with_identity_fingerprint(&"09".repeat(32))
                .unwrap(),
        ];
        document
    }

    #[test]
    fn signer_matching_uses_fingerprint_not_name() {
        let plan = vec![Some("ab".repeat(32))];
        // Same display name, different key: must not satisfy the slot.
        let impostor = report_with_signers(&[("CN=تست", &"cd".repeat(32))]);
        assert_eq!(signing_progress(&plan, &impostor).matched, 0);
        // Matching key, unrelated subject text: satisfies the slot.
        let genuine = report_with_signers(&[("CN=هرچیز", &"AB".repeat(32))]);
        assert_eq!(signing_progress(&plan, &genuine).matched, 1);
        // An unbound slot is never satisfied.
        assert_eq!(signing_progress(&[None], &genuine).matched, 0);
    }

    #[test]
    fn append_signature_refuses_duplicate_signer() {
        // FakeSigner's fingerprint is [9u8; 32], hex "09" repeated.
        let before = report_with_signers(&[("تست", &"09".repeat(32))]);
        let engine = ScriptedEngine {
            before,
            after: report_with_signers(&[]),
        };
        let append = AppendSignature {
            engine: &engine,
            store: None,
        };
        assert_eq!(
            append
                .execute(None, true, &request(), &confirmation(), &FakeSigner)
                .err(),
            Some(AppendSignatureError::DuplicateSigner)
        );
    }

    #[test]
    fn append_signature_propagates_verify_failure() {
        struct RejectingEngine;
        impl PdfSignatureEngine for RejectingEngine {
            fn sign_pdf(
                &self,
                _request: &SignPdfRequest,
                _signer: &dyn DocumentSigner,
            ) -> Result<SignedPdf, SigningError> {
                Err(SigningError::Rejected("unused".to_owned()))
            }
            fn verify_pdf(&self, _path: &Path) -> Result<VerificationReport, VerifyError> {
                Err(VerifyError::Rejected("bad pdf".to_owned()))
            }
        }
        let engine = RejectingEngine;
        let append = AppendSignature {
            engine: &engine,
            store: None,
        };
        assert!(matches!(
            append.execute(None, true, &request(), &confirmation(), &FakeSigner),
            Err(AppendSignatureError::Verify(VerifyError::Rejected(_)))
        ));
    }

    #[test]
    fn append_signature_completes_plan_and_persists_status() {
        let store = FakeDocumentStore {
            documents: std::cell::RefCell::new(Vec::new()),
        };
        store.save_document(&planned_document()).unwrap();
        let before = report_with_signers(&[("CN=تست", &"ab".repeat(32))]);
        let after =
            report_with_signers(&[("CN=تست", &"ab".repeat(32)), ("CN=دوم", &"09".repeat(32))]);
        let engine = ScriptedEngine { before, after };
        let append = AppendSignature {
            engine: &engine,
            store: Some(&store),
        };
        let outcome = append
            .execute(
                Some("doc-1"),
                true,
                &request(),
                &confirmation(),
                &FakeSigner,
            )
            .unwrap();
        assert_eq!(outcome.existing_signers, 1);
        assert_eq!(outcome.document_status, Some(DocumentStatus::FullySigned));
        let stored = store.load_document("doc-1").unwrap().unwrap();
        assert_eq!(stored.status, DocumentStatus::FullySigned);
    }

    #[test]
    fn sequential_order_is_enforced() {
        let a = "ab".repeat(32);
        let b = "09".repeat(32);
        let c = "cd".repeat(32);
        let plan = vec![Some(a.clone()), Some(b.clone())];
        let nothing = report_with_signers(&[]);
        // Second slot first: refused.
        assert_eq!(
            check_signing_turn(&plan, &nothing, &b),
            Err(AppendSignatureError::OutOfTurn)
        );
        // First slot: allowed.
        assert!(check_signing_turn(&plan, &nothing, &a).is_ok());
        // Second slot after the first has signed: allowed.
        let after_first = report_with_signers(&[("x", a.as_str())]);
        assert!(check_signing_turn(&plan, &after_first, &b).is_ok());
        // A stranger is never a bound signer.
        assert_eq!(
            check_signing_turn(&plan, &after_first, &c),
            Err(AppendSignatureError::NotPlannedSigner)
        );
        // An unbound earlier slot blocks the sequence.
        let blocked = vec![None, Some(b.clone())];
        assert_eq!(
            check_signing_turn(&blocked, &nothing, &b),
            Err(AppendSignatureError::OutOfTurn)
        );
        // No plan: no restriction.
        assert!(check_signing_turn(&[], &nothing, &c).is_ok());
    }

    #[test]
    fn append_signature_partial_plan_then_record_progress() {
        let store = FakeDocumentStore {
            documents: std::cell::RefCell::new(Vec::new()),
        };
        // The fake signer (fingerprint 09..) is the first slot here.
        let mut first = planned_document();
        first.participants.reverse();
        store.save_document(&first).unwrap();
        let after = report_with_signers(&[("CN=دوم", &"09".repeat(32))]);
        let engine = ScriptedEngine {
            before: report_with_signers(&[]),
            after: after.clone(),
        };
        let append = AppendSignature {
            engine: &engine,
            store: Some(&store),
        };
        let outcome = append
            .execute(
                Some("doc-1"),
                false,
                &request(),
                &confirmation(),
                &FakeSigner,
            )
            .unwrap();
        assert_eq!(outcome.existing_signers, 0);
        assert_eq!(
            outcome.document_status,
            Some(DocumentStatus::PartiallySigned)
        );
        // Not persisted yet (caller records after the file is saved).
        let stored = store.load_document("doc-1").unwrap().unwrap();
        assert_eq!(stored.status, DocumentStatus::Draft);

        let status = RecordSigningProgress { store: &store }
            .execute("doc-1", &after)
            .unwrap();
        assert_eq!(status, DocumentStatus::PartiallySigned);
        let stored = store.load_document("doc-1").unwrap().unwrap();
        assert_eq!(stored.status, DocumentStatus::PartiallySigned);
    }

    #[test]
    fn evidence_bundle_embeds_signer_certificates() {
        let mut report = good_report();
        report.signers[0].certificate_der_hex = "ab".repeat(16);
        let engine = FakeEngine { report };
        let export = ExportEvidenceBundle {
            engine: &engine,
            trust_store: None,
        };
        let path = temp_pdf("bundle-cert.pdf");
        let zip = export.execute(&path, None, 1_700_000_005).unwrap();
        let needle = b"certificates/signer-0.der";
        assert!(
            zip.windows(needle.len()).any(|w| w == needle),
            "bundle must embed the signer certificate entry"
        );
        // Stored (uncompressed) entries: the DER bytes appear verbatim.
        let der: Vec<u8> = (0..16).map(|_| 0xabu8).collect();
        assert!(
            zip.windows(der.len()).any(|w| w == der.as_slice()),
            "embedded certificate bytes must match the reported DER"
        );
        let _ = std::fs::remove_file(&path);
    }

    fn sample_stored_document(status: DocumentStatus, revision: u32) -> Document {
        let mut document = Document::new(
            "doc-1",
            "عنوان اصلی",
            "موضوع اصلی",
            DocumentKind::Agreement,
            "متن اصلی",
            Vec::new(),
            1_700_000_000,
        )
        .unwrap();
        document.status = status;
        document.revision = revision;
        document
    }

    #[test]
    fn revise_unsigned_document_bumps_revision_in_place() {
        let store = FakeDocumentStore {
            documents: std::cell::RefCell::new(Vec::new()),
        };
        store
            .save_document(&sample_stored_document(
                DocumentStatus::ReadyForSignature,
                1,
            ))
            .unwrap();
        let financial = FinancialTerms::new("۱۰۰ تومان", "IRR", "پرداخت کامل").unwrap();
        let revised = ReviseDocument { store: &store }
            .execute(
                "doc-1",
                "عنوان جدید",
                "موضوع جدید",
                "متن جدید",
                Some(financial.clone()),
                1_700_000_100,
            )
            .unwrap();
        assert_eq!(revised.id, "doc-1");
        assert_eq!(revised.revision, 2);
        assert_eq!(revised.status, DocumentStatus::Draft);
        assert_eq!(revised.title, "عنوان جدید");
        assert_eq!(revised.financial, Some(financial));
        assert_eq!(
            store.list_documents().unwrap().len(),
            1,
            "unsigned revision stays a single record"
        );
    }

    #[test]
    fn revise_signed_document_supersedes_previous_revision() {
        let store = FakeDocumentStore {
            documents: std::cell::RefCell::new(Vec::new()),
        };
        store
            .save_document(&sample_stored_document(DocumentStatus::PartiallySigned, 2))
            .unwrap();
        let revised = ReviseDocument { store: &store }
            .execute("doc-1", "نسخه تازه", "", "متن تازه", None, 1_700_000_200)
            .unwrap();
        assert_eq!(revised.id, "doc-1-r3");
        assert_eq!(revised.revision, 3);
        assert_eq!(revised.status, DocumentStatus::Draft);
        assert_eq!(revised.created_unix, 1_700_000_200);
        let previous = store.load_document("doc-1").unwrap().unwrap();
        assert_eq!(previous.status, DocumentStatus::Superseded);
        assert_eq!(previous.revision, 2);
        assert_eq!(previous.title, "عنوان اصلی");
        assert_eq!(store.list_documents().unwrap().len(), 2);
    }

    #[test]
    fn revise_missing_or_blank_title_is_rejected() {
        let store = FakeDocumentStore {
            documents: std::cell::RefCell::new(Vec::new()),
        };
        let revise = ReviseDocument { store: &store };
        assert_eq!(
            revise.execute("nope", "t", "", "", None, 0),
            Err(ReviseDocumentError::NotFound("nope".to_owned()))
        );
        store
            .save_document(&sample_stored_document(DocumentStatus::Draft, 1))
            .unwrap();
        assert_eq!(
            revise.execute("doc-1", "  ", "", "", None, 0),
            Err(ReviseDocumentError::Domain(DomainError::EmptyTitle))
        );
    }

    struct FakeIdentityRegistry {
        identities: std::cell::RefCell<Vec<RegisteredIdentity>>,
    }

    impl crate::ports::IdentityRegistryStore for FakeIdentityRegistry {
        fn save_identity(&self, identity: &RegisteredIdentity) -> Result<(), String> {
            self.identities.borrow_mut().push(identity.clone());
            Ok(())
        }

        fn load_identity(&self, id: &str) -> Result<Option<RegisteredIdentity>, String> {
            Ok(self
                .identities
                .borrow()
                .iter()
                .find(|i| i.id == id)
                .cloned())
        }

        fn list_identities(&self) -> Result<Vec<RegisteredIdentity>, String> {
            Ok(self.identities.borrow().clone())
        }

        fn delete_identity(&self, id: &str) -> Result<(), String> {
            self.identities.borrow_mut().retain(|i| i.id != id);
            Ok(())
        }
    }

    #[test]
    fn identity_registry_lifecycle_and_validation() {
        let store = FakeIdentityRegistry {
            identities: std::cell::RefCell::new(Vec::new()),
        };
        let register = RegisterIdentity { store: &store };
        assert!(matches!(
            register.execute("bad", "x", "zz", "/tmp/x.p12", 0),
            Err(IdentityRegistryError::Domain(
                DomainError::InvalidFingerprint
            ))
        ));
        register
            .execute("signer-b", "دوم", &"CD".repeat(32), "/tmp/b.p12", 2)
            .unwrap();
        let registered = register
            .execute("signer-a", "اول", &"ab".repeat(32), "/tmp/a.p12", 1)
            .unwrap();
        assert_eq!(registered.fingerprint_sha256_hex, "ab".repeat(32));
        let list = ListIdentities { store: &store }.execute().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "signer-a");
        RemoveIdentity { store: &store }
            .execute("signer-a")
            .unwrap();
        let remaining = ListIdentities { store: &store }.execute().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, "signer-b");
        assert_eq!(remaining[0].fingerprint_sha256_hex, "cd".repeat(32));
    }
}
