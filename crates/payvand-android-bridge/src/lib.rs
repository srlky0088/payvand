//! Narrow JNI boundary for the Android presentation shell.
//!
//! The bridge exposes typed document operations. Product validation,
//! identifiers, persistence and ordering remain in the Rust application
//! and runtime layers. Android owns the UI and supplies its private data path.

use jni::objects::{JClass, JString};
use jni::{EnvUnowned, strings::JNIString};
use payvand_domain::DocumentKind;
use payvand_localization::kind_label;
use payvand_runtime::PayvandRuntime;

/// Convert a successful Rust response into a Java String. The JNI crate
/// catches panics at the EnvUnowned boundary and resolves JNI errors into
/// a Java RuntimeException rather than unwinding into the VM.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_srlky0088_payvand_NativeBridge_nativeCoreSelfCheck(
    _env: *mut core::ffi::c_void,
    _class: *mut core::ffi::c_void,
) -> u8 {
    u8::from(kind_label(&DocumentKind::Agreement) == "قرارداد")
}

/// Create a document through PayvandRuntime and the existing application use-case.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_srlky0088_payvand_NativeBridge_nativeCreateDocument<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    data_dir: JString<'caller>,
    title: JString<'caller>,
    subject: JString<'caller>,
    body: JString<'caller>,
    kind: JString<'caller>,
) -> JString<'caller> {
    let outcome = unowned_env.with_env(|env| -> Result<_, jni::errors::Error> {
        let data_dir: String = data_dir.to_string();
        let title: String = title.to_string();
        let subject: String = subject.to_string();
        let body: String = body.to_string();
        let kind: String = kind.to_string();

        let message = match PayvandRuntime::open(data_dir)
            .and_then(|runtime| runtime.create_document(&title, &subject, &body, &kind))
        {
            Ok(document) => format!("سند ذخیره شد؛ شناسه: {}", document.id),
            Err(error) => format!("ذخیرهٔ سند ناموفق بود: {error}"),
        };

        JNIString::from(message).into_string(env)
    });
    outcome.resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

/// Return the persisted local document list through the application use-case.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_srlky0088_payvand_NativeBridge_nativeListDocuments<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    data_dir: JString<'caller>,
) -> JString<'caller> {
    let outcome = unowned_env.with_env(|env| -> Result<_, jni::errors::Error> {
        let data_dir: String = data_dir.to_string();
        let message = match PayvandRuntime::open(data_dir)
            .and_then(|runtime| runtime.documents_summary())
        {
            Ok(summary) => summary,
            Err(error) => format!("خواندن فهرست اسناد ناموفق بود: {error}"),
        };
        JNIString::from(message).into_string(env)
    });
    outcome.resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

/// Return the number of registered public identity records.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_srlky0088_payvand_NativeBridge_nativeIdentityCount<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    data_dir: JString<'caller>,
) -> jni::sys::jint {
    let outcome = unowned_env.with_env(|_env| -> Result<jni::sys::jint, jni::errors::Error> {
        let data_dir: String = data_dir.to_string();
        let count = PayvandRuntime::open(data_dir)
            .and_then(|runtime| runtime.list_identities())
            .unwrap_or(0);
        Ok(i32::try_from(count).unwrap_or(i32::MAX))
    });
    outcome.resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_smoke_check_uses_existing_persian_domain_label() {
        assert_eq!(kind_label(&DocumentKind::Agreement), "قرارداد");
        assert_eq!(
            Java_com_srlky0088_payvand_NativeBridge_nativeCoreSelfCheck(
                core::ptr::null_mut(),
                core::ptr::null_mut()
            ),
            1
        );
    }
}
