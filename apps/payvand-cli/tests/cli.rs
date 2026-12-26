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
