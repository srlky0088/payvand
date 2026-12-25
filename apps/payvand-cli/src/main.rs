//! Payvand diagnostic CLI.
//!
//! Offline-only. Document metadata commands work end-to-end today;
//! signing/verification commands fail closed until the Phase 0
//! `pdf_signer` adapter gate passes in CI (see `docs/PHASE0_REPORT.md`).

use payvand_application::DocumentStore as _;
use payvand_domain::{Document, DocumentKind, Participant, ParticipantRole};
use payvand_platform::{Clock as _, SystemClock};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
payvand-cli — ابزار تشخیص محلی پیوند (آفلاین)

Usage:
  payvand-cli version
  payvand-cli documents create --db <path> --id <id> --title <title>
      [--subject <text>] [--kind agreement|commitment|request|consent|declaration|notice|minutes|custom:<name>]
      [--body <text>] [--participant <name>:<author|signer|witness|recipient> ...]
  payvand-cli documents list --db <path>
  payvand-cli documents show --db <path> --id <id>
  payvand-cli manifest --document-id <id> --title <title> --pdf-sha256 <64-hex>
      [--signer-fingerprint <64-hex> ...] [--has-timestamp]
  payvand-cli fingerprint --hex <64-hex>
  payvand-cli identity create --id <id> --name <text> --out <p12-path>
      [--password-env <VAR>]            (default VAR: PAYVAND_P12_PASSWORD)
  payvand-cli identity import --id <id> --p12 <path>
      [--password-env <VAR>] [--consent-legacy]
  payvand-cli sign --pdf <path> --out <path> --p12 <path> --confirm
      [--identity <id>] [--password-env <VAR>] [--reason <text>]
  payvand-cli verify --pdf <path>

Notes:
  Passwords are read ONLY from an environment variable (never from
  argv, which is visible in process listings). sign refuses without
  the explicit --confirm flag.
  sign/verify/identity need a build with the `signing` feature; other
  builds fail closed.
";

fn flag_value(args: &[String], name: &str) -> Option<String> {
    let mut index = 0;
    while index + 1 < args.len() {
        if args[index] == name {
            return Some(args[index + 1].clone());
        }
        index += 1;
    }
    None
}

fn flag_values(args: &[String], name: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut index = 0;
    while index + 1 < args.len() {
        if args[index] == name {
            values.push(args[index + 1].clone());
        }
        index += 1;
    }
    values
}

fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|arg| arg == name)
}

fn kind_from_flag(value: &str) -> Result<DocumentKind, String> {
    match value {
        "agreement" => Ok(DocumentKind::Agreement),
        "commitment" => Ok(DocumentKind::Commitment),
        "request" => Ok(DocumentKind::Request),
        "consent" => Ok(DocumentKind::Consent),
        "declaration" => Ok(DocumentKind::Declaration),
        "notice" => Ok(DocumentKind::Notice),
        "minutes" => Ok(DocumentKind::Minutes),
        other => match other.strip_prefix("custom:") {
            Some(name) if !name.trim().is_empty() => Ok(DocumentKind::Custom(name.to_owned())),
            _ => Err(format!("unknown --kind value: {value}")),
        },
    }
}

fn role_from_key(value: &str) -> Result<ParticipantRole, String> {
    match value {
        "author" => Ok(ParticipantRole::Author),
        "signer" => Ok(ParticipantRole::Signer),
        "witness" => Ok(ParticipantRole::Witness),
        "recipient" => Ok(ParticipantRole::Recipient),
        other => match other.strip_prefix("custom:") {
            Some(name) if !name.trim().is_empty() => Ok(ParticipantRole::Custom(name.to_owned())),
            _ => Err(format!("unknown participant role: {value}")),
        },
    }
}

fn require(args: &[String], name: &str) -> Result<String, String> {
    flag_value(args, name).ok_or_else(|| format!("missing required flag {name}"))
}

