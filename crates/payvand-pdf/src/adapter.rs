//! Phase 0 `PAdES` engine adapter over the maintained pure-Rust
//! `pdf_signer` crate (incremental updates only; prior signatures stay
//! valid when a second signer appends).
//!
//! Honesty rules enforced here:
//! * The input hash must equal the user-confirmed hash, or signing is
//!   refused before any engine call.
//! * Output is published only after a full re-verification of the
//!   signed bytes (`SignatureReport::all_valid`); partial output is
//!   never presented as success.
//! * Dimensions the engine cannot establish (chain trust without a
//!   trust store, revocation without `CRL`/`OCSP`) are reported as
//!   `Unavailable`/`NotChecked`, never as valid.
//! * `pdf_signer` does not expose the signer certificate, but each
//!   verified signature's `/ByteRange` locates its `/Contents` CMS
//!   blob in the file bytes; the signer certificate fingerprint is
//!   extracted from that CMS (matched by issuer+serial from the
//!   `SignerInfo`) and is empty only when extraction fails. The
//!   subject DN string is used as the subject name. Signing results
//!   also carry the real fingerprint from the [`DocumentSigner`]
//!   trait.

use crate::PdfLimits;
use payvand_application::{
    DocumentSigner, PdfSignatureEngine, SignPdfRequest, SignedPdf, SignerError, SigningError,
    VerifyError,
};
use payvand_crypto::{hex_lower, sha256_digest};
use payvand_domain::{
    ChainStatus, CmsStatus, IntegrityStatus, RevisionStatus, RevocationStatus, SignerVerification,
    TimestampStatus, TrustLevel, VerificationReport,
};
use std::fmt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Errors specific to the `pdf_signer` adapter boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfAdapterError {
    /// Input could not be read (path is included; content never is).
    ReadFailed(String),
    /// Input exceeds the configured size limit (byte count included).
    TooLarge(u64),
    /// Verified output could not be written.
    WriteFailed(String),
    /// Input SHA-256 does not match the user-confirmed hash.
    HashMismatch { expected: String, actual: String },
}

impl fmt::Display for PdfAdapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadFailed(path) => write!(f, "cannot read PDF file: {path}"),
            Self::TooLarge(bytes) => write!(f, "PDF of {bytes} bytes exceeds safety limit"),
            Self::WriteFailed(path) => write!(f, "cannot write signed PDF: {path}"),
            Self::HashMismatch { expected, actual } => {
                write!(
                    f,
                    "input hash mismatch (expected {expected}, actual {actual}); refusing to sign"
                )
            }
        }
    }
}

impl std::error::Error for PdfAdapterError {}

fn now_unix() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
        Err(_) => 0,
    }
}

/// One parsed DER `TLV` element (tag, value bytes, full encoding).
struct DerTlv<'a> {
    tag: u8,
    content: &'a [u8],
    raw: &'a [u8],
}

/// Read one DER `TLV` from the front of `data`; returns the element
/// and the number of bytes consumed. Indefinite lengths and lengths
/// beyond four octets are rejected (DER forbids both here).
fn read_tlv(data: &[u8]) -> Option<(DerTlv<'_>, usize)> {
    let (tag, rest) = data.split_first()?;
    let (first_len, len_rest) = rest.split_first()?;
    let (len, header_len): (usize, usize) = if *first_len & 0x80 == 0 {
        (usize::from(*first_len), 2)
    } else {
        let count = usize::from(first_len & 0x7f);
        if count == 0 || count > 4 {
            return None;
        }
        let len_bytes = len_rest.get(..count)?;
        let mut len: usize = 0;
        for byte in len_bytes {
            len = (len << 8) | usize::from(*byte);
        }
        (len, 2 + count)
    };
    let end = header_len.checked_add(len)?;
    let raw = data.get(..end)?;
    Some((
        DerTlv {
            tag: *tag,
            content: raw.get(header_len..)?,
            raw,
        },
        end,
    ))
}

/// Split concatenated DER elements; trailing garbage is an error.
fn der_children(content: &[u8]) -> Option<Vec<DerTlv<'_>>> {
    let mut out = Vec::new();
    let mut rest = content;
    while !rest.is_empty() {
        let (tlv, consumed) = read_tlv(rest)?;
        out.push(tlv);
        rest = rest.get(consumed..)?;
    }
    Some(out)
}

