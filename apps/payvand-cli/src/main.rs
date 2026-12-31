//! Payvand diagnostic CLI.
//!
//! Offline-only. Document metadata commands work end-to-end;
//! signing/verification commands require a build with the `signing`
//! feature and fail closed otherwise (see `docs/ARCHITECTURE.md`).

use payvand_application::DocumentStore as _;
use payvand_domain::{
    Document, DocumentKind, FinancialTerms, Participant, ParticipantRole, TrustLevel,
};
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
      [--template <id>]   (fills title/subject/body/kind defaults; see templates list)
      [--amount <text>] [--currency <text>] [--terms <text>]   (optional financial section)
  payvand-cli documents list --db <path>
  payvand-cli documents show --db <path> --id <id>
  payvand-cli documents revise --db <path> --id <id> [--title <text>] [--subject <text>]
      [--body <text>] [--amount <text>] [--currency <text>] [--terms <text>] [--clear-financial]
      (every edit creates a new revision; signed revisions are superseded, never rewritten)
  payvand-cli documents import --db <path> --id <id> --pdf <path>   (signing build)
  payvand-cli documents pdf --db <path> --id <id> --out <path.pdf>   (signing build; renders the document)
  payvand-cli templates list
  payvand-cli trust add --db <path> --fingerprint <64-hex> --name <text>
      [--trust fingerprint] [--note <text>]
  payvand-cli trust list --db <path>
  payvand-cli trust revoke --db <path> --fingerprint <64-hex>
  payvand-cli evidence export --pdf <path> --out <path.zip>
      [--db <path> [--document <id>]] [--roots <pem>]   (signing build)
  payvand-cli manifest --document-id <id> --title <title> --pdf-sha256 <64-hex>
      [--signer-fingerprint <64-hex> ...] [--has-timestamp]
  payvand-cli fingerprint --hex <64-hex>
  payvand-cli identity create --id <id> --name <text> --out <p12-path>
      [--password-env <VAR>]            (default VAR: PAYVAND_P12_PASSWORD)
  payvand-cli identity import --id <id> --p12 <path>
      [--password-env <VAR>] [--consent-legacy]
  payvand-cli identity share --p12 <path>
      [--identity <id>] [--password-env <VAR>]   (signing build; prints the public share payload)
  payvand-cli identity register --db <path> --id <id> --p12 <path>
      [--password-env <VAR>]   (signing build; records public metadata only)
  payvand-cli identity list --db <path>
  payvand-cli identity unregister --db <path> --id <id>
  payvand-cli sign --pdf <path> --out <path> --p12 <path> --confirm
      [--identity <id>] [--password-env <VAR>] [--reason <text>]
      [--signer-name <text>] [--location <text>] [--visible]
      [--timestamp-url <url>]   (RFC 3161 signature timestamp, PAdES B-T)
      [--db <path> --document <id>]   (sequential signing: refuses a
      duplicate signer, tracks the signing plan in the document store)
  payvand-cli verify --pdf <path> [--db <path>] [--roots <pem>]
      [--expect-sha256 <64-hex>]   (--db enables local trust promotion;
      --roots validates certificate chains; --expect-sha256 refuses
      when the file hash differs from the recorded one)

Notes:
  Passwords are read ONLY from an environment variable (never from
  argv, which is visible in process listings). sign refuses without
  the explicit --confirm flag.
  sign/verify/identity need a build with the `signing` feature; other
  builds fail closed. trust contacts are stored beside --db
  (<db path>.trust.json); they record local out-of-band checks only.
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

/// Trust-store file for a `--db` documents path: contacts live in a
/// sibling JSON file so the two stores never share one file.
fn trust_path_for(db_path: &std::path::Path) -> PathBuf {
    let mut os = db_path.as_os_str().to_owned();
    os.push(".trust.json");
    PathBuf::from(os)
}

/// Identity-registry file for a `--db` path (separate from the documents file).
fn identity_registry_path_for(db_path: &std::path::Path) -> PathBuf {
    let mut os = db_path.as_os_str().to_owned();
    os.push(".identities.json");
    PathBuf::from(os)
}