fn documents_create(args: &[String]) -> Result<String, String> {
    let db_path = PathBuf::from(require(args, "--db")?);
    let id = require(args, "--id")?;
    let title = require(args, "--title")?;
    let kind = kind_from_flag(&flag_value(args, "--kind").unwrap_or_else(|| "agreement".into()))?;
    let subject = flag_value(args, "--subject").unwrap_or_default();
    let body = flag_value(args, "--body").unwrap_or_default();

    let mut participants = Vec::new();
    for (index, spec) in flag_values(args, "--participant").iter().enumerate() {
        let (name, role_key) = spec
            .rsplit_once(':')
            .ok_or_else(|| format!("--participant expects <name>:<role>, got: {spec}"))?;
        participants.push(
            Participant::new(
                format!("p{}", index + 1),
                name.to_owned(),
                role_from_key(role_key)?,
            )
            .map_err(|err| err.to_string())?,
        );
    }

    let document = Document::new(
        id.clone(),
        title,
        subject,
        kind,
        body,
        participants,
        SystemClock.now_unix(),
    )
    .map_err(|err| err.to_string())?;

    let store = payvand_storage::JsonFileDocumentStore::new(&db_path);
    payvand_application::CreateDocument { store: &store }
        .execute(document.clone())
        .map_err(|err| err.to_string())?;
    Ok(format!(
        "ایجاد شد: {} — {}",
        document.id,
        payvand_localization::kind_label(&document.kind)
    ))
}

fn documents_list(args: &[String]) -> Result<String, String> {
    let db_path = PathBuf::from(require(args, "--db")?);
    let store = payvand_storage::JsonFileDocumentStore::new(&db_path);
    let documents = store.list_documents()?;
    if documents.is_empty() {
        return Ok("سندی در مخزن نیست.".to_owned());
    }
    let mut out = String::new();
    for document in &documents {
        use std::fmt::Write as _;
        let _ = writeln!(
            out,
            "{} | {} | {} | ویرایش {}",
            document.id,
            payvand_localization::kind_label(&document.kind),
            document.title,
            payvand_localization::format_int_fa(i64::from(document.revision)),
        );
    }
    Ok(out.trim_end().to_owned())
}

fn documents_show(args: &[String]) -> Result<String, String> {
    let db_path = PathBuf::from(require(args, "--db")?);
    let id = require(args, "--id")?;
    let store = payvand_storage::JsonFileDocumentStore::new(&db_path);
    let document = store
        .load_document(&id)?
        .ok_or_else(|| format!("document not found: {id}"))?;
    let laid_out = payvand_pdf_create::layout_document(&document, 72);
    Ok(laid_out.lines.join("\n"))
}

fn manifest(args: &[String]) -> Result<String, String> {
    let manifest = payvand_evidence::EvidenceManifest::new(
        require(args, "--document-id")?,
        flag_value(args, "--title").unwrap_or_default(),
        require(args, "--pdf-sha256")?,
        flag_values(args, "--signer-fingerprint"),
        has_flag(args, "--has-timestamp"),
        SystemClock.now_unix(),
    )
    .map_err(|err| err.to_string())?;
    Ok(manifest.to_canonical_json())
}

fn fingerprint(args: &[String]) -> Result<String, String> {
    let hex = require(args, "--hex")?;
    let bytes = payvand_crypto::hex_decode(&hex).ok_or("invalid hex")?;
    let digest: [u8; 32] = bytes
        .try_into()
        .map_err(|_| "fingerprint must be 32 bytes (64 hex chars)".to_string())?;
    Ok(payvand_crypto::format_fingerprint_sha256(&digest))
}

#[cfg(feature = "signing")]
fn password_from_env(args: &[String]) -> Result<payvand_crypto::SecretPassword, String> {
    let var_name =
        flag_value(args, "--password-env").unwrap_or_else(|| "PAYVAND_P12_PASSWORD".to_owned());
    let value = std::env::var(&var_name)
        .map_err(|_| format!("environment variable {var_name} is not set"))?;
    if value.is_empty() {
        return Err(format!("environment variable {var_name} is empty"));
    }
    Ok(payvand_crypto::SecretPassword::from_text(&value))
}

