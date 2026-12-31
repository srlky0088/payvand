//! Phase 0 `PKCS#12` adapter over maintained `RustCrypto` libraries.
//!
//! * Key/certificate generation: `rcgen` (ECDSA `P-256`, self-signed).
//! * `PKCS#12` writing: this crate's own [`crate::p12`] module over
//!   the `pkcs12`/`pkcs5`/`pkcs8` types — `PBES2` +
//!   `PBKDF2`-HMAC-SHA-256 + `AES-256-CBC`, `HMAC`-SHA-256 MAC, 600k
//!   iterations. Legacy algorithms are never selected for creation.
//! * `PKCS#12` reading: `p12::parse_p12` (MAC verified; wrong
//!   password or corruption fails closed).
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
    /// The archive does not use modern `PBES2` encryption and the
    /// caller did not give explicit legacy consent.
    LegacyEncryptionRequiresConsent,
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
            Self::LegacyEncryptionRequiresConsent => {
                "PKCS#12 archive uses legacy or unknown encryption; explicit consent is required"
            }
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

    /// DER certificate bytes (public).
    #[must_use]
    pub fn certificate_der_bytes(&self) -> &[u8] {
        &self.certificate_der
    }

    /// `ECDSA` P-256 / SHA-256 signature over `message` with the identity key.
    ///
    /// # Errors
    /// [`SignerError::SigningFailed`] when the primitive fails.
    pub fn sign_sha256_message(&self, message: &[u8]) -> Result<Vec<u8>, SignerError> {
        self.sign_digest_sha256(&sha256_digest(message))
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

// OID value bytes (content octets only) used by the structural
// classifier below.
const OID_CONTENT_DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x01];
const OID_CONTENT_ENCRYPTED_DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x06];
const OID_CONTENT_PBES2: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x05, 0x0d];
const OID_BAG_KEY: &[u8] = &[
    0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x0c, 0x0a, 0x01, 0x01,
];
const OID_BAG_SHROUDED_KEY: &[u8] = &[
    0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x0c, 0x0a, 0x01, 0x02,
];

/// One parsed DER `TLV` element.
struct DerTlv<'a> {
    tag: u8,
    content: &'a [u8],
}

/// Read one DER `TLV` from the front of `data`; returns the element
/// and the number of bytes consumed. Indefinite lengths and lengths
/// beyond four octets are rejected (DER forbids both here).
fn read_tlv(data: &[u8]) -> Option<(DerTlv<'_>, usize)> {
    let (tag, rest) = data.split_first()?;
    let (first_len, len_rest) = rest.split_first()?;
    let (len, header_len): (usize, usize) = if *first_len & 0x80 == 0 {
        (usize::from(*first_len), 2)
    } else {
        let count = usize::from(first_len & 0x7f);
        if count == 0 || count > 4 {
            return None;
        }
        let len_bytes = len_rest.get(..count)?;
        let mut len: usize = 0;
        for byte in len_bytes {
            len = (len << 8) | usize::from(*byte);
        }
        (len, 2 + count)
    };
    let end = header_len.checked_add(len)?;
    let raw = data.get(..end)?;
    Some((
        DerTlv {
            tag: *tag,
            content: raw.get(header_len..)?,
        },
        end,
    ))
}

/// Split concatenated DER elements; trailing garbage is an error.
fn der_children(content: &[u8]) -> Option<Vec<DerTlv<'_>>> {
    let mut out = Vec::new();
    let mut rest = content;
    while !rest.is_empty() {
        let (tlv, consumed) = read_tlv(rest)?;
        out.push(tlv);
        rest = rest.get(consumed..)?;
    }
    Some(out)
}

#[derive(Default)]
struct EncryptionFlags {
    modern: bool,
    legacy: bool,
}

/// Record one key-encryption algorithm OID: only `PBES2` counts as
/// modern; every other algorithm (legacy `PBE` families and anything
/// unrecognized) counts as legacy for consent purposes.
fn note_algorithm(oid_content: &[u8], flags: &mut EncryptionFlags) {
    if oid_content == OID_CONTENT_PBES2 {
        flags.modern = true;
    } else {
        flags.legacy = true;
    }
}

/// Extract the algorithm OID from an `AlgorithmIdentifier` sequence.
fn algorithm_oid<'a>(alg_id: &DerTlv<'a>) -> Option<&'a [u8]> {
    if alg_id.tag != 0x30 {
        return None;
    }
    let first = der_children(alg_id.content)?.into_iter().next()?;
    (first.tag == 0x06).then_some(first.content)
}

