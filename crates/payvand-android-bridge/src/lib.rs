//! JNI bridge between the Android Java shell and the Payvand Rust engine.
//!
//! This crate is a `cdylib` compiled for `aarch64-linux-android`. It is
//! deliberately thin: every native method delegates to
//! `payvand-app-services` (which composes the existing application
//! use-cases) and returns a JSON envelope. The contract is explicit and
//! versioned; Java never receives a Rust pointer, reference, or owned
//! object — only `long` handles (opaque cookies into a Rust-side
//! registry) and JSON strings.
//!
//! Safety invariants enforced here (ARCHITECTURE §5 / GUI_ARCHITECTURE
//! §5):
//! * every call is wrapped in `catch_unwind` so a panic never crosses the
//!   JNI boundary as an undefined behaviour;
//! * no `SecretPassword` bytes or keystore material are ever returned;
//! * passwords are copied into a buffer that is zeroed immediately after
//!   the operation, and the engine's own `SecretPassword` zeroizes on drop;
//! * inputs are size-bounded before use;
//! * PDF/P12 bytes arrive as already-materialized app-private files that
//!   Java wrote from a `content://` URI; this crate never converts a
//!   `content://` string into a `PathBuf`.

use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jlong, jstring};
use jni::JNIEnv;
use payvand_app_services::{AppError, Session};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Bridge contract version reported by `bridgeVersion()`. Bump on any
/// change to the native method set or JSON shapes.
const BRIDGE_VERSION: &str = "1";

/// Hard cap on any single string argument (bytes) accepted at the
/// boundary. The engine enforces its own PDF/keystore limits.
const MAX_ARG_BYTES: usize = 1 << 20;

// ---------------------------------------------------------------------------
// Opaque session registry. Java holds only the u64 handle.
// ---------------------------------------------------------------------------

struct Registry {
    next: u64,
    sessions: HashMap<u64, Session>,
}

static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();

fn registry() -> &'static Mutex<Registry> {
    REGISTRY.get_or_init(|| Mutex::new(Registry {
        next: 1,
        sessions: HashMap::new(),
    }))
}

fn take_session(handle: jlong) -> Result<Session, AppError> {
    let guard = registry()
        .lock()
        .map_err(|_| AppError::Store("قفل ثبت نشست خراب شد".to_owned()))?;
    guard
        .sessions
        .get(&(handle as u64))
        .cloned()
        .ok_or_else(|| AppError::Store("نشست نامعتبر است".to_owned()))
}

// ---------------------------------------------------------------------------
// JSON envelope helpers.
// ---------------------------------------------------------------------------

fn error_json(code: &str, message: &str) -> String {
    serde_json::json!({ "ok": false, "code": code, "message": message }).to_string()
}

fn ok_json(value: serde_json::Value) -> String {
    serde_json::json!({ "ok": true, "data": value }).to_string()
}

/// Run a bridge operation inside a panic boundary. A panic is mapped to a
/// JSON error instead of crossing the FFI boundary.
fn with_env_json<F>(mut env: JNIEnv, f: F) -> jstring
where
    F: FnOnce(&mut JNIEnv) -> Result<String, AppError>,
{
    let produced = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut env)));
    let json = match produced {
        Ok(Ok(text)) => text,
        Ok(Err(err)) => error_json(err.code(), &err.to_string()),
        Err(_) => error_json("panic", "عملیات متوقف شد (خطای داخلی)"),
    };
    match env.new_string(&json) {
        Ok(jstr) => jstr.into_raw(),
        // The only failure path that cannot return a message: null string.
        Err(_) => std::ptr::null_mut(),
    }
}

// ---------------------------------------------------------------------------
// Boundary argument decoding.
// ---------------------------------------------------------------------------

/// Decode a `JString` argument into a Rust `String`.
fn read_str(env: &mut JNIEnv, value: &JString) -> Result<String, AppError> {
    let decoded = env
        .get_string(value)
        .map_err(|err| AppError::Io(format!("خطای رمزگشایی آرگومان: {err}")))?;
    let text: String = decoded.into();
    if text.len() > MAX_ARG_BYTES {
        return Err(AppError::Io("آرگومان بیش از حد طولانی است".to_owned()));
    }
    Ok(text)
}

