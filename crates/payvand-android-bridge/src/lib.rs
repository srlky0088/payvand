//! Narrow JNI boundary for the Android presentation shell.
//!
//! Product validation, random identifiers, persistence and ordering remain
//! in the existing Rust application/runtime layers. Android owns the native
//! UI and passes only its app-private data directory to this boundary.

use jni::objects::{JClass, JString};
use jni::EnvUnowned;
use payvand_domain::DocumentKind;
use payvand_localization::kind_label;
use payvand_runtime::PayvandRuntime;

#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_srlky0088_payvand_NativeBridge_nativeCoreSelfCheck(
    _env: *mut core::ffi::c_void,
    _class: *mut core::ffi::c_void,
) -> u8 {
    u8::from(kind_label(&DocumentKind::Agreement) == "قرارداد")
}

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

        JString::from_str(env, message)
    });
    outcome.resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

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
        JString::from_str(env, message)
    });
    outcome.resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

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
            .and_then(|runtime| runtime.list_identities());
        // A store failure is a typed negative status for the Java UI, not
        // an exception escaping a JNI callback.
        Ok(match count {
            Ok(value) => i32::try_from(value).unwrap_or(i32::MAX),
            Err(_) => -1,
        })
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