/// Classify one `SafeBag`: a shrouded key bag contributes its
/// algorithm; a plain (unencrypted) key bag is legacy; certificate
/// and other bags carry no key-encryption decision.
fn classify_safe_bag(bag: &DerTlv<'_>, flags: &mut EncryptionFlags) -> Option<()> {
    if bag.tag != 0x30 {
        return None;
    }
    let parts = der_children(bag.content)?;
    let bag_id = parts.first()?;
    if bag_id.tag != 0x06 {
        return None;
    }
    if bag_id.content == OID_BAG_KEY {
        flags.legacy = true;
        return Some(());
    }
    if bag_id.content != OID_BAG_SHROUDED_KEY {
        return Some(());
    }
    // Shrouded key bag: [0] EXPLICIT EncryptedPrivateKeyInfo.
    let value = parts.get(1)?;
    if value.tag != 0xa0 {
        return None;
    }
    let inner = der_children(value.content)?;
    let epki = inner.into_iter().next()?;
    if epki.tag != 0x30 {
        return None;
    }
    // EncryptedPrivateKeyInfo ::= SEQUENCE { algorithm, encryptedData }
    // (no version field, unlike PrivateKeyInfo).
    let epki_parts = der_children(epki.content)?;
    let alg_id = epki_parts.first()?;
    note_algorithm(algorithm_oid(alg_id)?, flags);
    Some(())
}

/// Split a `ContentInfo` sequence into its content-type OID bytes
/// and the `[0]` `EXPLICIT` value element.
fn content_info_parts<'a>(ci: &DerTlv<'a>) -> Option<(&'a [u8], DerTlv<'a>)> {
    if ci.tag != 0x30 {
        return None;
    }
    let parts = der_children(ci.content)?;
    let mut iter = parts.into_iter();
    let oid = iter.next()?;
    if oid.tag != 0x06 {
        return None;
    }
    let explicit = iter.next()?;
    if explicit.tag != 0xa0 {
        return None;
    }
    Some((oid.content, explicit))
}

/// Inner sequence content of a `data` `ContentInfo` value: `[0]`
/// `EXPLICIT` `OCTET STRING` wrapping exactly one `DER` sequence.
fn data_sequence_content<'a>(explicit: &DerTlv<'a>) -> Option<&'a [u8]> {
    let inner = der_children(explicit.content)?;
    let octet_string = inner.into_iter().next()?;
    if octet_string.tag != 0x04 {
        return None;
    }
    let (sequence, consumed) = read_tlv(octet_string.content)?;
    if sequence.tag != 0x30 || consumed != octet_string.content.len() {
        return None;
    }
    Some(sequence.content)
}

/// Contribute the algorithm `OID` of an `encryptedData` `ContentInfo`.
fn classify_encrypted_data(explicit: &DerTlv<'_>, flags: &mut EncryptionFlags) -> Option<()> {
    let inner = der_children(explicit.content)?;
    let encrypted_data = inner.into_iter().next()?;
    if encrypted_data.tag != 0x30 {
        return None;
    }
    let ed_parts = der_children(encrypted_data.content)?;
    let enc_info = ed_parts.get(1)?;
    if enc_info.tag != 0x30 {
        return None;
    }
    let enc_parts = der_children(enc_info.content)?;
    let alg_id = enc_parts.get(1)?;
    note_algorithm(algorithm_oid(alg_id)?, flags);
    Some(())
}

/// Classify one inner `ContentInfo` of an `AuthenticatedSafe`
/// (its `data` payload is a `SafeContents` sequence of bags).
fn classify_safe_contents_ci(ci: &DerTlv<'_>, flags: &mut EncryptionFlags) -> Option<()> {
    let (oid, explicit) = content_info_parts(ci)?;
    if oid == OID_CONTENT_DATA {
        for bag in der_children(data_sequence_content(&explicit)?)? {
            classify_safe_bag(&bag, flags)?;
        }
        Some(())
    } else if oid == OID_CONTENT_ENCRYPTED_DATA {
        classify_encrypted_data(&explicit, flags)
    } else {
        None
    }
}

/// Classify the outer `ContentInfo` wrapping the
/// `AuthenticatedSafe` (a sequence of inner `ContentInfo` values).
fn classify_auth_safe_ci(ci: &DerTlv<'_>, flags: &mut EncryptionFlags) -> Option<()> {
    let (oid, explicit) = content_info_parts(ci)?;
    if oid == OID_CONTENT_DATA {
        for element in der_children(data_sequence_content(&explicit)?)? {
            classify_safe_contents_ci(&element, flags)?;
        }
        Some(())
    } else if oid == OID_CONTENT_ENCRYPTED_DATA {
        classify_encrypted_data(&explicit, flags)
    } else {
        None
    }
}