/// Decode a password argument into an owned byte buffer (never a `String`
/// kept around). The caller must zero it after use.
fn read_secret(env: &mut JNIEnv, value: &JString) -> Result<Vec<u8>, AppError> {
    let decoded = env
        .get_string(value)
        .map_err(|err| AppError::Io(format!("خطای رمزگشایی رمزعبور: {err}")))?;
    let text: String = decoded.into();
    let bytes = text.into_bytes();
    if bytes.len() > MAX_ARG_BYTES {
        return Err(AppError::Io("رمزعبور بیش از حد طولانی است".to_owned()));
    }
    Ok(bytes)
}

fn opt_nonempty(text: String) -> Option<String> {
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Parse the `name<TAB>role` per-line participant specification.
fn parse_participants(spec: &str) -> Result<Vec<(String, String)>, AppError> {
    let mut out = Vec::new();
    for line in spec.split('\n') {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, role) = match line.split_once('\t') {
            Some((name, role)) => (name.trim().to_owned(), role.trim().to_owned()),
            None => (line.to_owned(), "signer".to_owned()),
        };
        if name.is_empty() {
            continue;
        }
        out.push((name, role));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Native methods (explicit, versioned contract).
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_bridgeVersion(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    with_env_json(env, |_env| {
        Ok(ok_json(serde_json::json!({ "version": BRIDGE_VERSION, "contract": "v1" })))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_openSession(
    env: JNIEnv,
    _class: JClass,
    db_path: JString,
) -> jstring {
    with_env_json(env, |env| {
        let db_path = read_str(env, &db_path)?;
        let session = Session::open(&db_path).map_err(|err| {
            AppError::Io(format!("باز کردن کتابخانه {}: {err}", db_path))
        })?;
        let mut guard = registry()
            .lock()
            .map_err(|_| AppError::Store("قفل ثبت نشست خراب شد".to_owned()))?;
        let handle = guard.next;
        guard.next += 1;
        guard.sessions.insert(handle, session);
        Ok(ok_json(serde_json::json!({ "handle": handle })))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_closeSession(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    with_env_json(env, |_env| {
        let mut guard = registry()
            .lock()
            .map_err(|_| AppError::Store("قفل ثبت نشست خراب شد".to_owned()))?;
        guard.sessions.remove(&(handle as u64));
        Ok(ok_json(serde_json::json!({})))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_listDocuments(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    with_env_json(env, |_env| {
        let session = take_session(handle)?;
        let documents = session.list_documents().map_err(map_app)?;
        let value = serde_json::to_value(&documents)
            .map_err(|err| AppError::Io(format!("سریال‌سازی: {err}")))?;
        Ok(ok_json(value))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_templates(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    with_env_json(env, |_env| {
        let templates = payvand_app_services::builtin_template_dtos();
        let value = serde_json::to_value(&templates)
            .map_err(|err| AppError::Io(format!("سریال‌سازی: {err}")))?;
        Ok(ok_json(value))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_createDocument(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    id: JString,
    title: JString,
    subject: JString,
    kind_key: JString,
    body: JString,
    participants: JString,
    amount: JString,
    currency: JString,
    terms: JString,
) -> jstring {
    with_env_json(env, |env| {
        let session = take_session(handle)?;
        let id = read_str(env, &id)?;
        let title = read_str(env, &title)?;
        let subject = read_str(env, &subject)?;
        let kind_key = read_str(env, &kind_key)?;
        let body = read_str(env, &body)?;
        let participants = parse_participants(&read_str(env, &participants)?)?;
        let amount = read_str(env, &amount)?;
        let currency = read_str(env, &currency)?;
        let terms = read_str(env, &terms)?;
        let financial = match opt_nonempty(amount) {
            Some(amount) => Some((amount, currency, terms)),
            None => None,
        };
        let document = session
            .create_document(&id, &title, &subject, &kind_key, &body, &participants, financial)
            .map_err(map_app)?;
        let value = serde_json::to_value(&document)
            .map_err(|err| AppError::Io(format!("سریال‌سازی: {err}")))?;
        Ok(ok_json(value))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_reviseDocument(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    id: JString,
    title: JString,
    subject: JString,
    body: JString,
    amount: JString,
    currency: JString,
    terms: JString,
) -> jstring {
    with_env_json(env, |env| {
        let session = take_session(handle)?;
        let id = read_str(env, &id)?;
        let title = read_str(env, &title)?;
        let subject = read_str(env, &subject)?;
        let body = read_str(env, &body)?;
        let amount = read_str(env, &amount)?;
        let currency = read_str(env, &currency)?;
        let terms = read_str(env, &terms)?;
        let financial = match opt_nonempty(amount) {
            Some(amount) => Some((amount, currency, terms)),
            None => None,
        };
        let document = session
            .revise_document(&id, &title, &subject, &body, financial)
            .map_err(map_app)?;
        let value = serde_json::to_value(&document)
            .map_err(|err| AppError::Io(format!("سریال‌سازی: {err}")))?;
        Ok(ok_json(value))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_listIdentities(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    with_env_json(env, |_env| {
        let session = take_session(handle)?;
        let identities = session.list_identities().map_err(map_app)?;
        let value = serde_json::to_value(&identities)
            .map_err(|err| AppError::Io(format!("سریال‌سازی: {err}")))?;
        Ok(ok_json(value))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_createIdentity(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    id: JString,
    name: JString,
    password: JString,
) -> jstring {
    with_env_json(env, |env| {
        let session = take_session(handle)?;
        let id = read_str(env, &id)?;
        let name = read_str(env, &name)?;
        let mut pw = read_secret(env, &password)?;
        let result = (|| {
            let pw_view =
                std::str::from_utf8(&pw).map_err(|_| AppError::Io("رمزعبور نامعتبر است".to_owned()))?;
            session
                .create_identity(&id, &name, pw_view)
                .map_err(map_app)
        })();
        for byte in &mut pw {
            *byte = 0;
        }
        let identity = result?;
        let value = serde_json::to_value(&identity)
            .map_err(|err| AppError::Io(format!("سریال‌سازی: {err}")))?;
        Ok(ok_json(value))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_registerIdentity(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    id: JString,
    p12_path: JString,
) -> jstring {
    with_env_json(env, |env| {
        let session = take_session(handle)?;
        let id = read_str(env, &id)?;
        let p12_path = read_str(env, &p12_path)?;
        let identity = session
            .register_identity(&id, std::path::Path::new(&p12_path))
            .map_err(map_app)?;
        let value = serde_json::to_value(&identity)
            .map_err(|err| AppError::Io(format!("سریال‌سازی: {err}")))?;
        Ok(ok_json(value))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_unregisterIdentity(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    id: JString,
) -> jstring {
    with_env_json(env, |env| {
        let session = take_session(handle)?;
        let id = read_str(env, &id)?;
        session.unregister_identity(&id).map_err(map_app)?;
        Ok(ok_json(serde_json::json!({})))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_listTrustedContacts(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    with_env_json(env, |_env| {
        let session = take_session(handle)?;
        let contacts = session.list_trusted_contacts().map_err(map_app)?;
        let value = serde_json::to_value(&contacts)
            .map_err(|err| AppError::Io(format!("سریال‌سازی: {err}")))?;
        Ok(ok_json(value))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_addTrustedContact(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    fingerprint: JString,
    name: JString,
    note: JString,
) -> jstring {
    with_env_json(env, |env| {
        let session = take_session(handle)?;
        let fingerprint = read_str(env, &fingerprint)?;
        let name = read_str(env, &name)?;
        let note = read_str(env, &note)?;
        let contact = session
            .add_trusted_contact(&fingerprint, &name, &note)
            .map_err(map_app)?;
        let value = serde_json::to_value(&contact)
            .map_err(|err| AppError::Io(format!("سریال‌سازی: {err}")))?;
        Ok(ok_json(value))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_revokeTrustedContact(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    fingerprint: JString,
) -> jstring {
    with_env_json(env, |env| {
        let session = take_session(handle)?;
        let fingerprint = read_str(env, &fingerprint)?;
        session.revoke_trusted_contact(&fingerprint).map_err(map_app)?;
        Ok(ok_json(serde_json::json!({})))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_importPdf(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    path: JString,
    id: JString,
) -> jstring {
    with_env_json(env, |env| {
        let session = take_session(handle)?;
        let path = read_str(env, &path)?;
        let id = read_str(env, &id)?;
        let document = session
            .import_pdf(std::path::Path::new(&path), &id)
            .map_err(map_app)?;
        let value = serde_json::to_value(&document)
            .map_err(|err| AppError::Io(format!("سریال‌سازی: {err}")))?;
        Ok(ok_json(value))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_verifyPdf(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    path: JString,
    use_trust: jboolean,
) -> jstring {
    with_env_json(env, |env| {
        let session = take_session(handle)?;
        let path = read_str(env, &path)?;
        let report = session
            .verify_pdf(std::path::Path::new(&path), use_trust != 0)
            .map_err(map_app)?;
        let value = serde_json::to_value(&report)
            .map_err(|err| AppError::Io(format!("سریال‌سازی: {err}")))?;
        Ok(ok_json(value))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_signPdf(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    input_path: JString,
    output_path: JString,
    identity_id: JString,
    p12_path: JString,
    password: JString,
    expected_hash: JString,
    reason: JString,
    signer_name: JString,
    location: JString,
    visible: jboolean,
    timestamp_url: JString,
    document_id: JString,
) -> jstring {
    with_env_json(env, |env| {
        let session = take_session(handle)?;
        let input_path = read_str(env, &input_path)?;
        let output_path = read_str(env, &output_path)?;
        let identity_id = read_str(env, &identity_id)?;
        let p12_path = read_str(env, &p12_path)?;
        let expected_hash = read_str(env, &expected_hash)?;
        let reason = opt_nonempty(read_str(env, &reason)?);
        let signer_name = opt_nonempty(read_str(env, &signer_name)?);
        let location = opt_nonempty(read_str(env, &location)?);
        let timestamp_url = opt_nonempty(read_str(env, &timestamp_url)?);
        let document_id = opt_nonempty(read_str(env, &document_id)?);

        let mut pw = read_secret(env, &password)?;
        let result = (|| {
            let pw_view =
                std::str::from_utf8(&pw).map_err(|_| AppError::Io("رمزعبور نامعتبر است".to_owned()))?;
            session.sign_pdf(
                std::path::Path::new(&input_path),
                std::path::Path::new(&output_path),
                &identity_id,
                std::path::Path::new(&p12_path),
                pw_view,
                &expected_hash,
                reason.as_deref(),
                signer_name.as_deref(),
                location.as_deref(),
                visible != 0,
                timestamp_url.as_deref(),
                document_id.as_deref(),
            )
        })();
        for byte in &mut pw {
            *byte = 0;
        }
        let signed = result.map_err(map_app)?;
        let value = serde_json::to_value(&signed)
            .map_err(|err| AppError::Io(format!("سریال‌سازی: {err}")))?;
        Ok(ok_json(value))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ir_payvand_Native_exportEvidence(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    pdf_path: JString,
    out_path: JString,
    document_id: JString,
) -> jstring {
    with_env_json(env, |env| {
        let session = take_session(handle)?;
        let pdf_path = read_str(env, &pdf_path)?;
        let out_path = read_str(env, &out_path)?;
        let document_id = opt_nonempty(read_str(env, &document_id)?);
        let evidence = session
            .export_evidence(
                std::path::Path::new(&pdf_path),
                std::path::Path::new(&out_path),
                document_id.as_deref(),
            )
            .map_err(map_app)?;
        let value = serde_json::to_value(&evidence)
            .map_err(|err| AppError::Io(format!("سریال‌سازی: {err}")))?;
        Ok(ok_json(value))
    })
}

/// Map a service error into the bridge's error type for `?`. The bridge
/// `AppError` is the only error type the JNI closures return.
fn map_app(err: AppError) -> AppError {
    err
}
