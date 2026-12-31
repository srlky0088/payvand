//! Signing request `.pvrq`, Payvand signature entries `.pvsig`, and the
//! sequential chain that binds them (ADR-0003, decisions 4, 5 and 9).
//!
//! * The author signs the request body with the author's identity key.
//!   The body fixes the request ID, the exact document SHA-256, the title,
//!   the author, and the ordered signer list (position = index + 1).
//! * Each signer signs an entry body that repeats the request ID, the
//!   document hash, the signer's position and fingerprint, and the SHA-256
//!   of the previous link (the request text for the first signer, otherwise
//!   the previous entry text). Reordering, removing, replacing, or reusing
//!   an entry from another request breaks a field or the hash link.
//!
//! No cryptographic primitive is implemented here. Signing uses the
//! identity's `ECDSA` P-256 key (SHA-256), verification uses the public key
//! from the signer's certificate. Files are canonical JSON: any byte that
//! differs from the canonical rebuild is refused.
//!
//! This module verifies Payvand's own chain. It is not a PAdES signature
//! and must not be presented as one.

use crate::adapter::Pkcs12Signer;
use crate::public_identity::{PublicIdentity, identity_id_for, json_string};
use der::{Decode, Encode};
use p256::ecdsa::{Signature, VerifyingKey, signature::hazmat::PrehashVerifier};
use p256::pkcs8::DecodePublicKey;
use payvand_crypto::{hex_decode, hex_lower, sha256_digest};
use serde_json::{Map, Value};
use x509_cert::Certificate;

/// Format identifier of a signing request.
pub const REQUEST_FORMAT: &str = "pvrq";
/// Format identifier of one signature entry.
pub const ENTRY_FORMAT: &str = "pvsig";
/// Format version for requests and entries.
pub const CHAIN_VERSION: u64 = 1;
/// Maximum number of signers in one request.
pub const MAX_SIGNERS: usize = 64;
/// Largest request or entry accepted (hostile-input bound).
pub const MAX_CHAIN_FILE_BYTES: usize = 64 * 1024;
const MAX_TITLE_CHARS: usize = 200;
const MAX_NAME_CHARS: usize = 200;
const REQUEST_DOMAIN: &[u8] = b"payvand-pvrq-v1\0";
const ENTRY_DOMAIN: &[u8] = b"payvand-pvsig-v1\0";

/// A party named in a request (author or signer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Party {
    pub identity_id: String,
    pub fingerprint: [u8; 32],
    pub display_name: String,
}

/// A verified signing request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub request_id: String,
    pub document_sha256: [u8; 32],
    pub title: String,
    pub author: Party,
    /// Ordered signers. Position is index + 1.
    pub signers: Vec<Party>,
    text: String,
}

impl Request {
    /// The exact canonical request text (as verified).
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// Signing state of one position in the request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignerStatus {
    pub position: usize,
    pub display_name: String,
    pub fingerprint: [u8; 32],
    pub signed: bool,
}

/// Result of verifying a request and its entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainReport {
    pub request_id: String,
    pub signers: Vec<SignerStatus>,
    /// True only when every position has a verified entry.
    pub complete: bool,
}

/// Refusal reasons. Messages never include file content or secrets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainError {
    TooLarge,
    Malformed,
    UnsupportedVersion,
    NotCanonical,
    InvalidName,
    InvalidTitle,
    EmptySigners,
    TooManySignatures,
    DuplicateSigner,
    AuthorMismatch,
    RequestSignatureInvalid,
    DocumentChanged,
    RequestMismatch,
    OutOfOrder,
    ChainBroken,
    UnauthorizedSigner,
    NotYourTurn,
    IdentityNotProvided,
    BadCertificate,
    EntrySignatureInvalid,
    SigningFailed,
    RandomUnavailable,
}

impl Request {
    /// SHA-256 of the canonical request text: the first link of the chain.
    #[must_use]
    pub fn link_hash(&self) -> [u8; 32] {
        sha256_digest(self.text.as_bytes())
    }
}

// ---------------------------------------------------------------- encoding