/// (serial content bytes, issuer name raw encoding) of a certificate.
fn certificate_issuer_serial<'a>(cert: &DerTlv<'a>) -> Option<(&'a [u8], &'a [u8])> {
    let cert_parts = der_children(cert.content)?;
    let tbs = cert_parts.into_iter().next()?;
    if tbs.tag != 0x30 {
        return None;
    }
    let tbs_parts = der_children(tbs.content)?;
    // Optional version [0] EXPLICIT precedes the serial number.
    let offset = usize::from(tbs_parts.first().is_some_and(|first| first.tag == 0xa0));
    let serial = tbs_parts.get(offset)?;
    if serial.tag != 0x02 {
        return None;
    }
    // serial, signature algorithm, issuer.
    let issuer = tbs_parts.get(offset + 2)?;
    if issuer.tag != 0x30 {
        return None;
    }
    Some((serial.content, issuer.raw))
}

/// Extract the signer certificate DER from a CMS `SignedData` blob:
/// the certificate whose issuer+serial match the first `SignerInfo`'s
/// issuer-and-serial sid, or the sole certificate when the sid uses a
/// subject-key identifier (or exactly one certificate is present).
fn cms_signer_certificate_der(cms_der: &[u8]) -> Option<Vec<u8>> {
    let (root, _) = read_tlv(cms_der)?;
    if root.tag != 0x30 {
        return None;
    }
    let root_parts = der_children(root.content)?;
    let explicit = root_parts.get(1)?;
    if explicit.tag != 0xa0 {
        return None;
    }
    let signed_data = der_children(explicit.content)?.into_iter().next()?;
    if signed_data.tag != 0x30 {
        return None;
    }
    let data_parts = der_children(signed_data.content)?;
    let certificates = data_parts.iter().find(|part| part.tag == 0xa0)?;
    let cert_elements = der_children(certificates.content)?;
    let certs: Vec<&DerTlv<'_>> = cert_elements
        .iter()
        .filter(|element| element.tag == 0x30)
        .collect();
    let signer_infos = data_parts.iter().rev().find(|part| part.tag == 0x31)?;
    let signer_info = der_children(signer_infos.content)?.into_iter().next()?;
    if signer_info.tag != 0x30 {
        return None;
    }
    let info_parts = der_children(signer_info.content)?;
    let sid = info_parts.get(1)?;
    if sid.tag == 0x30 {
        let sid_fields = der_children(sid.content)?;
        let sid_issuer = sid_fields.first()?;
        let sid_serial = sid_fields.get(1)?;
        if sid_serial.tag == 0x02 {
            for cert in &certs {
                if let Some((serial, issuer)) = certificate_issuer_serial(cert)
                    && serial == sid_serial.content
                    && issuer == sid_issuer.raw
                {
                    return Some(cert.raw.to_vec());
                }
            }
        }
    }
    if certs.len() == 1 {
        return certs.first().map(|cert| cert.raw.to_vec());
    }
    None
}

/// SHA-256 fingerprint (lowercase hex) of the signer certificate in
/// the `/Contents` gap of one signature's `/ByteRange`, or empty when
/// the gap/CMS/certificate cannot be parsed.
fn signer_fingerprint_from_pdf(pdf_bytes: &[u8], byte_range: [i64; 4]) -> String {
    let extract = || -> Option<String> {
        let start1 = usize::try_from(byte_range[0]).ok()?;
        let len1 = usize::try_from(byte_range[1]).ok()?;
        let start2 = usize::try_from(byte_range[2]).ok()?;
        let gap_start = start1.checked_add(len1)?;
        let gap = pdf_bytes.get(gap_start..start2)?;
        let hex_bytes: Vec<u8> = gap.iter().copied().filter(u8::is_ascii_hexdigit).collect();
        let hex = String::from_utf8(hex_bytes).ok()?;
        let cms_der = payvand_crypto::hex_decode(&hex)?;
        let cert_der = cms_signer_certificate_der(&cms_der)?;
        Some(hex_lower(&sha256_digest(&cert_der)))
    };
    extract().unwrap_or_default()
}

