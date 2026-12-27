//! Phase 0 gate: real `PAdES` round-trip through the `pdf_signer` adapter.
//!
//! * single signer appends an incremental signature;
//! * a second signer appends without invalidating the first;
//! * a wrong expected hash refuses before signing;
//! * tampering with signed content fails verification.
//!
//! Runs only with `--features pdf-signer` (crates.io is unreachable in
//! some sandboxes; CI provides the crates). When the environment
//! variable `PAYVAND_PHASE0_ARTIFACTS` names a directory, the signed
//! PDFs and signer certificates are copied there for the independent
//! Poppler `pdfsig` cross-check in CI.

#![cfg(feature = "pdf-signer")]
#![allow(unused_crate_dependencies)]

use payvand_application::{DocumentSigner as _, PdfSignatureEngine, SignPdfRequest, SigningError};
use payvand_crypto::{SecretPassword, hex_decode, hex_lower, sha256_digest};
use payvand_domain::{
    CmsStatus, IntegrityStatus, OverallStatus, RevisionStatus, SignerVerification,
};
use payvand_identity::adapter::{self, Pkcs12Signer};
use payvand_pdf::adapter::PdfSignerEngine;
use std::path::{Path, PathBuf};

/// Build a minimal but valid one-page PDF with correct xref offsets.
fn minimal_pdf() -> Vec<u8> {
    let objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
         /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_owned(),
        {
            let stream = "BT /F1 24 Tf 72 720 Td (Payvand phase zero) Tj ET";
            format!(
                "<< /Length {} >>\nstream\n{stream}\nendstream",
                stream.len()
            )
        },
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let xref_pos = out.len();
    let count = objects.len() + 1;
    out.extend_from_slice(format!("xref\n0 {count}\n").as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n")
            .as_bytes(),
    );
    out
}

fn test_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("payvand-pdf-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create test dir");
    dir
}

fn make_signer(id: &str, common_name: &str) -> Pkcs12Signer {
    let password = SecretPassword::from_text("phase0-test-passphrase");
    adapter::create_identity(id, common_name, &password, 1_700_000_000)
        .expect("create test identity")
        .signer
}

fn export_artifacts(signed1: &Path, cert1: &[u8], signed2: &Path, cert2: &[u8]) {
    if let Ok(dir) = std::env::var("PAYVAND_PHASE0_ARTIFACTS") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("create artifacts dir");
        // Loud on purpose: a silent copy failure here once left the
        // CI pdfsig cross-check with nothing to inspect.
        std::fs::copy(signed1, dir.join("signed1.pdf")).expect("export signed1.pdf");
        std::fs::copy(signed2, dir.join("signed2.pdf")).expect("export signed2.pdf");
        std::fs::write(dir.join("signer1.der"), cert1).expect("export signer1.der");
        std::fs::write(dir.join("signer2.der"), cert2).expect("export signer2.der");
    }
}

/// The report must embed the signer's real public certificate, and
/// its SHA-256 must be the reported fingerprint.
fn assert_embedded_certificate(signer: &SignerVerification, expected_der: &[u8]) {
    assert!(
        !signer.certificate_der_hex.is_empty(),
        "signer certificate must be embedded"
    );
    let cert_der = hex_decode(&signer.certificate_der_hex).expect("certificate hex must decode");
    assert_eq!(
        hex_lower(&sha256_digest(&cert_der)),
        signer.fingerprint_sha256_hex,
        "fingerprint must be the SHA-256 of the embedded certificate"
    );
    assert_eq!(
        cert_der,
        expected_der,
        "embedded certificate must be the signer's public certificate"
    );
}

/// Flipping one byte of signed page content must fail verification
/// overall, and specifically in the integrity dimension (the
/// independent `messageDigest` cross-check).
fn assert_tamper_fails(engine: &PdfSignerEngine, signed_path: &Path, dir: &Path) {
    let mut tampered = std::fs::read(signed_path).expect("read signed2");
    let needle = b"(Payvand phase zero)";
    let pos = tampered
        .windows(needle.len())
        .position(|w| w == needle)
        .expect("page content present");
    tampered[pos + 1] = b'X';
    let tampered_path = dir.join("tampered.pdf");
    std::fs::write(&tampered_path, &tampered).expect("write tampered");
    let tampered_report = engine.verify_pdf(&tampered_path).expect("verify tampered");
    assert_eq!(
        tampered_report.overall_status(),
        OverallStatus::Failed,
        "tampered content must fail verification"
    );
    assert_eq!(
        tampered_report.signers[0].integrity,
        IntegrityStatus::Invalid,
        "tampered bytes must fail the integrity dimension"
    );
}

