//! Evidence bundle manifests (SPEC §7).
//!
//! A bundle contains only public artifacts: the signed PDF (referenced by
//! hash here), public certificates, an optional timestamp token, optional
//! OCSP/CRL responses, and the validation report. This crate's manifest
//! type structurally cannot hold a private key, a PKCS#12 file, or a
//! password — there are no fields for them.

use payvand_domain::{Document, VerificationReport};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvidenceError {
    EmptyDocumentId,
    InvalidPdfHash,
    InvalidFingerprint,
}

impl fmt::Display for EvidenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::EmptyDocumentId => "evidence manifest requires a document id",
            Self::InvalidPdfHash => "PDF hash must be 64 hex characters",
            Self::InvalidFingerprint => "signer fingerprint must be 64 hex characters",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for EvidenceError {}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Canonical (stable key order) public evidence manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceManifest {
    pub document_id: String,
    pub document_title: String,
    /// SHA-256 hex of the exact signed PDF bytes (supplied by the
    /// verifier/hasher adapter; never computed from scratch here).
    pub pdf_sha256_hex: String,
    /// Public certificate fingerprints of signers, lowercase hex.
    pub signer_fingerprints_sha256_hex: Vec<String>,
    pub has_timestamp_token: bool,
    pub created_unix: i64,
}

impl EvidenceManifest {
    /// # Errors
    /// [`EvidenceError`] when ids or hashes are malformed.
    pub fn new(
        document_id: impl Into<String>,
        document_title: impl Into<String>,
        pdf_sha256_hex: impl Into<String>,
        signer_fingerprints_sha256_hex: Vec<String>,
        has_timestamp_token: bool,
        created_unix: i64,
    ) -> Result<Self, EvidenceError> {
        let document_id = document_id.into();
        if document_id.trim().is_empty() {
            return Err(EvidenceError::EmptyDocumentId);
        }
        let pdf_sha256_hex = pdf_sha256_hex.into();
        if !is_sha256_hex(&pdf_sha256_hex) {
            return Err(EvidenceError::InvalidPdfHash);
        }
        for fingerprint in &signer_fingerprints_sha256_hex {
            if !is_sha256_hex(fingerprint) {
                return Err(EvidenceError::InvalidFingerprint);
            }
        }
        Ok(Self {
            document_id,
            document_title: document_title.into(),
            pdf_sha256_hex,
            signer_fingerprints_sha256_hex,
            has_timestamp_token,
            created_unix,
        })
    }

    /// Build from a document plus its verification report. Signer counts
    /// and fingerprints come from the report; timestamp presence is
    /// derived from the per-signer timestamp dimension.
    ///
    /// # Errors
    /// [`EvidenceError`] when the report's hash is malformed.
    pub fn from_document_and_report(
        document: &Document,
        report: &VerificationReport,
        created_unix: i64,
    ) -> Result<Self, EvidenceError> {
        let fingerprints = report
            .signers
            .iter()
            .map(|signer| signer.fingerprint_sha256_hex.clone())
            .collect();
        let has_timestamp = report
            .signers
            .iter()
            .any(|signer| signer.timestamp == payvand_domain::TimestampStatus::Valid);
        Self::new(
            document.id.clone(),
            document.title.clone(),
            report.document_sha256_hex.clone(),
            fingerprints,
            has_timestamp,
            created_unix,
        )
    }

    /// Serialize as canonical JSON: fixed key order, no whitespace
    /// variance, deterministic string escaping. Suitable for hashing by
    /// an external adapter.
    #[must_use]
    pub fn to_canonical_json(&self) -> String {
        let fingerprints = self
            .signer_fingerprints_sha256_hex
            .iter()
            .map(|fp| format!("\"{}\"", escape_json(fp)))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"created_unix\":{},\"document_id\":\"{}\",\"document_title\":\"{}\",\"has_timestamp_token\":{},\"pdf_sha256_hex\":\"{}\",\"signer_fingerprints_sha256_hex\":[{}],\"version\":1}}",
            self.created_unix,
            escape_json(&self.document_id),
            escape_json(&self.document_title),
            self.has_timestamp_token,
            escape_json(&self.pdf_sha256_hex),
            fingerprints,
        )
    }
}

/// Escape a string for JSON output (quotes, backslash, control chars).
/// Non-ASCII text such as Persian is emitted as UTF-8.
#[must_use]
pub fn escape_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", ch as u32);
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_json_is_stable_and_public_only() {
        let manifest = EvidenceManifest::new(
            "doc-1",
            "قرارداد «نمونه»",
            "ab".repeat(32),
            vec!["cd".repeat(32)],
            false,
            1_700_000_000,
        )
        .unwrap();
        let json = manifest.to_canonical_json();
        assert!(json.contains("\"document_id\":\"doc-1\""));
        assert!(json.contains("قرارداد"));
        assert!(json.starts_with("{\"created_unix\":"));
        // No secret-bearing field names can ever appear.
        for forbidden in ["password", "private", "p12", "secret"] {
            assert!(!json.to_lowercase().contains(forbidden));
        }
    }

    #[test]
    fn malformed_hashes_are_rejected() {
        assert_eq!(
            EvidenceManifest::new("d", "t", "xyz", vec![], false, 0),
            Err(EvidenceError::InvalidPdfHash)
        );
        assert_eq!(
            EvidenceManifest::new("d", "t", "ab".repeat(32), vec!["zz".to_owned()], false, 0),
            Err(EvidenceError::InvalidFingerprint)
        );
    }

    #[test]
    fn escaping_covers_quotes_and_controls() {
        assert_eq!(escape_json("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
    }
}
