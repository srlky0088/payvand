//! Phase 0 `PKCS#12` adapter over maintained `RustCrypto` libraries.
//!
//! * Key/certificate generation: `rcgen` (ECDSA `P-256`, self-signed).
//! * `PKCS#12` writing: `pkcs12_builder` with its defaults — `PBES2` +
//!   `PBKDF2`-HMAC-SHA-256 + `AES-256-CBC`, `HMAC`-SHA-256 MAC, 600k
//!   iterations. Legacy algorithms are never selected for creation.
//! * `PKCS#12` reading: `pkcs12_builder::parse_pkcs12` (MAC verified;
//!   wrong password or corruption fails closed).
//! * Signing: `p256` pre-hash ECDSA/`SHA-256`.
//!
//! No cryptographic primitive is implemented in this crate. Private key
//! bytes exist only inside [`Pkcs12Signer`] and are zeroized where the
//! underlying types support it; they are never logged or persisted by
//! this module.

use crate::{Pkcs12EncryptionClass, validate_new_identity};
use payvand_application::{DocumentSigner, SignerError};
use payvand_crypto::{SecretPassword, hex_lower, sha256_digest};
use payvand_domain::{IdentitySummary, TrustLevel};
use std::fmt;

/// Errors from the `PKCS#12` adapter. Messages never contain secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityAdapterError {
    EmptySubjectName,
    EmptyPassword,
    PasswordTooShort,
    /// Password bytes are not valid UTF-8 (the `PKCS#12` APIs take text).
    InvalidPasswordEncoding,
    /// Wrong password, MAC failure, or malformed archive.
    WrongPasswordOrCorrupt,
    GenerationFailed,
    KeyParsingFailed,
}

impl fmt::Display for IdentityAdapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::EmptySubjectName => "subject name must not be empty",
            Self::EmptyPassword => "password must not be empty",
            Self::PasswordTooShort => "password is too short for a new identity",
            Self::InvalidPasswordEncoding => "password must be valid UTF-8 text",
            Self::WrongPasswordOrCorrupt => "PKCS#12 password is wrong or the file is damaged",
            Self::GenerationFailed => "identity generation failed",
            Self::KeyParsingFailed => "private key in PKCS#12 could not be parsed",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for IdentityAdapterError {}

impl From<crate::CreateIdentityError> for IdentityAdapterError {
    fn from(err: crate::CreateIdentityError) -> Self {
        match err {
            crate::CreateIdentityError::EmptySubjectName => Self::EmptySubjectName,
            crate::CreateIdentityError::EmptyPassword => Self::EmptyPassword,
            crate::CreateIdentityError::PasswordTooShort => Self::PasswordTooShort,
        }
    }
}

fn password_str(password: &SecretPassword) -> Result<&str, IdentityAdapterError> {
    std::str::from_utf8(password.as_bytes())
        .map_err(|_| IdentityAdapterError::InvalidPasswordEncoding)
}

/// An unlocked `PKCS#12` signer. Holds the keystore bytes needed by
/// keystore-based `PAdES` engines plus the parsed `P-256` signing key.
pub struct Pkcs12Signer {
    certificate_der: Vec<u8>,
    fingerprint: [u8; 32],
    signing_key: p256::ecdsa::SigningKey,
    pkcs12_der: Vec<u8>,
    password: SecretPassword,
}

impl Pkcs12Signer {
    /// Build a signer from DER parts (used after creation and import).
    ///
    /// # Errors
    /// [`IdentityAdapterError::KeyParsingFailed`] when the `PKCS#8` key
    /// cannot be parsed as `ECDSA` `P-256`.
    pub fn from_material(
        certificate_der: Vec<u8>,
        key_pkcs8_der: &[u8],
        pkcs12_der: Vec<u8>,
        password: &SecretPassword,
    ) -> Result<Self, IdentityAdapterError> {
        use p256::pkcs8::DecodePrivateKey as _;
        let signing_key = p256::ecdsa::SigningKey::from_pkcs8_der(key_pkcs8_der)
            .map_err(|_| IdentityAdapterError::KeyParsingFailed)?;
        let fingerprint = sha256_digest(&certificate_der);
        Ok(Self {
            certificate_der,
            fingerprint,
            signing_key,
            pkcs12_der,
            password: SecretPassword::new(password.as_bytes().to_vec()),
        })
    }