fn documents_create(args: &[String]) -> Result<String, String> {
    let db_path = PathBuf::from(require(args, "--db")?);
    let id = require(args, "--id")?;
    let template = flag_value(args, "--template")
        .map(|template_id| {
            payvand_domain::template_by_id(&template_id)
                .ok_or_else(|| format!("unknown template: {template_id}"))
        })
        .transpose()?;
    let title = flag_value(args, "--title")
        .or_else(|| template.map(|template| template.title.to_owned()))
        .ok_or_else(|| "missing required flag --title (or --template)".to_owned())?;
    let kind = match flag_value(args, "--kind") {
        Some(value) => kind_from_flag(&value)?,
        None => template.map_or(DocumentKind::Agreement, |template| template.kind.clone()),
    };
    let subject = flag_value(args, "--subject")
        .or_else(|| template.map(|template| template.subject.to_owned()))
        .unwrap_or_default();
    let body = flag_value(args, "--body")
        .or_else(|| template.map(|template| template.body.to_owned()))
        .unwrap_or_default();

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

    let mut document = Document::new(
        id.clone(),
        title,
        subject,
        kind,
        body,
        participants,
        SystemClock.now_unix(),
    )
    .map_err(|err| err.to_string())?;

    let amount = flag_value(args, "--amount").unwrap_or_default();
    let currency = flag_value(args, "--currency").unwrap_or_default();
    let terms = flag_value(args, "--terms").unwrap_or_default();
    if !amount.trim().is_empty() || !currency.trim().is_empty() || !terms.trim().is_empty() {
        document.financial =
            Some(FinancialTerms::new(amount, currency, terms).map_err(|err| err.to_string())?);
    }

    let store = payvand_storage::JsonFileDocumentStore::new(&db_path);
    if store.load_document(&id)?.is_some() {
        return Err(format!(
            "document id already exists: {id} (use documents revise instead)"
        ));
    }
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
            "{} | {} | {} | ویرایش {} | {}",
            document.id,
            payvand_localization::kind_label(&document.kind),
            document.title,
            payvand_localization::format_int_fa(i64::from(document.revision)),
            document.status.key(),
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

/// Render a managed document to PDF (the input that signing consumes).
#[cfg(feature = "signing")]
fn documents_pdf(args: &[String]) -> Result<String, String> {
    let db_path = PathBuf::from(require(args, "--db")?);
    let id = require(args, "--id")?;
    let out = PathBuf::from(require(args, "--out")?);
    let store = payvand_storage::JsonFileDocumentStore::new(&db_path);
    let document = store
        .load_document(&id)?
        .ok_or_else(|| format!("document not found: {id}"))?;
    let bytes = payvand_pdf_create::adapter::render_pdf(&document).map_err(|err| err.to_string())?;
    std::fs::write(&out, &bytes).map_err(|err| format!("{}: {err}", out.display()))?;
    Ok(format!("PDF نوشته شد: {} ({} بایت)", out.display(), bytes.len()))
}

#[cfg(not(feature = "signing"))]
fn documents_pdf(_args: &[String]) -> Result<String, String> {
    Err("this build was compiled without the `signing` feature (see `docs/ARCHITECTURE.md`)".into())
}

fn documents_revise(args: &[String]) -> Result<String, String> {
    let db_path = PathBuf::from(require(args, "--db")?);
    let id = require(args, "--id")?;
    let store = payvand_storage::JsonFileDocumentStore::new(&db_path);
    let existing = store
        .load_document(&id)?
        .ok_or_else(|| format!("document not found: {id}"))?;
    let title = flag_value(args, "--title").unwrap_or_else(|| existing.title.clone());
    let subject = flag_value(args, "--subject").unwrap_or_else(|| existing.subject.clone());
    let body = flag_value(args, "--body").unwrap_or_else(|| existing.body.clone());
    let financial = if has_flag(args, "--clear-financial") {
        None
    } else if flag_value(args, "--amount").is_some()
        || flag_value(args, "--currency").is_some()
        || flag_value(args, "--terms").is_some()
    {
        Some(
            FinancialTerms::new(
                flag_value(args, "--amount").unwrap_or_default(),
                flag_value(args, "--currency").unwrap_or_default(),
                flag_value(args, "--terms").unwrap_or_default(),
            )
            .map_err(|err| err.to_string())?,
        )
    } else {
        existing.financial.clone()
    };
    let revised = payvand_application::ReviseDocument { store: &store }
        .execute(
            &id,
            &title,
            &subject,
            &body,
            financial,
            SystemClock.now_unix(),
        )
        .map_err(|err| err.to_string())?;
    Ok(format!(
        "نسخه جدید: {} — بازبینی: {} — وضعیت: {}",
        revised.id,
        revised.revision,
        revised.status.key()
    ))
}

fn manifest(args: &[String]) -> Result<String, String> {
    let manifest = payvand_evidence::EvidenceManifest::new(
        require(args, "--document-id")?,
        flag_value(args, "--title").unwrap_or_default(),
        require(args, "--pdf-sha256")?,
        &flag_values(args, "--signer-fingerprint"),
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
    use std::io::Write as _;
    // create_new: a key file is never silently overwritten, and on
    // Unix it is born owner-only (no window where a pre-existing
    // world-readable file could be truncated and reused).
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::AlreadyExists {
            format!(
                "refusing to overwrite existing key file: {}",
                path.display()
            )
        } else {
            format!("cannot write key file: {}", path.display())
        }
    })?;
    file.write_all(bytes)
        .map_err(|_| format!("cannot write key file: {}", path.display()))?;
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
    // Policy gate (the adapter re-checks consent for non-modern
    // archives before parsing any key material).
    if payvand_identity::import_decision(class, !password.is_empty(), consented)
        == payvand_identity::ImportDecision::Deny
    {
        return Err(format!(
            "import refused by policy (encryption class: {class:?}); legacy/unknown archives need --consent-legacy"
        ));
    }
    let imported = payvand_identity::adapter::import_pkcs12_with_consent(
        &id,
        &der,
        &password,
        SystemClock.now_unix(),
        consented,
    )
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
    // Route through the application use-cases so the explicit
    // confirmation (--confirm above, plus this hash/identity pair)
    // and the post-signing revalidation rejection are enforced in
    // exactly one place, like the GUI path. With --document the
    // signing is sequential: the current revision is verified,
    // a duplicate signer is refused, and the managed document's
    // status follows its signing plan.
    let request = payvand_application::SignPdfRequest {
        input_path: pdf_path,
        output_path: out_path.clone(),
        expected_pdf_sha256_hex: expected.clone(),
        signer_identity_id: identity_id.clone(),
        visible_appearance_text: flag_value(args, "--reason"),
        signer_name: flag_value(args, "--signer-name"),
        sign_location: flag_value(args, "--location"),
        visible_appearance: has_flag(args, "--visible"),
        timestamp_url: flag_value(args, "--timestamp-url"),
    };
    let confirmation = payvand_application::ConfirmSigning {
        confirmed_pdf_sha256_hex: expected,
        confirmed_identity_id: identity_id,
    };
    let engine = payvand_pdf::adapter::PdfSignerEngine::default();
    if let Some(document_id) = flag_value(args, "--document") {
        let db_path = PathBuf::from(require(args, "--db")?);
        let store = payvand_storage::JsonFileDocumentStore::new(&db_path);
        let outcome = payvand_application::AppendSignature {
            engine: &engine,
            store: Some(&store),
        }
        .execute(
            Some(&document_id),
            true,
            &request,
            &confirmation,
            &imported.signer,
        )
        .map_err(|err| err.to_string())?;
        let signed = &outcome.signed;
        let existing = i64::try_from(outcome.existing_signers).unwrap_or(i64::MAX);
        Ok(format!(
            "امضا شد: {}\nSHA-256 خروجی: {}\nاثر انگشت امضاکننده: {}\nنتیجه کلی: {}\nامضاکنندگان پیشین: {}\nوضعیت سند: {}",
            out_path.display(),
            signed.output_sha256_hex,
            signed.signer_fingerprint_sha256_hex,
            payvand_localization::overall_label(signed.report_after_signing.overall_status()),
            payvand_localization::format_int_fa(existing),
            outcome
                .document_status
                .map_or("—", payvand_localization::status_label),
        ))
    } else {
        let signed = payvand_application::SignDocument { engine: &engine }
            .execute(&request, &confirmation, &imported.signer)
            .map_err(|err| err.to_string())?;
        Ok(format!(
            "امضا شد: {}\nSHA-256 خروجی: {}\nاثر انگشت امضاکننده: {}\nنتیجه کلی: {}",
            out_path.display(),
            signed.output_sha256_hex,
            signed.signer_fingerprint_sha256_hex,
            payvand_localization::overall_label(signed.report_after_signing.overall_status())
        ))
    }
}

