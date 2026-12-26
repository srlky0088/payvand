//! Minimal `PKCS#12` builder/parser on top of the `RustCrypto` `pkcs12`
//! crate types. This module replaces the former `pkcs12_builder` git
//! dependency, which ships without any license metadata.
//!
//! Creation always emits the modern profile: a shrouded key bag
//! (`PBES2` + `PBKDF2`-HMAC-SHA-256 with 600k iterations +
//! `AES-256-CBC`), a plain `X.509` cert bag, and an `HMAC`-SHA-256
//! integrity MAC (PKCS#12 KDF, 2048 iterations). Parsing verifies the
//! MAC before trusting any bag; a wrong password or corruption fails
//! closed. Legacy `PBE` key bags are decrypted on a best-effort basis
//! via the `pkcs8` crate; unsupported protection is an error, never a
//! guess.

use cms::content_info::ContentInfo;
use cms::encrypted_data::EncryptedData;
use der::asn1::{Any, BmpString, ContextSpecific, ObjectIdentifier, OctetString, SetOfVec};
use der::{Decode, Encode};
use hmac::{Hmac, KeyInit, Mac};
use pkcs12::kdf::{Pkcs12KeyType, derive_key_utf8};
use pkcs12::pfx::Version;
use pkcs12::safe_bag::SafeContents;
use pkcs12::{AuthenticatedSafe, CertBag, DigestInfo, MacData, Pfx, SafeBag};
use sha2::Sha256;
use spki::AlgorithmIdentifierOwned;
use x509_cert::attr::{Attribute, Attributes};

/// Single failure mode for this module: every caller-visible problem
/// (malformed DER, MAC mismatch, unsupported protection) collapses to
/// this error so probing the import path learns nothing. Callers map
/// it to their own error type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct P12Error;

pub(crate) type P12Result<T> = Result<T, P12Error>;

const OID_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1");
const OID_ENCRYPTED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.6");
const OID_SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");
const OID_FRIENDLY_NAME: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.20");
const OID_LOCAL_KEY_ID: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.21");

/// `PBKDF2` iterations for newly created key bags (OWASP 2023 guidance
/// for `PBKDF2`-HMAC-SHA-256).
const PBKDF2_ITERATIONS: u32 = 600_000;
/// PKCS#12 KDF iterations for the integrity MAC.
const MAC_ITERATIONS: i32 = 2048;

fn der_of<T: Encode>(value: &T) -> P12Result<Vec<u8>> {
    value.to_der().map_err(|_| P12Error)
}

/// DER `SEQUENCE` wrapping already-encoded elements: a `SEQUENCE OF`
/// built by hand so this module does not depend on `der` container
/// traits beyond `Encode`.
fn der_sequence(contents: &[u8]) -> P12Result<Vec<u8>> {
    let mut out = Vec::with_capacity(contents.len() + 4);
    out.push(0x30);
    push_der_len(contents.len(), &mut out)?;
    out.extend_from_slice(contents);
    Ok(out)
}

fn push_der_len(len: usize, out: &mut Vec<u8>) -> P12Result<()> {
    if len < 0x80 {
        out.push(u8::try_from(len).map_err(|_| P12Error)?);
        return Ok(());
    }
    let mut tmp = [0u8; 8];
    let mut index = tmp.len();
    let mut rest = len;
    while rest > 0 {
        index -= 1;
        tmp[index] = u8::try_from(rest & 0xff).map_err(|_| P12Error)?;
        rest >>= 8;
    }
    let len_bytes = &tmp[index..];
    out.push(0x80 | u8::try_from(len_bytes.len()).map_err(|_| P12Error)?);
    out.extend_from_slice(len_bytes);
    Ok(())
}