    /// Full SHA-256 fingerprint of the certificate (public).
    #[must_use]
    pub fn fingerprint(&self) -> &[u8; 32] {
        &self.fingerprint
    }
}

impl fmt::Debug for Pkcs12Signer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Pkcs12Signer(fingerprint={})",
            hex_lower(&self.fingerprint)
        )
    }
}

impl DocumentSigner for Pkcs12Signer {
    fn certificate_der(&self) -> Result<Vec<u8>, SignerError> {
        Ok(self.certificate_der.clone())
    }

    fn fingerprint_sha256(&self) -> [u8; 32] {
        self.fingerprint
    }

    fn sign_digest_sha256(&self, digest: &[u8; 32]) -> Result<Vec<u8>, SignerError> {
        use p256::ecdsa::signature::hazmat::PrehashSigner as _;
        let signature: p256::ecdsa::Signature = self
            .signing_key
            .sign_prehash(digest.as_slice())
            .map_err(|_| SignerError::SigningFailed)?;
        Ok(signature.to_bytes().to_vec())
    }

    fn keystore_p12(&self) -> Option<&[u8]> {
        Some(&self.pkcs12_der)
    }

    fn keystore_password(&self) -> Option<&str> {
        std::str::from_utf8(self.password.as_bytes()).ok()
    }
}

/// Result of creating a new identity: public summary plus unlocked signer.
pub struct CreatedIdentity {
    pub summary: IdentitySummary,
    pub signer: Pkcs12Signer,
}

/// Result of importing an existing `PKCS#12` archive.
pub struct ImportedIdentity {
    pub summary: IdentitySummary,
    pub signer: Pkcs12Signer,
    pub encryption_class: Pkcs12EncryptionClass,
}

// DER `TLV` encodings of the relevant algorithm OIDs (value bytes only,
// matched as substrings; see module docs for the heuristic's limits).
const OID_PBES2: &[u8] = &[
    0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x05, 0x0d,
];
const OID_PBE_SHA1_3DES: &[u8] = &[
    0x06, 0x08, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x0c, 0x01, 0x03,
];
const OID_PBE_SHA1_RC2_128: &[u8] = &[
    0x06, 0x08, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x0c, 0x01, 0x05,
];
const OID_PBE_SHA1_RC2_40: &[u8] = &[
    0x06, 0x08, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x0c, 0x01, 0x06,
];
// `PBES1` prefix `1.2.840.113549.1.5.x` (MD5/SHA1 + DES/RC2 schemes).
const OID_PBES1_PREFIX: &[u8] = &[0x06, 0x08, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x05];

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// Classify a `PKCS#12` archive by the algorithm OIDs it carries.
///
/// Phase 0 heuristic: presence of the `PBES2` OID means modern
/// `PBES2`; presence of legacy `PBE` OIDs (`SHA1`/3DES, `SHA1`/RC2,
/// `PBES1` family) means legacy-weak; anything else is `Unknown`
/// (which the import policy treats as consent-required). Structural
/// ASN.1 classification replaces this heuristic in Phase 2.
#[must_use]
pub fn classify_p12(der: &[u8]) -> Pkcs12EncryptionClass {
    if contains_subslice(der, OID_PBES2) {
        return Pkcs12EncryptionClass::ModernPbes2;
    }
    let legacy = contains_subslice(der, OID_PBE_SHA1_3DES)
        || contains_subslice(der, OID_PBE_SHA1_RC2_128)
        || contains_subslice(der, OID_PBE_SHA1_RC2_40)
        || contains_subslice(der, OID_PBES1_PREFIX);
    if legacy {
        Pkcs12EncryptionClass::LegacyWeak
    } else {
        Pkcs12EncryptionClass::Unknown
    }
}

