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
//!   `Unavailable`/`NotChecked`, never as valid. Chain validation
//!   with configured roots goes through the engine's trust store;
//!   the leaf certificate's own validity window additionally
//!   refines an untrusted/expired verdict, and the `messageDigest`
//!   signed attribute is cross-checked against a locally computed
//!   digest of the `/ByteRange` content for the integrity dimension.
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
    /// Trust-root PEM could not be loaded.
    InvalidTrustRoots(String),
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
            Self::InvalidTrustRoots(msg) => write!(f, "invalid trust root PEM: {msg}"),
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

/// Children of the first `SignedData` in a CMS blob.
fn cms_signed_data_parts(cms_der: &[u8]) -> Option<Vec<DerTlv<'_>>> {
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
    der_children(signed_data.content)
}

/// Children of the first `SignerInfo` in a CMS blob.
fn cms_signer_info_parts(cms_der: &[u8]) -> Option<Vec<DerTlv<'_>>> {
    let data_parts = cms_signed_data_parts(cms_der)?;
    let signer_infos = data_parts.iter().rev().find(|part| part.tag == 0x31)?;
    let signer_info = der_children(signer_infos.content)?.into_iter().next()?;
    if signer_info.tag != 0x30 {
        return None;
    }
    der_children(signer_info.content)
}

/// Extract the signer certificate DER from a CMS `SignedData` blob:
/// the certificate whose issuer+serial match the first `SignerInfo`'s
/// issuer-and-serial sid, or the sole certificate when the sid uses a
/// subject-key identifier (or exactly one certificate is present).
fn cms_signer_certificate_der(cms_der: &[u8]) -> Option<Vec<u8>> {
    let data_parts = cms_signed_data_parts(cms_der)?;
    let certificates = data_parts.iter().find(|part| part.tag == 0xa0)?;
    let cert_elements = der_children(certificates.content)?;
    let certs: Vec<&DerTlv<'_>> = cert_elements
        .iter()
        .filter(|element| element.tag == 0x30)
        .collect();
    let info_parts = cms_signer_info_parts(cms_der)?;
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

/// SHA-256 OID (`2.16.840.1.101.3.4.2.1`) content bytes.
const OID_SHA256: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01];
/// `messageDigest` attribute OID (`1.2.840.113549.1.9.4`) content bytes.
const OID_MESSAGE_DIGEST: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x04];

/// The `messageDigest` signed attribute of the first `SignerInfo`,
/// when its digest algorithm is SHA-256: the digest the signer
/// computed over the `/ByteRange` content. Comparing it with a
/// locally computed digest is an integrity check independent of
/// the engine's own CMS verdict.
fn cms_message_digest_sha256(cms_der: &[u8]) -> Option<Vec<u8>> {
    let info_parts = cms_signer_info_parts(cms_der)?;
    // version, sid, digestAlgorithm, signedAttrs?, ...
    let digest_alg = info_parts.get(2)?;
    if digest_alg.tag != 0x30 {
        return None;
    }
    let alg_oid = der_children(digest_alg.content)?.into_iter().next()?;
    if alg_oid.tag != 0x06 || alg_oid.content != OID_SHA256 {
        return None;
    }
    let signed_attrs = info_parts.get(3)?;
    if signed_attrs.tag != 0xa0 {
        return None;
    }
    for attribute in der_children(signed_attrs.content)? {
        if attribute.tag != 0x30 {
            continue;
        }
        let fields = der_children(attribute.content)?;
        let oid = fields.first()?;
        if oid.tag != 0x06 || oid.content != OID_MESSAGE_DIGEST {
            continue;
        }
        let values = fields.get(1)?;
        if values.tag != 0x31 {
            return None;
        }
        let value = der_children(values.content)?.into_iter().next()?;
        if value.tag != 0x04 {
            return None;
        }
        return Some(value.content.to_vec());
    }
    None
}