#[test]
fn pades_single_and_second_signer_round_trip() {
    let dir = test_dir("roundtrip");
    let unsigned_path = dir.join("unsigned.pdf");
    std::fs::write(&unsigned_path, minimal_pdf()).expect("write unsigned pdf");
    let unsigned_hash = hex_lower(&sha256_digest(&minimal_pdf()));

    let engine = PdfSignerEngine::default();
    let signer1 = make_signer("signer-1", "Payvand Signer One");
    let signer2 = make_signer("signer-2", "Payvand Signer Two");

    // --- first signature -------------------------------------------------
    let signed1_path = dir.join("signed1.pdf");
    let first = engine
        .sign_pdf(
            &SignPdfRequest {
                input_path: unsigned_path.clone(),
                output_path: signed1_path.clone(),
                expected_pdf_sha256_hex: unsigned_hash.clone(),
                signer_identity_id: "signer-1".to_owned(),
                visible_appearance_text: None,
                signer_name: None,
                sign_location: None,
                visible_appearance: false,
                timestamp_url: None,
            },
            &signer1,
        )
        .expect("first signing must succeed");
    assert!(signed1_path.exists());
    assert_eq!(first.report_after_signing.signers.len(), 1);
    assert_eq!(
        first.report_after_signing.signers[0].cms,
        CmsStatus::Valid,
        "first signature must be cryptographically valid"
    );
    // Chain/revocation cannot be established in Phase 0 (self-signed,
    // no CRL/OCSP): overall must be Incomplete, never a false Verified.
    assert_eq!(
        first.report_after_signing.overall_status(),
        OverallStatus::Incomplete
    );

    let verified1 = engine.verify_pdf(&signed1_path).expect("verify signed1");
    assert_eq!(verified1.signers.len(), 1);
    assert_eq!(verified1.signers[0].integrity, IntegrityStatus::Valid);
    // The embedded signer certificate is the signer's real public
    // certificate: its SHA-256 is the reported fingerprint.
    assert_embedded_certificate(
        &verified1.signers[0],
        &signer1.certificate_der().expect("signer1 certificate"),
    );

    // --- second signer (incremental append) ------------------------------
    let signed2_path = dir.join("signed2.pdf");
    let second = engine
        .sign_pdf(
            &SignPdfRequest {
                input_path: signed1_path.clone(),
                output_path: signed2_path.clone(),
                expected_pdf_sha256_hex: first.output_sha256_hex.clone(),
                signer_identity_id: "signer-2".to_owned(),
                visible_appearance_text: Some("Second signer".to_owned()),
                signer_name: Some("Signer Two".to_owned()),
                sign_location: None,
                visible_appearance: true,
                timestamp_url: None,
            },
            &signer2,
        )
        .expect("second signing must succeed");
    assert_eq!(second.report_after_signing.signers.len(), 2);
    assert!(
        second
            .report_after_signing
            .signers
            .iter()
            .all(|s| s.cms == CmsStatus::Valid),
        "both signatures must stay valid after the incremental append"
    );
    assert_eq!(
        second.report_after_signing.signers[0].revisions,
        RevisionStatus::LaterRevisionsPermitted
    );

    let verified2 = engine.verify_pdf(&signed2_path).expect("verify signed2");
    assert_eq!(verified2.signers.len(), 2);
    assert!(verified2.signers.iter().all(|s| s.cms == CmsStatus::Valid));

    // --- tamper detection -------------------------------------------------
    assert_tamper_fails(&engine, &signed2_path, &dir);

    export_artifacts(
        &signed1_path,
        &signer1.certificate_der().expect("cert1"),
        &signed2_path,
        &signer2.certificate_der().expect("cert2"),
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wrong_expected_hash_refuses_signing() {
    let dir = test_dir("hashgate");
    let unsigned_path = dir.join("unsigned.pdf");
    std::fs::write(&unsigned_path, minimal_pdf()).expect("write unsigned pdf");

    let engine = PdfSignerEngine::default();
    let signer = make_signer("signer-h", "Payvand Signer Hash");
    let out_path = dir.join("should-not-exist.pdf");
    let result = engine.sign_pdf(
        &SignPdfRequest {
            input_path: unsigned_path,
            output_path: out_path.clone(),
            expected_pdf_sha256_hex: "00".repeat(32),
            signer_identity_id: "signer-h".to_owned(),
            visible_appearance_text: None,
            signer_name: None,
            sign_location: None,
            visible_appearance: false,
            timestamp_url: None,
        },
        &signer,
    );
    assert!(
        matches!(result, Err(SigningError::Rejected(_))),
        "hash mismatch must be refused, got: {result:?}"
    );
    assert!(!out_path.exists(), "no output may be produced on refusal");

    let _ = std::fs::remove_dir_all(&dir);
}