/// Verification engine honoring an optional `--roots <pem>` trust
/// bundle. Signing paths never use roots (see the PDF adapter).
#[cfg(feature = "signing")]
fn engine_with_roots(args: &[String]) -> Result<payvand_pdf::adapter::PdfSignerEngine, String> {
    match flag_value(args, "--roots") {
        Some(path) => {
            let pem =
                std::fs::read(&path).map_err(|_| format!("cannot read trust roots PEM: {path}"))?;
            payvand_pdf::adapter::PdfSignerEngine::with_pem_roots(&pem)
                .map_err(|err| err.to_string())
        }
        None => Ok(payvand_pdf::adapter::PdfSignerEngine::default()),
    }
}

#[cfg(feature = "signing")]
fn cmd_verify(args: &[String]) -> Result<String, String> {
    use payvand_application::PdfSignatureEngine as _;
    use std::fmt::Write as _;
    let pdf_path = PathBuf::from(require(args, "--pdf")?);
    let engine = engine_with_roots(args)?;
    let report = match flag_value(args, "--db") {
        Some(db) => {
            let trust_store =
                payvand_storage::JsonFileTrustStore::new(trust_path_for(&PathBuf::from(db)));
            payvand_application::VerifyDocument {
                engine: &engine,
                trust_store: Some(&trust_store as &dyn payvand_application::TrustStore),
            }
            .execute(&pdf_path)
            .map_err(|err| err.to_string())?
        }
        None => engine
            .verify_pdf(&pdf_path)
            .map_err(|err| err.to_string())?,
    };
    if let Some(expected) = flag_value(args, "--expect-sha256") {
        let normalized = expected.trim().to_ascii_lowercase();
        let valid = normalized.len() == 64 && normalized.bytes().all(|b| b.is_ascii_hexdigit());
        if !valid {
            return Err("--expect-sha256 must be 64 hex characters".to_owned());
        }
        if normalized != report.document_sha256_hex {
            return Err(format!(
                "document SHA-256 mismatch (expected {normalized}, actual {}); the file is not the one that was recorded",
                report.document_sha256_hex
            ));
        }
    }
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
        let _ = writeln!(
            out,
            "  اعتماد: {}",
            payvand_localization::trust_label(signer.trust)
        );
    }
    Ok(out)
}