/// Create a new self-signed `ECDSA` `P-256` identity and export it as a
/// modern-encryption `PKCS#12` archive (`PBES2`/`AES-256-CBC`).
/// The certificate name is self-asserted only.
///
/// # Errors
/// [`IdentityAdapterError`] for invalid input or generation failure.
pub fn create_identity(
    id: &str,
    subject_name: &str,
    password: &SecretPassword,
    created_unix: i64,
) -> Result<CreatedIdentity, IdentityAdapterError> {
    // Policy validation first (fingerprint placeholder replaced below).
    validate_new_identity(id, subject_name, "", created_unix, password)?;
    let password_text = password_str(password)?;

    let mut params = rcgen::CertificateParams::default();
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, subject_name);
    let key_pair = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
        .map_err(|_| IdentityAdapterError::GenerationFailed)?;
    let cert = params
        .self_signed(&key_pair)
        .map_err(|_| IdentityAdapterError::GenerationFailed)?;
    let certificate_der = cert.der().to_vec();
    let key_pkcs8_der = key_pair.serialize_der();

    use der::Decode as _;
    let certificate = x509_cert::Certificate::from_der(&certificate_der)
        .map_err(|_| IdentityAdapterError::GenerationFailed)?;

    let mut builder = pkcs12_builder::Pkcs12Builder::new();
    let pkcs12_der = builder
        .build_with_rng(
            &certificate,
            &key_pkcs8_der,
            password_text,
            &mut rand::rng(),
        )
        .map_err(|_| IdentityAdapterError::GenerationFailed)?;

    let fingerprint_hex = hex_lower(&sha256_digest(&certificate_der));
    let summary =
        validate_new_identity(id, subject_name, &fingerprint_hex, created_unix, password)?;
    let signer =
        Pkcs12Signer::from_material(certificate_der, &key_pkcs8_der, pkcs12_der, password)?;
    Ok(CreatedIdentity { summary, signer })
}

/// Import and unlock an existing `PKCS#12` archive. The MAC is verified
/// by the parser; a wrong password or damaged file fails closed.
///
/// # Errors
/// [`IdentityAdapterError::WrongPasswordOrCorrupt`] on any parse or MAC
/// failure, [`IdentityAdapterError::EmptyPassword`] for empty input.
pub fn import_pkcs12(
    id: &str,
    pkcs12_der: &[u8],
    password: &SecretPassword,
    created_unix: i64,
) -> Result<ImportedIdentity, IdentityAdapterError> {
    if password.is_empty() {
        return Err(IdentityAdapterError::EmptyPassword);
    }
    let password_text = password_str(password)?;
    let contents = pkcs12_builder::parse_pkcs12(pkcs12_der, password_text)
        .map_err(|_| IdentityAdapterError::WrongPasswordOrCorrupt)?;
    let key_pkcs8_der = contents.key_der.as_slice().to_vec();
    let certificate_der = contents.certificate.der.clone();
    let subject_name = contents
        .certificate
        .friendly_name
        .clone()
        .unwrap_or_default();
    let signer = Pkcs12Signer::from_material(
        certificate_der.clone(),
        &key_pkcs8_der,
        pkcs12_der.to_vec(),
        password,
    )?;
    let summary = IdentitySummary {
        id: id.to_owned(),
        subject_name,
        fingerprint_sha256_hex: hex_lower(&sha256_digest(&certificate_der)),
        trust: TrustLevel::SelfAsserted,
        created_unix,
    };
    let encryption_class = classify_p12(pkcs12_der);
    Ok(ImportedIdentity {
        summary,
        signer,
        encryption_class,
    })
}

#[cfg(test)]
mod adapter_tests {
    use super::*;

    #[test]
    fn classify_detects_pbes2_and_legacy_oids() {
        let mut modern = vec![0x30, 0x03];
        modern.extend_from_slice(OID_PBES2);
        assert_eq!(classify_p12(&modern), Pkcs12EncryptionClass::ModernPbes2);

        let mut legacy = vec![0x30, 0x03];
        legacy.extend_from_slice(OID_PBE_SHA1_3DES);
        assert_eq!(classify_p12(&legacy), Pkcs12EncryptionClass::LegacyWeak);

        assert_eq!(classify_p12(&[0x30, 0x00]), Pkcs12EncryptionClass::Unknown);
    }

    #[test]
    fn created_signer_debug_redacts_secrets() {
        let password = SecretPassword::from_text("a-long-enough-passphrase");
        let created = create_identity("id-1", "تست", &password, 0).unwrap();
        let rendered = format!("{:?}", created.signer);
        assert!(!rendered.contains("a-long-enough-passphrase"));
        assert!(rendered.starts_with("Pkcs12Signer(fingerprint="));
        assert_eq!(created.summary.trust, TrustLevel::SelfAsserted);
    }
}
