//! Payvand pure domain model.
//!
//! This crate has no dependencies on Slint, SQLite, PDF engines, operating
//! systems, or the network (see `docs/ARCHITECTURE.md`). It models general
//! documents, public identity summaries, and the eight independently
//! reported verification dimensions from `docs/SPEC.md` section 6.

use std::fmt;

/// Why a document could not be constructed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DomainError {
    EmptyTitle,
    EmptyParticipantId,
    EmptyParticipantName,
    DuplicateParticipantId,
    EmptyCustomKind,
    EmptyCustomRole,
    InvalidFingerprint,
    EmptyContactName,
    EmptyIdentityId,
    EmptyIdentitySubject,
    EmptyIdentityPath,
    EmptyFinancialTerms,
}

impl fmt::Display for DomainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::EmptyTitle => "document title must not be empty",
            Self::EmptyParticipantId => "participant id must not be empty",
            Self::EmptyParticipantName => "participant name must not be empty",
            Self::DuplicateParticipantId => "participant ids must be unique",
            Self::EmptyCustomKind => "custom document kind must not be empty",
            Self::EmptyCustomRole => "custom participant role must not be empty",
            Self::InvalidFingerprint => "fingerprint must be 64 hexadecimal characters",
            Self::EmptyContactName => "contact name must not be empty",
            Self::EmptyIdentityId => "identity id must not be empty",
            Self::EmptyIdentitySubject => "identity subject name must not be empty",
            Self::EmptyIdentityPath => "identity file path must not be empty",
            Self::EmptyFinancialTerms => "financial terms must not be all empty",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for DomainError {}

/// Document intent. Financial terms are an optional extension, never a
/// mandatory field (SPEC section 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentKind {
    Agreement,
    Commitment,
    Request,
    Consent,
    Declaration,
    Notice,
    Minutes,
    Custom(String),
}

impl DocumentKind {
    /// # Errors
    /// Returns [`DomainError::EmptyCustomKind`] for a blank name.
    pub fn new_custom(name: impl Into<String>) -> Result<Self, DomainError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(DomainError::EmptyCustomKind);
        }
        Ok(Self::Custom(name))
    }

    /// Stable machine key used for storage and tests.
    #[must_use]
    pub fn key(&self) -> &str {
        match self {
            Self::Agreement => "agreement",
            Self::Commitment => "commitment",
            Self::Request => "request",
            Self::Consent => "consent",
            Self::Declaration => "declaration",
            Self::Notice => "notice",
            Self::Minutes => "minutes",
            Self::Custom(_) => "custom",
        }
    }

    #[must_use]
    pub fn custom_name(&self) -> Option<&str> {
        match self {
            Self::Custom(name) => Some(name),
            _ => None,
        }
    }
}

/// Role of a document participant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParticipantRole {
    Author,
    Signer,
    Witness,
    Recipient,
    Custom(String),
}