fn party_json(party: &Party, position: Option<usize>) -> String {
    let base = format!(
        "\"display_name\":{},\"fingerprint_hex\":\"{}\",\"identity_id\":\"{}\"",
        json_string(&party.display_name),
        hex_lower(&party.fingerprint),
        party.identity_id
    );
    match position {
        None => format!("{{{base}}}"),
        Some(p) => format!("{{{base},\"position\":{p}}}"),
    }
}

fn request_body(
    request_id: &str,
    document_hex: &str,
    title: &str,
    author: &Party,
    signers: &[Party],
) -> String {
    let signer_list = signers
        .iter()
        .enumerate()
        .map(|(index, party)| party_json(party, Some(index + 1)))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"author\":{},\"document_sha256_hex\":\"{document_hex}\",\"document_title\":{},\"format\":\"{REQUEST_FORMAT}\",\"request_id\":\"{request_id}\",\"signers\":[{signer_list}],\"version\":{CHAIN_VERSION}}}",
        party_json(author, None),
        json_string(title)
    )
}

fn entry_body(
    request_id: &str,
    document_hex: &str,
    position: usize,
    previous_hex: &str,
    signer_hex: &str,
) -> String {
    format!(
        "{{\"document_sha256_hex\":\"{document_hex}\",\"format\":\"{ENTRY_FORMAT}\",\"position\":{position},\"previous_sha256_hex\":\"{previous_hex}\",\"request_id\":\"{request_id}\",\"signer_fingerprint_hex\":\"{signer_hex}\",\"version\":{CHAIN_VERSION}}}"
    )
}

/// Append the signature as the last member, closing the object.
fn with_signature(body: &str, field: &str, signature_hex: &str) -> String {
    let open = &body[..body.len() - 1];
    format!("{open},\"{field}\":\"{signature_hex}\"}}")
}

fn domain_message(domain: &[u8], body: &str) -> Vec<u8> {
    let mut message = Vec::with_capacity(domain.len() + body.len());
    message.extend_from_slice(domain);
    message.extend_from_slice(body.as_bytes());
    message
}

// ---------------------------------------------------------------- parsing

fn validate_name(name: &str) -> Result<(), ChainError> {
    if name.trim().is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(ChainError::InvalidName);
    }
    Ok(())
}

fn validate_title(title: &str) -> Result<(), ChainError> {
    if title.trim().is_empty() || title.chars().count() > MAX_TITLE_CHARS {
        return Err(ChainError::InvalidTitle);
    }
    Ok(())
}

fn is_lower_hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn fixed32(text: &str) -> Result<[u8; 32], ChainError> {
    if !is_lower_hex(text, 64) {
        return Err(ChainError::Malformed);
    }
    let bytes = hex_decode(text).ok_or(ChainError::Malformed)?;
    <[u8; 32]>::try_from(bytes.as_slice()).map_err(|_| ChainError::Malformed)
}

fn object_of(bytes: &[u8], keys: usize) -> Result<(&str, Map<String, Value>), ChainError> {
    if bytes.len() > MAX_CHAIN_FILE_BYTES {
        return Err(ChainError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ChainError::Malformed)?;
    let value: Value = serde_json::from_str(text).map_err(|_| ChainError::Malformed)?;
    let Value::Object(map) = value else {
        return Err(ChainError::Malformed);
    };
    if map.len() != keys {
        return Err(ChainError::Malformed);
    }
    Ok((text, map))
}

fn str_of<'a>(map: &'a Map<String, Value>, key: &str) -> Result<&'a str, ChainError> {
    map.get(key)
        .and_then(Value::as_str)
        .ok_or(ChainError::Malformed)
}

fn verifying_key(certificate_der: &[u8]) -> Result<VerifyingKey, ChainError> {
    let certificate = Certificate::from_der(certificate_der).map_err(|_| ChainError::BadCertificate)?;
    let spki = certificate
        .tbs_certificate()
        .subject_public_key_info()
        .to_der()
        .map_err(|_| ChainError::BadCertificate)?;
    VerifyingKey::from_public_key_der(&spki).map_err(|_| ChainError::BadCertificate)
}

fn check_signature(
    key: &VerifyingKey,
    domain: &[u8],
    body: &str,
    signature_hex: &str,
    refusal: ChainError,
) -> Result<(), ChainError> {
    let bytes = hex_decode(signature_hex).ok_or(ChainError::Malformed)?;
    let signature = Signature::try_from(bytes.as_slice()).map_err(|_| refusal)?;
    key.verify_prehash(&sha256_digest(&domain_message(domain, body)), &signature)
        .map_err(|_| refusal)
}

