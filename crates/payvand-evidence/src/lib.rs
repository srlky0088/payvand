//! Evidence bundle manifests (SPEC §7).
//!
//! A bundle contains only public artifacts: the signed PDF (referenced by
//! hash here), public certificates, an optional timestamp token, optional
//! OCSP/CRL responses, and the validation report. This crate's manifest
//! type structurally cannot hold a private key, a PKCS#12 file, or a
//! password — there are no fields for them.

use payvand_domain::{
    ChainStatus, CmsStatus, Document, DocumentStatus, IntegrityStatus, OverallStatus,
    RevisionStatus, RevocationStatus, SignerVerification, TimestampStatus, VerificationReport,
};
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
    /// Overall verification conclusion at export time. `Incomplete`
    /// when the manifest was built without a verification report
    /// (for example the standalone `manifest` CLI command).
    pub overall_status: OverallStatus,
    /// Managed-document revision at export time, when the bundle is
    /// linked to a stored document.
    pub document_revision: Option<u32>,
    /// Managed-document workflow status at export time, when linked.
    pub document_status: Option<DocumentStatus>,
}

impl EvidenceManifest {
    /// # Errors
    /// [`EvidenceError`] when ids or hashes are malformed.
    pub fn new(
        document_id: impl Into<String>,
        document_title: impl Into<String>,
        pdf_sha256_hex: impl Into<String>,
        signer_fingerprints_sha256_hex: &[String],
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
        let mut normalized_fingerprints = Vec::with_capacity(signer_fingerprints_sha256_hex.len());
        for fingerprint in signer_fingerprints_sha256_hex {
            if fingerprint.is_empty() {
                // An empty fingerprint means the signer identity
                // could not be extracted (engine limitation), not
                // malformed data. The entry is kept (as an empty
                // string) so the canonical manifest lists exactly
                // the same signers, in the same order, as
                // signers.json — dropping it would silently change
                // the signer count between bundle files.
                normalized_fingerprints.push(String::new());
                continue;
            }
            if !is_sha256_hex(fingerprint) {
                return Err(EvidenceError::InvalidFingerprint);
            }
            normalized_fingerprints.push(fingerprint.to_ascii_lowercase());
        }
        Ok(Self {
            document_id,
            document_title: document_title.into(),
            pdf_sha256_hex,
            signer_fingerprints_sha256_hex: normalized_fingerprints,
            has_timestamp_token,
            created_unix,
            overall_status: OverallStatus::Incomplete,
            document_revision: None,
            document_status: None,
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
        let fingerprints: Vec<String> = report
            .signers
            .iter()
            .map(|signer| signer.fingerprint_sha256_hex.clone())
            .collect();
        let has_timestamp = report
            .signers
            .iter()
            .any(|signer| signer.timestamp == payvand_domain::TimestampStatus::Valid);
        let mut manifest = Self::new(
            document.id.clone(),
            document.title.clone(),
            report.document_sha256_hex.clone(),
            &fingerprints,
            has_timestamp,
            created_unix,
        )?;
        manifest.overall_status = report.overall_status();
        manifest.document_revision = Some(document.revision);
        manifest.document_status = Some(document.status);
        Ok(manifest)
    }

    /// Record the verification conclusion this manifest was exported
    /// under (builder used by exporters that build the manifest
    /// without a linked document).
    #[must_use]
    pub fn with_overall_status(mut self, overall_status: OverallStatus) -> Self {
        self.overall_status = overall_status;
        self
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
        let overall = match self.overall_status {
            OverallStatus::Verified => "verified",
            OverallStatus::Failed => "failed",
            OverallStatus::Incomplete => "incomplete",
        };
        let revision = self
            .document_revision
            .map_or_else(|| "null".to_owned(), |revision| revision.to_string());
        let status_value = match self.document_status {
            Some(status) => format!("\"{}\"", status.key()),
            None => "null".to_owned(),
        };
        format!(
            "{{\"created_unix\":{},\"document_id\":\"{}\",\"document_revision\":{},\"document_status\":{},\"document_title\":\"{}\",\"has_timestamp_token\":{},\"overall_status\":\"{overall}\",\"pdf_sha256_hex\":\"{}\",\"signer_fingerprints_sha256_hex\":[{}],\"version\":2}}",
            self.created_unix,
            escape_json(&self.document_id),
            revision,
            status_value,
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

fn signer_json(signer: &SignerVerification) -> String {
    let integrity = match signer.integrity {
        IntegrityStatus::Valid => "valid",
        IntegrityStatus::Invalid => "invalid",
        IntegrityStatus::Unknown => "unknown",
    };
    let cms = match signer.cms {
        CmsStatus::Valid => "valid",
        CmsStatus::Invalid => "invalid",
        CmsStatus::Unknown => "unknown",
    };
    let chain = match signer.chain {
        ChainStatus::Valid => "valid",
        ChainStatus::Invalid => "invalid",
        ChainStatus::Expired => "expired",
        ChainStatus::NotYetValid => "not_yet_valid",
        ChainStatus::Unknown => "unknown",
        ChainStatus::Unavailable => "unavailable",
    };
    let revocation = match signer.revocation {
        RevocationStatus::Good => "good",
        RevocationStatus::Revoked => "revoked",
        RevocationStatus::Unknown => "unknown",
        RevocationStatus::Unavailable => "unavailable",
        RevocationStatus::NotChecked => "not_checked",
    };
    let timestamp = match signer.timestamp {
        TimestampStatus::Valid => "valid",
        TimestampStatus::Invalid => "invalid",
        TimestampStatus::NotPresent => "not_present",
        TimestampStatus::Unavailable => "unavailable",
    };
    let revisions = match signer.revisions {
        RevisionStatus::NoLaterRevisions => "no_later_revisions",
        RevisionStatus::LaterRevisionsPermitted => "later_revisions_permitted",
        RevisionStatus::LaterRevisionsDisallowed => "later_revisions_disallowed",
        RevisionStatus::Unknown => "unknown",
    };
    format!(
        "{{\"certificate_der_hex\":\"{}\",\"chain\":\"{chain}\",\"cms\":\"{cms}\",\"fingerprint_sha256_hex\":\"{}\",\"integrity\":\"{integrity}\",\"revocation\":\"{revocation}\",\"revisions\":\"{revisions}\",\"signer_index\":{},\"subject_name\":\"{}\",\"timestamp\":\"{timestamp}\",\"trust\":\"{}\"}}",
        escape_json(&signer.certificate_der_hex),
        escape_json(&signer.fingerprint_sha256_hex),
        signer.signer_index,
        escape_json(&signer.subject_name),
        signer.trust.key(),
    )
}

/// Serialize the per-signer public summaries as a JSON array
/// (subject, fingerprint, trust level, and every dimension),
/// suitable for `signers.json` inside an evidence bundle.
#[must_use]
pub fn signers_to_json(report: &VerificationReport) -> String {
    let parts: Vec<String> = report.signers.iter().map(signer_json).collect();
    format!("[{}]", parts.join(","))
}

/// Serialize a full verification report as compact deterministic JSON
/// for `report.json` inside an evidence bundle.
#[must_use]
pub fn report_to_json(report: &VerificationReport) -> String {
    let overall = match report.overall_status() {
        OverallStatus::Verified => "verified",
        OverallStatus::Failed => "failed",
        OverallStatus::Incomplete => "incomplete",
    };
    format!(
        "{{\"document_sha256_hex\":\"{}\",\"overall_status\":\"{overall}\",\"signers\":{},\"verified_unix\":{}}}",
        escape_json(&report.document_sha256_hex),
        signers_to_json(report),
        report.verified_unix,
    )
}

/// CRC-32 (IEEE, as used by ZIP) of `data`.
#[must_use]
pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

/// Serialize `entries` as a deterministic ZIP archive (stored, no
/// compression; fixed 1980-01-01 entry timestamps) for evidence
/// bundles (SPEC section 7). Entry names must be unique and valid
/// UTF-8; oversized fields saturate instead of wrapping.
#[must_use]
pub fn bundle_to_zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    // DOS date for 1980-01-01; time 00:00:00.
    const DOS_DATE: u16 = 0x0021;
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(data);
        let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
        let name_len = u16::try_from(name_bytes.len()).unwrap_or(u16::MAX);
        let local_offset = u32::try_from(out.len()).unwrap_or(u32::MAX);
        // Local file header.
        push_u32(&mut out, 0x0403_4B50);
        push_u16(&mut out, 20); // version needed
        push_u16(&mut out, 0x0800); // UTF-8 names
        push_u16(&mut out, 0); // stored
        push_u16(&mut out, 0); // time
        push_u16(&mut out, DOS_DATE);
        push_u32(&mut out, crc);
        push_u32(&mut out, size);
        push_u32(&mut out, size);
        push_u16(&mut out, name_len);
        push_u16(&mut out, 0); // extra length
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);
        // Central directory header.
        push_u32(&mut central, 0x0201_4B50);
        push_u16(&mut central, 20); // version made by
        push_u16(&mut central, 20); // version needed
        push_u16(&mut central, 0x0800); // UTF-8 names
        push_u16(&mut central, 0); // stored
        push_u16(&mut central, 0); // time
        push_u16(&mut central, DOS_DATE);
        push_u32(&mut central, crc);
        push_u32(&mut central, size);
        push_u32(&mut central, size);
        push_u16(&mut central, name_len);
        push_u16(&mut central, 0); // extra length
        push_u16(&mut central, 0); // comment length
        push_u16(&mut central, 0); // disk number
        push_u16(&mut central, 0); // internal attributes
        push_u32(&mut central, 0); // external attributes
        push_u32(&mut central, local_offset);
        central.extend_from_slice(name_bytes);
    }
    let central_offset = u32::try_from(out.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&central);
    let entry_count = u16::try_from(entries.len()).unwrap_or(u16::MAX);
    // End of central directory.
    push_u32(&mut out, 0x0605_4B50);
    push_u16(&mut out, 0); // disk number
    push_u16(&mut out, 0); // central directory disk
    push_u16(&mut out, entry_count);
    push_u16(&mut out, entry_count);
    push_u32(&mut out, u32::try_from(central.len()).unwrap_or(u32::MAX));
    push_u32(&mut out, central_offset);
    push_u16(&mut out, 0); // comment length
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
            &["cd".repeat(32)],
            false,
            1_700_000_000,
        )
        .unwrap();
        let json = manifest.to_canonical_json();
        assert!(json.contains("\"document_id\":\"doc-1\""));
        // Unlinked manifests carry an honest incomplete conclusion
        // and null document context (schema version 2).
        assert!(json.contains("\"overall_status\":\"incomplete\""));
        assert!(json.contains("\"document_revision\":null"));
        assert!(json.contains("\"document_status\":null"));
        assert!(json.contains("\"version\":2"));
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
            EvidenceManifest::new("d", "t", "xyz", &[], false, 0),
            Err(EvidenceError::InvalidPdfHash)
        );
        assert_eq!(
            EvidenceManifest::new("d", "t", "ab".repeat(32), &["zz".to_owned()], false, 0),
            Err(EvidenceError::InvalidFingerprint)
        );
    }

    #[test]
    fn empty_signer_fingerprint_means_unknown_and_is_kept() {
        // An unextractable fingerprint stays as an empty entry so
        // the manifest's signer list matches signers.json in count
        // and order.
        let manifest =
            EvidenceManifest::new("d", "t", "ab".repeat(32), &[String::new()], false, 0).unwrap();
        assert_eq!(manifest.signer_fingerprints_sha256_hex, vec![String::new()]);
        let mixed = EvidenceManifest::new(
            "d",
            "t",
            "ab".repeat(32),
            &[String::new(), "CD".repeat(32)],
            false,
            0,
        )
        .unwrap();
        assert_eq!(
            mixed.signer_fingerprints_sha256_hex,
            vec![String::new(), "cd".repeat(32)]
        );
    }

    #[test]
    fn manifest_from_document_carries_context_and_overall() {
        let document = Document::new(
            "doc-9",
            "عنوان سند",
            "",
            payvand_domain::DocumentKind::Agreement,
            "متن",
            Vec::new(),
            1_700_000_000,
        )
        .unwrap();
        let report = VerificationReport {
            document_sha256_hex: "ab".repeat(32),
            signers: Vec::new(),
            verified_unix: 0,
        };
        let manifest = EvidenceManifest::from_document_and_report(&document, &report, 5).unwrap();
        assert_eq!(manifest.document_revision, Some(document.revision));
        assert_eq!(manifest.document_status, Some(document.status));
        assert_eq!(manifest.overall_status, OverallStatus::Incomplete);
        let json = manifest.to_canonical_json();
        assert!(json.contains(&format!("\"document_revision\":{}", document.revision)));
        assert!(json.contains(&format!(
            "\"document_status\":\"{}\"",
            document.status.key()
        )));
    }

    #[test]
    fn signer_json_includes_certificate_der_hex() {
        let signer = SignerVerification {
            signer_index: 0,
            subject_name: "تست".to_owned(),
            fingerprint_sha256_hex: "ab".repeat(32),
            certificate_der_hex: "3000".to_owned(),
            trust: payvand_domain::TrustLevel::SelfAsserted,
            integrity: IntegrityStatus::Valid,
            cms: CmsStatus::Valid,
            chain: ChainStatus::Unavailable,
            revocation: RevocationStatus::NotChecked,
            timestamp: TimestampStatus::NotPresent,
            revisions: RevisionStatus::NoLaterRevisions,
        };
        let json = signer_json(&signer);
        assert!(json.contains("\"certificate_der_hex\":\"3000\""));
        // Keys stay alphabetically ordered (certificate before chain).
        assert!(json.find("certificate_der_hex").unwrap() < json.find("\"chain\"").unwrap());
    }

    #[test]
    fn escaping_covers_quotes_and_controls() {
        assert_eq!(escape_json("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
    }

    #[test]
    fn crc32_known_vector() {
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32_ieee(b""), 0);
    }

    #[test]
    fn bundle_zip_roundtrips_stored_entries() {
        let entries = vec![
            ("a.txt".to_owned(), b"hello".to_vec()),
            ("dir/b.bin".to_owned(), vec![0u8, 1, 2, 255]),
        ];
        let zip = bundle_to_zip(&entries);
        // Deterministic.
        assert_eq!(zip, bundle_to_zip(&entries));
        // First local header + stored payload placement.
        assert_eq!(&zip[0..4], b"PK\x03\x04");
        let name_len = u16::from_le_bytes([zip[26], zip[27]]) as usize;
        let data_start = 30 + name_len;
        assert_eq!(&zip[data_start..data_start + 5], b"hello");
        // Two central headers and a well-formed EOCD at the tail.
        let central_sig = [0x50, 0x4B, 0x01, 0x02];
        let count = zip
            .windows(4)
            .filter(|window| *window == central_sig)
            .count();
        assert_eq!(count, 2);
        let tail = &zip[zip.len() - 22..];
        assert_eq!(&tail[0..4], b"PK\x05\x06");
        assert_eq!(u16::from_le_bytes([tail[10], tail[11]]), 2);
    }
}
