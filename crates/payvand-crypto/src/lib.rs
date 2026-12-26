//! Secret handling helpers and public-key fingerprint formatting.
//!
//! This crate intentionally contains **no cryptographic primitives of
//! its own**. Hashing, signing, `PKCS#12`, and `X.509` are performed by
//! maintained standard libraries behind the traits in
//! `payvand-application` (see `docs/ARCHITECTURE.md` section 5). The
//! optional `sha256` feature wires the real `RustCrypto` implementation;
//! without it, [`unavailable_sha256`] fails closed.

use std::fmt;

/// A password held in memory with best-effort zeroization on drop.
///
/// Zeroization here is hygiene, not a guarantee: copies may exist in
/// registers, stack slots, or swap. The type never implements `Debug`,
/// `Display`, or serialization, so a password cannot leak through logs
/// or formatting by accident.
pub struct SecretPassword {
    bytes: Vec<u8>,
}

impl SecretPassword {
    #[must_use]
    pub fn new(bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            bytes: bytes.into(),
        }
    }

    #[must_use]
    pub fn from_text(value: &str) -> Self {
        Self {
            bytes: value.as_bytes().to_vec(),
        }
    }

    /// Borrow the secret bytes for a crypto adapter. Callers must not log,
    /// persist, or copy the returned slice unnecessarily.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }
}

impl Drop for SecretPassword {
    fn drop(&mut self) {
        // Best-effort overwrite before the Vec releases its allocation.
        for byte in &mut self.bytes {
            // `black_box` discourages the compiler from deleting the stores
            // as dead code; this is not a formal erasure guarantee.
            std::hint::black_box(&mut *byte);
            *byte = 0;
        }
        std::hint::black_box(&self.bytes);
    }
}

impl fmt::Debug for SecretPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretPassword(***)")
    }
}

/// Lowercase hex encoding of raw bytes (formatting only, no hashing).
#[must_use]
pub fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Parse lowercase/uppercase hex into bytes. Returns `None` on odd length
/// or non-hex input.
#[must_use]
pub fn hex_decode(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let hi = char::from(bytes[index]).to_digit(16)?;
        let lo = char::from(bytes[index + 1]).to_digit(16)?;
        out.push(u8::try_from((hi << 4) | lo).unwrap_or_default());
        index += 2;
    }
    Some(out)
}

/// Format a 32-byte SHA-256 fingerprint as colon-separated uppercase hex,
/// the conventional certificate fingerprint display form.
#[must_use]
pub fn format_fingerprint_sha256(digest: &[u8; 32]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(32 * 3 - 1);
    for (index, byte) in digest.iter().enumerate() {
        if index > 0 {
            out.push(':');
        }
        let _ = write!(out, "{byte:02X}");
    }
    out
}

/// True when two 32-byte digests match. The comparison does not
/// short-circuit on the first differing byte.
#[must_use]
pub fn fingerprint_matches(candidate: &[u8; 32], expected: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for (a, b) in candidate.iter().zip(expected.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Error returned by a hasher that has no standard-library adapter wired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HasherUnavailable;

impl fmt::Display for HasherUnavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SHA-256 adapter unavailable in this build (Phase 0 gate pending)")
    }
}

impl std::error::Error for HasherUnavailable {}

/// Fails closed until a maintained `SHA-256` implementation (for example the
/// `RustCrypto` `sha2` crate) is added behind the application hasher port.
///
/// # Errors
/// Always returns [`HasherUnavailable`] in this build.
pub fn unavailable_sha256(_data: &[u8]) -> Result<[u8; 32], HasherUnavailable> {
    Err(HasherUnavailable)
}

/// SHA-256 digest via the maintained `RustCrypto` `sha2` crate.
/// Available only with the `sha256` feature (Phase 0 gate).
#[cfg(feature = "sha256")]
#[must_use]
pub fn sha256_digest(data: &[u8]) -> [u8; 32] {
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(data);
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_debug_never_prints_secret() {
        let secret = SecretPassword::from_text("correct horse battery staple");
        let rendered = format!("{secret:?}");
        assert!(!rendered.contains("correct"));
        assert_eq!(rendered, "SecretPassword(***)");
    }

    #[test]
    fn hex_roundtrip() {
        let bytes = [0x00u8, 0xff, 0x24, 0xea];
        assert_eq!(hex_lower(&bytes), "00ff24ea");
        assert_eq!(hex_decode("00FF24ea").unwrap(), bytes);
        assert_eq!(hex_decode("0"), None);
        assert_eq!(hex_decode("zz"), None);
    }

    #[test]
    fn fingerprint_formatting_and_matching() {
        let mut digest = [0u8; 32];
        digest[0] = 0x24;
        digest[31] = 0x87;
        let formatted = format_fingerprint_sha256(&digest);
        assert!(formatted.starts_with("24:00:"));
        assert!(formatted.ends_with(":87"));
        assert!(fingerprint_matches(&digest, &digest));
        let mut other = digest;
        other[5] ^= 1;
        assert!(!fingerprint_matches(&digest, &other));
    }

    #[test]
    fn unavailable_hasher_fails_closed() {
        assert_eq!(unavailable_sha256(b"payvand"), Err(HasherUnavailable));
    }
}
