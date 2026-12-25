//! Payvand diagnostic CLI.
//!
//! Offline-only. Document metadata commands work end-to-end today;
//! signing/verification commands fail closed until the Phase 0
//! `pdf_signer` adapter gate passes in CI (see docs/PHASE0_REPORT.md).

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
  payvand-cli verify --pdf <path>    (Phase 0: فعلاً در دسترس نیست)
  payvand-cli sign --pdf <path> --out <path>   (Phase 0: فعلاً در دسترس نیست)

Notes:
  --pdf-sha256 / --hex values are hashes computed OUTSIDE this tool during
  Phase 0, e.g.:  openssl dgst -sha256 file.pdf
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
    let documents = store.list_documents().map_err(|err| err.to_string())?;
    if documents.is_empty() {
        return Ok("سندی در مخزن نیست.".to_owned());
    }
    let mut out = String::new();
    for document in &documents {
        out.push_str(&format!(
            "{} | {} | {} | ویرایش {}\n",
            document.id,
            payvand_localization::kind_label(&document.kind),
            document.title,
            payvand_localization::format_int_fa(i64::from(document.revision)),
        ));
    }
    Ok(out.trim_end().to_owned())
}

fn documents_show(args: &[String]) -> Result<String, String> {
    let db_path = PathBuf::from(require(args, "--db")?);
    let id = require(args, "--id")?;
    let store = payvand_storage::JsonFileDocumentStore::new(&db_path);
    let document = store
        .load_document(&id)
        .map_err(|err| err.to_string())?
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
        Some("verify" | "sign") => Err(
            "Phase 0: PDF engine adapter not yet gated in this build (see docs/PHASE0_REPORT.md)"
                .to_owned(),
        ),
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
