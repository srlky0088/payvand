//! Narrow JNI boundary for the Android presentation shell.
//!
//! This initial bridge deliberately exposes one harmless, real operation
//! from the existing Rust core. Product operations will be added through
//! typed, versioned JNI methods; domain and cryptographic logic stays in
//! the existing Rust crates.

use core::ffi::c_void;
use payvand_domain::DocumentKind;
use payvand_localization::kind_label;

/// JNI export for `NativeBridge.nativeCoreSelfCheck()`.
///
/// The JNI environment and class pointers are opaque and are not dereferenced.
/// JNI's jboolean is an unsigned 8-bit value; 0 means false and 1 means true.
///
/// # Safety
/// The caller must be the JVM invoking the matching static native method.
/// The opaque JNI arguments are intentionally unused and no Rust-owned
/// pointer or reference is retained or returned.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_srlky0088_payvand_NativeBridge_nativeCoreSelfCheck(
    _env: *mut c_void,
    _class: *mut c_void,
) -> u8 {
    u8::from(kind_label(&DocumentKind::Agreement) == "قرارداد")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_smoke_check_uses_existing_persian_domain_label() {
        assert_eq!(
            kind_label(&DocumentKind::Agreement),
            "قرارداد"
        );
        assert_eq!(
            Java_com_srlky0088_payvand_NativeBridge_nativeCoreSelfCheck(
                core::ptr::null_mut(),
                core::ptr::null_mut()
            ),
            1
        );
    }
}
