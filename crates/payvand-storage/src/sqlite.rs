//! SQLite-backed [`DocumentStore`] (Phase 1).
//!
//! Metadata lives in a single `documents` table; the full document
//! payload is stored as the same canonical JSON the file store
//! writes, so both stores share one serialization. The store holds
//! document metadata only — never passwords, keys, or PDF bytes
//! (those remain user-controlled files).

use payvand_application::{DocumentStore, TrustStore};
use payvand_domain::{Document, TrustedContact};
use rusqlite::{Connection, OptionalExtension, params};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
PRAGMA busy_timeout = 5000;
PRAGMA user_version = 2;
CREATE TABLE IF NOT EXISTS documents (
    id TEXT PRIMARY KEY,
    created_unix INTEGER NOT NULL,
    payload TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_documents_created
    ON documents (created_unix, id);
CREATE TABLE IF NOT EXISTS trusted_contacts (
    fingerprint TEXT PRIMARY KEY,
    payload TEXT NOT NULL
);
";

/// SQLite file store implementing the same port as the JSON store.
pub struct SqliteDocumentStore {
    path: PathBuf,
    connection: Mutex<Connection>,
}

impl SqliteDocumentStore {
    /// Open (creating if needed) the store at `path`, creating parent
    /// directories and the schema.
    ///
    /// # Errors
    /// Returns a message when the database cannot be opened or the
    /// schema cannot be created. Messages never contain document data.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("cannot create metadata directory: {err}"))?;
        }
        let connection = Connection::open(&path)
            .map_err(|err| format!("cannot open metadata database: {err}"))?;
        connection
            .execute_batch(SCHEMA)
            .map_err(|err| format!("cannot initialize metadata database: {err}"))?;
        Ok(Self {
            path,
            connection: Mutex::new(connection),
        })
    }

    /// Database file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, String> {
        self.connection
            .lock()
            .map_err(|_| "metadata database lock poisoned".to_owned())
    }
}

impl fmt::Debug for SqliteDocumentStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SqliteDocumentStore")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

fn parse_payload(payload: &str) -> Result<Document, String> {
    let parsed = crate::json::parse(payload)
        .ok_or_else(|| "metadata database has malformed JSON".to_owned())?;
    crate::document_from_json(&parsed)
        .ok_or_else(|| "metadata database has a malformed document".to_owned())
}

impl DocumentStore for SqliteDocumentStore {
    fn save_document(&self, document: &Document) -> Result<(), String> {
        let payload = crate::document_to_json(document).to_json_string();
        let connection = self.lock()?;
        connection
            .execute(
                "INSERT INTO documents (id, created_unix, payload) VALUES (?1, ?2, ?3)
                 ON CONFLICT(id) DO UPDATE SET
                     created_unix = excluded.created_unix,
                     payload = excluded.payload",
                params![document.id, document.created_unix, payload],
            )
            .map_err(|err| format!("cannot save document metadata: {err}"))?;
        Ok(())
    }

    fn load_document(&self, id: &str) -> Result<Option<Document>, String> {
        let connection = self.lock()?;
        let payload: Option<String> = connection
            .query_row(
                "SELECT payload FROM documents WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| format!("cannot load document metadata: {err}"))?;
        payload.map(|p| parse_payload(&p)).transpose()
    }

    fn list_documents(&self) -> Result<Vec<Document>, String> {
        let connection = self.lock()?;
        let mut statement = connection
            .prepare("SELECT payload FROM documents ORDER BY created_unix ASC, id ASC")
            .map_err(|err| format!("cannot list document metadata: {err}"))?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|err| format!("cannot list document metadata: {err}"))?;
        let mut documents = Vec::new();
        for row in rows {
            let payload = row.map_err(|err| format!("cannot read document metadata row: {err}"))?;
            documents.push(parse_payload(&payload)?);
        }
        Ok(documents)
    }
}

/// SQLite-backed [`TrustStore`]: contacts as JSON payloads in a
/// `trusted_contacts` table (schema v2). Can share the database file
/// with [`SqliteDocumentStore`].
pub struct SqliteTrustStore {
    path: PathBuf,
    connection: Mutex<Connection>,
}

impl SqliteTrustStore {
    /// Open (creating if needed) the store at `path`, creating parent
    /// directories and the schema.
    ///
    /// # Errors
    /// Returns a message when the database cannot be opened or the
    /// schema cannot be created. Messages never contain contact data.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("cannot create metadata directory: {err}"))?;
        }
        let connection = Connection::open(&path)
            .map_err(|err| format!("cannot open metadata database: {err}"))?;
        connection
            .execute_batch(SCHEMA)
            .map_err(|err| format!("cannot initialize metadata database: {err}"))?;
        Ok(Self {
            path,
            connection: Mutex::new(connection),
        })
    }

    /// Database file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, String> {
        self.connection
            .lock()
            .map_err(|_| "metadata database lock poisoned".to_owned())
    }
}

impl fmt::Debug for SqliteTrustStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SqliteTrustStore")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

fn parse_contact_payload(payload: &str) -> Result<TrustedContact, String> {
    let parsed = crate::json::parse(payload)
        .ok_or_else(|| "metadata database has malformed JSON".to_owned())?;
    crate::contact_from_json(&parsed)
        .ok_or_else(|| "metadata database has a malformed trusted contact".to_owned())
}

