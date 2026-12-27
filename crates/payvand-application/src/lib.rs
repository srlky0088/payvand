//! Application use-cases and ports.
//!
//! Dependency direction (docs/ARCHITECTURE.md): the Slint UI calls these
//! use-cases; infrastructure crates (crypto, PDF, storage, platform)
//! implement the ports defined here. CPU-heavy work (PDF parsing, hashing,
//! signing) runs off the UI thread in the composition root; use-cases
//! themselves stay synchronous and allocation-light.

pub mod ports;
pub mod usecases;

pub use ports::{
    DocumentSigner, DocumentStore, IdentityRegistryStore, PdfSignatureEngine, Sha256Hasher,
    SignPdfRequest, SignedPdf, SignerError, SigningError, TrustStore, VerifyError,
};
pub use usecases::{
    AppendSignature, AppendSignatureError, AppendSignatureOutcome, ConfirmSigning, CreateDocument,
    CreateDocumentError, ExportEvidenceBundle, ExportEvidenceError, IdentityRegistryError,
    ImportExternalPdf, ImportExternalPdfError, ListIdentities, ListTrustedContacts,
    RecordSigningProgress, RegisterIdentity, RemoveIdentity, ReviseDocument, ReviseDocumentError,
    RevokeTrustedContact, SignDocument, SignDocumentError, TrustContactByFingerprint,
    TrustStoreError, VerifyDocument, VerifyDocumentError,
};
