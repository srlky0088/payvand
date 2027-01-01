//! Metadata storage for Payvand documents.
//!
//! Phase 0/1 implementation: an in-memory store (tests, CLI demos) and a
//! JSON file store with atomic replace (write temp file in the same
//! directory, then rename; owner-only permissions on Unix). This keeps
//! the workspace buildable and testable offline with the standard
//! library only. JSON stores are single-writer by design: concurrent
//! processes can lose updates (each save is read-modify-write), so
//! multi-process deployments should use the SQLite store, whose
//! engine handles locking. The production SQLite store (`rusqlite`, bundled
//! engine, behind the opt-in `sqlite` feature) implements the same
//! [`DocumentStore`] port since Phase 1; the JSON format here remains
//! the portable on-disk shape and carries
//! metadata only — never document bodies in logs, passwords, or keys
//! (PDF bytes and P12 files remain user-controlled files).

mod json;

#[cfg(feature = "sqlite")]
mod sqlite;

#[cfg(feature = "sqlite")]
pub use sqlite::SqliteDocumentStore;
#[cfg(feature = "sqlite")]
pub use sqlite::SqliteTrustStore;

use json::JsonValue;
use payvand_application::{DocumentStore, IdentityRegistryStore, TrustStore};
use payvand_domain::{
    Document, DocumentKind, DocumentStatus, FinancialTerms, Participant, ParticipantRole,
    RegisteredIdentity, TrustLevel, TrustedContact,
};
use std::cell::RefCell;
use std::path::{Path, PathBuf};

const STORE_VERSION: i64 = 1;

// ---------------------------------------------------------------------------
// Document <-> JSON
// ---------------------------------------------------------------------------

fn kind_to_json(kind: &DocumentKind) -> JsonValue {
    gently_object(vec![
        ("key", JsonValue::Str(kind.key().to_owned())),
        (
            "custom",
            match kind.custom_name() {
                Some(name) => JsonValue::Str(name.to_owned()),
                None => JsonValue::Null,
            },
        ),
    ])
}

fn kind_from_json(value: &JsonValue) -> Option<DocumentKind> {
    let key = value.get("key")?.as_str()?;
    let custom = value.get("custom").and_then(JsonValue::as_str);
    Some(match key {
        "agreement" => DocumentKind::Agreement,
        "commitment" => DocumentKind::Commitment,
        "request" => DocumentKind::Request,
        "consent" => DocumentKind::Consent,
        "declaration" => DocumentKind::Declaration,
        "notice" => DocumentKind::Notice,
        "minutes" => DocumentKind::Minutes,
        "custom" => DocumentKind::Custom(custom?.to_owned()),
        _ => return None,
    })
}

fn role_to_json(role: &ParticipantRole) -> JsonValue {
    gently_object(vec![
        ("key", JsonValue::Str(role.key().to_owned())),
        (
            "custom",
            match role.custom_name() {
                Some(name) => JsonValue::Str(name.to_owned()),
                None => JsonValue::Null,
            },
        ),
    ])
}

fn role_from_json(value: &JsonValue) -> Option<ParticipantRole> {
    let key = value.get("key")?.as_str()?;
    let custom = value.get("custom").and_then(JsonValue::as_str);
    Some(match key {
        "author" => ParticipantRole::Author,
        "signer" => ParticipantRole::Signer,
        "witness" => ParticipantRole::Witness,
        "recipient" => ParticipantRole::Recipient,
        "custom" => ParticipantRole::Custom(custom?.to_owned()),
        _ => return None,
    })
}