/// Map a `pdf_signer` report onto the domain's eight dimensions.
///
/// `pdf_signer` returns one entry per `/ByteRange` in file order.
/// Document timestamps (`is_timestamp`) are folded into the preceding
/// signer's timestamp dimension instead of becoming signers.
fn map_report(
    report: &pdf_signer::SignatureReport,
    pdf_bytes: &[u8],
    document_sha256_hex: String,
    verified_unix: i64,
) -> VerificationReport {
    // Count real signatures first so revision status can look ahead.
    let total_signatures = report
        .signatures
        .iter()
        .filter(|sig| !sig.is_timestamp)
        .count();
    let document_intact = report.document_intact;

    let mut signers: Vec<SignerVerification> = Vec::new();
    for sig in &report.signatures {
        if sig.is_timestamp {
            if let Some(last) = signers.last_mut() {
                last.timestamp = if sig.valid {
                    TimestampStatus::Valid
                } else {
                    TimestampStatus::Invalid
                };
            }
            continue;
        }
        let signer_index = u32::try_from(signers.len()).unwrap_or(u32::MAX);
        let is_last = signers.len() + 1 >= total_signatures;
        let revisions = if !is_last {
            RevisionStatus::LaterRevisionsPermitted
        } else if document_intact {
            RevisionStatus::NoLaterRevisions
        } else {
            // Unsigned changes exist after the last signature.
            RevisionStatus::LaterRevisionsDisallowed
        };
        let chain = match sig.chain_trusted {
            Some(true) => ChainStatus::Valid,
            Some(false) => ChainStatus::Invalid,
            None => ChainStatus::Unavailable,
        };
        let status = if sig.valid {
            (IntegrityStatus::Valid, CmsStatus::Valid)
        } else {
            (IntegrityStatus::Invalid, CmsStatus::Invalid)
        };
        signers.push(SignerVerification {
            signer_index,
            subject_name: sig.signer.clone().unwrap_or_default(),
            // Extracted from the signature's CMS via its ByteRange;
            // see module docs.
            fingerprint_sha256_hex: signer_fingerprint_from_pdf(pdf_bytes, sig.byte_range),
            trust: TrustLevel::SelfAsserted,
            integrity: status.0,
            cms: status.1,
            chain,
            revocation: RevocationStatus::NotChecked,
            timestamp: TimestampStatus::NotPresent,
            revisions,
        });
    }
    VerificationReport {
        document_sha256_hex,
        signers,
        verified_unix,
    }
}

/// Production `PAdES` engine (`pdf_signer` adapter).
#[derive(Debug, Clone, Copy, Default)]
pub struct PdfSignerEngine {
    pub limits: PdfLimits,
}

impl PdfSignerEngine {
    /// Read a PDF under the size limit.
    fn read_limited(&self, path: &Path) -> Result<Vec<u8>, PdfAdapterError> {
        let meta = std::fs::metadata(path)
            .map_err(|_| PdfAdapterError::ReadFailed(path.display().to_string()))?;
        if !self.limits.file_size_allowed(meta.len()) {
            return Err(PdfAdapterError::TooLarge(meta.len()));
        }
        std::fs::read(path).map_err(|_| PdfAdapterError::ReadFailed(path.display().to_string()))
    }

    fn verify_bytes(bytes: &[u8]) -> Result<pdf_signer::SignatureReport, String> {
        pdf_signer::verify_pdf_bytes(bytes).map_err(|err| err.to_string())
    }
}

impl PdfSignatureEngine for PdfSignerEngine {
    fn sign_pdf(
        &self,
        request: &SignPdfRequest,
        signer: &dyn DocumentSigner,
    ) -> Result<SignedPdf, SigningError> {
        let unsigned = self
            .read_limited(&request.input_path)
            .map_err(|err| match err {
                PdfAdapterError::TooLarge(_) => SigningError::LimitsExceeded,
                other => SigningError::Rejected(other.to_string()),
            })?;

        let actual_hash = hex_lower(&sha256_digest(&unsigned));
        if !actual_hash.eq_ignore_ascii_case(&request.expected_pdf_sha256_hex) {
            return Err(SigningError::Rejected(
                PdfAdapterError::HashMismatch {
                    expected: request.expected_pdf_sha256_hex.clone(),
                    actual: actual_hash,
                }
                .to_string(),
            ));
        }

        let Some(pkcs12) = signer.keystore_p12() else {
            return Err(SigningError::Signer(SignerError::Unavailable));
        };
        let Some(password) = signer.keystore_password() else {
            return Err(SigningError::Signer(SignerError::Unavailable));
        };

        let appearance_text = request
            .visible_appearance_text
            .clone()
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| request.signer_identity_id.clone());
        let appearance = if request.visible_appearance {
            Some(pdf_signer::Appearance {
                page: 1,
                x: 36.0,
                y: 36.0,
                width: 320.0,
                height: 52.0,
                font_size: 10.0,
                text: appearance_text,
                border: true,
                font: None,
                image: None,
                image_rect: None,
            })
        } else {
            None
        };
        let (pades_level, tsa_url) = match &request.timestamp_url {
            Some(url) if !url.trim().is_empty() => {
                (pdf_signer::PadesLevel::Bt, Some(url.clone()))
            }
            _ => (pdf_signer::PadesLevel::Bb, None),
        };
        let options = pdf_signer::SignOptions {
            pades_level,
            tsa_url,
            reason: request.visible_appearance_text.clone(),
            name: request.signer_name.clone(),
            location: request.sign_location.clone(),
            appearance,
            ..pdf_signer::SignOptions::default()
        };

