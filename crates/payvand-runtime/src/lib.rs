//! Shared composition root used by the native frontends.
//!
//! The platform UIs never implement document rules or touch JSON storage
//! directly. They call this layer, which delegates product operations to
//! the existing application use-cases and adapters.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use payvand_application::{CreateDocument, ListDocuments, ListIdentities};
use payvand_domain::{Document, DocumentKind, Participant};
use payvand_localization::{kind_label, status_label};
use payvand_storage::{JsonFileDocumentStore, JsonFileIdentityRegistry};

/// Persistent local paths for metadata only. PDFs and encrypted P12 files
/// remain user-controlled files outside these JSON registries.
pub struct PayvandRuntime {
    data_dir: PathBuf,
    documents: JsonFileDocumentStore,
    identities: JsonFileIdentityRegistry,
}

impl PayvandRuntime {
    /// Open a local data directory. No network activity is performed.
    ///
    /// # Errors
    /// Returns an error if the directory cannot be created or the local stores
    /// cannot be initialized.
    pub fn open(data_dir: impl Into<PathBuf>) -> Result<Self, String> {
        let data_dir = data_dir.into();
        std::fs::create_dir_all(&data_dir)
            .map_err(|_| "cannot create Payvand data directory".to_owned())?;

        let documents = JsonFileDocumentStore::new(data_dir.join("documents.json"));
        let identities = JsonFileIdentityRegistry::new(data_dir.join("identities.json"));

        Ok(Self {
            data_dir,
            documents,
            identities,
        })
    }

    /// Data directory owned by this runtime instance.
    #[must_use]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Create a general-purpose document through the application use-case.
    ///
    /// # Errors
    /// Returns an error if the kind is unsupported, the domain document fails
    /// validation, an identifier/time value cannot be created, or persistence fails.
    pub fn create_document(
        &self,
        title: &str,
        subject: &str,
        body: &str,
        kind_key: &str,
    ) -> Result<Document, String> {
        let kind = parse_document_kind(kind_key)?;
        let id = new_document_id()?;
        let created_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "system clock is before the Unix epoch".to_owned())?
            .as_secs()
            .try_into()
            .map_err(|_| "system clock value is out of range".to_owned())?;

        let document = Document::new(
            id,
            title,
            subject,
            kind,
            body,
            Vec::<Participant>::new(),
            created_unix,
        )
        .map_err(|_| "document validation failed".to_owned())?;

        CreateDocument {
            store: &self.documents,
        }
        .execute(document)
        .map_err(|_| "cannot save document metadata".to_owned())
    }

    /// List documents through the application use-case.
    ///
    /// # Errors
    /// Returns an error if the document metadata store cannot be read.
    pub fn list_documents(&self) -> Result<Vec<Document>, String> {
        ListDocuments {
            store: &self.documents,
        }
        .execute()
    }

    /// A compact Persian summary for simple native list controls.
    ///
    /// # Errors
    /// Returns an error if the document metadata store cannot be read.
    pub fn documents_summary(&self) -> Result<String, String> {
        let documents = self.list_documents()?;
        if documents.is_empty() {
            return Ok("هنوز سندی ایجاد نشده است.".to_owned());
        }

        let mut output = String::new();
        for document in documents.iter().rev() {
            let _ = writeln!(
                output,
                "{}  |  {}  |  {}",
                document.title,
                kind_label(&document.kind),
                status_label(document.status)
            );
        }
        Ok(output.trim_end().to_owned())
    }

    /// List registered public identity metadata using the application use-case.
    ///
    /// # Errors
    /// Returns an error if the local identity registry cannot be read.
    pub fn list_identities(&self) -> Result<usize, String> {
        let identities = ListIdentities {
            store: &self.identities,
        }
        .execute()
        .map_err(|_| "cannot read identity registry".to_owned())?;
        Ok(identities.len())
    }
}

fn parse_document_kind(value: &str) -> Result<DocumentKind, String> {
    match value {
        "agreement" => Ok(DocumentKind::Agreement),
        "commitment" => Ok(DocumentKind::Commitment),
        "request" => Ok(DocumentKind::Request),
        "consent" => Ok(DocumentKind::Consent),
        "declaration" => Ok(DocumentKind::Declaration),
        "notice" => Ok(DocumentKind::Notice),
        "minutes" => Ok(DocumentKind::Minutes),
        "other" => Ok(DocumentKind::Custom("سایر".to_owned())),
        _ => Err("unsupported document type".to_owned()),
    }
}

fn new_document_id() -> Result<String, String> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| "cannot generate document identifier".to_owned())?;
    let mut value = String::with_capacity(36);
    value.push_str("doc-");
    for byte in bytes {
        let _ = write!(value, "{byte:02x}");
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_and_list_documents_uses_persistent_application_store() {
        let unique = new_document_id().unwrap();
        let dir = std::env::temp_dir().join(format!("payvand-runtime-{unique}"));
        let runtime = PayvandRuntime::open(&dir).unwrap();

        let created = runtime
            .create_document("قرارداد همکاری", "موضوع آزمایشی", "متن سند", "agreement")
            .unwrap();
        assert_eq!(created.kind, DocumentKind::Agreement);
        assert!(created.id.starts_with("doc-"));
        assert_eq!(runtime.list_documents().unwrap().len(), 1);

        drop(runtime);
        let reopened = PayvandRuntime::open(&dir).unwrap();
        let documents = reopened.list_documents().unwrap();
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].title, "قرارداد همکاری");
        assert_eq!(documents[0].body, "متن سند");

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rejects_unknown_document_kind() {
        assert!(parse_document_kind("transfer").is_err());
    }
}
