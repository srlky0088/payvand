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
        })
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
        })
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
}