fn bag_attributes(key_id: &[u8], friendly_name: &str) -> P12Result<Option<Attributes>> {
    let key_id_octet = OctetString::new(key_id).map_err(|_| P12Error)?;
    let key_id_value = Any::from_der(&der_of(&key_id_octet)?).map_err(|_| P12Error)?;
    let name_bmp = BmpString::from_utf8(friendly_name).map_err(|_| P12Error)?;
    let name_value = Any::from_der(&der_of(&name_bmp)?).map_err(|_| P12Error)?;
    let attributes = [
        Attribute {
            oid: OID_LOCAL_KEY_ID,
            values: SetOfVec::from_iter([key_id_value]).map_err(|_| P12Error)?,
        },
        Attribute {
            oid: OID_FRIENDLY_NAME,
            values: SetOfVec::from_iter([name_value]).map_err(|_| P12Error)?,
        },
    ];
    Attributes::from_iter(attributes)
        .map_err(|_| P12Error)
        .map(Some)
}

fn data_content_info(payload_der: &[u8]) -> P12Result<ContentInfo> {
    let octet = OctetString::new(payload_der).map_err(|_| P12Error)?;
    let content = Any::from_der(&der_of(&octet)?).map_err(|_| P12Error)?;
    Ok(ContentInfo {
        content_type: OID_DATA,
        content,
    })
}

/// Build a modern-encryption `PKCS#12` archive from certificate and
/// `PKCS#8` private-key DER under `password` (UTF-8 text).
///
/// # Errors
/// [`P12Error`] on randomness, encoding, or encryption failure.
pub(crate) fn build_p12(
    certificate_der: &[u8],
    key_pkcs8_der: &[u8],
    password: &str,
    friendly_name: &str,
) -> P12Result<Vec<u8>> {
    // Key/cert pairing attributes: keystore readers (e.g. the
    // `p12-keystore` crate used by `pdf_signer`) only form a private
    // key chain for bags carrying a matching `localKeyID`, so both
    // bags get the same key id (the certificate fingerprint) and the
    // same friendly name.
    let key_id = payvand_crypto::sha256_digest(certificate_der);
    // Shrouded key bag: PBES2 + PBKDF2-HMAC-SHA-256 + AES-256-CBC.
    let mut salt = [0u8; 16];
    let mut iv = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|_| P12Error)?;
    getrandom::fill(&mut iv).map_err(|_| P12Error)?;
    let params =
        pkcs5::pbes2::Parameters::generate_pbkdf2_sha256_aes256cbc(PBKDF2_ITERATIONS, &salt, iv)
            .map_err(|_| P12Error)?;
    let scheme = pkcs5::EncryptionScheme::from(params);
    let ciphertext = scheme
        .encrypt(password.as_bytes(), key_pkcs8_der)
        .map_err(|_| P12Error)?;
    let encrypted_key = pkcs8::EncryptedPrivateKeyInfoOwned {
        encryption_algorithm: scheme,
        encrypted_data: OctetString::new(ciphertext).map_err(|_| P12Error)?,
    };
    let key_bag = SafeBag {
        bag_id: pkcs12::PKCS_12_PKCS8_KEY_BAG_OID,
        bag_value: der_of(&encrypted_key)?,
        bag_attributes: bag_attributes(&key_id, friendly_name)?,
    };

    // Plain X.509 cert bag.
    let cert_bag = CertBag {
        cert_id: pkcs12::PKCS_12_X509_CERT_OID,
        cert_value: OctetString::new(certificate_der).map_err(|_| P12Error)?,
    };
    let cert_bag_rec = SafeBag {
        bag_id: pkcs12::PKCS_12_CERT_BAG_OID,
        bag_value: der_of(&cert_bag)?,
        bag_attributes: bag_attributes(&key_id, friendly_name)?,
    };

    let mut safe_contents = der_of(&key_bag)?;
    safe_contents.extend_from_slice(&der_of(&cert_bag_rec)?);
    let safe_contents = der_sequence(&safe_contents)?;
    let inner = data_content_info(&safe_contents)?;
    let auth_safe_der = der_sequence(&der_of(&inner)?)?;
    let outer = data_content_info(&auth_safe_der)?;

    // Integrity MAC: PKCS#12 KDF (SHA-256, id 3) + HMAC-SHA-256 over
    // the AuthenticatedSafe DER bytes.
    let mut mac_salt = [0u8; 8];
    getrandom::fill(&mut mac_salt).map_err(|_| P12Error)?;
    let mac_key =
        derive_key_utf8::<Sha256>(password, &mac_salt, Pkcs12KeyType::Mac, MAC_ITERATIONS, 32)
            .map_err(|_| P12Error)?;
    let mut mac_state = Hmac::<Sha256>::new_from_slice(&mac_key).map_err(|_| P12Error)?;
    mac_state.update(&auth_safe_der);
    let tag = mac_state.finalize().into_bytes();
    let null_any = Any::from_der(&[0x05, 0x00]).map_err(|_| P12Error)?;
    let mac_data = MacData {
        mac: DigestInfo {
            algorithm: AlgorithmIdentifierOwned {
                oid: OID_SHA256,
                parameters: Some(null_any),
            },
            digest: OctetString::new(tag.as_slice()).map_err(|_| P12Error)?,
        },
        mac_salt: OctetString::new(mac_salt.as_slice()).map_err(|_| P12Error)?,
        iterations: MAC_ITERATIONS,
    };
    let pfx = Pfx {
        version: Version::V3,
        auth_safe: outer,
        mac_data: Some(mac_data),
    };
    der_of(&pfx)
}