fn parse_party(value: &Value, position: Option<usize>) -> Result<Party, ChainError> {
    let Value::Object(map) = value else {
        return Err(ChainError::Malformed);
    };
    let expected_keys = if position.is_some() { 4 } else { 3 };
    if map.len() != expected_keys {
        return Err(ChainError::Malformed);
    }
    let display_name = str_of(map, "display_name")?;
    validate_name(display_name)?;
    let fingerprint = fixed32(str_of(map, "fingerprint_hex")?)?;
    let identity_id = str_of(map, "identity_id")?;
    if identity_id != identity_id_for(&fingerprint) {
        return Err(ChainError::Malformed);
    }
    if let Some(expected) = position {
        if map.get("position").and_then(Value::as_u64) != Some(expected as u64) {
            return Err(ChainError::OutOfOrder);
        }
    }
    Ok(Party {
        identity_id: identity_id.to_owned(),
        fingerprint,
        display_name: display_name.to_owned(),
    })
}

fn parse_request(bytes: &[u8], author: &PublicIdentity) -> Result<Request, ChainError> {
    let (text, map) = object_of(bytes, 8)?;
    if str_of(&map, "format")? != REQUEST_FORMAT {
        return Err(ChainError::Malformed);
    }
    if map.get("version").and_then(Value::as_u64) != Some(CHAIN_VERSION) {
        return Err(ChainError::UnsupportedVersion);
    }
    let request_id = str_of(&map, "request_id")?;
    if !is_lower_hex(request_id, 32) {
        return Err(ChainError::Malformed);
    }
    let document_sha256 = fixed32(str_of(&map, "document_sha256_hex")?)?;
    let title = str_of(&map, "document_title")?;
    validate_title(title)?;

    let author_party = parse_party(map.get("author").ok_or(ChainError::Malformed)?, None)?;
    if author_party.fingerprint != author.fingerprint {
        return Err(ChainError::AuthorMismatch);
    }

    let entries = map
        .get("signers")
        .and_then(Value::as_array)
        .ok_or(ChainError::Malformed)?;
    if entries.is_empty() {
        return Err(ChainError::EmptySigners);
    }
    if entries.len() > MAX_SIGNERS {
        return Err(ChainError::TooManySignatures);
    }
    let mut signers = Vec::with_capacity(entries.len());
    for (index, value) in entries.iter().enumerate() {
        signers.push(parse_party(value, Some(index + 1))?);
    }
    for (index, party) in signers.iter().enumerate() {
        if signers[..index]
            .iter()
            .any(|other| other.fingerprint == party.fingerprint)
        {
            return Err(ChainError::DuplicateSigner);
        }
    }

    let body = request_body(
        request_id,
        &hex_lower(&document_sha256),
        title,
        &author_party,
        &signers,
    );
    let signature_hex = str_of(&map, "author_signature_hex")?;
    let key = verifying_key(&author.certificate_der)?;
    check_signature(
        &key,
        REQUEST_DOMAIN,
        &body,
        signature_hex,
        ChainError::RequestSignatureInvalid,
    )?;
    if with_signature(&body, "author_signature_hex", signature_hex) != text {
        return Err(ChainError::NotCanonical);
    }
    Ok(Request {
        request_id: request_id.to_owned(),
        document_sha256,
        title: title.to_owned(),
        author: author_party,
        signers,
        text: text.to_owned(),
    })
}

struct Entry {
    position: usize,
    request_id: String,
    document_sha256: [u8; 32],
    previous: [u8; 32],
    signer_fingerprint: [u8; 32],
    body: String,
    signature_hex: String,
    text: String,
}