#[cfg(feature = "signing")]
fn write_private_file(path: &PathBuf, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes)
        .map_err(|_| format!("cannot write key file: {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

#[cfg(feature = "signing")]
fn identity_create(args: &[String]) -> Result<String, String> {
    use payvand_application::DocumentSigner as _;
    let id = require(args, "--id")?;
    let name = require(args, "--name")?;
    let out = PathBuf::from(require(args, "--out")?);
    let password = password_from_env(args)?;
    let created =
        payvand_identity::adapter::create_identity(&id, &name, &password, SystemClock.now_unix())
            .map_err(|err| err.to_string())?;
    let der = created
        .signer
        .keystore_p12()
        .ok_or("internal error: keystore bytes unavailable")?;
    write_private_file(&out, der)?;
    let digest = created.signer.fingerprint_sha256();
    Ok(format!(
        "هویت ساخته شد: {}\nاثر انگشت: {}\nاعتماد: {}\nفایل کلید خصوصی: {} (با کسی به اشتراک نگذارید)",
        created.summary.subject_name,
        payvand_crypto::format_fingerprint_sha256(&digest),
        payvand_localization::trust_label(created.summary.trust),
        out.display()
    ))
}

#[cfg(feature = "signing")]
fn identity_import(args: &[String]) -> Result<String, String> {
    let id = require(args, "--id")?;
    let p12_path = PathBuf::from(require(args, "--p12")?);
    let password = password_from_env(args)?;
    let der = std::fs::read(&p12_path)
        .map_err(|_| format!("cannot read PKCS#12 file: {}", p12_path.display()))?;
    let class = payvand_identity::adapter::classify_p12(&der);
    let consented = has_flag(args, "--consent-legacy");
    match payvand_identity::import_decision(class, !password.is_empty(), consented) {
        payvand_identity::ImportDecision::Allow
        | payvand_identity::ImportDecision::RequireExplicitConsent => {}
        payvand_identity::ImportDecision::Deny => {
            return Err(format!(
                "import refused by policy (encryption class: {class:?}); legacy/unknown archives need --consent-legacy"
            ));
        }
    }
    let imported =
        payvand_identity::adapter::import_pkcs12(&id, &der, &password, SystemClock.now_unix())
            .map_err(|err| err.to_string())?;
    Ok(format!(
        "هویت وارد شد: {}\nاثر انگشت: {}\nاعتماد: {}\nکلاس رمزنگاری: {class:?}",
        imported.summary.subject_name,
        payvand_crypto::format_fingerprint_sha256(imported.signer.fingerprint()),
        payvand_localization::trust_label(imported.summary.trust)
    ))
}

#[cfg(feature = "signing")]
fn cmd_sign(args: &[String]) -> Result<String, String> {
    use payvand_application::PdfSignatureEngine as _;
    if !has_flag(args, "--confirm") {
        return Err(
            "refusing to sign without --confirm (explicit user confirmation required)".to_owned(),
        );
    }
    let pdf_path = PathBuf::from(require(args, "--pdf")?);
    let out_path = PathBuf::from(require(args, "--out")?);
    let p12_path = PathBuf::from(require(args, "--p12")?);
    let identity_id = flag_value(args, "--identity").unwrap_or_else(|| "cli-signer".into());
    let password = password_from_env(args)?;
    let der = std::fs::read(&p12_path)
        .map_err(|_| format!("cannot read PKCS#12 file: {}", p12_path.display()))?;
    let imported = payvand_identity::adapter::import_pkcs12(
        &identity_id,
        &der,
        &password,
        SystemClock.now_unix(),
    )
    .map_err(|err| err.to_string())?;
    let pdf_bytes = std::fs::read(&pdf_path)
        .map_err(|_| format!("cannot read PDF file: {}", pdf_path.display()))?;
    let expected = payvand_crypto::hex_lower(&payvand_crypto::sha256_digest(&pdf_bytes));
    let engine = payvand_pdf::adapter::PdfSignerEngine::default();
    let signed = engine
        .sign_pdf(
            &payvand_application::SignPdfRequest {
                input_path: pdf_path,
                output_path: out_path.clone(),
                expected_pdf_sha256_hex: expected,
                signer_identity_id: identity_id,
                visible_appearance_text: flag_value(args, "--reason"),
            },
            &imported.signer,
        )
        .map_err(|err| err.to_string())?;
    Ok(format!(
        "امضا شد: {}\nSHA-256 خروجی: {}\nاثر انگشت امضاکننده: {}\nنتیجه کلی: {}",
        out_path.display(),
        signed.output_sha256_hex,
        signed.signer_fingerprint_sha256_hex,
        payvand_localization::overall_label(signed.report_after_signing.overall_status())
    ))
}

#[cfg(feature = "signing")]
fn cmd_verify(args: &[String]) -> Result<String, String> {
    use payvand_application::PdfSignatureEngine as _;
    use std::fmt::Write as _;
    let pdf_path = PathBuf::from(require(args, "--pdf")?);
    let engine = payvand_pdf::adapter::PdfSignerEngine::default();
    let report = engine
        .verify_pdf(&pdf_path)
        .map_err(|err| err.to_string())?;
    let mut out = format!(
        "SHA-256 سند: {}\nنتیجه کلی: {}",
        report.document_sha256_hex,
        payvand_localization::overall_label(report.overall_status())
    );
    for signer in &report.signers {
        let _ = writeln!(
            out,
            "امضاکننده {}: {}\n  یکپارچگی: {} | CMS: {} | زنجیره: {}\n  ابطال: {} | زمان‌مهر: {} | ویرایش‌ها: {}",
            signer.signer_index,
            signer.subject_name,
            payvand_localization::integrity_label(signer.integrity),
            payvand_localization::cms_label(signer.cms),
            payvand_localization::chain_label(signer.chain),
            payvand_localization::revocation_label(signer.revocation),
            payvand_localization::timestamp_label(signer.timestamp),
            payvand_localization::revision_label(signer.revisions),
        );
    }
    Ok(out)
}

#[cfg(not(feature = "signing"))]
fn identity_create(_args: &[String]) -> Result<String, String> {
    Err(
        "this build was compiled without the `signing` feature (see `docs/PHASE0_REPORT.md`)"
            .into(),
    )
}

#[cfg(not(feature = "signing"))]
fn identity_import(_args: &[String]) -> Result<String, String> {
    Err(
        "this build was compiled without the `signing` feature (see `docs/PHASE0_REPORT.md`)"
            .into(),
    )
}

#[cfg(not(feature = "signing"))]
fn cmd_sign(_args: &[String]) -> Result<String, String> {
    Err(
        "this build was compiled without the `signing` feature (see `docs/PHASE0_REPORT.md`)"
            .into(),
    )
}

#[cfg(not(feature = "signing"))]
fn cmd_verify(_args: &[String]) -> Result<String, String> {
    Err(
        "this build was compiled without the `signing` feature (see `docs/PHASE0_REPORT.md`)"
            .into(),
    )
}

fn run(args: &[String]) -> Result<String, String> {
    match args.first().map(String::as_str) {
        None | Some("--help" | "-h" | "help") => Ok(USAGE.trim_end().to_owned()),
        Some("version" | "--version" | "-V") => Ok(format!(
            "payvand-cli {} (Phase 0 core)",
            env!("CARGO_PKG_VERSION")
        )),
        Some("documents") => match args.get(1).map(String::as_str) {
            Some("create") => documents_create(&args[2..]),
            Some("list") => documents_list(&args[2..]),
            Some("show") => documents_show(&args[2..]),
            _ => Err("usage: payvand-cli documents <create|list|show> ...".into()),
        },
        Some("manifest") => manifest(&args[1..]),
        Some("fingerprint") => fingerprint(&args[1..]),
        Some("verify") => cmd_verify(&args[1..]),
        Some("sign") => cmd_sign(&args[1..]),
        Some("identity") => match args.get(1).map(String::as_str) {
            Some("create") => identity_create(&args[2..]),
            Some("import") => identity_import(&args[2..]),
            _ => Err("usage: payvand-cli identity <create|import> ...".into()),
        },
        Some(other) => Err(format!("unknown command: {other}\n\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("خطا: {error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_and_role_parsing() {
        assert_eq!(kind_from_flag("consent").unwrap(), DocumentKind::Consent);
        assert_eq!(
            kind_from_flag("custom:تفاهم‌نامه").unwrap(),
            DocumentKind::Custom("تفاهم‌نامه".to_owned())
        );
        assert!(kind_from_flag("bogus").is_err());
        assert_eq!(role_from_key("signer").unwrap(), ParticipantRole::Signer);
    }

    #[test]
    fn help_and_version_commands() {
        assert!(run(&[]).unwrap().contains("payvand-cli"));
        assert!(run(&["version".into()]).unwrap().contains("payvand-cli"));
        assert!(run(&["bogus".into()]).is_err());
    }

    #[test]
    fn verify_fails_closed_in_phase0() {
        assert!(run(&["verify".into(), "--pdf".into(), "x.pdf".into()]).is_err());
    }
}
