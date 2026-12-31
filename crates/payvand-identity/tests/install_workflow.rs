//! End-to-end sequential signing across independent installations
//! (ADR-0003, phase 5 and the test list of phase 10).
//!
//! Each person has its own directory and keystore file. Only files move
//! between directories, as they would over USB or a messenger: a `.pvid`,
//! a `.pvrq` request, and `.pvpack` packages. Nothing is shared in memory
//! except the fixtures that create the installations.

#![cfg(feature = "rustcrypto")]
#![allow(unused_crate_dependencies)]

use payvand_application::DocumentSigner as _;
use payvand_crypto::SecretPassword;
use payvand_identity::adapter::{Pkcs12Signer, create_identity, import_pkcs12};
use payvand_identity::package::{Package, PackageError, decode_and_verify, encode};
use payvand_identity::public_identity::{PublicIdentity, export, parse_and_verify};
use payvand_identity::signing_chain::{ChainError, create_request, sign_next};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const DOC: &[u8] = b"%PDF-1.7\nsequential agreement for three signers\n%%EOF\n";
const TS: i64 = 1_767_225_600;

/// One independent installation: its own directory, keystore, and identity.
struct Install {
    dir: PathBuf,
    signer: Pkcs12Signer,
    public: PublicIdentity,
    pvid: String,
    password: String,
}

