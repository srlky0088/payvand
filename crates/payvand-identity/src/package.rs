//! Package `.pvpack` (ADR-0003, decision 6): one canonical JSON file that
//! carries the document bytes, the signing request, the signature entries,
//! and the public identities needed to verify them.
//!
//! The package is a transport container, not an authority. `decode_and_verify`
//! re-runs the full chain check (`signing_chain::verify_chain`) from the
//! parts; it never trusts stored status values or file names. The container
//! itself must be canonical: any byte that differs from the canonical rebuild
//! is refused.
//!
//! Layout (sorted keys, one line):
//! `{"document_hex":"..","entries":[..],"format":"pvpack","identities":[..],`
//! `"request":"..","version":1}`
//!
//! It is Payvand's own container. It is not a PDF and must not be presented
//! as a PAdES signature.

use crate::public_identity::{PublicIdentity, PvidError, json_string, parse_and_verify};
use crate::signing_chain::{ChainError, ChainReport, MAX_SIGNERS, verify_chain};
use payvand_crypto::{hex_decode, hex_lower};
use serde_json::{Map, Value};

/// Format identifier stored in every package.
pub const PACKAGE_FORMAT: &str = "pvpack";
/// Format version. Other versions are refused.
pub const PACKAGE_VERSION: u64 = 1;
/// Largest package accepted (hostile-input bound, includes the document).
pub const MAX_PACKAGE_BYTES: usize = 64 * 1024 * 1024;

/// Unverified package contents, as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub document: Vec<u8>,
    /// Canonical signing request text.
    pub request: String,
    /// Canonical signature entry texts, in order.
    pub entries: Vec<String>,
    /// Canonical `.pvid` texts of the parties.
    pub identities: Vec<String>,
}

/// A package whose chain has been verified from scratch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedPackage {
    pub document: Vec<u8>,
    pub report: ChainReport,
    pub identities: Vec<PublicIdentity>,
    /// The verified container contents (request, entries, identity texts),
    /// needed by the next signer to continue the chain.
    pub package: Package,
}

impl VerifiedPackage {
    /// True only when every signer position has a verified entry.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.report.complete
    }
}

/// Refusal reasons. Messages never include file content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageError {
    TooLarge,
    Malformed,
    UnsupportedVersion,
    NotCanonical,
    TooManyParts,
    DuplicateIdentity,
    ExtraIdentity,
    IdentityRejected(PvidError),
    Chain(ChainError),
}

fn check_counts(entries: usize, identities: usize) -> Result<(), PackageError> {
    if entries > MAX_SIGNERS || identities > MAX_SIGNERS + 1 {
        return Err(PackageError::TooManyParts);
    }
    Ok(())
}

fn encode_text(package: &Package) -> String {
    let entries = package
        .entries
        .iter()
        .map(|entry| json_string(entry))
        .collect::<Vec<_>>()
        .join(",");
    let identities = package
        .identities
        .iter()
        .map(|identity| json_string(identity))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"document_hex\":\"{}\",\"entries\":[{entries}],\"format\":\"{PACKAGE_FORMAT}\",\"identities\":[{identities}],\"request\":{},\"version\":{PACKAGE_VERSION}}}",
        hex_lower(&package.document),
        json_string(&package.request)
    )
}

/// Encode a package to canonical bytes.
///
/// # Errors
/// [`PackageError::TooManyParts`] or [`PackageError::TooLarge`].
pub fn encode(package: &Package) -> Result<Vec<u8>, PackageError> {
    check_counts(package.entries.len(), package.identities.len())?;
    let text = encode_text(package);
    if text.len() > MAX_PACKAGE_BYTES {
        return Err(PackageError::TooLarge);
    }
    Ok(text.into_bytes())
}

fn string_array(value: Option<&Value>) -> Result<Vec<String>, PackageError> {
    let items = value
        .and_then(Value::as_array)
        .ok_or(PackageError::Malformed)?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or(PackageError::Malformed)
        })
        .collect()
}