/// Parse one entry and check its canonical form. The signature is checked
/// later, once the signer identity is known.
fn parse_entry(bytes: &[u8]) -> Result<Entry, ChainError> {
    let (text, map) = object_of(bytes, 8)?;
    if str_of(&map, "format")? != ENTRY_FORMAT {
        return Err(ChainError::Malformed);
    }
    if map.get("version").and_then(Value::as_u64) != Some(CHAIN_VERSION) {
        return Err(ChainError::UnsupportedVersion);
    }
    let position = map
        .get("position")
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .ok_or(ChainError::Malformed)?;
    if position == 0 || position > MAX_SIGNERS {
        return Err(ChainError::Malformed);
    }
    let request_id = str_of(&map, "request_id")?;
    if !is_lower_hex(request_id, 32) {
        return Err(ChainError::Malformed);
    }
    let document_sha256 = fixed32(str_of(&map, "document_sha256_hex")?)?;
    let previous = fixed32(str_of(&map, "previous_sha256_hex")?)?;
    let signer_fingerprint = fixed32(str_of(&map, "signer_fingerprint_hex")?)?;
    let signature_hex = str_of(&map, "signature_hex")?;
    let body = entry_body(
        request_id,
        &hex_lower(&document_sha256),
        position,
        &hex_lower(&previous),
        &hex_lower(&signer_fingerprint),
    );
    if with_signature(&body, "signature_hex", signature_hex) != text {
        return Err(ChainError::NotCanonical);
    }
    Ok(Entry {
        position,
        request_id: request_id.to_owned(),
        document_sha256,
        previous,
        signer_fingerprint,
        body,
        signature_hex: signature_hex.to_owned(),
        text: text.to_owned(),
    })
}

/// Verify the request and the entries in order. Returns the request and the
/// link hash the next signer must reference.
fn walk(
    request_bytes: &[u8],
    author: &PublicIdentity,
    document: &[u8],
    entries: &[&[u8]],
    identities: &[PublicIdentity],
) -> Result<(Request, [u8; 32]), ChainError> {
    let request = parse_request(request_bytes, author)?;
    if sha256_digest(document) != request.document_sha256 {
        return Err(ChainError::DocumentChanged);
    }
    if entries.len() > request.signers.len() {
        return Err(ChainError::TooManySignatures);
    }
    let mut link = request.link_hash();
    for (index, bytes) in entries.iter().enumerate() {
        let entry = parse_entry(bytes)?;
        if entry.position != index + 1 {
            return Err(ChainError::OutOfOrder);
        }
        if entry.request_id != request.request_id || entry.document_sha256 != request.document_sha256
        {
            return Err(ChainError::RequestMismatch);
        }
        if entry.previous != link {
            return Err(ChainError::ChainBroken);
        }
        let slot = &request.signers[index];
        if entry.signer_fingerprint != slot.fingerprint {
            return Err(ChainError::UnauthorizedSigner);
        }
        let identity = identities
            .iter()
            .find(|candidate| candidate.fingerprint == slot.fingerprint)
            .ok_or(ChainError::IdentityNotProvided)?;
        let key = verifying_key(&identity.certificate_der)?;
        check_signature(
            &key,
            ENTRY_DOMAIN,
            &entry.body,
            &entry.signature_hex,
            ChainError::EntrySignatureInvalid,
        )?;
        link = sha256_digest(entry.text.as_bytes());
    }
    Ok((request, link))
}

// ---------------------------------------------------------------- public API

/// Create and author-sign a request.
///
/// `signers` must already be verified public identities (`.pvid`). The
/// author may also appear in `signers`.
///
/// # Errors
/// [`ChainError`] for invalid names, title, signer list, or randomness.
pub fn create_request(
    author: &Pkcs12Signer,
    author_name: &str,
    title: &str,
    document: &[u8],
    signers: &[PublicIdentity],
) -> Result<String, ChainError> {
    validate_name(author_name)?;
    validate_title(title)?;
    if signers.is_empty() {
        return Err(ChainError::EmptySigners);
    }
    if signers.len() > MAX_SIGNERS {
        return Err(ChainError::TooManySignatures);
    }
    for (index, signer) in signers.iter().enumerate() {
        if signers[..index]
            .iter()
            .any(|other| other.fingerprint == signer.fingerprint)
        {
            return Err(ChainError::DuplicateSigner);
        }
    }
    let mut request_id = [0_u8; 16];
    getrandom::fill(&mut request_id).map_err(|_| ChainError::RandomUnavailable)?;

    let fingerprint = *author.fingerprint();
    let author_party = Party {
        identity_id: identity_id_for(&fingerprint),
        fingerprint,
        display_name: author_name.to_owned(),
    };
    let signer_parties: Vec<Party> = signers
        .iter()
        .map(|signer| Party {
            identity_id: signer.identity_id.clone(),
            fingerprint: signer.fingerprint,
            display_name: signer.display_name.clone(),
        })
        .collect();
    let body = request_body(
        &hex_lower(&request_id),
        &hex_lower(&sha256_digest(document)),
        title,
        &author_party,
        &signer_parties,
    );
    let signature = author
        .sign_sha256_message(&domain_message(REQUEST_DOMAIN, &body))
        .map_err(|_| ChainError::SigningFailed)?;
    Ok(with_signature(
        &body,
        "author_signature_hex",
        &hex_lower(&signature),
    ))
}