/// Bytes covered by a `/ByteRange` (everything except the
/// `/Contents` gap); `None` when the range is out of bounds.
fn byte_range_content(pdf_bytes: &[u8], byte_range: [i64; 4]) -> Option<Vec<u8>> {
    fn segment<'a>(pdf_bytes: &'a [u8], start: i64, len: i64) -> Option<&'a [u8]> {
        let start = usize::try_from(start).ok()?;
        let len = usize::try_from(len).ok()?;
        pdf_bytes.get(start..start.checked_add(len)?)
    }
    let mut out = Vec::new();
    out.extend_from_slice(segment(pdf_bytes, byte_range[0], byte_range[1])?);
    out.extend_from_slice(segment(pdf_bytes, byte_range[2], byte_range[3])?);
    Some(out)
}

/// Independent integrity verdict for one signature: recompute the
/// SHA-256 of the `/ByteRange` content and compare it with the CMS
/// `messageDigest` attribute. `None` when either side cannot be
/// established (the caller then falls back to the engine verdict).
fn integrity_from_cms(pdf_bytes: &[u8], byte_range: [i64; 4], cms_der: &[u8]) -> Option<bool> {
    let expected = cms_message_digest_sha256(cms_der)?;
    let content = byte_range_content(pdf_bytes, byte_range)?;
    let actual = sha256_digest(&content);
    Some(actual.as_slice() == expected.as_slice())
}

