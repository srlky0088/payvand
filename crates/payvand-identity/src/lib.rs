//! Identity policy for file-based PKCS#12 identities (SPEC section 3,
//! SECURITY section 2).
//!
//! Actual PKCS#12/X.509 parsing and generation live in the Phase 0
//! adapter ([`adapter`], behind the `rustcrypto` feature) over the
//! maintained `RustCrypto` ecosystem. This crate also owns the project
//! policy around that adapter: weak-encryption consent, trust
//! transitions, and fingerprint verification.

pub mod share;

#[cfg(feature = "rustcrypto")]
pub mod adapter;

#[cfg(feature = "rustcrypto")]
pub(crate) mod p12;

#[cfg(feature = "rustcrypto")]
pub mod public_identity;

#[cfg(feature = "rustcrypto")]
pub mod signing_chain;

#[cfg(feature = "rustcrypto")]
pub mod package;

use payvand_crypto::{SecretPassword, fingerprint_matches};
use payvand_domain::{IdentitySummary, TrustLevel};

/// Encryption class reported by the PKCS#12 adapter for an imported file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pkcs12EncryptionClass {
    /// PBES2 with AES-256 and a strong KDF: the required export profile.
    ModernPbes2,
    /// Legacy algorithms (RC2, 3DES, weak KDF): import only with explicit
    /// user consent, never silently re-exported the same way.
    LegacyWeak,
    /// The adapter could not classify the file.
    Unknown,
}

/// Decision for a PKCS#12 import attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportDecision {
    Allow,
    RequireExplicitConsent,
    Deny,
}

#[must_use]
pub fn import_decision(
    class: Pkcs12EncryptionClass,
    password_nonempty: bool,
    user_consented: bool,
) -> ImportDecision {
    if !password_nonempty {
        return ImportDecision::Deny;
    }
    match class {
        Pkcs12EncryptionClass::ModernPbes2 => ImportDecision::Allow,
        Pkcs12EncryptionClass::LegacyWeak | Pkcs12EncryptionClass::Unknown => {
            if user_consented {
                ImportDecision::RequireExplicitConsent
            } else {
                ImportDecision::Deny
            }
        }
    }
}

/// Whether re-export must upgrade encryption instead of preserving the
/// imported (legacy) parameters.
#[must_use]
pub fn export_must_upgrade(class: Pkcs12EncryptionClass) -> bool {
    !matches!(class, Pkcs12EncryptionClass::ModernPbes2)
}

/// Outcome of an out-of-band fingerprint comparison.
#[derive(Debug, PartialEq, Eq)]
pub enum FingerprintCheck {
    Matched,
    Mismatched,
}

/// Compare a candidate certificate fingerprint (digest bytes supplied by
/// the user through an independent channel) with the stored digest.
#[must_use]
pub fn check_fingerprint(
    candidate_digest: &[u8; 32],
    expected_digest: &[u8; 32],
) -> FingerprintCheck {
    if fingerprint_matches(candidate_digest, expected_digest) {
        FingerprintCheck::Matched
    } else {
        FingerprintCheck::Mismatched
    }
}

/// Advance trust after a successful out-of-band fingerprint match.
/// Trust never decreases through this path, and a self-asserted identity
/// becomes fingerprint-matched — still not civil identity proof.
#[must_use]
pub fn trust_after_fingerprint_match(current: TrustLevel) -> TrustLevel {
    match current {
        TrustLevel::SelfAsserted => TrustLevel::FingerprintMatched,
        other => other,
    }
}

/// Validate a to-be-created identity request before handing it to the
/// PKCS#12 adapter. Returns the public summary skeleton (without any key
/// material) on success.
#[derive(Debug, PartialEq, Eq)]
pub enum CreateIdentityError {
    EmptySubjectName,
    EmptyPassword,
    PasswordTooShort,
}

/// Minimum password length accepted for new PKCS#12 creation requests.
pub const MIN_NEW_PASSWORD_CHARS: usize = 10;

/// # Errors
/// [`CreateIdentityError`] for an empty subject or a weak new password.
pub fn validate_new_identity(
    id: &str,
    subject_name: &str,
    fingerprint_sha256_hex: &str,
    created_unix: i64,
    password: &SecretPassword,
) -> Result<IdentitySummary, CreateIdentityError> {
    if subject_name.trim().is_empty() {
        return Err(CreateIdentityError::EmptySubjectName);
    }
    if password.is_empty() {
        return Err(CreateIdentityError::EmptyPassword);
    }
    // Length in chars of the UTF-8 password bytes is an approximation; the
    // adapter applies its own PBKDF2 iteration policy. Imported passwords
    // are never length-checked here (only creation is).
    if password.len() < MIN_NEW_PASSWORD_CHARS {
        return Err(CreateIdentityError::PasswordTooShort);
    }
    Ok(IdentitySummary {
        id: id.to_owned(),
        subject_name: subject_name.to_owned(),
        fingerprint_sha256_hex: fingerprint_sha256_hex.to_owned(),
        trust: TrustLevel::SelfAsserted,
        created_unix,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_import_requires_consent_and_denies_without_it() {
        assert_eq!(
            import_decision(Pkcs12EncryptionClass::LegacyWeak, true, false),
            ImportDecision::Deny
        );
        assert_eq!(
            import_decision(Pkcs12EncryptionClass::LegacyWeak, true, true),
            ImportDecision::RequireExplicitConsent
        );
        assert_eq!(
            import_decision(Pkcs12EncryptionClass::Unknown, true, true),
            ImportDecision::RequireExplicitConsent
        );
    }

    #[test]
    fn modern_import_allowed_but_empty_password_denied() {
        assert_eq!(
            import_decision(Pkcs12EncryptionClass::ModernPbes2, true, false),
            ImportDecision::Allow
        );
        assert_eq!(
            import_decision(Pkcs12EncryptionClass::ModernPbes2, false, true),
            ImportDecision::Deny
        );
    }

    #[test]
    fn legacy_export_must_upgrade() {
        assert!(export_must_upgrade(Pkcs12EncryptionClass::LegacyWeak));
        assert!(!export_must_upgrade(Pkcs12EncryptionClass::ModernPbes2));
    }

    #[test]
    fn fingerprint_match_only_upgrades_self_asserted() {
        assert_eq!(
            check_fingerprint(&[7u8; 32], &[7u8; 32]),
            FingerprintCheck::Matched
        );
        assert_eq!(
            check_fingerprint(&[7u8; 32], &[8u8; 32]),
            FingerprintCheck::Mismatched
        );
        assert_eq!(
            trust_after_fingerprint_match(TrustLevel::SelfAsserted),
            TrustLevel::FingerprintMatched
        );
        assert_eq!(
            trust_after_fingerprint_match(TrustLevel::CaValidated),
            TrustLevel::CaValidated
        );
    }

    #[test]
    fn new_identity_validation_enforces_password_policy() {
        let weak = SecretPassword::from_text("short");
        assert_eq!(
            validate_new_identity("id", "علی", "ab", 0, &weak),
            Err(CreateIdentityError::PasswordTooShort)
        );
        let strong = SecretPassword::from_text("a-long-enough-passphrase");
        let summary = validate_new_identity("id", "علی", "ab", 0, &strong).unwrap();
        assert_eq!(summary.trust, TrustLevel::SelfAsserted);
        assert!(!summary.trust.proves_civil_identity());
    }
}