fn templates_list() -> String {
    let mut out = String::new();
    for template in payvand_domain::builtin_templates() {
        use std::fmt::Write as _;
        let _ = writeln!(
            out,
            "{} | {} | {}",
            template.id,
            payvand_localization::kind_label(&template.kind),
            template.title
        );
    }
    out.trim_end().to_owned()
}

fn trust_level_from_flag(value: &str) -> Result<TrustLevel, String> {
    // Only the out-of-band fingerprint comparison exists today; a
    // manual "ca" label would claim CA validation that never ran.
    match value {
        "fingerprint" => Ok(TrustLevel::FingerprintMatched),
        other => Err(format!("unknown --trust value: {other} (fingerprint)")),
    }
}

fn trust_add(args: &[String]) -> Result<String, String> {
    let db_path = PathBuf::from(require(args, "--db")?);
    let store = payvand_storage::JsonFileTrustStore::new(trust_path_for(&db_path));
    let trust = trust_level_from_flag(
        &flag_value(args, "--trust").unwrap_or_else(|| "fingerprint".into()),
    )?;
    let contact = payvand_application::TrustContactByFingerprint { store: &store }
        .execute(
            &require(args, "--fingerprint")?,
            &require(args, "--name")?,
            trust,
            &flag_value(args, "--note").unwrap_or_default(),
            SystemClock.now_unix(),
        )
        .map_err(|err| err.to_string())?;
    Ok(format!(
        "اعتماد ثبت شد: {} — {}",
        contact.subject_name,
        payvand_localization::trust_label(contact.trust)
    ))
}

