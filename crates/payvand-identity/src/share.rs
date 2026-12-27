//! Public identity sharing payload and QR rendering (SPEC sections
//! 3 and 6.2). The payload carries the certificate fingerprint only
//! — never key material, a password, or a `.p12` file — so it is
//! safe to print, photograph, or transmit over any channel. The
//! receiver compares the fingerprint out-of-band before trusting.

use payvand_domain::is_sha256_hex;

/// Prefix of the versioned identity-sharing payload format.
pub const IDENTITY_SHARE_PREFIX: &str = "payvand-identity:v1:";

/// Quiet-zone width in modules around the QR symbol.
const QR_QUIET_MODULES: usize = 4;

/// Build the share payload for a certificate fingerprint
/// (64 hex characters, case-insensitive). Returns `None` for a
/// malformed fingerprint.
#[must_use]
pub fn identity_share_payload(fingerprint_sha256_hex: &str) -> Option<String> {
    let normalized = fingerprint_sha256_hex.to_ascii_lowercase();
    if !is_sha256_hex(&normalized) {
        return None;
    }
    Some(format!("{IDENTITY_SHARE_PREFIX}{normalized}"))
}

/// Parse a share payload back to the normalized fingerprint.
/// Surrounding whitespace is tolerated (scanner input); anything
/// else malformed is rejected.
#[must_use]
pub fn parse_identity_share_payload(text: &str) -> Option<String> {
    let fingerprint = text.trim().strip_prefix(IDENTITY_SHARE_PREFIX)?;
    let normalized = fingerprint.to_ascii_lowercase();
    if !is_sha256_hex(&normalized) {
        return None;
    }
    Some(normalized)
}

/// Render `payload` as a QR code RGBA image (dark modules on white,
/// with the standard 4-module quiet zone), `scale` pixels per
/// module. Returns `(width, height, rgba)` or `None` when the
/// payload cannot be encoded at error-correction level M.
#[must_use]
pub fn identity_qr_rgba(payload: &str, scale: u32) -> Option<(u32, u32, Vec<u8>)> {
    let qr = qrcodegen::QrCode::encode_text(payload, qrcodegen::QrCodeEcc::Medium).ok()?;
    let modules = usize::try_from(qr.size()).ok()?;
    let scale_usize = scale.max(1) as usize;
    let dim_modules = modules + 2 * QR_QUIET_MODULES;
    let dim_usize = dim_modules.checked_mul(scale_usize)?;
    let dim = u32::try_from(dim_usize).ok()?;
    let buffer_len = dim_usize.checked_mul(dim_usize)?.checked_mul(4)?;
    // Opaque white background (R=G=B=A=255).
    let mut pixels = vec![255u8; buffer_len];
    for module_y in 0..qr.size() {
        for module_x in 0..qr.size() {
            if !qr.get_module(module_x, module_y) {
                continue;
            }
            let (Ok(module_x_usize), Ok(module_y_usize)) =
                (usize::try_from(module_x), usize::try_from(module_y))
            else {
                continue;
            };
            let x0 = (module_x_usize + QR_QUIET_MODULES) * scale_usize;
            let y0 = (module_y_usize + QR_QUIET_MODULES) * scale_usize;
            for dy in 0..scale_usize {
                for dx in 0..scale_usize {
                    let index = ((y0 + dy) * dim_usize + (x0 + dx)) * 4;
                    pixels[index] = 0;
                    pixels[index + 1] = 0;
                    pixels[index + 2] = 0;
                }
            }
        }
    }
    Some((dim, dim, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_roundtrips_and_normalizes() {
        let fingerprint = "AB".repeat(32);
        let payload = identity_share_payload(&fingerprint).unwrap();
        assert_eq!(payload, format!("payvand-identity:v1:{}", "ab".repeat(32)));
        assert_eq!(
            parse_identity_share_payload(&payload),
            Some("ab".repeat(32))
        );
        assert_eq!(
            parse_identity_share_payload(&format!("  {payload}\n")),
            Some("ab".repeat(32))
        );
    }

    #[test]
    fn malformed_inputs_are_rejected() {
        assert_eq!(identity_share_payload("xyz"), None);
        assert_eq!(identity_share_payload(&"ab".repeat(31)), None);
        assert_eq!(
            parse_identity_share_payload("payvand-identity:v1:xyz"),
            None
        );
        assert_eq!(parse_identity_share_payload("other:v1:abc"), None);
        assert_eq!(parse_identity_share_payload(""), None);
    }

    #[test]
    fn qr_rgba_renders_dark_modules_on_white() {
        let payload = identity_share_payload(&"cd".repeat(32)).unwrap();
        let (width, height, rgba) = identity_qr_rgba(&payload, 4).unwrap();
        assert_eq!(width, height);
        assert_eq!(rgba.len(), (width * height * 4) as usize);
        // Quiet zone corner is white; the image contains dark pixels.
        assert_eq!(&rgba[0..4], &[255, 255, 255, 255]);
        assert!(rgba.array_chunks::<4>().any(|pixel| pixel[0] == 0));
    }
}
