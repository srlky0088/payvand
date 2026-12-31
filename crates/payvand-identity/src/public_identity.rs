//! Public identity file `.pvid` (ADR-0003, decision 2).
//!
//! The file holds only public data: a display name, the identity ID, the
//! DER certificate (its SHA-256 is the identity fingerprint used across
//! Payvand), and a self-signature made by the identity's private key over
//! the canonical body. It never contains a private key, keystore, or
//! password.
//!
//! Format (one line, UTF-8, keys in this exact order, no whitespace):
//! `{"alg":"ecdsa-p256-sha256","certificate_der_hex":"..","display_name":"..",`
//! `"format":"pvid","identity_id":"..","version":1,"self_signature_hex":".."}`
//!
//! The self-signature covers `DOMAIN || body`, where `body` is the object
//! without the `self_signature_hex` member. Verification rebuilds the
//! canonical text from the parsed fields and rejects any file whose bytes
//! differ, so the file cannot be re-formatted or padded without detection.

use crate::adapter::Pkcs12Signer;
use der::{Decode, Encode};
use p256::ecdsa::{Signature, VerifyingKey, signature::hazmat::PrehashVerifier};
use p256::pkcs8::DecodePublicKey;
use payvand_crypto::{hex_decode, hex_lower, sha256_digest};
use x509_cert::Certificate;

/// Format identifier stored in every `.pvid` file.
pub const PVID_FORMAT: &str = "pvid";
/// Current format version. Other versions are refused.
pub const PVID_VERSION: u64 = 1;
/// Algorithm identifier for the self-signature and the certificate key.
pub const PVID_ALG: &str = "ecdsa-p256-sha256";
/// Domain-separation tag prepended to the signed body.
const DOMAIN: &[u8] = b"payvand-pvid-v1\0";
/// Largest file accepted on import (hostile-input bound).
pub const MAX_PVID_BYTES: usize = 16 * 1024;
/// Longest display name accepted, in characters.
pub const MAX_NAME_CHARS: usize = 200;

/// A verified public identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicIdentity {
    pub display_name: String,
    pub identity_id: String,
    pub certificate_der: Vec<u8>,
    /// SHA-256 of `certificate_der`. Same value as the signer fingerprint.
    pub fingerprint: [u8; 32],
}

/// Reasons a `.pvid` file is refused. Messages never include file content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PvidError {
    TooLarge,
    Malformed,
    UnsupportedVersion,
    UnsupportedAlgorithm,
    EmptyName,
    NameTooLong,
    BadCertificate,
    IdentityIdMismatch,
    BadSignature,
    /// Valid JSON with a valid signature, but not in canonical form.
    NotCanonical,
    SigningFailed,
}

/// Identity ID derived from the fingerprint: the first 128 bits, lower hex.
/// Deriving it avoids a second stored secret-free value that could drift.
#[must_use]
pub fn identity_id_for(fingerprint: &[u8; 32]) -> String {
    hex_lower(&fingerprint[..16])
}

/// Minimal JSON string encoder for the canonical form: escapes `"`, `\`,
/// and control characters; other characters (including Persian) are raw
/// UTF-8, as RFC 8785 requires.
pub(crate) fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Canonical object without the signature member, closed with `}`.
fn canonical_body(display_name: &str, certificate_hex: &str, identity_id: &str) -> String {
    format!(
        "{{\"alg\":\"{PVID_ALG}\",\"certificate_der_hex\":\"{certificate_hex}\",\"display_name\":{},\"format\":\"{PVID_FORMAT}\",\"identity_id\":\"{identity_id}\",\"version\":{PVID_VERSION}}}",
        json_string(display_name)
    )
}

/// Append the signature member to a canonical body.
fn with_signature(body: &str, signature_hex: &str) -> String {
    let open = &body[..body.len() - 1];
    format!("{open},\"self_signature_hex\":\"{signature_hex}\"}}")
}

fn signed_message(body: &str) -> Vec<u8> {
    let mut message = Vec::with_capacity(DOMAIN.len() + body.len());
    message.extend_from_slice(DOMAIN);
    message.extend_from_slice(body.as_bytes());
    message
}

fn validate_name(name: &str) -> Result<(), PvidError> {
    if name.trim().is_empty() {
        return Err(PvidError::EmptyName);
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(PvidError::NameTooLong);
    }
    Ok(())
}

/// Export the public identity of an unlocked signer as `.pvid` text.
///
/// # Errors
/// [`PvidError::EmptyName`], [`PvidError::NameTooLong`], or
/// [`PvidError::SigningFailed`].
pub fn export(signer: &Pkcs12Signer, display_name: &str) -> Result<String, PvidError> {
    validate_name(display_name)?;
    let certificate = signer.certificate_der_bytes();
    let fingerprint = sha256_digest(certificate);
    let body = canonical_body(
        display_name,
        &hex_lower(certificate),
        &identity_id_for(&fingerprint),
    );
    let signature = signer
        .sign_sha256_message(&signed_message(&body))
        .map_err(|_| PvidError::SigningFailed)?;
    Ok(with_signature(&body, &hex_lower(&signature)))
}