fn gently_object(pairs: Vec<(&str, JsonValue)>) -> JsonValue {
    JsonValue::Object(
        pairs
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

#[must_use]
pub fn document_to_json(document: &Document) -> JsonValue {
    gently_object(vec![
        ("body", JsonValue::Str(document.body.clone())),
        (
            "content_sha256",
            match &document.content_sha256 {
                Some(hash) => JsonValue::Str(hash.clone()),
                None => JsonValue::Null,
            },
        ),
        ("created_unix", JsonValue::Number(document.created_unix)),
        (
            "financial_note",
            match &document.financial_note {
                Some(note) => JsonValue::Str(note.clone()),
                None => JsonValue::Null,
            },
        ),
        (
            "financial",
            match &document.financial {
                Some(terms) => gently_object(vec![
                    ("amount", JsonValue::Str(terms.amount.clone())),
                    ("currency", JsonValue::Str(terms.currency.clone())),
                    ("terms", JsonValue::Str(terms.terms.clone())),
                ]),
                None => JsonValue::Null,
            },
        ),
        ("id", JsonValue::Str(document.id.clone())),
        ("kind", kind_to_json(&document.kind)),
        ("language", JsonValue::Str(document.language.clone())),
        (
            "participants",
            JsonValue::Array(
                document
                    .participants
                    .iter()
                    .map(|p| {
                        gently_object(vec![
                            ("display_name", JsonValue::Str(p.display_name.clone())),
                            ("id", JsonValue::Str(p.id.clone())),
                            (
                                "identity_fingerprint",
                                match &p.identity_fingerprint {
                                    Some(fp) => JsonValue::Str(fp.clone()),
                                    None => JsonValue::Null,
                                },
                            ),
                            ("role", role_to_json(&p.role)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("revision", JsonValue::Number(i64::from(document.revision))),
        (
            "source_path",
            match &document.source_path {
                Some(path) => JsonValue::Str(path.clone()),
                None => JsonValue::Null,
            },
        ),
        ("status", JsonValue::Str(document.status.key().to_owned())),
        ("subject", JsonValue::Str(document.subject.clone())),
        ("title", JsonValue::Str(document.title.clone())),
    ])
}

#[must_use]
pub fn document_from_json(value: &JsonValue) -> Option<Document> {
    let participants = value
        .get("participants")?
        .as_array()?
        .iter()
        .map(|item| {
            Some(Participant {
                id: item.get("id")?.as_str()?.to_owned(),
                display_name: item.get("display_name")?.as_str()?.to_owned(),
                role: role_from_json(item.get("role")?)?,
                // Documents saved before fingerprints existed have none.
                identity_fingerprint: item
                    .get("identity_fingerprint")
                    .and_then(JsonValue::as_str)
                    .map(str::to_owned),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Document {
        id: value.get("id")?.as_str()?.to_owned(),
        title: value.get("title")?.as_str()?.to_owned(),
        subject: value
            .get("subject")?
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        kind: kind_from_json(value.get("kind")?)?,
        language: value
            .get("language")
            .and_then(JsonValue::as_str)
            .unwrap_or("fa")
            .to_owned(),
        body: value.get("body")?.as_str()?.to_owned(),
        participants,
        revision: value.get("revision")?.as_i64()?.try_into().ok()?,
        created_unix: value.get("created_unix")?.as_i64()?,
        financial_note: value
            .get("financial_note")
            .and_then(JsonValue::as_str)
            .map(ToOwned::to_owned),
        // Tolerant reader: a missing/malformed financial object
        // (older files, hand edits) degrades to "no financial
        // section" instead of dropping the whole document; the
        // domain constructor re-applies the all-blank rule.
        financial: value.get("financial").and_then(|financial| {
            FinancialTerms::new(
                financial
                    .get("amount")
                    .and_then(JsonValue::as_str)
                    .unwrap_or_default(),
                financial
                    .get("currency")
                    .and_then(JsonValue::as_str)
                    .unwrap_or_default(),
                financial
                    .get("terms")
                    .and_then(JsonValue::as_str)
                    .unwrap_or_default(),
            )
            .ok()
        }),
        status: value
            .get("status")
            .and_then(JsonValue::as_str)
            .and_then(DocumentStatus::from_key)
            .unwrap_or(DocumentStatus::Draft),
        source_path: value
            .get("source_path")
            .and_then(JsonValue::as_str)
            .map(ToOwned::to_owned),
        content_sha256: value
            .get("content_sha256")
            .and_then(JsonValue::as_str)
            .map(ToOwned::to_owned),
    })
}

// ---------------------------------------------------------------------------
// Stores
// ---------------------------------------------------------------------------

/// Process-local store for tests and demos.
#[derive(Debug, Default)]
pub struct InMemoryDocumentStore {
    documents: RefCell<Vec<Document>>,
}

impl InMemoryDocumentStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl DocumentStore for InMemoryDocumentStore {
    fn save_document(&self, document: &Document) -> Result<(), String> {
        let mut documents = self.documents.borrow_mut();
        if let Some(existing) = documents.iter_mut().find(|d| d.id == document.id) {
            *existing = document.clone();
        } else {
            documents.push(document.clone());
        }
        Ok(())
    }

    fn load_document(&self, id: &str) -> Result<Option<Document>, String> {
        Ok(self.documents.borrow().iter().find(|d| d.id == id).cloned())
    }

    fn list_documents(&self) -> Result<Vec<Document>, String> {
        Ok(self.documents.borrow().clone())
    }
}

/// JSON file store: `{"version":1,"documents":[...]}` written atomically.
#[derive(Debug, Clone)]
pub struct JsonFileDocumentStore {
    path: PathBuf,
}

impl JsonFileDocumentStore {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read_all(&self) -> Result<Vec<Document>, String> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let text = std::fs::read_to_string(&self.path)
            .map_err(|err| format!("cannot read metadata store: {err}"))?;
        if text.trim().is_empty() {
            return Ok(Vec::new());
        }
        let parsed = json::parse(&text).ok_or("metadata store is not valid JSON")?;
        let documents = parsed
            .get("documents")
            .and_then(JsonValue::as_array)
            .ok_or("metadata store has no documents array")?;
        documents
            .iter()
            .map(|item| {
                document_from_json(item)
                    .ok_or_else(|| "metadata store has a malformed document".to_owned())
            })
            .collect()
    }

    fn write_all(&self, documents: &[Document]) -> Result<(), String> {
        let root = gently_object(vec![
            (
                "documents",
                JsonValue::Array(documents.iter().map(document_to_json).collect()),
            ),
            ("version", JsonValue::Number(STORE_VERSION)),
        ]);
        let text = root.to_json_string();
        let parent = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create metadata directory: {err}"))?;
        // Unique per call: threads of one process must not share a temp file,
        // or one thread's rename moves another thread's pending write.
        static NEXT_TMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let unique = NEXT_TMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp_path = parent.join(format!(
            ".payvand-metadata.{}.{unique}.tmp",
            std::process::id()
        ));
        write_with_owner_only_permissions(&tmp_path, &text)?;
        if let Err(err) = std::fs::rename(&tmp_path, &self.path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!("cannot replace metadata store: {err}"));
        }
        Ok(())
    }
}

fn write_with_owner_only_permissions(path: &Path, text: &str) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        use std::os::unix::fs::PermissionsExt as _;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|err| format!("cannot create metadata store: {err}"))?;
        file.write_all(text.as_bytes())
            .map_err(|err| format!("cannot write metadata store: {err}"))?;
        // `mode(0o600)` only applies at creation; enforce owner-only
        // access even if a stale temp file with wider permissions
        // was reused.
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, text).map_err(|err| format!("cannot write metadata store: {err}"))
    }
}

impl DocumentStore for JsonFileDocumentStore {
    fn save_document(&self, document: &Document) -> Result<(), String> {
        let mut documents = self.read_all()?;
        if let Some(existing) = documents.iter_mut().find(|d| d.id == document.id) {
            *existing = document.clone();
        } else {
            documents.push(document.clone());
        }
        self.write_all(&documents)
    }

    fn load_document(&self, id: &str) -> Result<Option<Document>, String> {
        Ok(self.read_all()?.into_iter().find(|d| d.id == id))
    }

    fn list_documents(&self) -> Result<Vec<Document>, String> {
        self.read_all()
    }
}

// ---------------------------------------------------------------------------
// TrustedContact <-> JSON
// ---------------------------------------------------------------------------

pub(crate) fn contact_to_json(contact: &TrustedContact) -> JsonValue {
    gently_object(vec![
        ("created_unix", JsonValue::Number(contact.created_unix)),
        (
            "fingerprint_sha256_hex",
            JsonValue::Str(contact.fingerprint_sha256_hex.clone()),
        ),
        ("note", JsonValue::Str(contact.note.clone())),
        ("subject_name", JsonValue::Str(contact.subject_name.clone())),
        ("trust", JsonValue::Str(contact.trust.key().to_owned())),
    ])
}

pub(crate) fn contact_from_json(value: &JsonValue) -> Option<TrustedContact> {
    TrustedContact::new(
        value.get("fingerprint_sha256_hex")?.as_str()?.to_owned(),
        value.get("subject_name")?.as_str()?.to_owned(),
        TrustLevel::from_key(value.get("trust")?.as_str()?)?,
        value.get("note")?.as_str().unwrap_or_default(),
        value.get("created_unix")?.as_i64()?,
    )
    .ok()
}

/// Process-local trusted-contact store for tests and demos.
#[derive(Debug, Default)]
pub struct InMemoryTrustStore {
    contacts: RefCell<Vec<TrustedContact>>,
}

impl InMemoryTrustStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl TrustStore for InMemoryTrustStore {
    fn save_contact(&self, contact: &TrustedContact) -> Result<(), String> {
        let mut contacts = self.contacts.borrow_mut();
        if let Some(existing) = contacts
            .iter_mut()
            .find(|existing| existing.fingerprint_sha256_hex == contact.fingerprint_sha256_hex)
        {
            *existing = contact.clone();
        } else {
            contacts.push(contact.clone());
        }
        Ok(())
    }

    fn load_contact(&self, fingerprint_sha256_hex: &str) -> Result<Option<TrustedContact>, String> {
        Ok(self
            .contacts
            .borrow()
            .iter()
            .find(|contact| {
                contact
                    .fingerprint_sha256_hex
                    .eq_ignore_ascii_case(fingerprint_sha256_hex)
            })
            .cloned())
    }

    fn list_contacts(&self) -> Result<Vec<TrustedContact>, String> {
        Ok(self.contacts.borrow().clone())
    }

    fn delete_contact(&self, fingerprint_sha256_hex: &str) -> Result<(), String> {
        self.contacts.borrow_mut().retain(|contact| {
            !contact
                .fingerprint_sha256_hex
                .eq_ignore_ascii_case(fingerprint_sha256_hex)
        });
        Ok(())
    }
}

/// JSON file trusted-contact store: `{"version":1,"contacts":[...]}`
/// written atomically with owner-only permissions.
#[derive(Debug, Clone)]
pub struct JsonFileTrustStore {
    path: PathBuf,
}

impl JsonFileTrustStore {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read_all(&self) -> Result<Vec<TrustedContact>, String> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let text = std::fs::read_to_string(&self.path)
            .map_err(|err| format!("cannot read trust store: {err}"))?;
        if text.trim().is_empty() {
            return Ok(Vec::new());
        }
        let parsed = json::parse(&text).ok_or("trust store is not valid JSON")?;
        let contacts = parsed
            .get("contacts")
            .and_then(JsonValue::as_array)
            .ok_or("trust store has no contacts array")?;
        contacts
            .iter()
            .map(|item| {
                contact_from_json(item)
                    .ok_or_else(|| "trust store has a malformed contact".to_owned())
            })
            .collect()
    }

    fn write_all(&self, contacts: &[TrustedContact]) -> Result<(), String> {
        let root = gently_object(vec![
            (
                "contacts",
                JsonValue::Array(contacts.iter().map(contact_to_json).collect()),
            ),
            ("version", JsonValue::Number(STORE_VERSION)),
        ]);
        let text = root.to_json_string();
        let parent = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create trust store directory: {err}"))?;
        static NEXT_TMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let unique = NEXT_TMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp_path = parent.join(format!(
            ".payvand-trust.{}.{unique}.tmp",
            std::process::id()
        ));
        write_with_owner_only_permissions(&tmp_path, &text)?;
        if let Err(err) = std::fs::rename(&tmp_path, &self.path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!("cannot replace trust store: {err}"));
        }
        Ok(())
    }
}

impl TrustStore for JsonFileTrustStore {
    fn save_contact(&self, contact: &TrustedContact) -> Result<(), String> {
        let mut contacts = self.read_all()?;
        if let Some(existing) = contacts
            .iter_mut()
            .find(|existing| existing.fingerprint_sha256_hex == contact.fingerprint_sha256_hex)
        {
            *existing = contact.clone();
        } else {
            contacts.push(contact.clone());
        }
        self.write_all(&contacts)
    }

    fn load_contact(&self, fingerprint_sha256_hex: &str) -> Result<Option<TrustedContact>, String> {
        Ok(self.read_all()?.into_iter().find(|contact| {
            contact
                .fingerprint_sha256_hex
                .eq_ignore_ascii_case(fingerprint_sha256_hex)
        }))
    }

    fn list_contacts(&self) -> Result<Vec<TrustedContact>, String> {
        self.read_all()
    }

    fn delete_contact(&self, fingerprint_sha256_hex: &str) -> Result<(), String> {
        let mut contacts = self.read_all()?;
        contacts.retain(|contact| {
            !contact
                .fingerprint_sha256_hex
                .eq_ignore_ascii_case(fingerprint_sha256_hex)
        });
        self.write_all(&contacts)
    }
}

// ---------------------------------------------------------------------------
// RegisteredIdentity <-> JSON
// ---------------------------------------------------------------------------

pub(crate) fn identity_to_json(identity: &RegisteredIdentity) -> JsonValue {
    gently_object(vec![
        ("created_unix", JsonValue::Number(identity.created_unix)),
        (
            "fingerprint_sha256_hex",
            JsonValue::Str(identity.fingerprint_sha256_hex.clone()),
        ),
        ("id", JsonValue::Str(identity.id.clone())),
        ("p12_path", JsonValue::Str(identity.p12_path.clone())),
        (
            "subject_name",
            JsonValue::Str(identity.subject_name.clone()),
        ),
    ])
}

pub(crate) fn identity_from_json(value: &JsonValue) -> Option<RegisteredIdentity> {
    RegisteredIdentity::new(
        value.get("id")?.as_str()?.to_owned(),
        value.get("subject_name")?.as_str()?.to_owned(),
        value.get("fingerprint_sha256_hex")?.as_str()?.to_owned(),
        value.get("p12_path")?.as_str()?.to_owned(),
        value.get("created_unix")?.as_i64()?,
    )
    .ok()
}

/// Process-local identity registry for tests and demos.
#[derive(Debug, Default)]
pub struct InMemoryIdentityRegistry {
    identities: RefCell<Vec<RegisteredIdentity>>,
}

impl InMemoryIdentityRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl IdentityRegistryStore for InMemoryIdentityRegistry {
    fn save_identity(&self, identity: &RegisteredIdentity) -> Result<(), String> {
        let mut identities = self.identities.borrow_mut();
        if let Some(existing) = identities
            .iter_mut()
            .find(|existing| existing.id == identity.id)
        {
            *existing = identity.clone();
        } else {
            identities.push(identity.clone());
        }
        Ok(())
    }

    fn load_identity(&self, id: &str) -> Result<Option<RegisteredIdentity>, String> {
        Ok(self
            .identities
            .borrow()
            .iter()
            .find(|i| i.id == id)
            .cloned())
    }

    fn list_identities(&self) -> Result<Vec<RegisteredIdentity>, String> {
        Ok(self.identities.borrow().clone())
    }

    fn delete_identity(&self, id: &str) -> Result<(), String> {
        self.identities.borrow_mut().retain(|i| i.id != id);
        Ok(())
    }
}

/// JSON file identity registry: `{"version":1,"identities":[...]}`,
/// written atomically with owner-only permissions. Public metadata
/// only — never key material or passwords.
#[derive(Debug, Clone)]
pub struct JsonFileIdentityRegistry {
    path: PathBuf,
}

impl JsonFileIdentityRegistry {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read_all(&self) -> Result<Vec<RegisteredIdentity>, String> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let text = std::fs::read_to_string(&self.path)
            .map_err(|err| format!("cannot read identity registry: {err}"))?;
        if text.trim().is_empty() {
            return Ok(Vec::new());
        }
        let parsed = json::parse(&text).ok_or("identity registry is not valid JSON")?;
        let identities = parsed
            .get("identities")
            .and_then(JsonValue::as_array)
            .ok_or("identity registry has no identities array")?;
        identities
            .iter()
            .map(|item| {
                identity_from_json(item)
                    .ok_or_else(|| "identity registry has a malformed identity".to_owned())
            })
            .collect()
    }

    fn write_all(&self, identities: &[RegisteredIdentity]) -> Result<(), String> {
        let root = gently_object(vec![
            (
                "identities",
                JsonValue::Array(identities.iter().map(identity_to_json).collect()),
            ),
            ("version", JsonValue::Number(STORE_VERSION)),
        ]);
        let text = root.to_json_string();
        let parent = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create identity registry directory: {err}"))?;
        // Unique per write: threads of one process must never share a temp name.
        static NEXT_TMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let unique = NEXT_TMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp_path = parent.join(format!(
            ".payvand-identities.{}.{unique}.tmp",
            std::process::id()
        ));
        write_with_owner_only_permissions(&tmp_path, &text)?;
        if let Err(err) = std::fs::rename(&tmp_path, &self.path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!("cannot replace identity registry: {err}"));
        }
        Ok(())
    }
}

impl IdentityRegistryStore for JsonFileIdentityRegistry {
    fn save_identity(&self, identity: &RegisteredIdentity) -> Result<(), String> {
        let mut identities = self.read_all()?;
        if let Some(existing) = identities.iter_mut().find(|i| i.id == identity.id) {
            *existing = identity.clone();
        } else {
            identities.push(identity.clone());
        }
        self.write_all(&identities)
    }

    fn load_identity(&self, id: &str) -> Result<Option<RegisteredIdentity>, String> {
        Ok(self.read_all()?.into_iter().find(|i| i.id == id))
    }

    fn list_identities(&self) -> Result<Vec<RegisteredIdentity>, String> {
        self.read_all()
    }

    fn delete_identity(&self, id: &str) -> Result<(), String> {
        let mut identities = self.read_all()?;
        identities.retain(|i| i.id != id);
        self.write_all(&identities)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use payvand_domain::TrustLevel;

    fn sample_contact() -> TrustedContact {
        TrustedContact::new(
            "AB".repeat(32),
            "علی رضایی",
            TrustLevel::FingerprintMatched,
            "مقایسه حضوری",
            1_700_000_000,
        )
        .unwrap()
    }

    #[test]
    fn trust_contact_json_roundtrips_and_normalizes_case() {
        let contact = sample_contact();
        assert_eq!(contact.fingerprint_sha256_hex, "ab".repeat(32));
        let value = contact_to_json(&contact);
        assert_eq!(contact_from_json(&value), Some(contact));
    }

    #[test]
    fn in_memory_trust_store_crud() {
        let store = InMemoryTrustStore::new();
        let contact = sample_contact();
        store.save_contact(&contact).unwrap();
        assert_eq!(
            store.load_contact(&"ab".repeat(32)).unwrap(),
            Some(contact.clone())
        );
        store.delete_contact(&"AB".repeat(32)).unwrap();
        assert_eq!(store.load_contact(&"ab".repeat(32)).unwrap(), None);
        assert_eq!(store.list_contacts().unwrap(), Vec::new());
    }

    #[test]
    fn json_trust_store_persists_atomically() {
        let dir = std::env::temp_dir().join(format!("payvand-trust-test-{}", std::process::id()));
        let path = dir.join("trust.json");
        let store = JsonFileTrustStore::new(&path);
        let contact = sample_contact();
        store.save_contact(&contact).unwrap();
        assert_eq!(
            JsonFileTrustStore::new(&path)
                .load_contact(&contact.fingerprint_sha256_hex)
                .unwrap(),
            Some(contact)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn sample_document() -> Document {
        Document::new(
            "doc-1",
            "قرارداد «همکاری»",
            "موضوع: سند نمونه",
            DocumentKind::Agreement,
            "«طرفین» توافق کردند؛ متن آزمایشی با نیم‌فاصله و \"نقل‌قول\".",
            vec![
                Participant::new("p1", "علی رضایی", ParticipantRole::Signer)
                    .unwrap()
                    .with_identity_fingerprint(&"ab".repeat(32))
                    .unwrap(),
                Participant::new("p2", "شرکت ABC", ParticipantRole::Author).unwrap(),
            ],
            1_700_000_000,
        )
        .unwrap()
    }

    #[test]
    fn in_memory_upsert_replaces_by_id() {
        let store = InMemoryDocumentStore::new();
        store.save_document(&sample_document()).unwrap();
        let mut updated = sample_document();
        updated.revision = 2;
        store.save_document(&updated).unwrap();
        assert_eq!(store.list_documents().unwrap().len(), 1);
        assert_eq!(store.load_document("doc-1").unwrap().unwrap().revision, 2);
        assert!(store.load_document("nope").unwrap().is_none());
    }

    #[test]
    fn document_json_roundtrips_persian_and_zwnj() {
        let document = sample_document();
        let json = document_to_json(&document).to_json_string();
        let parsed = json::parse(&json).unwrap();
        assert_eq!(document_from_json(&parsed), Some(document));
    }

    #[test]
    fn document_json_roundtrips_financial_terms() {
        let mut document = sample_document();
        document.financial =
            Some(FinancialTerms::new("۵۰٬۰۰۰ تومان", "IRR", "تسویه نقدی").unwrap());
        let json = document_to_json(&document).to_json_string();
        let parsed = json::parse(&json).unwrap();
        assert_eq!(document_from_json(&parsed), Some(document));
    }

    #[test]
    fn document_json_tolerates_malformed_financial_section() {
        // A malformed financial object degrades to None instead of
        // dropping the whole document.
        let mut value = document_to_json(&sample_document());
        let JsonValue::Object(pairs) = &mut value else {
            panic!("document JSON must be an object");
        };
        pairs.retain(|(key, _)| key != "financial");
        pairs.push((
            "financial".to_owned(),
            JsonValue::Object(vec![("amount".to_owned(), JsonValue::Number(42))]),
        ));
        let parsed = document_from_json(&value).expect("document survives");
        assert_eq!(parsed.financial, None);

        // All-blank stored values also degrade to None.
        let mut blanks = document_to_json(&sample_document());
        let JsonValue::Object(blanks_pairs) = &mut blanks else {
            panic!("document JSON must be an object");
        };
        blanks_pairs.retain(|(key, _)| key != "financial");
        blanks_pairs.push((
            "financial".to_owned(),
            JsonValue::Object(vec![
                ("amount".to_owned(), JsonValue::Str("  ".to_owned())),
                ("currency".to_owned(), JsonValue::Str(String::new())),
                ("terms".to_owned(), JsonValue::Str(String::new())),
            ]),
        ));
        assert_eq!(document_from_json(&blanks).map(|d| d.financial), Some(None));
    }

    fn sample_identity() -> RegisteredIdentity {
        RegisteredIdentity::new(
            "signer-1",
            "علی رضایی",
            "AB".repeat(32),
            "/home/user/keys/signer-1.p12",
            1_700_000_000,
        )
        .unwrap()
    }

    #[test]
    fn identity_registry_crud_in_memory_and_json_file() {
        let identity = sample_identity();
        let memory = InMemoryIdentityRegistry::new();
        memory.save_identity(&identity).unwrap();
        assert_eq!(
            memory.load_identity("signer-1").unwrap(),
            Some(identity.clone())
        );
        assert_eq!(memory.list_identities().unwrap().len(), 1);
        memory.delete_identity("signer-1").unwrap();
        assert_eq!(memory.load_identity("signer-1").unwrap(), None);

        let dir =
            std::env::temp_dir().join(format!("payvand-identity-test-{}", std::process::id()));
        let path = dir.join("identities.json");
        let _ = std::fs::remove_dir_all(&dir);
        let store = JsonFileIdentityRegistry::new(&path);
        store.save_identity(&identity).unwrap();
        assert_eq!(
            JsonFileIdentityRegistry::new(&path)
                .load_identity("signer-1")
                .unwrap(),
            Some(identity)
        );
        assert!(!dir.join(".payvand-identities.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn json_file_store_persists_atomically() {
        let dir = std::env::temp_dir().join(format!("payvand-storage-test-{}", std::process::id()));
        let path = dir.join("metadata.json");
        let _ = std::fs::remove_dir_all(&dir);
        let store = JsonFileDocumentStore::new(&path);
        store.save_document(&sample_document()).unwrap();
        let reopened = JsonFileDocumentStore::new(&path);
        let loaded = reopened.load_document("doc-1").unwrap().unwrap();
        assert_eq!(loaded.title, "قرارداد «همکاری»");
        assert_eq!(loaded.participants.len(), 2);
        assert_eq!(
            loaded.participants[0].identity_fingerprint.as_deref(),
            Some("ab".repeat(32).as_str())
        );
        assert_eq!(loaded.participants[1].identity_fingerprint, None);
        // Temp file must not linger after the atomic rename.
        assert!(!dir.join(".payvand-metadata.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