fn trust_list(args: &[String]) -> Result<String, String> {
    let db_path = PathBuf::from(require(args, "--db")?);
    let store = payvand_storage::JsonFileTrustStore::new(trust_path_for(&db_path));
    let contacts = payvand_application::ListTrustedContacts { store: &store }
        .execute()
        .map_err(|err| err.to_string())?;
    if contacts.is_empty() {
        return Ok("مخاطب مورداعتمادی ثبت نشده است.".to_owned());
    }
    let mut out = String::new();
    for contact in &contacts {
        use std::fmt::Write as _;
        let _ = writeln!(
            out,
            "{} | {} | {}",
            contact.fingerprint_sha256_hex,
            contact.subject_name,
            payvand_localization::trust_label(contact.trust)
        );
    }
    Ok(out.trim_end().to_owned())
}

fn trust_revoke(args: &[String]) -> Result<String, String> {
    let db_path = PathBuf::from(require(args, "--db")?);
    let store = payvand_storage::JsonFileTrustStore::new(trust_path_for(&db_path));
    payvand_application::RevokeTrustedContact { store: &store }
        .execute(&require(args, "--fingerprint")?)
        .map_err(|err| err.to_string())?;
    Ok("اعتماد محلی لغو شد.".to_owned())
}

#[cfg(feature = "signing")]
fn documents_import(args: &[String]) -> Result<String, String> {
    let db_path = PathBuf::from(require(args, "--db")?);
    let id = require(args, "--id")?;
    let pdf_path = PathBuf::from(require(args, "--pdf")?);
    let store = payvand_storage::JsonFileDocumentStore::new(&db_path);
    if store.load_document(&id)?.is_some() {
        return Err(format!(
            "document id already exists: {id} (use documents revise instead)"
        ));
    }
    let engine = payvand_pdf::adapter::PdfSignerEngine::default();
    let document = payvand_application::ImportExternalPdf {
        store: &store,
        engine: &engine,
    }
    .execute(&pdf_path, id, SystemClock.now_unix())
    .map_err(|err| err.to_string())?;
    Ok(format!(
        "وارد شد: {} — {} — وضعیت: {}",
        document.id,
        document.title,
        document.status.key()
    ))
}

#[cfg(feature = "signing")]
fn evidence_export(args: &[String]) -> Result<String, String> {
    let pdf_path = PathBuf::from(require(args, "--pdf")?);
    let out_path = PathBuf::from(require(args, "--out")?);
    let engine = engine_with_roots(args)?;
    let db = flag_value(args, "--db");
    let document_store;
    let document = match (&db, flag_value(args, "--document")) {
        (Some(db), Some(id)) => {
            document_store = payvand_storage::JsonFileDocumentStore::new(PathBuf::from(db));
            Some(
                document_store
                    .load_document(&id)?
                    .ok_or_else(|| format!("document not found: {id}"))?,
            )
        }
        _ => None,
    };
    let trust_store;
    let trust_ref = match &db {
        Some(db) => {
            trust_store =
                payvand_storage::JsonFileTrustStore::new(trust_path_for(&PathBuf::from(db)));
            Some(&trust_store as &dyn payvand_application::TrustStore)
        }
        None => None,
    };
    let zip = payvand_application::ExportEvidenceBundle {
        engine: &engine,
        trust_store: trust_ref,
    }
    .execute(&pdf_path, document.as_ref(), SystemClock.now_unix())
    .map_err(|err| err.to_string())?;
    std::fs::write(&out_path, &zip)
        .map_err(|err| format!("cannot write evidence bundle: {err}"))?;
    Ok(format!(
        "بسته شواهد نوشته شد: {} ({} بایت)",
        out_path.display(),
        zip.len()
    ))
}

