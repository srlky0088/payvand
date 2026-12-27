//! End-to-end CLI test: create, list, and show a Persian document.

use std::path::PathBuf;
use std::process::Command;

fn run_cli(args: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_payvand-cli"))
        .args(args)
        .output()
        .expect("failed to run payvand-cli");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    (output.status.success(), format!("{stdout}{stderr}"))
}

#[test]
fn create_list_show_persian_document() {
    let dir = std::env::temp_dir().join(format!("payvand-cli-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("metadata.json");
    let db_str = db.to_str().unwrap().to_owned();

    let (ok, out) = run_cli(&[
        "documents",
        "create",
        "--db",
        &db_str,
        "--id",
        "doc-1",
        "--title",
        "قرارداد نمونه",
        "--kind",
        "agreement",
        "--body",
        "متن قرارداد آزمایشی",
        "--participant",
        "علی رضایی:signer",
    ]);
    assert!(ok, "create failed: {out}");

    let (ok, out) = run_cli(&["documents", "list", "--db", &db_str]);
    assert!(ok, "list failed: {out}");
    assert!(out.contains("قرارداد نمونه"), "list output: {out}");
    assert!(out.contains("doc-1"));

    let (ok, out) = run_cli(&["documents", "show", "--db", &db_str, "--id", "doc-1"]);
    assert!(ok, "show failed: {out}");
    assert!(out.contains("علی رضایی"), "show output: {out}");
    assert!(out.contains("امضاکننده"), "show output: {out}");
    assert!(out.contains("متن قرارداد آزمایشی"));

    let _ = std::fs::remove_dir_all(&dir);
    let _: PathBuf = db;
}

/// Minimal valid one-page PDF (correct xref offsets) for signing tests.
#[cfg(feature = "signing")]
fn minimal_pdf() -> Vec<u8> {
    let objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
         /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_owned(),
        {
            let stream = "BT /F1 24 Tf 72 720 Td (CLI signing test) Tj ET";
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

#[cfg(feature = "signing")]
fn run_cli_with_password(args: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_payvand-cli"))
        .args(args)
        .env("PAYVAND_P12_PASSWORD", "cli-test-passphrase-9")
        .output()
        .expect("failed to run payvand-cli");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    (output.status.success(), format!("{stdout}{stderr}"))
}

#[cfg(feature = "signing")]
#[test]
fn identity_create_sign_verify_round_trip() {
    let dir = std::env::temp_dir().join(format!("payvand-cli-sign-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p12 = dir.join("signer.p12");
    let pdf = dir.join("doc.pdf");
    let signed = dir.join("doc-signed.pdf");
    std::fs::write(&pdf, minimal_pdf()).unwrap();

    let (ok, out) = run_cli_with_password(&[
        "identity",
        "create",
        "--id",
        "cli-1",
        "--name",
        "CLI Signer",
        "--out",
        p12.to_str().unwrap(),
    ]);
    assert!(ok, "identity create failed: {out}");
    assert!(p12.exists(), "p12 file must be written");
    assert!(
        !out.contains("cli-test-passphrase-9"),
        "password leaked: {out}"
    );

    // Signing without --confirm must refuse.
    let (ok, out) = run_cli_with_password(&[
        "sign",
        "--pdf",
        pdf.to_str().unwrap(),
        "--out",
        signed.to_str().unwrap(),
        "--p12",
        p12.to_str().unwrap(),
    ]);
    assert!(!ok, "sign without --confirm must fail: {out}");
    assert!(!signed.exists());

    let (ok, out) = run_cli_with_password(&[
        "sign",
        "--pdf",
        pdf.to_str().unwrap(),
        "--out",
        signed.to_str().unwrap(),
        "--p12",
        p12.to_str().unwrap(),
        "--identity",
        "cli-1",
        "--confirm",
    ]);
    assert!(ok, "sign failed: {out}");
    assert!(signed.exists());

    let (ok, out) = run_cli_with_password(&["verify", "--pdf", signed.to_str().unwrap()]);
    assert!(ok, "verify failed: {out}");
    assert!(out.contains("نتیجه کلی"), "verify output: {out}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn trust_add_list_revoke_round_trip() {
    let dir = std::env::temp_dir().join(format!("payvand-cli-trust-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("metadata.json");
    let db_str = db.to_str().unwrap().to_owned();
    let fingerprint = "ab".repeat(32);

    let (ok, out) = run_cli(&[
        "trust",
        "add",
        "--db",
        &db_str,
        "--fingerprint",
        &fingerprint,
        "--name",
        "علی رضایی",
        "--note",
        "مقایسه حضوری",
    ]);
    assert!(ok, "trust add failed: {out}");

    let (ok, out) = run_cli(&["trust", "list", "--db", &db_str]);
    assert!(ok, "trust list failed: {out}");
    assert!(out.contains(&fingerprint), "list output: {out}");
    assert!(out.contains("علی رضایی"), "list output: {out}");

    let (ok, out) = run_cli(&[
        "trust",
        "revoke",
        "--db",
        &db_str,
        "--fingerprint",
        &fingerprint,
    ]);
    assert!(ok, "trust revoke failed: {out}");

    let (ok, out) = run_cli(&["trust", "list", "--db", &db_str]);
    assert!(ok, "trust list failed: {out}");
    assert!(!out.contains(&fingerprint), "revoked contact listed: {out}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn templates_list_and_create_from_template() {
    let (ok, out) = run_cli(&["templates", "list"]);
    assert!(ok, "templates list failed: {out}");
    assert!(out.contains("agreement-coop"), "templates output: {out}");

    let dir = std::env::temp_dir().join(format!("payvand-cli-template-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("metadata.json");
    let db_str = db.to_str().unwrap().to_owned();

    let (ok, out) = run_cli(&[
        "documents",
        "create",
        "--db",
        &db_str,
        "--id",
        "doc-tpl",
        "--template",
        "minutes",
    ]);
    assert!(ok, "create from template failed: {out}");

    let (ok, out) = run_cli(&["documents", "show", "--db", &db_str, "--id", "doc-tpl"]);
    assert!(ok, "show failed: {out}");
    assert!(out.contains("صورت‌جلسه"), "show output: {out}");
    assert!(out.contains("تصمیم‌های اتخاذشده"), "show output: {out}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "signing")]
#[test]
fn identity_share_import_and_evidence_export() {
    let dir = std::env::temp_dir().join(format!("payvand-cli-phase2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p12 = dir.join("signer.p12");
    let pdf = dir.join("doc.pdf");
    let signed = dir.join("doc-signed.pdf");
    let bundle = dir.join("evidence.zip");
    let db = dir.join("metadata.json");
    let db_str = db.to_str().unwrap().to_owned();
    std::fs::write(&pdf, minimal_pdf()).unwrap();

    let (ok, out) = run_cli_with_password(&[
        "identity",
        "create",
        "--id",
        "cli-2",
        "--name",
        "CLI Signer",
        "--out",
        p12.to_str().unwrap(),
    ]);
    assert!(ok, "identity create failed: {out}");

    // Share payload: fingerprint only, never the password.
    let (ok, out) = run_cli_with_password(&[
        "identity",
        "share",
        "--p12",
        p12.to_str().unwrap(),
        "--identity",
        "cli-2",
    ]);
    assert!(ok, "identity share failed: {out}");
    assert!(out.contains("payvand-identity:v1:"), "share output: {out}");
    assert!(
        !out.contains("cli-test-passphrase-9"),
        "password leaked: {out}"
    );

    let (ok, out) = run_cli_with_password(&[
        "sign",
        "--pdf",
        pdf.to_str().unwrap(),
        "--out",
        signed.to_str().unwrap(),
        "--p12",
        p12.to_str().unwrap(),
        "--identity",
        "cli-2",
        "--confirm",
    ]);
    assert!(ok, "sign failed: {out}");

    // Import the signed PDF into the library, then export evidence.
    let (ok, out) = run_cli_with_password(&[
        "documents",
        "import",
        "--db",
        &db_str,
        "--id",
        "imported-1",
        "--pdf",
        signed.to_str().unwrap(),
    ]);
    assert!(ok, "import failed: {out}");
    assert!(out.contains("partially_signed"), "import output: {out}");

    let (ok, out) = run_cli_with_password(&[
        "evidence",
        "export",
        "--pdf",
        signed.to_str().unwrap(),
        "--out",
        bundle.to_str().unwrap(),
        "--db",
        &db_str,
        "--document",
        "imported-1",
    ]);
    assert!(ok, "evidence export failed: {out}");
    let zip = std::fs::read(&bundle).unwrap();
    assert_eq!(&zip[0..4], b"PK\x03\x04");
    for needle in [
        &b"document.pdf"[..],
        &b"manifest.json"[..],
        &b"report.json"[..],
    ] {
        assert!(
            zip.windows(needle.len()).any(|w| w == needle),
            "evidence zip missing entry"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn documents_revise_and_financial_section() {
    let dir = std::env::temp_dir().join(format!("payvand-cli-revise-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("metadata.json");
    let db_str = db.to_str().unwrap().to_owned();

    let (ok, out) = run_cli(&[
        "documents",
        "create",
        "--db",
        &db_str,
        "--id",
        "doc-fin",
        "--title",
        "قرارداد مالی",
        "--kind",
        "agreement",
        "--body",
        "متن قرارداد",
        "--amount",
        "۵۰٬۰۰۰",
        "--currency",
        "تومان",
        "--terms",
        "تسویه نقدی",
    ]);
    assert!(ok, "create with financial failed: {out}");

    let (ok, out) = run_cli(&["documents", "show", "--db", &db_str, "--id", "doc-fin"]);
    assert!(ok, "show failed: {out}");
    assert!(out.contains("بخش مالی"), "show output: {out}");
    assert!(out.contains("۵۰٬۰۰۰"), "show output: {out}");

    let (ok, out) = run_cli(&[
        "documents",
        "revise",
        "--db",
        &db_str,
        "--id",
        "doc-fin",
        "--title",
        "قرارداد مالی (بازبینی‌شده)",
    ]);
    assert!(ok, "revise failed: {out}");
    assert!(out.contains("بازبینی: 2"), "revise output: {out}");

    let (ok, out) = run_cli(&["documents", "show", "--db", &db_str, "--id", "doc-fin"]);
    assert!(ok, "show after revise failed: {out}");
    assert!(out.contains("بازبینی‌شده"), "show output: {out}");
    assert!(
        out.contains("بخش مالی"),
        "financial must survive revise: {out}"
    );

    let (ok, out) = run_cli(&[
        "documents",
        "revise",
        "--db",
        &db_str,
        "--id",
        "doc-fin",
        "--clear-financial",
    ]);
    assert!(ok, "revise clear-financial failed: {out}");
    assert!(out.contains("بازبینی: 3"), "revise output: {out}");

    let (ok, out) = run_cli(&["documents", "show", "--db", &db_str, "--id", "doc-fin"]);
    assert!(ok, "show after clear failed: {out}");
    assert!(!out.contains("بخش مالی"), "financial cleared: {out}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "signing")]
#[test]
fn identity_registry_and_visible_signing() {
    let dir = std::env::temp_dir().join(format!("payvand-cli-phase3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p12 = dir.join("signer.p12");
    let pdf = dir.join("doc.pdf");
    let signed = dir.join("doc-visible.pdf");
    let registry = dir.join("identities.json");
    let registry_str = registry.to_str().unwrap().to_owned();
    std::fs::write(&pdf, minimal_pdf()).unwrap();

    let (ok, out) = run_cli_with_password(&[
        "identity",
        "create",
        "--id",
        "cli-3",
        "--name",
        "CLI Three",
        "--out",
        p12.to_str().unwrap(),
    ]);
    assert!(ok, "identity create failed: {out}");

    let (ok, out) = run_cli_with_password(&[
        "identity",
        "register",
        "--db",
        &registry_str,
        "--id",
        "cli-3",
        "--p12",
        p12.to_str().unwrap(),
    ]);
    assert!(ok, "identity register failed: {out}");
    assert!(out.contains("cli-3"), "register output: {out}");

    let (ok, out) = run_cli(&["identity", "list", "--db", &registry_str]);
    assert!(ok, "identity list failed: {out}");
    assert!(out.contains("cli-3"), "list output: {out}");
    assert!(out.contains("CLI Three"), "list output: {out}");

    let (ok, out) = run_cli_with_password(&[
        "sign",
        "--pdf",
        pdf.to_str().unwrap(),
        "--out",
        signed.to_str().unwrap(),
        "--p12",
        p12.to_str().unwrap(),
        "--identity",
        "cli-3",
        "--confirm",
        "--visible",
        "--reason",
        "Phase 3 visible signature test",
        "--signer-name",
        "CLI Three",
    ]);
    assert!(ok, "visible sign failed: {out}");

    let (ok, out) = run_cli(&["verify", "--pdf", signed.to_str().unwrap()]);
    assert!(ok, "verify visible-signed failed: {out}");
    assert!(out.contains("نتیجه کلی"), "verify output: {out}");

    let (ok, out) = run_cli(&[
        "identity",
        "unregister",
        "--db",
        &registry_str,
        "--id",
        "cli-3",
    ]);
    assert!(ok, "identity unregister failed: {out}");

    let (ok, out) = run_cli(&["identity", "list", "--db", &registry_str]);
    assert!(ok, "identity list after unregister failed: {out}");
    assert!(
        !out.contains("cli-3"),
        "unregistered identity listed: {out}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