impl ParticipantRole {
    /// # Errors
    /// Returns [`DomainError::EmptyCustomRole`] for a blank name.
    pub fn new_custom(name: impl Into<String>) -> Result<Self, DomainError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(DomainError::EmptyCustomRole);
        }
        Ok(Self::Custom(name))
    }

    #[must_use]
    pub fn key(&self) -> &str {
        match self {
            Self::Author => "author",
            Self::Signer => "signer",
            Self::Witness => "witness",
            Self::Recipient => "recipient",
            Self::Custom(_) => "custom",
        }
    }

    #[must_use]
    pub fn custom_name(&self) -> Option<&str> {
        match self {
            Self::Custom(name) => Some(name),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Participant {
    pub id: String,
    pub display_name: String,
    pub role: ParticipantRole,
    /// SHA-256 fingerprint (lowercase hex, 64 characters) of the identity
    /// that must sign in this role. Names are display text only; a signer
    /// is matched to a participant by this fingerprint alone (ADR-0003).
    pub identity_fingerprint: Option<String>,
}

impl Participant {
    /// # Errors
    /// Returns [`DomainError`] for an empty id or display name.
    pub fn new(
        id: impl Into<String>,
        display_name: impl Into<String>,
        role: ParticipantRole,
    ) -> Result<Self, DomainError> {
        let id = id.into();
        let display_name = display_name.into();
        if id.trim().is_empty() {
            return Err(DomainError::EmptyParticipantId);
        }
        if display_name.trim().is_empty() {
            return Err(DomainError::EmptyParticipantName);
        }
        Ok(Self {
            id,
            display_name,
            role,
            identity_fingerprint: None,
        })
    }

    /// Bind this participant to the identity fingerprint that must sign.
    ///
    /// # Errors
    /// [`DomainError::InvalidFingerprint`] unless the value is 64 lowercase
    /// hexadecimal characters.
    pub fn with_identity_fingerprint(
        mut self,
        fingerprint_sha256_hex: &str,
    ) -> Result<Self, DomainError> {
        let valid = fingerprint_sha256_hex.len() == 64
            && fingerprint_sha256_hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !valid {
            return Err(DomainError::InvalidFingerprint);
        }
        self.identity_fingerprint = Some(fingerprint_sha256_hex.to_owned());
        Ok(self)
    }
}

/// Local workflow status of a document (SPEC section 8). This is local
/// bookkeeping only; it is never conflated with the cryptographic
/// validity of any signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentStatus {
    Draft,
    ReadyForSignature,
    PartiallySigned,
    FullySigned,
    Rejected,
    Superseded,
    Archived,
}

impl DocumentStatus {
    /// Stable machine key used for storage and tests.
    #[must_use]
    pub fn key(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::ReadyForSignature => "ready_for_signature",
            Self::PartiallySigned => "partially_signed",
            Self::FullySigned => "fully_signed",
            Self::Rejected => "rejected",
            Self::Superseded => "superseded",
            Self::Archived => "archived",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "draft" => Some(Self::Draft),
            "ready_for_signature" => Some(Self::ReadyForSignature),
            "partially_signed" => Some(Self::PartiallySigned),
            "fully_signed" => Some(Self::FullySigned),
            "rejected" => Some(Self::Rejected),
            "superseded" => Some(Self::Superseded),
            "archived" => Some(Self::Archived),
            _ => None,
        }
    }

    /// Status after one more signature is appended. `FullySigned` is
    /// never derived automatically: only the caller knows whether
    /// every required participant has signed.
    #[must_use]
    pub fn after_signing(self) -> Self {
        match self {
            Self::Draft | Self::ReadyForSignature | Self::PartiallySigned => Self::PartiallySigned,
            other => other,
        }
    }

    /// True when at least one signature has been appended; such a
    /// revision is immutable and edits create a new revision.
    #[must_use]
    pub fn is_signed(self) -> bool {
        matches!(self, Self::PartiallySigned | Self::FullySigned)
    }

    /// True when no further workflow transitions are expected.
    #[must_use]
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::FullySigned | Self::Superseded | Self::Archived)
    }
}

/// A general-purpose electronic document. The signed revision is immutable;
/// edits create a new revision (SPEC section 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    pub id: String,
    pub title: String,
    pub subject: String,
    pub kind: DocumentKind,
    /// BCP-47 language tag, Persian-first by default ("fa").
    pub language: String,
    pub body: String,
    pub participants: Vec<Participant>,
    pub revision: u32,
    pub created_unix: i64,
    /// Optional financial extension; never required.
    pub financial_note: Option<String>,
    /// Optional structured financial section (SPEC section 4).
    /// Finance-neutral by default: `None` unless the user opted in.
    pub financial: Option<FinancialTerms>,
    /// Local workflow status (see [`DocumentStatus`]).
    pub status: DocumentStatus,
    /// Local path of an imported external PDF, when this document
    /// wraps one. `None` for documents authored in Payvand. This is
    /// a local convenience pointer only, never written into evidence.
    pub source_path: Option<String>,
    /// SHA-256 (lower hex) of the exact bytes of an imported PDF. Set
    /// only for documents that wrap an external PDF; `None` otherwise.
    pub content_sha256: Option<String>,
}

