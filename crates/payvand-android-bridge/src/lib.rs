//! Minimal JNI boundary for the Android native frontend.
//!
//! This G0 entry point deliberately calls an existing application use-case.
//! It uses an in-memory registry only for the startup/bridge smoke test; the
//! persistent Android storage adapter is a later implementation phase.

use std::ffi::c_void;
use std::panic::catch_unwind;

use payvand_application::ListIdentities;
use payvand_storage::InMemoryIdentityRegistry;

/// JNI entry point for org.payvand.app.MainActivity.nativeListIdentityCount.
///
/// Returns the number of identities visible through the application use-case,
/// or -1 if the registry operation fails. No Rust pointers or references cross JNI.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_payvand_app_MainActivity_nativeListIdentityCount(
    _env: *mut c_void,
    _class: *mut c_void,
) -> i32 {
    catch_unwind(|| {
        let registry = InMemoryIdentityRegistry::new();
        ListIdentities { store: &registry }
            .execute()
            .map_or(-1, |identities| {
                i32::try_from(identities.len()).unwrap_or(i32::MAX)
            })
    })
    .unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jni_smoke_calls_the_real_identity_listing_use_case() {
        let count = Java_org_payvand_app_MainActivity_nativeListIdentityCount(
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        assert_eq!(count, 0);
    }
}