/// Parse and fully verify `.pvid` bytes. Nothing is trusted before the
/// certificate, the identity ID, the self-signature, and the canonical form
/// have all been checked.
///
/// # Errors
/// A [`PvidError`] describing the first failed check.
pub fn parse_and_verify(bytes: &[u8]) -> Result<PublicIdentity, PvidError> {
    if bytes.len() > MAX_PVID_BYTES {
        return Err(PvidError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| PvidError::Malformed)?;
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| PvidError::Malformed)?;
    let object = value.as_object().ok_or(PvidError::Malformed)?;
    if object.len() != 7 {
        return Err(PvidError::Malformed);
    }
    let string_field = |key: &str| {
        object
            .get(key)
            .and_then(serde_json::Value::as_str)
            .ok_or(PvidError::Malformed)
    };
    if string_field("format")? != PVID_FORMAT {
        return Err(PvidError::Malformed);
    }
    if object.get("version").and_then(serde_json::Value::as_u64) != Some(PVID_VERSION) {
        return Err(PvidError::UnsupportedVersion);
    }
    if string_field("alg")? != PVID_ALG {
        return Err(PvidError::UnsupportedAlgorithm);
    }
    let display_name = string_field("display_name")?;
    validate_name(display_name)?;
    let certificate_hex = string_field("certificate_der_hex")?;
    let identity_id = string_field("identity_id")?;
    let signature_hex = string_field("self_signature_hex")?;

    let certificate_der = hex_decode(certificate_hex).ok_or(PvidError::Malformed)?;
    let certificate = Certificate::from_der(&certificate_der).map_err(|_| PvidError::BadCertificate)?;
    let spki_der = certificate
        .tbs_certificate()
        .subject_public_key_info()
        .to_der()
        .map_err(|_| PvidError::BadCertificate)?;
    let verifying_key =
        VerifyingKey::from_public_key_der(&spki_der).map_err(|_| PvidError::BadCertificate)?;

    let fingerprint = sha256_digest(&certificate_der);
    if identity_id != identity_id_for(&fingerprint) {
        return Err(PvidError::IdentityIdMismatch);
    }

    let body = canonical_body(display_name, certificate_hex, identity_id);
    let signature_bytes = hex_decode(signature_hex).ok_or(PvidError::Malformed)?;
    let signature =
        Signature::try_from(signature_bytes.as_slice()).map_err(|_| PvidError::BadSignature)?;
    verifying_key
        .verify_prehash(&sha256_digest(&signed_message(&body)), &signature)
        .map_err(|_| PvidError::BadSignature)?;

    if with_signature(&body, signature_hex) != text {
        return Err(PvidError::NotCanonical);
    }

    Ok(PublicIdentity {
        display_name: display_name.to_owned(),
        identity_id: identity_id.to_owned(),
        certificate_der,
        fingerprint,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::create_identity;
    use payvand_crypto::SecretPassword;

    fn signer(id: &str, name: &str) -> Pkcs12Signer {
        let password = SecretPassword::from_text("correct horse battery staple");
        create_identity(id, name, &password, 1_767_225_600)
            .expect("identity")
            .signer
    }

    #[test]
    fn export_then_verify_round_trip() {
        let alice = signer("alice", "علی رضایی");
        let text = export(&alice, "علی رضایی").expect("export");
        assert!(!text.contains("private"));
        let parsed = parse_and_verify(text.as_bytes()).expect("verify");
        assert_eq!(parsed.display_name, "علی رضایی");
        assert_eq!(&parsed.fingerprint, alice.fingerprint());
    }

    #[test]
    fn one_byte_change_is_refused() {
        let text = export(&signer("a", "Ali"), "Ali").expect("export");
        let tampered = text.replace("\"Ali\"", "\"Alo\"");
        assert!(parse_and_verify(tampered.as_bytes()).is_err());
    }

    #[test]
    fn padding_or_reformatting_is_refused() {
        let text = export(&signer("a", "Ali"), "Ali").expect("export");
        let padded = format!("{text} ");
        assert_eq!(
            parse_and_verify(padded.as_bytes()),
            Err(PvidError::NotCanonical)
        );
    }

    #[test]
    fn same_name_different_keys_are_distinct() {
        let first = export(&signer("one", "Sara"), "Sara").expect("export");
        let second = export(&signer("two", "Sara"), "Sara").expect("export");
        let a = parse_and_verify(first.as_bytes()).expect("first");
        let b = parse_and_verify(second.as_bytes()).expect("second");
        assert_eq!(a.display_name, b.display_name);
        assert_ne!(a.fingerprint, b.fingerprint);
        assert_ne!(a.identity_id, b.identity_id);
    }

    #[test]
    fn hostile_inputs_are_refused() {
        assert_eq!(
            parse_and_verify(&vec![b' '; MAX_PVID_BYTES + 1]),
            Err(PvidError::TooLarge)
        );
        assert_eq!(parse_and_verify(b"not json"), Err(PvidError::Malformed));
        assert_eq!(parse_and_verify(b"{}"), Err(PvidError::Malformed));
        assert_eq!(parse_and_verify(&[0xff, 0xfe]), Err(PvidError::Malformed));
    }

    #[test]
    fn private_key_material_is_not_exported() {
        let text = export(&signer("p", "Pat"), "Pat").expect("export");
        assert!(!text.contains("pkcs8"));
        assert!(!text.contains("password"));
        assert!(!text.contains("p12"));
    }
}