impl Document {
    /// # Errors
    /// Returns [`DomainError`] when the title is empty or participant ids
    /// are duplicated.
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        subject: impl Into<String>,
        kind: DocumentKind,
        body: impl Into<String>,
        participants: Vec<Participant>,
        created_unix: i64,
    ) -> Result<Self, DomainError> {
        let title = title.into();
        if title.trim().is_empty() {
            return Err(DomainError::EmptyTitle);
        }
        for (index, participant) in participants.iter().enumerate() {
            if participants[..index]
                .iter()
                .any(|seen| seen.id == participant.id)
            {
                return Err(DomainError::DuplicateParticipantId);
            }
        }
        Ok(Self {
            id: id.into(),
            title,
            subject: subject.into(),
            kind,
            language: "fa".to_owned(),
            body: body.into(),
            participants,
            revision: 1,
            created_unix,
            financial_note: None,
            financial: None,
            status: DocumentStatus::Draft,
            source_path: None,
            content_sha256: None,
        })
    }

    /// Identity fingerprints of the participants expected to sign this
    /// document (role `Signer`, in participant order). `None` marks a
    /// signer slot with no identity bound yet; such a slot can never be
    /// satisfied. Empty when no signer participants are declared.
    #[must_use]
    pub fn signing_plan_fingerprints(&self) -> Vec<Option<String>> {
        self.participants
            .iter()
            .filter(|participant| participant.role == ParticipantRole::Signer)
            .map(|participant| participant.identity_fingerprint.clone())
            .collect()
    }
}

/// How much an identity's claimed name may be trusted (SPEC section 3,
/// SECURITY section 3). A self-signed name is self-asserted only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TrustLevel {
    SelfAsserted = 0,
    FingerprintMatched = 1,
    CaValidated = 2,
}

impl TrustLevel {
    /// True only for CA-validated civil identity. Fingerprint matching and
    /// self-assertion never prove civil identity.
    #[must_use]
    pub fn proves_civil_identity(&self) -> bool {
        matches!(self, Self::CaValidated)
    }

    /// Stable machine key used for storage and reports.
    #[must_use]
    pub fn key(&self) -> &'static str {
        match self {
            Self::SelfAsserted => "self_asserted",
            Self::FingerprintMatched => "fingerprint_matched",
            Self::CaValidated => "ca_validated",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "self_asserted" => Some(Self::SelfAsserted),
            "fingerprint_matched" => Some(Self::FingerprintMatched),
            "ca_validated" => Some(Self::CaValidated),
            _ => None,
        }
    }
}

/// Public identity summary. Never holds private key material or passwords.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentitySummary {
    pub id: String,
    /// Self-asserted subject name unless trust says otherwise.
    pub subject_name: String,
    /// Full SHA-256 fingerprint of the DER-encoded certificate, as
    /// lowercase hex without separators.
    pub fingerprint_sha256_hex: String,
    pub trust: TrustLevel,
    pub created_unix: i64,
}

/// True when `text` is exactly 64 hexadecimal characters (a SHA-256
/// fingerprint in hex form).
#[must_use]
pub fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// A locally trusted identity, keyed by certificate fingerprint
/// (SPEC sections 3 and 6.2). Recording a contact is a local act:
/// `FingerprintMatched` means the user compared the fingerprint
/// out-of-band; `CaValidated` means the user recorded an out-of-band
/// CA check. Neither is verified by the application itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedContact {
    /// Lowercase hex SHA-256 fingerprint of the signer's certificate.
    pub fingerprint_sha256_hex: String,
    /// Self-asserted subject name as presented by the contact.
    pub subject_name: String,
    pub trust: TrustLevel,
    /// Free-form local note (never exported as proof of identity).
    pub note: String,
    pub created_unix: i64,
}