/// Parsed contents of a `PKCS#12` archive after MAC verification.
pub(crate) struct ParsedP12 {
    pub key_pkcs8_der: Vec<u8>,
    pub certificate_der: Vec<u8>,
    pub friendly_name: Option<String>,
}

/// Parse `pkcs12_der`, verify its integrity MAC, decrypt the key bag
/// with `password`, and return the key/cert pair. Any failure
/// collapses to [`P12Error`].
///
/// # Errors
/// [`P12Error`] on malformed DER, MAC mismatch, wrong password, or
/// unsupported protection.
pub(crate) fn parse_p12(pkcs12_der: &[u8], password: &str) -> P12Result<ParsedP12> {
    let pfx = Pfx::from_der(pkcs12_der).map_err(|_| P12Error)?;
    if pfx.auth_safe.content_type != OID_DATA {
        return Err(P12Error);
    }
    let auth_safe_octet =
        OctetString::from_der(&der_of(&pfx.auth_safe.content)?).map_err(|_| P12Error)?;
    let auth_safe_bytes = auth_safe_octet.as_bytes();
    verify_mac(&pfx, auth_safe_bytes, password)?;
    let auth_safe = AuthenticatedSafe::from_der(auth_safe_bytes).map_err(|_| P12Error)?;
    let mut key_pkcs8_der: Option<Vec<u8>> = None;
    let mut certificate_der: Option<Vec<u8>> = None;
    let mut friendly_name: Option<String> = None;
    for content_info in &auth_safe {
        let bags = safe_contents_of(content_info, password)?;
        for bag in &bags {
            if friendly_name.is_none() {
                friendly_name = bag_friendly_name(bag);
            }
            if bag.bag_id == pkcs12::PKCS_12_PKCS8_KEY_BAG_OID {
                if key_pkcs8_der.is_none() {
                    key_pkcs8_der = Some(decrypt_key_bag(bag, password)?);
                }
            } else if bag.bag_id == pkcs12::PKCS_12_CERT_BAG_OID && certificate_der.is_none() {
                certificate_der = Some(parse_cert_bag(bag)?);
            }
        }
    }
    let (Some(key_pkcs8_der), Some(certificate_der)) = (key_pkcs8_der, certificate_der) else {
        return Err(P12Error);
    };
    Ok(ParsedP12 {
        key_pkcs8_der,
        certificate_der,
        friendly_name,
    })
}