/// Verify a request and every entry it carries, from scratch.
///
/// # Errors
/// The first [`ChainError`] found. Nothing is reported as valid unless the
/// whole chain verifies.
pub fn verify_chain(
    request_bytes: &[u8],
    author: &PublicIdentity,
    document: &[u8],
    entries: &[&[u8]],
    identities: &[PublicIdentity],
) -> Result<ChainReport, ChainError> {
    let (request, _) = walk(request_bytes, author, document, entries, identities)?;
    let done = entries.len();
    let signers = request
        .signers
        .iter()
        .enumerate()
        .map(|(index, party)| SignerStatus {
            position: index + 1,
            display_name: party.display_name.clone(),
            fingerprint: party.fingerprint,
            signed: index < done,
        })
        .collect();
    Ok(ChainReport {
        request_id: request.request_id,
        signers,
        complete: done == request.signers.len(),
    })
}

/// Verify the chain so far, check that `signer` is the next expected
/// signer, and return that signer's entry text.
///
/// # Errors
/// [`ChainError::NotYourTurn`] for a known signer at another position,
/// [`ChainError::UnauthorizedSigner`] for an unlisted key, plus every
/// verification error of [`verify_chain`].
pub fn sign_next(
    request_bytes: &[u8],
    author: &PublicIdentity,
    document: &[u8],
    prior: &[&[u8]],
    identities: &[PublicIdentity],
    signer: &Pkcs12Signer,
) -> Result<String, ChainError> {
    let (request, link) = walk(request_bytes, author, document, prior, identities)?;
    let position = prior.len() + 1;
    if position > request.signers.len() {
        return Err(ChainError::TooManySignatures);
    }
    let fingerprint = *signer.fingerprint();
    let slot = &request.signers[position - 1];
    if fingerprint != slot.fingerprint {
        return Err(
            if request
                .signers
                .iter()
                .any(|party| party.fingerprint == fingerprint)
            {
                ChainError::NotYourTurn
            } else {
                ChainError::UnauthorizedSigner
            },
        );
    }
    let body = entry_body(
        &request.request_id,
        &hex_lower(&request.document_sha256),
        position,
        &hex_lower(&link),
        &hex_lower(&fingerprint),
    );
    let signature = signer
        .sign_sha256_message(&domain_message(ENTRY_DOMAIN, &body))
        .map_err(|_| ChainError::SigningFailed)?;
    Ok(with_signature(
        &body,
        "signature_hex",
        &hex_lower(&signature),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::create_identity;
    use crate::public_identity::{export, parse_and_verify};
    use payvand_crypto::SecretPassword;
    use std::sync::OnceLock;

    const DOC: &[u8] = b"%PDF-1.7\nagreement text for the chain tests\n%%EOF";

    struct Person {
        signer: Pkcs12Signer,
        public: PublicIdentity,
    }

    /// Each person is an independent keystore with its own key pair.
    fn person(id: &str, name: &str) -> Person {
        let password = SecretPassword::from_text("correct horse battery staple");
        let created = create_identity(id, name, &password, 1_767_225_600).expect("identity");
        let text = export(&created.signer, name).expect("export");
        let public = parse_and_verify(text.as_bytes()).expect("verify");
        Person {
            signer: created.signer,
            public,
        }
    }

    struct People {
        alice: Person,
        bob: Person,
        carol: Person,
        dave: Person,
    }

    fn people() -> &'static People {
        static PEOPLE: OnceLock<People> = OnceLock::new();
        PEOPLE.get_or_init(|| People {
            alice: person("alice", "Alice"),
            bob: person("bob", "Bob"),
            carol: person("carol", "Carol"),
            dave: person("dave", "Dave"),
        })
    }

    fn refs(values: &[String]) -> Vec<&[u8]> {
        values.iter().map(String::as_bytes).collect()
    }

    /// Request by Alice with signers [Alice, Bob, Carol] and a full chain.
    fn full_chain() -> (String, Vec<String>) {
        let p = people();
        let request = create_request(
            &p.alice.signer,
            "Alice",
            "قرارداد همکاری",
            DOC,
            &[p.alice.public.clone(), p.bob.public.clone(), p.carol.public.clone()],
        )
        .expect("request");
        let ids = all_ids();
        let e1 = sign_next(request.as_bytes(), &p.alice.public, DOC, &[], &ids, &p.alice.signer)
            .expect("alice");
        let e2 = sign_next(
            request.as_bytes(),
            &p.alice.public,
            DOC,
            &[e1.as_bytes()],
            &ids,
            &p.bob.signer,
        )
        .expect("bob");
        let e3 = sign_next(
            request.as_bytes(),
            &p.alice.public,
            DOC,
            &[e1.as_bytes(), e2.as_bytes()],
            &ids,
            &p.carol.signer,
        )
        .expect("carol");
        (request, vec![e1, e2, e3])
    }

    fn all_ids() -> Vec<PublicIdentity> {
        let p = people();
        vec![p.alice.public.clone(), p.bob.public.clone(), p.carol.public.clone()]
    }

    #[test]
    fn full_sequential_chain_verifies_independently() {
        let (request, entries) = full_chain();
        let report = verify_chain(
            request.as_bytes(),
            &people().alice.public,
            DOC,
            &refs(&entries),
            &all_ids(),
        )
        .expect("verify");
        assert!(report.complete);
        assert!(report.signers.iter().all(|status| status.signed));
    }

    #[test]
    fn partial_chain_is_incomplete_not_refused() {
        let (request, entries) = full_chain();
        let report = verify_chain(
            request.as_bytes(),
            &people().alice.public,
            DOC,
            &refs(&entries[..1]),
            &all_ids(),
        )
        .expect("verify");
        assert!(!report.complete);
        assert!(!report.signers[1].signed);
    }

    #[test]
    fn request_tampering_is_refused() {
        let (request, entries) = full_chain();
        let tampered = request.replace("\"Bob\"", "\"Eve\"");
        assert!(verify_chain(
            tampered.as_bytes(),
            &people().alice.public,
            DOC,
            &refs(&entries),
            &all_ids(),
        )
        .is_err());
    }

    #[test]
    fn one_byte_document_change_is_refused() {
        let (request, entries) = full_chain();
        let mut changed = DOC.to_vec();
        changed[10] ^= 0x01;
        assert_eq!(
            verify_chain(
                request.as_bytes(),
                &people().alice.public,
                &changed,
                &refs(&entries),
                &all_ids(),
            ),
            Err(ChainError::DocumentChanged)
        );
    }

    #[test]
    fn reordered_entries_are_refused() {
        let (request, entries) = full_chain();
        let swapped = [refs(&entries)[1], refs(&entries)[0]];
        assert_eq!(
            verify_chain(
                request.as_bytes(),
                &people().alice.public,
                DOC,
                &swapped,
                &all_ids(),
            ),
            Err(ChainError::OutOfOrder)
        );
    }

    #[test]
    fn removed_middle_entry_is_refused() {
        let (request, entries) = full_chain();
        let gapped = [refs(&entries)[0], refs(&entries)[2]];
        assert_eq!(
            verify_chain(
                request.as_bytes(),
                &people().alice.public,
                DOC,
                &gapped,
                &all_ids(),
            ),
            Err(ChainError::OutOfOrder)
        );
    }

    #[test]
    fn substituted_signature_is_refused() {
        let (request, entries) = full_chain();
        let mut forged = entries[1].clone();
        let end = forged.rfind("\"}").expect("end");
        let flipped = if forged.as_bytes()[end - 1] == b'0' { '1' } else { '0' };
        forged.replace_range(end - 1..end, &flipped.to_string());
        let mut chain = refs(&entries);
        chain[1] = forged.as_bytes();
        assert!(verify_chain(
            request.as_bytes(),
            &people().alice.public,
            DOC,
            &chain,
            &all_ids(),
        )
        .is_err());
    }

    #[test]
    fn entry_from_another_request_is_refused() {
        let p = people();
        let (request, entries) = full_chain();
        let other = create_request(
            &p.alice.signer,
            "Alice",
            "قرارداد دیگر",
            DOC,
            &[p.alice.public.clone(), p.bob.public.clone(), p.carol.public.clone()],
        )
        .expect("second request");
        assert_eq!(
            verify_chain(
                other.as_bytes(),
                &p.alice.public,
                DOC,
                &refs(&entries[..1]),
                &all_ids(),
            ),
            Err(ChainError::RequestMismatch)
        );
        assert!(verify_chain(
            request.as_bytes(),
            &p.alice.public,
            DOC,
            &refs(&entries),
            &all_ids(),
        )
        .is_ok());
    }

    #[test]
    fn unauthorised_signer_is_refused() {
        let p = people();
        let (request, _) = full_chain();
        assert_eq!(
            sign_next(
                request.as_bytes(),
                &p.alice.public,
                DOC,
                &[],
                &all_ids(),
                &p.dave.signer,
            ),
            Err(ChainError::UnauthorizedSigner)
        );
    }

    #[test]
    fn duplicate_signature_by_same_person_is_refused() {
        let p = people();
        let (request, entries) = full_chain();
        assert_eq!(
            sign_next(
                request.as_bytes(),
                &p.alice.public,
                DOC,
                &refs(&entries[..1]),
                &all_ids(),
                &p.alice.signer,
            ),
            Err(ChainError::NotYourTurn)
        );
    }

    #[test]
    fn out_of_turn_signature_is_refused() {
        let p = people();
        let (request, _) = full_chain();
        assert_eq!(
            sign_next(
                request.as_bytes(),
                &p.alice.public,
                DOC,
                &[],
                &all_ids(),
                &p.bob.signer,
            ),
            Err(ChainError::NotYourTurn)
        );
    }

    #[test]
    fn impostor_with_same_display_name_is_refused() {
        let p = people();
        let (request, _) = full_chain();
        let impostor = person("impostor", "Alice");
        assert_eq!(
            sign_next(
                request.as_bytes(),
                &p.alice.public,
                DOC,
                &[],
                &all_ids(),
                &impostor.signer,
            ),
            Err(ChainError::UnauthorizedSigner)
        );
    }

    #[test]
    fn wrong_author_identity_is_refused() {
        let p = people();
        let (request, _) = full_chain();
        assert_eq!(
            verify_chain(request.as_bytes(), &p.bob.public, DOC, &[], &all_ids()),
            Err(ChainError::AuthorMismatch)
        );
    }

    #[test]
    fn missing_signer_identity_is_refused() {
        let p = people();
        let (request, entries) = full_chain();
        let without_bob = [p.alice.public.clone(), p.carol.public.clone()];
        assert_eq!(
            verify_chain(
                request.as_bytes(),
                &p.alice.public,
                DOC,
                &refs(&entries[..2]),
                &without_bob,
            ),
            Err(ChainError::IdentityNotProvided)
        );
    }

    #[test]
    fn too_many_entries_are_refused() {
        let (request, entries) = full_chain();
        let mut chain = refs(&entries);
        chain.push(entries[2].as_bytes());
        assert_eq!(
            verify_chain(
                request.as_bytes(),
                &people().alice.public,
                DOC,
                &chain,
                &all_ids(),
            ),
            Err(ChainError::TooManySignatures)
        );
    }

    #[test]
    fn duplicate_signers_in_request_are_refused() {
        let p = people();
        assert_eq!(
            create_request(
                &p.alice.signer,
                "Alice",
                "t",
                DOC,
                &[p.bob.public.clone(), p.bob.public.clone()],
            ),
            Err(ChainError::DuplicateSigner)
        );
    }

    #[test]
    fn hostile_inputs_are_refused() {
        let p = people();
        assert_eq!(
            verify_chain(b"\xff", &p.alice.public, DOC, &[], &all_ids()),
            Err(ChainError::Malformed)
        );
        let huge = vec![b' '; MAX_CHAIN_FILE_BYTES + 1];
        assert_eq!(
            verify_chain(&huge, &p.alice.public, DOC, &[], &all_ids()),
            Err(ChainError::TooLarge)
        );
    }
}