impl TrustedContact {
    /// # Errors
    /// [`DomainError::InvalidFingerprint`] for a malformed fingerprint,
    /// [`DomainError::EmptyContactName`] for a blank name.
    pub fn new(
        fingerprint_sha256_hex: impl Into<String>,
        subject_name: impl Into<String>,
        trust: TrustLevel,
        note: impl Into<String>,
        created_unix: i64,
    ) -> Result<Self, DomainError> {
        let fingerprint_sha256_hex = fingerprint_sha256_hex.into().to_ascii_lowercase();
        if !is_sha256_hex(&fingerprint_sha256_hex) {
            return Err(DomainError::InvalidFingerprint);
        }
        let subject_name = subject_name.into();
        if subject_name.trim().is_empty() {
            return Err(DomainError::EmptyContactName);
        }
        Ok(Self {
            fingerprint_sha256_hex,
            subject_name,
            trust,
            note: note.into(),
            created_unix,
        })
    }
}

/// Optional structured financial section of a document (SPEC
/// section 4). Amount and currency are free-form localized text as
/// entered by the user (for example `۱۰۰٬۰۰۰ تومان`); Payvand never
/// interprets them numerically.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinancialTerms {
    pub amount: String,
    pub currency: String,
    pub terms: String,
}

impl FinancialTerms {
    /// # Errors
    /// [`DomainError::EmptyFinancialTerms`] when every field is blank.
    pub fn new(
        amount: impl Into<String>,
        currency: impl Into<String>,
        terms: impl Into<String>,
    ) -> Result<Self, DomainError> {
        let amount = amount.into().trim().to_owned();
        let currency = currency.into().trim().to_owned();
        let terms = terms.into().trim().to_owned();
        if amount.is_empty() && currency.is_empty() && terms.is_empty() {
            return Err(DomainError::EmptyFinancialTerms);
        }
        Ok(Self {
            amount,
            currency,
            terms,
        })
    }
}

/// A locally registered identity: public metadata only (SPEC
/// section 6.1). The `.p12` file stays a user-controlled file; the
/// registry never carries key material or passwords.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredIdentity {
    pub id: String,
    pub subject_name: String,
    pub fingerprint_sha256_hex: String,
    pub p12_path: String,
    pub created_unix: i64,
}

impl RegisteredIdentity {
    /// # Errors
    /// [`DomainError`] when the id, subject, or path is blank, or
    /// the fingerprint is malformed.
    pub fn new(
        id: impl Into<String>,
        subject_name: impl Into<String>,
        fingerprint_sha256_hex: impl Into<String>,
        p12_path: impl Into<String>,
        created_unix: i64,
    ) -> Result<Self, DomainError> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(DomainError::EmptyIdentityId);
        }
        let subject_name = subject_name.into();
        if subject_name.trim().is_empty() {
            return Err(DomainError::EmptyIdentitySubject);
        }
        let p12_path = p12_path.into();
        if p12_path.trim().is_empty() {
            return Err(DomainError::EmptyIdentityPath);
        }
        let fingerprint_sha256_hex = fingerprint_sha256_hex.into().to_ascii_lowercase();
        if !is_sha256_hex(&fingerprint_sha256_hex) {
            return Err(DomainError::InvalidFingerprint);
        }
        Ok(Self {
            id,
            subject_name,
            fingerprint_sha256_hex,
            p12_path,
            created_unix,
        })
    }
}

/// A lightweight structured starting point for a new document
/// (SPEC section 6.3). Templates are skeletons with placeholders;
/// the user edits them freely before signing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentTemplate {
    /// Stable machine id (e.g. `"agreement-coop"`).
    pub id: &'static str,
    pub kind: DocumentKind,
    pub title: &'static str,
    pub subject: &'static str,
    pub body: &'static str,
}