/// Decode a package, verify every identity and the whole chain, and check
/// that the package carries no unrelated identity.
///
/// Partial packages are accepted and reported as incomplete, because they
/// travel between signers. The final export must check `is_complete()`.
///
/// # Errors
/// A [`PackageError`] for the first failed check.
pub fn decode_and_verify(
    bytes: &[u8],
    author: &PublicIdentity,
) -> Result<VerifiedPackage, PackageError> {
    if bytes.len() > MAX_PACKAGE_BYTES {
        return Err(PackageError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| PackageError::Malformed)?;
    let value: Value = serde_json::from_str(text).map_err(|_| PackageError::Malformed)?;
    let Value::Object(map) = value else {
        return Err(PackageError::Malformed);
    };
    decode_object(text, map, author)
}

fn decode_object(
    text: &str,
    map: Map<String, Value>,
    author: &PublicIdentity,
) -> Result<VerifiedPackage, PackageError> {
    if map.len() != 6 {
        return Err(PackageError::Malformed);
    }
    if map.get("format").and_then(Value::as_str) != Some(PACKAGE_FORMAT) {
        return Err(PackageError::Malformed);
    }
    if map.get("version").and_then(Value::as_u64) != Some(PACKAGE_VERSION) {
        return Err(PackageError::UnsupportedVersion);
    }
    let document = map
        .get("document_hex")
        .and_then(Value::as_str)
        .and_then(hex_decode)
        .ok_or(PackageError::Malformed)?;
    let request = map
        .get("request")
        .and_then(Value::as_str)
        .ok_or(PackageError::Malformed)?
        .to_owned();
    let entries = string_array(map.get("entries"))?;
    let identity_texts = string_array(map.get("identities"))?;
    check_counts(entries.len(), identity_texts.len())?;

    let mut identities = Vec::with_capacity(identity_texts.len());
    for identity_text in &identity_texts {
        let identity = parse_and_verify(identity_text.as_bytes())
            .map_err(PackageError::IdentityRejected)?;
        if identities
            .iter()
            .any(|other: &PublicIdentity| other.fingerprint == identity.fingerprint)
        {
            return Err(PackageError::DuplicateIdentity);
        }
        identities.push(identity);
    }

    let package = Package {
        document: document.clone(),
        request: request.clone(),
        entries: entries.clone(),
        identities: identity_texts,
    };
    if encode_text(&package) != text {
        return Err(PackageError::NotCanonical);
    }

    let entry_refs: Vec<&[u8]> = entries.iter().map(String::as_bytes).collect();
    let report = verify_chain(
        request.as_bytes(),
        author,
        &document,
        &entry_refs,
        &identities,
    )
    .map_err(PackageError::Chain)?;

    for identity in &identities {
        let listed = identity.fingerprint == author.fingerprint
            || report
                .signers
                .iter()
                .any(|signer| signer.fingerprint == identity.fingerprint);
        if !listed {
            return Err(PackageError::ExtraIdentity);
        }
    }

    Ok(VerifiedPackage {
        document: package.document.clone(),
        report,
        identities,
        package,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::{Pkcs12Signer, create_identity};
    use crate::public_identity::export;
    use crate::signing_chain::{create_request, sign_next};
    use payvand_crypto::SecretPassword;
    use std::sync::OnceLock;

    const DOC: &[u8] = b"%PDF-1.7\npackage test document\n%%EOF";

    struct Person {
        signer: Pkcs12Signer,
        public: PublicIdentity,
        pvid: String,
    }

    fn person(id: &str, name: &str) -> Person {
        let password = SecretPassword::from_text("correct horse battery staple");
        let created = create_identity(id, name, &password, 1_767_225_600).expect("identity");
        let pvid = export(&created.signer, name).expect("export");
        let public = parse_and_verify(pvid.as_bytes()).expect("verify");
        Person {
            signer: created.signer,
            public,
            pvid,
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

    struct Chain {
        request: String,
        entries: Vec<String>,
        pvids: Vec<String>,
    }

    fn chain() -> Chain {
        let p = people();
        let publics = [p.alice.public.clone(), p.bob.public.clone(), p.carol.public.clone()];
        let request = create_request(&p.alice.signer, "Alice", "پکیج آزمون", DOC, &publics)
            .expect("request");
        let e1 = sign_next(request.as_bytes(), &p.alice.public, DOC, &[], &publics, &p.alice.signer)
            .expect("alice");
        let e2 = sign_next(
            request.as_bytes(),
            &p.alice.public,
            DOC,
            &[e1.as_bytes()],
            &publics,
            &p.bob.signer,
        )
        .expect("bob");
        let e3 = sign_next(
            request.as_bytes(),
            &p.alice.public,
            DOC,
            &[e1.as_bytes(), e2.as_bytes()],
            &publics,
            &p.carol.signer,
        )
        .expect("carol");
        Chain {
            request,
            entries: vec![e1, e2, e3],
            pvids: vec![p.alice.pvid.clone(), p.bob.pvid.clone(), p.carol.pvid.clone()],
        }
    }

    fn package_of(chain: &Chain, entries: usize) -> Package {
        Package {
            document: DOC.to_vec(),
            request: chain.request.clone(),
            entries: chain.entries[..entries].to_vec(),
            identities: chain.pvids.clone(),
        }
    }

    #[test]
    fn complete_package_round_trips_and_verifies() {
        let c = chain();
        let bytes = encode(&package_of(&c, 3)).expect("encode");
        let verified = decode_and_verify(&bytes, &people().alice.public).expect("decode");
        assert!(verified.is_complete());
        assert_eq!(verified.document, DOC);
        assert_eq!(verified.identities.len(), 3);
    }

    #[test]
    fn partial_package_is_accepted_but_incomplete() {
        let c = chain();
        let bytes = encode(&package_of(&c, 1)).expect("encode");
        let verified = decode_and_verify(&bytes, &people().alice.public).expect("decode");
        assert!(!verified.is_complete());
    }

    #[test]
    fn changed_document_inside_package_is_refused() {
        let c = chain();
        let mut package = package_of(&c, 3);
        package.document[12] ^= 0x01;
        let bytes = encode(&package).expect("encode");
        assert_eq!(
            decode_and_verify(&bytes, &people().alice.public),
            Err(PackageError::Chain(ChainError::DocumentChanged))
        );
    }

    #[test]
    fn non_canonical_container_is_refused() {
        let c = chain();
        let text = String::from_utf8(encode(&package_of(&c, 3)).expect("encode")).expect("utf8");
        let idx = text.rfind("\"version\":1}").expect("version member");
        let padded = format!("{} {}", &text[..idx + 11], &text[idx + 11..]);
        assert_eq!(
            decode_and_verify(padded.as_bytes(), &people().alice.public),
            Err(PackageError::NotCanonical)
        );
    }

    #[test]
    fn duplicate_member_is_refused() {
        let c = chain();
        let text = String::from_utf8(encode(&package_of(&c, 3)).expect("encode")).expect("utf8");
        let doubled = text.replacen(
            "\"format\":\"pvpack\"",
            "\"format\":\"pvpack\",\"format\":\"pvpack\"",
            1,
        );
        assert!(decode_and_verify(doubled.as_bytes(), &people().alice.public).is_err());
    }

    #[test]
    fn unrelated_identity_in_package_is_refused() {
        let c = chain();
        let mut package = package_of(&c, 3);
        package.identities.push(people().dave.pvid.clone());
        let bytes = encode(&package).expect("encode");
        assert_eq!(
            decode_and_verify(&bytes, &people().alice.public),
            Err(PackageError::ExtraIdentity)
        );
    }

    #[test]
    fn wrong_author_is_refused() {
        let c = chain();
        let bytes = encode(&package_of(&c, 3)).expect("encode");
        assert_eq!(
            decode_and_verify(&bytes, &people().bob.public),
            Err(PackageError::Chain(ChainError::AuthorMismatch))
        );
    }

    #[test]
    fn reordered_entries_are_refused() {
        let c = chain();
        let mut package = package_of(&c, 3);
        package.entries.swap(0, 1);
        let bytes = encode(&package).expect("encode");
        assert_eq!(
            decode_and_verify(&bytes, &people().alice.public),
            Err(PackageError::Chain(ChainError::OutOfOrder))
        );
    }

    #[test]
    fn missing_signer_identity_is_refused() {
        let c = chain();
        let mut package = package_of(&c, 2);
        package.identities.remove(1);
        let bytes = encode(&package).expect("encode");
        assert_eq!(
            decode_and_verify(&bytes, &people().alice.public),
            Err(PackageError::Chain(ChainError::IdentityNotProvided))
        );
    }

    #[test]
    fn duplicate_identity_is_refused() {
        let c = chain();
        let mut package = package_of(&c, 3);
        package.identities.push(c.pvids[1].clone());
        let bytes = encode(&package).expect("encode");
        assert_eq!(
            decode_and_verify(&bytes, &people().alice.public),
            Err(PackageError::DuplicateIdentity)
        );
    }

    #[test]
    fn hostile_containers_are_refused() {
        let alice = &people().alice.public;
        assert_eq!(
            decode_and_verify(b"not json", alice),
            Err(PackageError::Malformed)
        );
        let huge = vec![b' '; MAX_PACKAGE_BYTES + 1];
        assert_eq!(decode_and_verify(&huge, alice), Err(PackageError::TooLarge));
        assert_eq!(
            decode_and_verify(b"{\"format\":\"pvpack\",\"version\":2}", alice),
            Err(PackageError::Malformed)
        );
    }

    #[test]
    fn container_never_contains_private_key_material() {
        let c = chain();
        let text = String::from_utf8(encode(&package_of(&c, 3)).expect("encode")).expect("utf8");
        assert!(!text.contains("PRIVATE"));
        assert!(!text.contains("password"));
    }
}