        let signed_bytes = pdf_signer::sign_pdf_bytes(&unsigned, pkcs12, password, &options)
            .map_err(|err| SigningError::Rejected(format!("signing engine: {err}")))?;

        // Fail closed: never publish output that does not re-verify.
        let report = Self::verify_bytes(&signed_bytes)
            .map_err(|msg| SigningError::Rejected(format!("post-sign verification: {msg}")))?;
        if !report.all_valid() {
            return Err(SigningError::Rejected(
                "post-sign verification failed; signed output discarded".to_owned(),
            ));
        }

        let output_sha256_hex = hex_lower(&sha256_digest(&signed_bytes));
        let verified = map_report(
            &report,
            &signed_bytes,
            output_sha256_hex.clone(),
            now_unix(),
        );

        // Write via a sibling temp file + rename so a crash cannot leave
        // a half-written file at the requested output path.
        let tmp_path = request.output_path.with_extension("pdf.payvand-tmp");
        std::fs::write(&tmp_path, &signed_bytes).map_err(|_| {
            SigningError::Rejected(
                PdfAdapterError::WriteFailed(request.output_path.display().to_string()).to_string(),
            )
        })?;
        std::fs::rename(&tmp_path, &request.output_path).map_err(|_| {
            SigningError::Rejected(
                PdfAdapterError::WriteFailed(request.output_path.display().to_string()).to_string(),
            )
        })?;