#[cfg(feature = "signing")]
fn identity_register(args: &[String]) -> Result<String, String> {
    let db_path = PathBuf::from(require(args, "--db")?);
    let id = require(args, "--id")?;
    let p12_path = PathBuf::from(require(args, "--p12")?);
    let password = password_from_env(args)?;
    let der = std::fs::read(&p12_path)
        .map_err(|_| format!("cannot read PKCS#12 file: {}", p12_path.display()))?;
    let imported =
        payvand_identity::adapter::import_pkcs12(&id, &der, &password, SystemClock.now_unix())
            .map_err(|err| err.to_string())?;
    let registry = payvand_storage::JsonFileIdentityRegistry::new(identity_registry_path_for(&db_path));
    let identity = payvand_application::RegisterIdentity { store: &registry }
        .execute(
            &id,
            &imported.summary.subject_name,
            &payvand_crypto::hex_lower(imported.signer.fingerprint()),
            &p12_path.to_string_lossy(),
            SystemClock.now_unix(),
        )
        .map_err(|err| err.to_string())?;
    Ok(format!(
        "هویت ثبت شد: {} — {} — {}",
        identity.id, identity.subject_name, identity.fingerprint_sha256_hex
    ))
}

fn identity_list(args: &[String]) -> Result<String, String> {
    let db_path = PathBuf::from(require(args, "--db")?);
    let registry = payvand_storage::JsonFileIdentityRegistry::new(identity_registry_path_for(&db_path));
    let identities = payvand_application::ListIdentities { store: &registry }
        .execute()
        .map_err(|err| err.to_string())?;
    if identities.is_empty() {
        return Ok("هویتی ثبت نشده است.".to_owned());
    }
    let mut out = String::new();
    for identity in &identities {
        use std::fmt::Write as _;
        let _ = writeln!(
            out,
            "{} | {} | {} | {}",
            identity.id, identity.subject_name, identity.fingerprint_sha256_hex, identity.p12_path
        );
    }
    Ok(out.trim_end().to_owned())
}

fn identity_unregister(args: &[String]) -> Result<String, String> {
    let db_path = PathBuf::from(require(args, "--db")?);
    let id = require(args, "--id")?;
    let registry = payvand_storage::JsonFileIdentityRegistry::new(identity_registry_path_for(&db_path));
    payvand_application::RemoveIdentity { store: &registry }
        .execute(&id)
        .map_err(|err| err.to_string())?;
    Ok("ثبت هویت حذف شد (فایل p12 دست‌نخورده ماند).".to_owned())
}

#[cfg(feature = "signing")]
fn identity_share(args: &[String]) -> Result<String, String> {
    let id = flag_value(args, "--identity").unwrap_or_else(|| "cli-signer".into());
    let p12_path = PathBuf::from(require(args, "--p12")?);
    let password = password_from_env(args)?;
    let der = std::fs::read(&p12_path)
        .map_err(|_| format!("cannot read PKCS#12 file: {}", p12_path.display()))?;
    let imported =
        payvand_identity::adapter::import_pkcs12(&id, &der, &password, SystemClock.now_unix())
            .map_err(|err| err.to_string())?;
    let fingerprint_hex = payvand_crypto::hex_lower(imported.signer.fingerprint());
    let payload = payvand_identity::share::identity_share_payload(&fingerprint_hex)
        .ok_or("internal error: malformed fingerprint")?;
    Ok(format!(
        "اثر انگشت: {}\nبار اشتراک‌گذاری (عمومی؛ بدون کلید خصوصی): {}",
        payvand_crypto::format_fingerprint_sha256(imported.signer.fingerprint()),
        payload
    ))
}

#[cfg(not(feature = "signing"))]
fn documents_import(_args: &[String]) -> Result<String, String> {
    Err(
        "this build was compiled without the `signing` feature (see `docs/ARCHITECTURE.md`)"
            .into(),
    )
}

