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
    DocumentSigner, DocumentStore, PdfSignatureEngine, Sha256Hasher, SignPdfRequest, SignedPdf,
    SignerError, SigningError, VerifyError,
};
pub use usecases::{
    ConfirmSigning, CreateDocument, CreateDocumentError, SignDocument, SignDocumentError,
    VerifyDocument, VerifyDocumentError,
};
