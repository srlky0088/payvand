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