#[cfg(not(feature = "signing"))]
fn evidence_export(_args: &[String]) -> Result<String, String> {
    Err(
        "this build was compiled without the `signing` feature (see `docs/ARCHITECTURE.md`)"
            .into(),
    )
}

#[cfg(not(feature = "signing"))]
fn identity_register(_args: &[String]) -> Result<String, String> {
    Err(
        "this build was compiled without the `signing` feature (see `docs/ARCHITECTURE.md`)"
            .into(),
    )
}

#[cfg(not(feature = "signing"))]
fn identity_share(_args: &[String]) -> Result<String, String> {
    Err(
        "this build was compiled without the `signing` feature (see `docs/ARCHITECTURE.md`)"
            .into(),
    )
}

#[cfg(not(feature = "signing"))]
fn identity_create(_args: &[String]) -> Result<String, String> {
    Err(
        "this build was compiled without the `signing` feature (see `docs/ARCHITECTURE.md`)"
            .into(),
    )
}

#[cfg(not(feature = "signing"))]
fn identity_import(_args: &[String]) -> Result<String, String> {
    Err(
        "this build was compiled without the `signing` feature (see `docs/ARCHITECTURE.md`)"
            .into(),
    )
}

#[cfg(not(feature = "signing"))]
fn cmd_sign(_args: &[String]) -> Result<String, String> {
    Err(
        "this build was compiled without the `signing` feature (see `docs/ARCHITECTURE.md`)"
            .into(),
    )
}

#[cfg(not(feature = "signing"))]
fn cmd_verify(_args: &[String]) -> Result<String, String> {
    Err(
        "this build was compiled without the `signing` feature (see `docs/ARCHITECTURE.md`)"
            .into(),
    )
}

fn run(args: &[String]) -> Result<String, String> {
    match args.first().map(String::as_str) {
        None | Some("--help" | "-h" | "help") => Ok(USAGE.trim_end().to_owned()),
        Some("version" | "--version" | "-V") => {
            Ok(format!("payvand-cli {}", env!("CARGO_PKG_VERSION")))
        }
        Some("documents") => match args.get(1).map(String::as_str) {
            Some("create") => documents_create(&args[2..]),
            Some("list") => documents_list(&args[2..]),
            Some("show") => documents_show(&args[2..]),
            Some("revise") => documents_revise(&args[2..]),
            Some("import") => documents_import(&args[2..]),
            Some("pdf") => documents_pdf(&args[2..]),
            _ => Err("usage: payvand-cli documents <create|list|show|revise|import|pdf> ...".into()),
        },
        Some("manifest") => manifest(&args[1..]),
        Some("fingerprint") => fingerprint(&args[1..]),
        Some("verify") => cmd_verify(&args[1..]),
        Some("sign") => cmd_sign(&args[1..]),
        Some("identity") => match args.get(1).map(String::as_str) {
            Some("create") => identity_create(&args[2..]),
            Some("import") => identity_import(&args[2..]),
            Some("share") => identity_share(&args[2..]),
            Some("register") => identity_register(&args[2..]),
            Some("list") => identity_list(&args[2..]),
            Some("unregister") => identity_unregister(&args[2..]),
            _ => Err(
                "usage: payvand-cli identity <create|import|share|register|list|unregister> ..."
                    .into(),
            ),
        },
        Some("templates") => match args.get(1).map(String::as_str) {
            Some("list") | None => Ok(templates_list()),
            _ => Err("usage: payvand-cli templates list".into()),
        },
        Some("trust") => match args.get(1).map(String::as_str) {
            Some("add") => trust_add(&args[2..]),
            Some("list") => trust_list(&args[2..]),
            Some("revoke") => trust_revoke(&args[2..]),
            _ => Err("usage: payvand-cli trust <add|list|revoke> ...".into()),
        },
        Some("evidence") => match args.get(1).map(String::as_str) {
            Some("export") => evidence_export(&args[2..]),
            _ => Err("usage: payvand-cli evidence export ...".into()),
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
    fn verify_fails_closed_without_signing_feature() {
        assert!(run(&["verify".into(), "--pdf".into(), "x.pdf".into()]).is_err());
    }
}