/// Built-in Persian document templates.
///
/// `DocumentKind::Custom` is intentionally absent: templates always
/// map to a standard intent so reports stay comparable.
#[must_use]
pub fn builtin_templates() -> &'static [DocumentTemplate] {
    &[
        DocumentTemplate {
            id: "agreement-coop",
            kind: DocumentKind::Agreement,
            title: "توافق‌نامه همکاری",
            subject: "موضوع همکاری میان طرفین",
            body: "این توافق‌نامه میان «نام طرف اول» و «نام طرف دوم» با موضوع «موضوع همکاری» منعقد می‌شود.\n\nماده ۱ — تعهدات طرفین: هر یک از طرفین متعهد می‌شود وظایف محوله را مطابق برنامه زمان‌بندی انجام دهد.\n\nماده ۲ — مدت: مدت این توافق‌نامه از تاریخ امضا تا «تاریخ پایان» است.\n\nماده ۳ — حل اختلاف: اختلافات احتمالی ابتدا از طریق مذاکره و در صورت عدم توافق از طریق مراجع ذی‌صلاح حل‌وفصل می‌شود.",
        },
        DocumentTemplate {
            id: "commitment",
            kind: DocumentKind::Commitment,
            title: "تعهدنامه",
            subject: "تعهد انجام تکلیف",
            body: "اینجانب «نام متعهد» متعهد می‌شوم «شرح تکلیف» را تا تاریخ «مهلت انجام» انجام دهم.\n\nدر صورت عدم انجام به‌موقع، مسئولیت‌های مقرر در «مبنای تعهد» را می‌پذیرم.",
        },
        DocumentTemplate {
            id: "minutes",
            kind: DocumentKind::Minutes,
            title: "صورت‌جلسه",
            subject: "نتایج جلسه",
            body: "جلسه در تاریخ «تاریخ جلسه» با حضور «نام حاضران» برگزار شد.\n\nتصمیم‌های اتخاذشده:\n۱. «تصمیم اول»\n۲. «تصمیم دوم»\n\nاقدام‌های بعدی و مسئولان آن‌ها در پیوست ثبت می‌شود.",
        },
        DocumentTemplate {
            id: "consent",
            kind: DocumentKind::Consent,
            title: "رضایت‌نامه",
            subject: "اعلام رضایت",
            body: "اینجانب «نام رضایت‌دهنده» با اطلاع از «شرح موضوع»، با انجام آن رضایت می‌دهم.\n\nاین رضایت قابل پس‌گرفتن در چارچوب «شرایط لغو» است.",
        },
        DocumentTemplate {
            id: "declaration",
            kind: DocumentKind::Declaration,
            title: "اعلامیه",
            subject: "اعلام رسمی موضوع",
            body: "بدین‌وسیله «نام اعلام‌کننده» موضوع زیر را اعلام می‌کند:\n\n«شرح اعلام»\n\nاین اعلامیه در تاریخ «تاریخ اعلام» صادر شده است.",
        },
    ]
}

/// Look up a built-in template by stable id.
#[must_use]
pub fn template_by_id(id: &str) -> Option<&'static DocumentTemplate> {
    builtin_templates()
        .iter()
        .find(|template| template.id == id)
}