impl TrustStore for SqliteTrustStore {
    fn save_contact(&self, contact: &TrustedContact) -> Result<(), String> {
        let payload = crate::contact_to_json(contact).to_json_string();
        let connection = self.lock()?;
        connection
            .execute(
                "INSERT INTO trusted_contacts (fingerprint, payload) VALUES (?1, ?2)
                 ON CONFLICT(fingerprint) DO UPDATE SET
                     payload = excluded.payload",
                params![contact.fingerprint_sha256_hex, payload],
            )
            .map_err(|err| format!("cannot save trusted contact: {err}"))?;
        Ok(())
    }

    fn load_contact(&self, fingerprint_sha256_hex: &str) -> Result<Option<TrustedContact>, String> {
        let connection = self.lock()?;
        let payload: Option<String> = connection
            .query_row(
                "SELECT payload FROM trusted_contacts WHERE fingerprint = ?1",
                params![fingerprint_sha256_hex.to_ascii_lowercase()],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| format!("cannot load trusted contact: {err}"))?;
        payload.map(|p| parse_contact_payload(&p)).transpose()
    }

    fn list_contacts(&self) -> Result<Vec<TrustedContact>, String> {
        let connection = self.lock()?;
        let mut statement = connection
            .prepare("SELECT payload FROM trusted_contacts ORDER BY fingerprint ASC")
            .map_err(|err| format!("cannot list trusted contacts: {err}"))?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|err| format!("cannot list trusted contacts: {err}"))?;
        let mut contacts = Vec::new();
        for row in rows {
            let payload = row.map_err(|err| format!("cannot read trusted contact row: {err}"))?;
            contacts.push(parse_contact_payload(&payload)?);
        }
        Ok(contacts)
    }

    fn delete_contact(&self, fingerprint_sha256_hex: &str) -> Result<(), String> {
        let connection = self.lock()?;
        connection
            .execute(
                "DELETE FROM trusted_contacts WHERE fingerprint = ?1",
                params![fingerprint_sha256_hex.to_ascii_lowercase()],
            )
            .map_err(|err| format!("cannot delete trusted contact: {err}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use payvand_domain::{DocumentKind, Participant, ParticipantRole};

    fn sample_document(id: &str, created_unix: i64) -> Document {
        Document::new(
            id,
            "قرارداد «همکاری»",
            "موضوع: سند نمونه",
            DocumentKind::Agreement,
            "«طرفین» توافق کردند؛ متن آزمایشی با نیم‌فاصله.",
            vec![
                Participant::new("p1", "علی رضایی", ParticipantRole::Signer).unwrap(),
                Participant::new("p2", "شرکت ABC", ParticipantRole::Author).unwrap(),
            ],
            created_unix,
        )
        .unwrap()
    }

    fn test_path(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("payvand-sqlite-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("nested/metadata.db")
    }

    #[test]
    fn sqlite_roundtrips_persian_upsert_and_order() {
        let path = test_path("roundtrip");
        let store = SqliteDocumentStore::open(&path).unwrap();
        let later = sample_document("doc-2", 1_700_000_100);
        let earlier = sample_document("doc-1", 1_700_000_000);
        store.save_document(&later).unwrap();
        store.save_document(&earlier).unwrap();

        // Upsert replaces by id instead of duplicating.
        let mut updated = sample_document("doc-1", 1_700_000_000);
        updated.revision = 2;
        store.save_document(&updated).unwrap();

        let listed = store.list_documents().unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, "doc-1");
        assert_eq!(listed[0].revision, 2);
        assert_eq!(listed[1].id, "doc-2");

        let loaded = store.load_document("doc-1").unwrap().unwrap();
        assert_eq!(loaded.title, "قرارداد «همکاری»");
        assert_eq!(loaded.participants.len(), 2);
        assert!(store.load_document("missing").unwrap().is_none());

        let dir = path.parent().unwrap().parent().unwrap().to_owned();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sqlite_persists_across_reopen() {
        let path = test_path("reopen");
        {
            let store = SqliteDocumentStore::open(&path).unwrap();
            store
                .save_document(&sample_document("doc-9", 1_700_000_500))
                .unwrap();
        }
        let reopened = SqliteDocumentStore::open(&path).unwrap();
        let loaded = reopened.load_document("doc-9").unwrap().unwrap();
        assert_eq!(loaded.created_unix, 1_700_000_500);

        let dir = path.parent().unwrap().parent().unwrap().to_owned();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sqlite_trust_store_roundtrips_and_shares_schema() {
        use payvand_domain::TrustLevel;
        let path = test_path("trust");
        let contact = TrustedContact::new(
            "cd".repeat(32),
            "مخاطب نمونه",
            TrustLevel::FingerprintMatched,
            "",
            1_700_000_600,
        )
        .unwrap();
        {
            let store = SqliteTrustStore::open(&path).unwrap();
            store.save_contact(&contact).unwrap();
        }
        // Reopen (schema v2 on an existing file) and load.
        let reopened = SqliteTrustStore::open(&path).unwrap();
        assert_eq!(
            reopened.load_contact(&"CD".repeat(32)).unwrap(),
            Some(contact.clone())
        );
        assert_eq!(reopened.list_contacts().unwrap(), vec![contact]);
        reopened.delete_contact(&"cd".repeat(32)).unwrap();
        assert_eq!(reopened.list_contacts().unwrap(), Vec::new());

        let dir = path.parent().unwrap().parent().unwrap().to_owned();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