/// Classify a `PKCS#12` archive structurally: walk the `PFX` →
/// `AuthenticatedSafe` → `SafeContents`/`EncryptedData` tree and
/// inspect the algorithm OID of every encrypted key bag. Any
/// non-`PBES2` key encryption (legacy `PBE` families, unencrypted
/// key bags, unrecognized algorithms) makes the archive legacy;
/// `PBES2` everywhere makes it modern; anything unparseable or
/// without key bags is `Unknown`. OID bytes appearing in unrelated
/// payloads (for example a certificate) never influence the result.
#[must_use]
pub fn classify_p12(der: &[u8]) -> Pkcs12EncryptionClass {
    let classify = || -> Option<EncryptionFlags> {
        let (root, _) = read_tlv(der)?;
        if root.tag != 0x30 {
            return None;
        }
        let parts = der_children(root.content)?;
        let auth_safe_ci = parts.get(1)?;
        let mut flags = EncryptionFlags::default();
        classify_auth_safe_ci(auth_safe_ci, &mut flags)?;
        Some(flags)
    };
    match classify() {
        Some(flags) if flags.legacy => Pkcs12EncryptionClass::LegacyWeak,
        Some(flags) if flags.modern => Pkcs12EncryptionClass::ModernPbes2,
        _ => Pkcs12EncryptionClass::Unknown,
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

    let pkcs12_der = crate::p12::build_p12(
        &certificate_der,
        &key_pkcs8_der,
        password_text,
        subject_name,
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
/// Archives that are not modern-`PBES2` are refused; use
/// [`import_pkcs12_with_consent`] after explicit user consent.
///
/// # Errors
/// [`IdentityAdapterError::WrongPasswordOrCorrupt`] on any parse or MAC
/// failure, [`IdentityAdapterError::EmptyPassword`] for empty input,
/// [`IdentityAdapterError::LegacyEncryptionRequiresConsent`] for
/// legacy/unknown encryption.
pub fn import_pkcs12(
    id: &str,
    pkcs12_der: &[u8],
    password: &SecretPassword,
    created_unix: i64,
) -> Result<ImportedIdentity, IdentityAdapterError> {
    import_pkcs12_with_consent(id, pkcs12_der, password, created_unix, false)
}

/// Import with an explicit legacy-consent flag (CLI `--consent-legacy`).
/// Without consent, non-modern archives are refused before any parsing
/// of key material beyond the structural classification.
///
/// # Errors
/// Same errors as [`import_pkcs12`], except that with consent a legacy
/// archive proceeds to parsing (and may still fail closed there).
pub fn import_pkcs12_with_consent(
    id: &str,
    pkcs12_der: &[u8],
    password: &SecretPassword,
    created_unix: i64,
    legacy_consented: bool,
) -> Result<ImportedIdentity, IdentityAdapterError> {
    if password.is_empty() {
        return Err(IdentityAdapterError::EmptyPassword);
    }
    let encryption_class = classify_p12(pkcs12_der);
    if !legacy_consented && encryption_class != Pkcs12EncryptionClass::ModernPbes2 {
        return Err(IdentityAdapterError::LegacyEncryptionRequiresConsent);
    }
    let password_text = password_str(password)?;
    let parsed = crate::p12::parse_p12(pkcs12_der, password_text)
        .map_err(|_| IdentityAdapterError::WrongPasswordOrCorrupt)?;
    let key_pkcs8_der = parsed.key_pkcs8_der;
    let certificate_der = parsed.certificate_der;
    let subject_name = parsed.friendly_name.unwrap_or_default();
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
    Ok(ImportedIdentity {
        summary,
        signer,
        encryption_class,
    })
}

#[cfg(test)]
mod adapter_tests {
    use super::*;

    // Minimal DER builders for structural classifier tests.
    fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        let len = content.len();
        if len < 0x80 {
            out.push(u8::try_from(len).unwrap());
        } else if len < 0x100 {
            out.push(0x81);
            out.push(u8::try_from(len).unwrap());
        } else {
            out.push(0x82);
            out.push(u8::try_from(len >> 8).unwrap());
            out.push(u8::try_from(len & 0xff).unwrap());
        }
        out.extend_from_slice(content);
        out
    }

    fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
        tlv(0x30, &parts.concat())
    }

    fn oid(content: &[u8]) -> Vec<u8> {
        tlv(0x06, content)
    }

    fn octet(content: &[u8]) -> Vec<u8> {
        tlv(0x04, content)
    }

    fn explicit0(inner: &[u8]) -> Vec<u8> {
        tlv(0xa0, inner)
    }

    fn integer0() -> Vec<u8> {
        tlv(0x02, &[0])
    }

    const OID_LEGACY_PBE: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x0c, 0x05, 0x01];

    fn shrouded_bag(alg_oid_content: &[u8]) -> Vec<u8> {
        // Bag value: EncryptedPrivateKeyInfo ::= SEQUENCE {
        //   algorithm AlgorithmIdentifier, encryptedData OCTET STRING }
        seq(&[
            oid(OID_BAG_SHROUDED_KEY),
            explicit0(&seq(&[
                seq(&[oid(alg_oid_content), tlv(0x05, &[])]),
                octet(&[1, 2, 3]),
            ])),
        ])
    }

    fn cert_bag_with_payload(payload: &[u8]) -> Vec<u8> {
        seq(&[
            oid(&[
                0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x0c, 0x0a, 0x01, 0x03,
            ]),
            explicit0(&seq(&[
                oid(&[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x16, 0x01]),
                explicit0(&octet(payload)),
            ])),
        ])
    }

    fn data_content_info(sequence_der: &[u8]) -> Vec<u8> {
        seq(&[oid(OID_CONTENT_DATA), explicit0(&octet(sequence_der))])
    }

    fn synthetic_pfx(bags: &[Vec<u8>]) -> Vec<u8> {
        let inner_ci = data_content_info(&seq(bags));
        let outer_ci = data_content_info(&seq(&[inner_ci]));
        seq(&[integer0(), outer_ci])
    }

    #[test]
    fn classify_is_structural_not_substring() {
        // Modern shrouded key bag classifies modern.
        let modern = synthetic_pfx(&[shrouded_bag(OID_CONTENT_PBES2)]);
        assert_eq!(classify_p12(&modern), Pkcs12EncryptionClass::ModernPbes2);

        // Legacy shrouded key bag stays legacy even when a cert bag
        // carries the PBES2 OID as dead payload bytes (the old
        // substring heuristic misclassified this as modern).
        let pbes2_tlv = oid(OID_CONTENT_PBES2);
        let smuggled = synthetic_pfx(&[
            cert_bag_with_payload(&pbes2_tlv),
            shrouded_bag(OID_LEGACY_PBE),
        ]);
        assert_eq!(classify_p12(&smuggled), Pkcs12EncryptionClass::LegacyWeak);

        // A plain (unencrypted) key bag is legacy.
        let plain_key_bag = seq(&[oid(OID_BAG_KEY), explicit0(&seq(&[integer0()]))]);
        let plain = synthetic_pfx(&[plain_key_bag]);
        assert_eq!(classify_p12(&plain), Pkcs12EncryptionClass::LegacyWeak);

        // Garbage and empty input are unknown, never modern.
        assert_eq!(classify_p12(&[]), Pkcs12EncryptionClass::Unknown);
        assert_eq!(classify_p12(&[0x30, 0x00]), Pkcs12EncryptionClass::Unknown);
        assert_eq!(classify_p12(&modern[..8]), Pkcs12EncryptionClass::Unknown);
    }

    #[test]
    fn classify_of_own_generated_archive_is_modern() {
        let password = SecretPassword::from_text("a-long-enough-passphrase");
        let created = create_identity("id-rt", "گردش تست", &password, 0).unwrap();
        let der = created.signer.keystore_p12().unwrap();
        assert_eq!(classify_p12(der), Pkcs12EncryptionClass::ModernPbes2);
    }

    #[test]
    fn import_refuses_legacy_archive_without_consent() {
        let password = SecretPassword::from_text("some-password-123");
        let legacy = synthetic_pfx(&[shrouded_bag(OID_LEGACY_PBE)]);
        assert_eq!(
            import_pkcs12("id-x", &legacy, &password, 0).err(),
            Some(IdentityAdapterError::LegacyEncryptionRequiresConsent)
        );
        // With consent the gate opens and the (synthetic) parse fails
        // closed instead of yielding a signer.
        assert_eq!(
            import_pkcs12_with_consent("id-x", &legacy, &password, 0, true).err(),
            Some(IdentityAdapterError::WrongPasswordOrCorrupt)
        );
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