fn verify_mac(pfx: &Pfx, auth_safe_bytes: &[u8], password: &str) -> P12Result<()> {
    let mac_data = pfx.mac_data.as_ref().ok_or(P12Error)?;
    if mac_data.mac.algorithm.oid != OID_SHA256 {
        return Err(P12Error);
    }
    let key = derive_key_utf8::<Sha256>(
        password,
        mac_data.mac_salt.as_bytes(),
        Pkcs12KeyType::Mac,
        mac_data.iterations,
        32,
    )
    .map_err(|_| P12Error)?;
    let mut mac_state = Hmac::<Sha256>::new_from_slice(&key).map_err(|_| P12Error)?;
    mac_state.update(auth_safe_bytes);
    let expected = mac_state.finalize().into_bytes();
    if constant_time_eq(&expected, mac_data.mac.digest.as_bytes()) {
        Ok(())
    } else {
        Err(P12Error)
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn safe_contents_of(content_info: &ContentInfo, password: &str) -> P12Result<SafeContents> {
    if content_info.content_type == OID_DATA {
        let octet = OctetString::from_der(&der_of(&content_info.content)?).map_err(|_| P12Error)?;
        SafeContents::from_der(octet.as_bytes()).map_err(|_| P12Error)
    } else if content_info.content_type == OID_ENCRYPTED_DATA {
        decrypt_safe_contents(content_info, password)
    } else {
        // Unknown content types are skipped, not trusted: with no key
        // or cert bag found overall, parsing still fails closed.
        Ok(Vec::new())
    }
}

fn decrypt_safe_contents(content_info: &ContentInfo, password: &str) -> P12Result<SafeContents> {
    let encrypted =
        EncryptedData::from_der(&der_of(&content_info.content)?).map_err(|_| P12Error)?;
    let params_any = encrypted
        .enc_content_info
        .content_enc_alg
        .parameters
        .ok_or(P12Error)?;
    let params = pkcs5::pbes2::Parameters::from_der(&der_of(&params_any)?).map_err(|_| P12Error)?;
    let scheme = pkcs5::EncryptionScheme::from(params);
    let ciphertext_octet = encrypted
        .enc_content_info
        .encrypted_content
        .ok_or(P12Error)?;
    let mut ciphertext = ciphertext_octet.as_bytes().to_vec();
    let plaintext = scheme
        .decrypt_in_place(password, &mut ciphertext)
        .map_err(|_| P12Error)?;
    SafeContents::from_der(plaintext).map_err(|_| P12Error)
}

fn decrypt_key_bag(bag: &SafeBag, password: &str) -> P12Result<Vec<u8>> {
    let encrypted_key = parse_encrypted_key(&bag.bag_value)?;
    let secret = encrypted_key
        .decrypt(password.as_bytes())
        .map_err(|_| P12Error)?;
    Ok(secret.as_bytes().to_vec())
}

fn parse_encrypted_key(bag_value: &[u8]) -> P12Result<pkcs8::EncryptedPrivateKeyInfoOwned> {
    if let Ok(cs) = ContextSpecific::<pkcs8::EncryptedPrivateKeyInfoOwned>::from_der(bag_value) {
        return Ok(cs.value);
    }
    pkcs8::EncryptedPrivateKeyInfoOwned::from_der(bag_value).map_err(|_| P12Error)
}

fn parse_cert_bag(bag: &SafeBag) -> P12Result<Vec<u8>> {
    let cert_bag = parse_cert_bag_value(&bag.bag_value)?;
    if cert_bag.cert_id != pkcs12::PKCS_12_X509_CERT_OID {
        return Err(P12Error);
    }
    Ok(cert_bag.cert_value.as_bytes().to_vec())
}

fn parse_cert_bag_value(bag_value: &[u8]) -> P12Result<CertBag> {
    if let Ok(cs) = ContextSpecific::<CertBag>::from_der(bag_value) {
        return Ok(cs.value);
    }
    CertBag::from_der(bag_value).map_err(|_| P12Error)
}

fn bag_friendly_name(bag: &SafeBag) -> Option<String> {
    let attributes = bag.bag_attributes.as_ref()?;
    for attribute in attributes.iter() {
        if attribute.oid != OID_FRIENDLY_NAME {
            continue;
        }
        for value in attribute.values.iter() {
            if let Some(name) = decode_bmp_string(value) {
                return Some(name);
            }
        }
    }
    None
}

fn decode_bmp_string(value: &Any) -> Option<String> {
    // BMPString universal tag byte (value.tag() is not available on
    // the pinned der 0.8.1 `Any` type).
    let encoded = value.to_der().ok()?;
    if encoded.first() != Some(&0x1e) {
        return None;
    }
    let bytes = value.value();
    let mut units = Vec::with_capacity(bytes.len() / 2);
    let mut index = 0;
    while index + 1 < bytes.len() {
        units.push(u16::from_be_bytes([bytes[index], bytes[index + 1]]));
        index += 2;
    }
    String::from_utf16(&units).ok()
}