/// Days since 1970-01-01 for a proleptic Gregorian date
/// (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * i64::from(mp) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parse a DER `UTCTime`/`GeneralizedTime` into Unix seconds.
/// Only the trailing-`Z` form is accepted (fractional seconds are
/// ignored); offsets and malformed values are rejected.
fn parse_der_time(tag: u8, content: &[u8]) -> Option<i64> {
    let text = std::str::from_utf8(content).ok()?;
    let digits = text.strip_suffix('Z')?;
    let digits = digits.split('.').next()?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let num = |range: std::ops::Range<usize>| -> Option<i64> { digits.get(range)?.parse().ok() };
    let (year, offset) = match tag {
        0x17 => {
            let yy = num(0..2)?;
            // RFC 5280: 00-49 are 20xx, 50-99 are 19xx.
            (if yy < 50 { 2000 + yy } else { 1900 + yy }, 2)
        }
        0x18 => (num(0..4)?, 4),
        _ => return None,
    };
    let month = u32::try_from(num(offset..offset + 2)?).ok()?;
    let day = u32::try_from(num(offset + 2..offset + 4)?).ok()?;
    let hour = num(offset + 4..offset + 6)?;
    let minute = num(offset + 6..offset + 8)?;
    let second = if digits.len() >= offset + 10 {
        num(offset + 8..offset + 10)?
    } else {
        0
    };
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// `(notBefore, notAfter)` Unix seconds of a certificate's validity
/// window, when it can be located and parsed.
fn certificate_validity_unix(cert_der: &[u8]) -> Option<(i64, i64)> {
    let (cert, _) = read_tlv(cert_der)?;
    if cert.tag != 0x30 {
        return None;
    }
    let tbs = der_children(cert.content)?.into_iter().next()?;
    if tbs.tag != 0x30 {
        return None;
    }
    for part in der_children(tbs.content)? {
        if part.tag != 0x30 {
            continue;
        }
        let pair = der_children(part.content)?;
        // The validity SEQUENCE is the one holding two times; the
        // issuer name and algorithm identifiers never match.
        if pair.len() == 2
            && matches!(pair[0].tag, 0x17 | 0x18)
            && matches!(pair[1].tag, 0x17 | 0x18)
        {
            return Some((
                parse_der_time(pair[0].tag, pair[0].content)?,
                parse_der_time(pair[1].tag, pair[1].content)?,
            ));
        }
    }
    None
}

/// Refine a non-valid chain verdict with the leaf certificate's own
/// validity window at the judged-at time (the trusted timestamp
/// time when the engine supplies one, otherwise verification time).
fn refine_chain(chain: ChainStatus, cert_der: Option<&[u8]>, judged_unix: i64) -> ChainStatus {
    if chain == ChainStatus::Valid {
        return chain;
    }
    let Some(cert_der) = cert_der else {
        return chain;
    };
    let Some((not_before, not_after)) = certificate_validity_unix(cert_der) else {
        return chain;
    };
    if judged_unix > not_after {
        ChainStatus::Expired
    } else if judged_unix < not_before {
        ChainStatus::NotYetValid
    } else {
        chain
    }
}

/// CMS DER blob in the `/Contents` gap of one signature's
/// `/ByteRange`, or `None` when the gap cannot be located/decoded.
fn cms_der_from_pdf(pdf_bytes: &[u8], byte_range: [i64; 4]) -> Option<Vec<u8>> {
    let start1 = usize::try_from(byte_range[0]).ok()?;
    let len1 = usize::try_from(byte_range[1]).ok()?;
    let start2 = usize::try_from(byte_range[2]).ok()?;
    let gap_start = start1.checked_add(len1)?;
    let gap = pdf_bytes.get(gap_start..start2)?;
    let hex_bytes: Vec<u8> = gap.iter().copied().filter(u8::is_ascii_hexdigit).collect();
    let hex = String::from_utf8(hex_bytes).ok()?;
    payvand_crypto::hex_decode(&hex)
}

/// Signer certificate DER of one signature, or `None` when the
/// gap/CMS/certificate cannot be parsed.
fn signer_certificate_der_from_pdf(pdf_bytes: &[u8], byte_range: [i64; 4]) -> Option<Vec<u8>> {
    let cms_der = cms_der_from_pdf(pdf_bytes, byte_range)?;
    cms_signer_certificate_der(&cms_der)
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
                // A token whose TSA chain was judged untrusted does
                // not establish trusted time, even when the token's
                // own CMS signature is mathematically valid.
                last.timestamp = if sig.valid && sig.chain_trusted != Some(false) {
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
        let cms_der = cms_der_from_pdf(pdf_bytes, sig.byte_range);
        let cert_der = cms_der.as_deref().and_then(cms_signer_certificate_der);
        // Integrity is established independently when the CMS
        // messageDigest can be compared; the engine verdict is the
        // fallback. CMS validity always follows the engine, which
        // verifies the signature over the signed attributes.
        let computed_integrity = cms_der
            .as_deref()
            .and_then(|cms| integrity_from_cms(pdf_bytes, sig.byte_range, cms));
        let integrity = match computed_integrity {
            Some(true) => IntegrityStatus::Valid,
            Some(false) => IntegrityStatus::Invalid,
            None if sig.valid => IntegrityStatus::Valid,
            None => IntegrityStatus::Invalid,
        };
        let cms = if sig.valid {
            CmsStatus::Valid
        } else {
            CmsStatus::Invalid
        };
        let judged_unix = sig
            .trusted_time
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| i64::try_from(d.as_secs()).ok())
            .unwrap_or(verified_unix);
        let chain_base = match sig.chain_trusted {
            Some(true) => ChainStatus::Valid,
            Some(false) => ChainStatus::Invalid,
            None => ChainStatus::Unavailable,
        };
        let chain = refine_chain(chain_base, cert_der.as_deref(), judged_unix);
        signers.push(SignerVerification {
            signer_index,
            subject_name: sig.signer.clone().unwrap_or_default(),
            // Extracted from the signature's CMS via its ByteRange;
            // see module docs.
            fingerprint_sha256_hex: cert_der
                .as_ref()
                .map_or_else(String::new, |der| hex_lower(&sha256_digest(der))),
            certificate_der_hex: cert_der
                .as_ref()
                .map_or_else(String::new, |der| hex_lower(der)),
            trust: TrustLevel::SelfAsserted,
            integrity,
            cms,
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
#[derive(Clone, Default)]
pub struct PdfSignerEngine {
    pub limits: PdfLimits,
    /// Optional trusted-root store for chain validation during
    /// verification. Signing never uses it (see
    /// [`PdfSignerEngine::verify_bytes`]).
    pub roots: Option<pdf_signer::TrustStore>,
}

impl fmt::Debug for PdfSignerEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PdfSignerEngine")
            .field("limits", &self.limits)
            .field("roots_configured", &self.roots.is_some())
            .finish()
    }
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

    /// Engine with certificate-chain validation against the trusted
    /// roots in a PEM bundle. Verification paths use it; signing
    /// re-verifies without roots so a self-signed signer is never
    /// rejected at signing time for lacking a chain.
    ///
    /// # Errors
    /// [`PdfAdapterError::InvalidTrustRoots`] when the PEM cannot be
    /// parsed.
    pub fn with_pem_roots(pem: &[u8]) -> Result<Self, PdfAdapterError> {
        let roots = pdf_signer::TrustStore::from_pem(pem)
            .map_err(|err| PdfAdapterError::InvalidTrustRoots(err.to_string()))?;
        Ok(Self {
            limits: PdfLimits::default(),
            roots: Some(roots),
        })
    }

    fn verify_bytes_plain(bytes: &[u8]) -> Result<pdf_signer::SignatureReport, String> {
        pdf_signer::verify_pdf_bytes(bytes).map_err(|err| err.to_string())
    }

    /// Verify honoring this engine's trust roots when configured.
    fn verify_bytes(&self, bytes: &[u8]) -> Result<pdf_signer::SignatureReport, String> {
        match &self.roots {
            Some(roots) => pdf_signer::verify_pdf_bytes_with_roots(bytes, roots)
                .map_err(|err| err.to_string()),
            None => Self::verify_bytes_plain(bytes),
        }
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
            Some(url) if !url.trim().is_empty() => (pdf_signer::PadesLevel::Bt, Some(url.clone())),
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
        let report = Self::verify_bytes_plain(&signed_bytes)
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
        let report = self.verify_bytes(&bytes).map_err(VerifyError::Rejected)?;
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
            roots: None,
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
    fn certificate_from_pdf_gap_matches_signer_certificate() {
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
        let extracted = signer_certificate_der_from_pdf(&pdf, [start1, len1, start2, 7]);
        assert_eq!(extracted, Some(cert_b_expected.clone()));
        let fingerprint = extracted.map(|der| hex_lower(&sha256_digest(&der))).unwrap();
        assert_eq!(fingerprint, hex_lower(&sha256_digest(&cert_b_expected)));
    }

    #[test]
    fn certificate_extraction_fails_closed_to_none() {
        assert_eq!(signer_certificate_der_from_pdf(b"not a pdf", [0, 0, 3, 0]), None);
        assert_eq!(signer_certificate_der_from_pdf(b"%PDF-<>", [0, 5, 6, 0]), None);
        assert_eq!(
            signer_certificate_der_from_pdf(b"%PDF-<zz>", [-1, 5, 6, 0]),
            None
        );
    }

    /// CMS whose single SignerInfo carries the given messageDigest
    /// under SHA-256 (test fixture builder).
    fn cms_with_message_digest(digest: &[u8]) -> Vec<u8> {
        let sid = seq(&[issuer_name(b"Issuer"), integer(&[0x22])]);
        let digest_alg = seq(&[oid(OID_SHA256)]);
        let md_attr = seq(&[oid(OID_MESSAGE_DIGEST), set(&[tlv(0x04, digest)])]);
        let signer_info = seq(&[
            integer(&[1]),
            sid,
            digest_alg,
            tlv(0xa0, &md_attr),
            seq(&[oid(OID_SHA256)]),
            tlv(0x04, &[0xaa; 16]),
        ]);
        let signed_data = seq(&[
            integer(&[3]),
            set(&[seq(&[oid(OID_SHA256)])]),
            seq(&[oid(&[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x01])]),
            tlv(0xa0, &fake_cert(&[0x22], b"Issuer")),
            set(&[signer_info]),
        ]);
        seq(&[
            oid(&[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02]),
            tlv(0xa0, &signed_data),
        ])
    }

    #[test]
    fn integrity_from_cms_matches_and_detects_mismatch() {
        let content = b"signed content bytes";
        let digest = sha256_digest(content);
        let cms = cms_with_message_digest(&digest);
        let pdf = content.to_vec();
        let range = [0, i64::try_from(content.len()).unwrap(), 0, 0];
        assert_eq!(integrity_from_cms(&pdf, range, &cms), Some(true));

        let mut tampered = pdf.clone();
        tampered[0] = b'X';
        assert_eq!(integrity_from_cms(&tampered, range, &cms), Some(false));
        // Wrong digest attribute is a mismatch, not a parse failure.
        let wrong = cms_with_message_digest(&[0u8; 32]);
        assert_eq!(integrity_from_cms(&pdf, range, &wrong), Some(false));
        // Out-of-bounds range cannot be established.
        assert_eq!(integrity_from_cms(&pdf, [0, 9999, 0, 0], &cms), None);
        // Non-CMS input cannot be established.
        assert_eq!(integrity_from_cms(&pdf, range, b"not cms"), None);
    }

    #[test]
    fn der_time_parsing_utc_and_generalized() {
        // 2025-01-01T12:00:00Z == 1_735_732_800
        assert_eq!(
            parse_der_time(0x17, b"250101120000Z"),
            Some(1_735_732_800)
        );
        assert_eq!(
            parse_der_time(0x18, b"20250101120000Z"),
            Some(1_735_732_800)
        );
        // Fractional seconds are ignored.
        assert_eq!(
            parse_der_time(0x18, b"20250101120000.5Z"),
            Some(1_735_732_800)
        );
        // 19xx UTCTime pivot and leap day.
        assert_eq!(parse_der_time(0x17, b"991231235959Z"), Some(946_684_799));
        assert_eq!(
            parse_der_time(0x18, b"20000229000000Z"),
            Some(951_782_400)
        );
        // Offsets and garbage are rejected, never guessed.
        assert_eq!(parse_der_time(0x17, b"250101120000+0500"), None);
        assert_eq!(parse_der_time(0x17, b"garbage"), None);
        assert_eq!(parse_der_time(0x17, b"251301120000Z"), None);
        assert_eq!(parse_der_time(0x04, b"250101120000Z"), None);
    }

    #[test]
    fn certificate_validity_window_is_located() {
        let validity = seq(&[
            tlv(0x17, b"250101000000Z"),
            tlv(0x17, b"260101000000Z"),
        ]);
        let tbs = seq(&[
            tlv(0xa0, &[0x02, 0x01, 0x00]),
            integer(&[0x11]),
            seq(&[oid(OID_SHA256)]),
            issuer_name(b"Issuer"),
            validity,
        ]);
        let cert = seq(&[tbs, seq(&[oid(OID_SHA256)]), tlv(0x03, &[0x00, 0xaa])]);
        assert_eq!(
            certificate_validity_unix(&cert),
            Some((1_735_689_600, 1_767_225_600))
        );
        assert_eq!(certificate_validity_unix(b"not a cert"), None);
    }

    #[test]
    fn refine_chain_marks_expired_and_not_yet_valid() {
        let validity = seq(&[
            tlv(0x17, b"250101000000Z"),
            tlv(0x17, b"260101000000Z"),
        ]);
        let tbs = seq(&[integer(&[0x11]), validity]);
        let cert = seq(&[tbs]);
        // Judged inside the window: verdict unchanged.
        assert_eq!(
            refine_chain(ChainStatus::Unavailable, Some(&cert), 1_750_000_000),
            ChainStatus::Unavailable
        );
        assert_eq!(
            refine_chain(ChainStatus::Expired, Some(&cert), 1_800_000_000),
            ChainStatus::Expired
        );
        assert_eq!(
            refine_chain(ChainStatus::Unavailable, Some(&cert), 1_800_000_000),
            ChainStatus::Expired
        );
        assert_eq!(
            refine_chain(ChainStatus::Unavailable, Some(&cert), 1_600_000_000),
            ChainStatus::NotYetValid
        );
        // A valid chain verdict is never downgraded by the window.
        assert_eq!(
            refine_chain(ChainStatus::Valid, Some(&cert), 1_800_000_000),
            ChainStatus::Valid
        );
        // Unparseable certificate: verdict unchanged.
        assert_eq!(
            refine_chain(ChainStatus::Unavailable, Some(b"junk"), 1_800_000_000),
            ChainStatus::Unavailable
        );
    }
}