fn install(id: &str, name: &str) -> Install {
    let dir = std::env::temp_dir().join(format!("payvand-e2e-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("install dir");
    let password = format!("{id}-long-passphrase-2026");
    let created = create_identity(id, name, &SecretPassword::from_text(&password), TS)
        .expect("create identity");
    std::fs::write(
        dir.join("identity.p12"),
        created.signer.keystore_p12().expect("keystore bytes"),
    )
    .expect("write keystore");
    // Restart: the installation reloads its identity from disk, not memory.
    let bytes = std::fs::read(dir.join("identity.p12")).expect("read keystore");
    let restored = import_pkcs12(id, &bytes, &SecretPassword::from_text(&password), TS)
        .expect("restore identity");
    let pvid = export(&restored.signer, name).expect("export public identity");
    std::fs::write(dir.join("my-identity.pvid"), &pvid).expect("write pvid");
    let public = parse_and_verify(pvid.as_bytes()).expect("verify own pvid");
    Install {
        dir,
        signer: restored.signer,
        public,
        pvid,
        password,
    }
}

struct World {
    alice: Install,
    bob: Install,
    carol: Install,
    dave: Install,
    /// Different key, same display name as Bob.
    impostor: Install,
}

fn world() -> &'static World {
    static WORLD: OnceLock<World> = OnceLock::new();
    WORLD.get_or_init(|| World {
        alice: install("alice", "Alice"),
        bob: install("bob", "Bob"),
        carol: install("carol", "Carol"),
        dave: install("dave", "Dave"),
        impostor: install("impostor", "Bob"),
    })
}

/// A file arrives in the receiver's directory and is read back from there.
fn receive(dir: &Path, name: &str, bytes: &[u8]) -> Vec<u8> {
    std::fs::write(dir.join(name), bytes).expect("receive file");
    std::fs::read(dir.join(name)).expect("read received file")
}

fn package(request: &str, entries: &[String], parties: &[&Install]) -> Vec<u8> {
    encode(&Package {
        document: DOC.to_vec(),
        request: request.to_owned(),
        entries: entries.to_vec(),
        identities: parties.iter().map(|party| party.pvid.clone()).collect(),
    })
    .expect("encode package")
}

fn refs(values: &[String]) -> Vec<&[u8]> {
    values.iter().map(String::as_bytes).collect()
}

fn publics(parties: &[&Install]) -> Vec<PublicIdentity> {
    parties.iter().map(|party| party.public.clone()).collect()
}

/// Request and the three entries of a complete Alice-Bob-Carol chain.
fn complete_chain() -> (String, Vec<String>) {
    let w = world();
    let parties = [&w.alice, &w.bob, &w.carol];
    let request = create_request(&w.alice.signer, "Alice", "قرارداد همکاری", DOC, &publics(&parties))
        .expect("request");
    let ids = publics(&parties);
    let e1 = sign_next(request.as_bytes(), &w.alice.public, DOC, &[], &ids, &w.alice.signer)
        .expect("alice signs");
    let e2 = sign_next(
        request.as_bytes(),
        &w.alice.public,
        DOC,
        &[e1.as_bytes()],
        &ids,
        &w.bob.signer,
    )
    .expect("bob signs");
    let e3 = sign_next(
        request.as_bytes(),
        &w.alice.public,
        DOC,
        &[e1.as_bytes(), e2.as_bytes()],
        &ids,
        &w.carol.signer,
    )
    .expect("carol signs");
    (request, vec![e1, e2, e3])
}

#[test]
fn three_installations_sign_in_order_and_author_completes() {
    let w = world();
    let parties = [&w.alice, &w.bob, &w.carol];

    // The author gathers the others' .pvid files as files.
    let received: Vec<PublicIdentity> = parties
        .iter()
        .map(|party| {
            let bytes = receive(&w.alice.dir, &format!("{}.pvid", party.public.identity_id), &std::fs::read(party.dir.join("my-identity.pvid")).expect("pvid"));
            parse_and_verify(&bytes).expect("received pvid verifies")
        })
        .collect();
    let request = create_request(&w.alice.signer, "Alice", "قرارداد همکاری", DOC, &received)
        .expect("request");
    let request = String::from_utf8(receive(&w.alice.dir, "agreement.pvrq", request.as_bytes()))
        .expect("utf8 request");

    // Alice signs first (she is author and first signer).
    let e1 = sign_next(request.as_bytes(), &w.alice.public, DOC, &[], &received, &w.alice.signer)
        .expect("alice signs");
    let first = package(&request, &[e1.clone()], &parties);

    // Bob receives, verifies, and signs.
    let got = receive(&w.bob.dir, "agreement.pvpack", &first);
    let at_bob = decode_and_verify(&got, &w.alice.public).expect("bob verifies package");
    assert!(!at_bob.is_complete());
    let e2 = sign_next(
        at_bob.package.request.as_bytes(),
        &w.alice.public,
        &at_bob.package.document,
        &refs(&at_bob.package.entries),
        &at_bob.identities,
        &w.bob.signer,
    )
    .expect("bob signs");
    let second = package(&at_bob.package.request, &[e1.clone(), e2.clone()], &parties);

    // Carol receives, verifies, and signs.
    let got = receive(&w.carol.dir, "agreement.pvpack", &second);
    let at_carol = decode_and_verify(&got, &w.alice.public).expect("carol verifies package");
    let e3 = sign_next(
        at_carol.package.request.as_bytes(),
        &w.alice.public,
        &at_carol.package.document,
        &refs(&at_carol.package.entries),
        &at_carol.identities,
        &w.carol.signer,
    )
    .expect("carol signs");
    let final_package = package(&at_carol.package.request, &[e1, e2, e3], &parties);

    // The author verifies from scratch and completes.
    let got = receive(&w.alice.dir, "final.pvpack", &final_package);
    let done = decode_and_verify(&got, &w.alice.public).expect("author verifies final");
    assert!(done.is_complete());
    assert_eq!(done.document, DOC);
    assert!(done.report.signers.iter().all(|signer| signer.signed));
}

#[test]
fn changed_document_in_transit_is_refused() {
    let w = world();
    let (request, entries) = complete_chain();
    let mut changed = DOC.to_vec();
    changed[20] ^= 0x01;
    let bytes = encode(&Package {
        document: changed,
        request,
        entries: entries[..1].to_vec(),
        identities: [&w.alice, &w.bob, &w.carol].iter().map(|p| p.pvid.clone()).collect(),
    })
    .expect("encode");
    assert_eq!(
        decode_and_verify(&bytes, &w.alice.public),
        Err(PackageError::Chain(ChainError::DocumentChanged))
    );
}

#[test]
fn carol_refuses_when_bob_has_not_signed() {
    let w = world();
    let (request, entries) = complete_chain();
    assert_eq!(
        sign_next(
            request.as_bytes(),
            &w.alice.public,
            DOC,
            &refs(&entries[..1]),
            &publics(&[&w.alice, &w.bob, &w.carol]),
            &w.carol.signer,
        ),
        Err(ChainError::NotYourTurn)
    );
}

#[test]
fn bob_cannot_sign_twice() {
    let w = world();
    let (request, entries) = complete_chain();
    assert_eq!(
        sign_next(
            request.as_bytes(),
            &w.alice.public,
            DOC,
            &refs(&entries[..2]),
            &publics(&[&w.alice, &w.bob, &w.carol]),
            &w.bob.signer,
        ),
        Err(ChainError::NotYourTurn)
    );
}

#[test]
fn unlisted_person_cannot_sign() {
    let w = world();
    let (request, entries) = complete_chain();
    assert_eq!(
        sign_next(
            request.as_bytes(),
            &w.alice.public,
            DOC,
            &refs(&entries[..1]),
            &publics(&[&w.alice, &w.bob, &w.carol]),
            &w.dave.signer,
        ),
        Err(ChainError::UnauthorizedSigner)
    );
}

#[test]
fn same_display_name_with_other_key_cannot_sign() {
    let w = world();
    let (request, entries) = complete_chain();
    assert_eq!(
        sign_next(
            request.as_bytes(),
            &w.alice.public,
            DOC,
            &refs(&entries[..1]),
            &publics(&[&w.alice, &w.bob, &w.carol]),
            &w.impostor.signer,
        ),
        Err(ChainError::UnauthorizedSigner)
    );
}

#[test]
fn entries_from_another_request_are_refused() {
    let w = world();
    let (request, entries) = complete_chain();
    let other = create_request(
        &w.alice.signer,
        "Alice",
        "قرارداد دیگر",
        DOC,
        &publics(&[&w.alice, &w.bob, &w.carol]),
    )
    .expect("second request");
    let replay = package(&other, &entries[..1], &[&w.alice, &w.bob, &w.carol]);
    assert_eq!(
        decode_and_verify(&replay, &w.alice.public),
        Err(PackageError::Chain(ChainError::RequestMismatch))
    );
    let _ = request;
}

#[test]
fn partial_package_cannot_be_treated_as_final() {
    let w = world();
    let (request, entries) = complete_chain();
    let partial = package(&request, &entries[..1], &[&w.alice, &w.bob, &w.carol]);
    let verified = decode_and_verify(&partial, &w.alice.public).expect("partial verifies");
    assert!(!verified.is_complete());
}

#[test]
fn unrelated_identity_in_package_is_refused() {
    let w = world();
    let (request, entries) = complete_chain();
    let bytes = package(&request, &entries, &[&w.alice, &w.bob, &w.carol, &w.dave]);
    assert_eq!(
        decode_and_verify(&bytes, &w.alice.public),
        Err(PackageError::ExtraIdentity)
    );
}

#[test]
fn keystore_is_bound_to_its_own_passphrase() {
    let w = world();
    let stolen = std::fs::read(w.alice.dir.join("identity.p12")).expect("keystore");
    assert!(import_pkcs12("alice", &stolen, &SecretPassword::from_text(&w.bob.password), TS).is_err());
}

#[test]
fn shared_files_never_contain_private_key_material() {
    let w = world();
    let (request, entries) = complete_chain();
    let bytes = package(&request, &entries, &[&w.alice, &w.bob, &w.carol]);
    let text = String::from_utf8(bytes).expect("utf8 package");
    for shared in [text.as_str(), request.as_str(), w.alice.pvid.as_str(), w.bob.pvid.as_str()] {
        assert!(!shared.contains("PRIVATE"));
        assert!(!shared.contains("password"));
        assert!(!shared.contains(&w.alice.password));
    }
}