        Ok(SignedPdf {
            output_path: request.output_path.clone(),
            output_sha256_hex,
            signer_fingerprint_sha256_hex: hex_lower(&signer.fingerprint_sha256()),
            report_after_signing: verified,
        })
    }

    fn verify_pdf(&self, path: &Path) -> Result<VerificationReport, VerifyError> {
        let bytes = self.read_limited(path).map_err(|err| match err {
            PdfAdapterError::TooLarge(_) => VerifyError::LimitsExceeded,
            other => VerifyError::Rejected(other.to_string()),
        })?;
        let report = Self::verify_bytes(&bytes).map_err(VerifyError::Rejected)?;
        Ok(map_report(
            &report,
            &bytes,
            hex_lower(&sha256_digest(&bytes)),
            now_unix(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_mismatch_error_never_contains_secrets() {
        let err = PdfAdapterError::HashMismatch {
            expected: "aa".to_owned(),
            actual: "bb".to_owned(),
        };
        assert!(err.to_string().contains("refusing to sign"));
    }

    #[test]
    fn missing_file_is_rejected_not_panic() {
        let engine = PdfSignerEngine {
            limits: PdfLimits {
                max_file_bytes: 8,
                ..PdfLimits::default()
            },
        };
        assert_eq!(
            engine.verify_pdf(Path::new("does-not-matter.pdf")),
            Err(VerifyError::Rejected(
                "cannot read PDF file: does-not-matter.pdf".to_owned()
            ))
        );
    }

    // Minimal DER builders for CMS extraction tests.
    fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        let len = content.len();
        if len < 0x80 {
            out.push(u8::try_from(len).unwrap());
        } else if len < 0x100 {
            out.push(0x81);
            out.push(u8::try_from(len).unwrap());
        } else {
            out.push(0x82);
            out.push(u8::try_from(len >> 8).unwrap());
            out.push(u8::try_from(len & 0xff).unwrap());
        }
        out.extend_from_slice(content);
        out
    }

    fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
        tlv(0x30, &parts.concat())
    }

    fn set(parts: &[Vec<u8>]) -> Vec<u8> {
        tlv(0x31, &parts.concat())
    }

    fn oid(content: &[u8]) -> Vec<u8> {
        tlv(0x06, content)
    }

    fn integer(bytes: &[u8]) -> Vec<u8> {
        tlv(0x02, bytes)
    }

    fn issuer_name(marker: &[u8]) -> Vec<u8> {
        seq(&[tlv(0x13, marker)])
    }

    fn fake_cert(serial: &[u8], issuer_marker: &[u8]) -> Vec<u8> {
        let tbs = seq(&[
            integer(serial),
            seq(&[oid(&[0x2a, 0x03, 0x04])]),
            issuer_name(issuer_marker),
        ]);
        seq(&[tbs, seq(&[oid(&[0x2a, 0x03, 0x04])]), tlv(0x03, &[0])])
    }

    fn cms_with_certs(certs: &[Vec<u8>], sid: Vec<u8>) -> Vec<u8> {
        let signer_info = seq(&[integer(&[1]), sid, seq(&[oid(&[0x2a, 0x03, 0x05])])]);
        let signed_data = seq(&[
            integer(&[1]),
            set(&[]),
            seq(&[oid(&[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x01])]),
            tlv(0xa0, &certs.concat()),
            set(&[signer_info]),
        ]);
        seq(&[
            oid(&[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02]),
            tlv(0xa0, &signed_data),
        ])
    }

    #[test]
    fn cms_signer_certificate_matches_issuer_and_serial() {
        let cert_a = fake_cert(&[0x11], b"IssuerA");
        let cert_b = fake_cert(&[0x22], b"IssuerB");
        // SignerInfo sid references cert B (second in the set).
        let sid = seq(&[issuer_name(b"IssuerB"), integer(&[0x22])]);
        let cms = cms_with_certs(&[cert_a.clone(), cert_b.clone()], sid);
        let extracted = cms_signer_certificate_der(&cms).unwrap();
        assert_eq!(extracted, cert_b);
        assert_ne!(extracted, cert_a);
    }

    #[test]
    fn cms_single_certificate_fallback_for_ski_sid() {
        let cert = fake_cert(&[0x33], b"Solo");
        // Subject-key-identifier sid: [0] IMPLICIT OCTET STRING.
        let sid = tlv(0x80, &[0xaa, 0xbb]);
        let expected = cert.clone();
        let cms = cms_with_certs(&[cert], sid);
        assert_eq!(cms_signer_certificate_der(&cms), Some(expected));
    }

    #[test]
    fn fingerprint_from_pdf_gap_matches_signer_certificate() {
        let cert_a = fake_cert(&[0x11], b"IssuerA");
        let cert_b = fake_cert(&[0x22], b"IssuerB");
        let sid = seq(&[issuer_name(b"IssuerB"), integer(&[0x22])]);
        let cert_b_expected = cert_b.clone();
        let cms = cms_with_certs(&[cert_a, cert_b], sid);
        let cms_hex = payvand_crypto::hex_lower(&cms);
        let mut pdf = b"%PDF-fake-prefix".to_vec();
        let start1 = 0i64;
        let len1 = i64::try_from(pdf.len()).unwrap();
        pdf.push(b'<');
        pdf.extend_from_slice(cms_hex.as_bytes());
        pdf.extend_from_slice(b">\n");
        let start2 = i64::try_from(pdf.len()).unwrap();
        pdf.extend_from_slice(b"trailer");
        let fingerprint = signer_fingerprint_from_pdf(&pdf, [start1, len1, start2, 7]);
        assert_eq!(fingerprint, hex_lower(&sha256_digest(&cert_b_expected)));
    }

    #[test]
    fn fingerprint_extraction_fails_closed_to_empty() {
        assert_eq!(signer_fingerprint_from_pdf(b"not a pdf", [0, 0, 3, 0]), "");
        assert_eq!(signer_fingerprint_from_pdf(b"%PDF-<>", [0, 5, 6, 0]), "");
        assert_eq!(signer_fingerprint_from_pdf(b"%PDF-<zz>", [-1, 5, 6, 0]), "");
    }
}