// ---------------------------------------------------------------------------
// Verification: eight dimensions reported separately (SPEC section 6).
// Unknown / unavailable / not-checked must never collapse into "valid".
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegrityStatus {
    Valid,
    Invalid,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmsStatus {
    Valid,
    Invalid,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainStatus {
    Valid,
    Invalid,
    Expired,
    NotYetValid,
    Unknown,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevocationStatus {
    Good,
    Revoked,
    Unknown,
    Unavailable,
    NotChecked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimestampStatus {
    Valid,
    Invalid,
    NotPresent,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevisionStatus {
    /// No bytes were appended after this signature.
    NoLaterRevisions,
    /// Later revisions exist and are permitted by the signature policy.
    LaterRevisionsPermitted,
    /// Later revisions violate the signature policy (for example `DocMDP`).
    LaterRevisionsDisallowed,
    Unknown,
}

/// Verification result for one signer, with every dimension kept separate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignerVerification {
    pub signer_index: u32,
    pub subject_name: String,
    pub fingerprint_sha256_hex: String,
    /// DER encoding of the signer certificate, lowercase hex; empty
    /// when the certificate could not be extracted from the PDF.
    /// Public material only (never a key).
    pub certificate_der_hex: String,
    pub trust: TrustLevel,
    pub integrity: IntegrityStatus,
    pub cms: CmsStatus,
    pub chain: ChainStatus,
    pub revocation: RevocationStatus,
    pub timestamp: TimestampStatus,
    pub revisions: RevisionStatus,
}

impl SignerVerification {
    /// A signer is a hard failure when any critical dimension is positively
    /// invalid (as opposed to merely unknown).
    #[must_use]
    pub fn has_invalid_dimension(&self) -> bool {
        self.integrity == IntegrityStatus::Invalid
            || self.cms == CmsStatus::Invalid
            || matches!(
                self.chain,
                ChainStatus::Invalid | ChainStatus::Expired | ChainStatus::NotYetValid
            )
            || self.revocation == RevocationStatus::Revoked
            || self.timestamp == TimestampStatus::Invalid
            || self.revisions == RevisionStatus::LaterRevisionsDisallowed
    }

    /// True when any dimension could not be positively established.
    /// Timestamp absence alone does not make a signer incomplete: absence
    /// is reported as its own dimension, unlike unknown revocation.
    #[must_use]
    pub fn has_unknown_dimension(&self) -> bool {
        self.integrity == IntegrityStatus::Unknown
            || self.cms == CmsStatus::Unknown
            || matches!(self.chain, ChainStatus::Unknown | ChainStatus::Unavailable)
            || matches!(
                self.revocation,
                RevocationStatus::Unknown
                    | RevocationStatus::Unavailable
                    | RevocationStatus::NotChecked
            )
            || self.timestamp == TimestampStatus::Unavailable
            || self.revisions == RevisionStatus::Unknown
    }
}

/// Aggregated verification conclusion. Deliberately has no single
/// "trusted" boolean: [`OverallStatus::Verified`] requires every critical
/// dimension of every signer to be positively established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverallStatus {
    /// Every signer passed integrity, CMS, chain, and known-good
    /// revocation checks, with no disallowed later revisions.
    Verified,
    /// At least one dimension was positively invalid.
    Failed,
    /// Verification could not be completed: unknown, unavailable, or
    /// not-checked dimensions, or no signatures present.
    Incomplete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationReport {
    /// SHA-256 of the exact verified PDF bytes, lowercase hex.
    pub document_sha256_hex: String,
    pub signers: Vec<SignerVerification>,
    pub verified_unix: i64,
}

impl VerificationReport {
    #[must_use]
    pub fn overall_status(&self) -> OverallStatus {
        if self.signers.is_empty() {
            return OverallStatus::Incomplete;
        }
        if self
            .signers
            .iter()
            .any(SignerVerification::has_invalid_dimension)
        {
            return OverallStatus::Failed;
        }
        if self
            .signers
            .iter()
            .any(SignerVerification::has_unknown_dimension)
        {
            return OverallStatus::Incomplete;
        }
        OverallStatus::Verified
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signer() -> SignerVerification {
        SignerVerification {
            signer_index: 0,
            subject_name: "تست".to_owned(),
            fingerprint_sha256_hex: "00".repeat(32),
            certificate_der_hex: String::new(),
            trust: TrustLevel::SelfAsserted,
            integrity: IntegrityStatus::Valid,
            cms: CmsStatus::Valid,
            chain: ChainStatus::Valid,
            revocation: RevocationStatus::Good,
            timestamp: TimestampStatus::NotPresent,
            revisions: RevisionStatus::NoLaterRevisions,
        }
    }

    #[test]
    fn empty_title_is_rejected() {
        let result = Document::new("id1", "  ", "", DocumentKind::Agreement, "متن", vec![], 0);
        assert_eq!(result, Err(DomainError::EmptyTitle));
    }

    #[test]
    fn duplicate_participant_ids_are_rejected() {
        let first = Participant::new("p1", "یک", ParticipantRole::Author).unwrap();
        let second = Participant::new("p1", "دو", ParticipantRole::Signer).unwrap();
        let result = Document::new(
            "id1",
            "عنوان",
            "",
            DocumentKind::Consent,
            "متن",
            vec![first, second],
            0,
        );
        assert_eq!(result, Err(DomainError::DuplicateParticipantId));
    }

    #[test]
    fn custom_kind_requires_name() {
        assert_eq!(
            DocumentKind::new_custom("  "),
            Err(DomainError::EmptyCustomKind)
        );
        assert_eq!(
            DocumentKind::new_custom("صورت‌جلسه ویژه").unwrap().key(),
            "custom"
        );
    }

    #[test]
    fn self_asserted_never_proves_civil_identity() {
        assert!(!TrustLevel::SelfAsserted.proves_civil_identity());
        assert!(!TrustLevel::FingerprintMatched.proves_civil_identity());
        assert!(TrustLevel::CaValidated.proves_civil_identity());
    }

    #[test]
    fn unknown_revocation_is_not_verified() {
        let mut bad = signer();
        bad.revocation = RevocationStatus::NotChecked;
        let report = VerificationReport {
            document_sha256_hex: "ab".repeat(32),
            signers: vec![bad],
            verified_unix: 0,
        };
        assert_eq!(report.overall_status(), OverallStatus::Incomplete);
    }

    #[test]
    fn invalid_cms_is_failed_not_incomplete() {
        let mut bad = signer();
        bad.cms = CmsStatus::Invalid;
        let report = VerificationReport {
            document_sha256_hex: "ab".repeat(32),
            signers: vec![bad],
            verified_unix: 0,
        };
        assert_eq!(report.overall_status(), OverallStatus::Failed);
    }

    #[test]
    fn fully_established_signer_is_verified_even_without_timestamp() {
        let report = VerificationReport {
            document_sha256_hex: "ab".repeat(32),
            signers: vec![signer()],
            verified_unix: 0,
        };
        assert_eq!(report.overall_status(), OverallStatus::Verified);
    }

    #[test]
    fn no_signatures_is_incomplete() {
        let report = VerificationReport {
            document_sha256_hex: "ab".repeat(32),
            signers: vec![],
            verified_unix: 0,
        };
        assert_eq!(report.overall_status(), OverallStatus::Incomplete);
    }

    #[test]
    fn one_bad_signer_fails_whole_report() {
        let mut bad = signer();
        bad.signer_index = 1;
        bad.chain = ChainStatus::Expired;
        let report = VerificationReport {
            document_sha256_hex: "ab".repeat(32),
            signers: vec![signer(), bad],
            verified_unix: 0,
        };
        assert_eq!(report.overall_status(), OverallStatus::Failed);
    }

    #[test]
    fn signing_plan_lists_signer_participants_in_order() {
        let document = Document::new(
            "d-plan",
            "عنوان",
            "",
            DocumentKind::Agreement,
            "متن",
            vec![
                Participant::new("p1", "نویسنده", ParticipantRole::Author).unwrap(),
                Participant::new("p2", "علی رضایی", ParticipantRole::Signer).unwrap(),
                Participant::new("p3", "شاهد", ParticipantRole::Witness).unwrap(),
                Participant::new("p4", "رضا کریمی", ParticipantRole::Signer).unwrap(),
            ],
            0,
        )
        .unwrap();
        assert_eq!(document.signing_plan_fingerprints(), vec![None, None]);

        let no_signers = Document::new(
            "d-none",
            "عنوان",
            "",
            DocumentKind::Agreement,
            "متن",
            vec![Participant::new("p1", "نویسنده", ParticipantRole::Author).unwrap()],
            0,
        )
        .unwrap();
        assert!(no_signers.signing_plan_fingerprints().is_empty());
    }
}
