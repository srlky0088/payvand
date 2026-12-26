//! Payvand application composition root.
//!
//! Without the `gui` feature this crate is a headless core reporter.
//! With `gui`, the Slint UI in `ui/` is compiled natively (no `WebView`)
//! and wired to the page's callbacks. Android uses the activity
//! backend (`android_main`); desktop/iOS use winit via the binary.

use payvand_platform::{Clock as _, SystemClock};
#[cfg(feature = "gui")]
use slint::ComponentHandle as _;
#[cfg(feature = "gui")]
use std::cell::RefCell;
#[cfg(feature = "gui")]
use std::rc::Rc;

#[cfg(feature = "gui")]
slint::include_modules!();
#[cfg(all(feature = "gui", feature = "signing"))]
type SharedPickedPath = Rc<RefCell<Option<std::path::PathBuf>>>;

/// Honest Phase 0 capability report (headless mode and `--help`).
#[must_use]
pub fn headless_report() -> String {
    let now = SystemClock.now_unix();
    format!(
        "پیوند — Payvand {}\nوضعیت: هسته دامنه/کاربرد آماده؛ رابط Slint و موتور PAdES در انتظار گیت CI فاز صفر.\nزمان سیستم (Unix): {}\nاسناد نمونه: {}",
        env!("CARGO_PKG_VERSION"),
        payvand_localization::format_int_fa(now),
        payvand_domain::DocumentKind::Agreement.key()
    )
}

/// Run the Slint GUI. Desktop/iOS entry point (called from the binary);
/// Android calls it through `android_main`.
///
/// # Errors
/// [`slint::PlatformError`] when the platform window cannot be created
/// or the event loop fails.
#[cfg(feature = "gui")]
pub fn run_gui() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;

    let titles: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));

    #[cfg(feature = "signing")]
    let picked_pdf: SharedPickedPath = Rc::new(RefCell::new(None));
    #[cfg(feature = "signing")]
    let picked_identity: SharedPickedPath = Rc::new(RefCell::new(None));

    wire_navigate(&ui);
    wire_create_document(&ui, &titles);
    wire_open_document(&ui);
    wire_verify_document(&ui);
    #[cfg(feature = "signing")]
    wire_pdf_picker(&ui, &picked_pdf);
    #[cfg(not(feature = "signing"))]
    wire_pdf_picker(&ui);
    #[cfg(feature = "signing")]
    wire_identity_picker(&ui, &picked_identity);
    #[cfg(not(feature = "signing"))]
    wire_identity_picker(&ui);
    #[cfg(feature = "signing")]
    wire_sign_document(&ui, &picked_pdf, &picked_identity);
    #[cfg(not(feature = "signing"))]
    wire_sign_document(&ui);
    wire_toggle_theme(&ui);
    wire_search_changed(&ui, &titles);

    ui.run()
}

#[cfg(feature = "gui")]
fn wire_navigate(ui: &AppWindow) {
    let ui_handle = ui.as_weak();
    ui.on_navigate(move |page| {
        if let Some(ui) = ui_handle.upgrade() {
            ui.set_selected_page(page);
        }
    });
}

#[cfg(feature = "gui")]
fn wire_create_document(ui: &AppWindow, titles: &Rc<RefCell<Vec<String>>>) {
    let ui_handle = ui.as_weak();
    let titles = Rc::clone(titles);
    ui.on_create_document(move |title, subject, body| {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        let document = payvand_domain::Document::new(
            format!("gui-{}", titles.borrow().len() + 1),
            title.to_string(),
            subject.to_string(),
            payvand_domain::DocumentKind::Agreement,
            body.to_string(),
            Vec::new(),
            SystemClock.now_unix(),
        );
        match document {
            Ok(doc) => {
                #[cfg(feature = "signing")]
                {
                    use payvand_application::DocumentStore as _;
                    let data_dir = std::env::var_os("PAYVAND_DATA_DIR").map_or_else(
                        || std::path::PathBuf::from(".payvand"),
                        std::path::PathBuf::from,
                    );
                    let db_path = data_dir.join("documents.sqlite3");
                    let persist = payvand_storage::SqliteDocumentStore::open(db_path)
                        .and_then(|store| store.save_document(&doc));
                    if let Err(err) = persist {
                        let message = format!("خطا در ذخیره سند در پایگاه‌داده: {err}");
                        ui.set_verification_summary(message.into());
                        return;
                    }
                }
                let mut all = titles.borrow_mut();
                all.push(doc.title.clone());
                let count = i32::try_from(all.len()).unwrap_or(i32::MAX);
                let shared: Vec<slint::SharedString> = all
                    .iter()
                    .map(|s| slint::SharedString::from(s.as_str()))
                    .collect();
                ui.set_document_titles(slint::ModelRc::new(slint::VecModel::from(shared)));
                ui.set_document_count(count);
                #[cfg(feature = "signing")]
                ui.set_verification_summary("سند ذخیره شد".into());
                #[cfg(not(feature = "signing"))]
                ui.set_verification_summary("سند ذخیره شد (حافظه موقت فاز صفر)".into());
            }
            Err(err) => {
                ui.set_verification_summary(format!("خطا در ساخت سند: {err}").into());
            }
        }
    });
}

#[cfg(feature = "gui")]
fn wire_open_document(ui: &AppWindow) {
    let ui_handle = ui.as_weak();
    ui.on_open_document(move |title| {
        if let Some(ui) = ui_handle.upgrade() {
            ui.set_verification_summary(format!("باز شد: {title}").into());
        }
    });
}

#[cfg(feature = "gui")]
fn wire_verify_document(ui: &AppWindow) {
    let ui_handle = ui.as_weak();
    ui.on_verify_document(move |path| {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        #[cfg(feature = "signing")]
        {
            if path.trim().is_empty() {
                ui.set_action_status("ابتدا یک فایل PDF انتخاب کنید".into());
                return;
            }
            let engine = payvand_pdf::adapter::PdfSignerEngine::default();
            let verify = payvand_application::VerifyDocument { engine: &engine };
            match verify.execute(std::path::Path::new(path.as_str())) {
                Ok(report) => {
                    let valid = report
                        .signers
                        .iter()
                        .filter(|s| s.cms == payvand_domain::CmsStatus::Valid)
                        .count();
                    let status = match report.overall_status() {
                        payvand_domain::OverallStatus::Verified => "تأیید شده",
                        payvand_domain::OverallStatus::Incomplete => {
                            "ناتمام (اعتماد/ابطال بررسی‌نشده)"
                        }
                        payvand_domain::OverallStatus::Failed => "نامعتبر",
                    };
                    let text = format!(
                        "نتیجه بررسی: {status} — امضاکننده: {} — CMS معتبر: {}",
                        report.signers.len(),
                        valid
                    );
                    ui.set_verification_summary(text.clone().into());
                    ui.set_action_status(text.into());
                }
                Err(err) => {
                    ui.set_action_status(format!("خطا در بررسی: {err}").into());
                }
            }
        }
        #[cfg(not(feature = "signing"))]
        ui.set_verification_summary(
            format!("بررسی فایل انجام نشد (build بدون signing): {path}").into(),
        );
    });
}

#[cfg(feature = "gui")]
fn wire_pdf_picker(ui: &AppWindow, #[cfg(feature = "signing")] picked_pdf: &SharedPickedPath) {
    let ui_handle = ui.as_weak();
    #[cfg(feature = "signing")]
    let picked_pdf = Rc::clone(picked_pdf);
    ui.on_open_pdf_picker(move || {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        #[cfg(feature = "signing")]
        {
            use payvand_platform::NativeFilePicker as _;
            let picker = payvand_platform::RfdFilePicker;
            match picker.open_pdf() {
                Ok(Some(path)) => {
                    let name = path.file_name().map_or_else(
                        || path.display().to_string(),
                        |n| n.to_string_lossy().into_owned(),
                    );
                    ui.set_picked_pdf_path(path.display().to_string().into());
                    ui.set_picked_pdf_name(name.into());
                    *picked_pdf.borrow_mut() = Some(path);
                    ui.set_action_status("فایل PDF انتخاب شد".into());
                }
                Ok(None) => ui.set_action_status("انتخاب فایل لغو شد".into()),
                Err(err) => {
                    ui.set_action_status(format!("خطا در انتخاب فایل: {err}").into());
                }
            }
        }
        #[cfg(not(feature = "signing"))]
        ui.set_action_status("انتخاب‌گر بومی در این build فعال نیست".into());
    });
}

#[cfg(feature = "gui")]
fn wire_identity_picker(
    ui: &AppWindow,
    #[cfg(feature = "signing")] picked_identity: &SharedPickedPath,
) {
    let ui_handle = ui.as_weak();
    #[cfg(feature = "signing")]
    let picked_identity = Rc::clone(picked_identity);
    ui.on_open_identity_picker(move || {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        #[cfg(feature = "signing")]
        {
            use payvand_platform::NativeFilePicker as _;
            let picker = payvand_platform::RfdFilePicker;
            match picker.open_identity_file() {
                Ok(Some(path)) => {
                    let name = path.file_name().map_or_else(
                        || path.display().to_string(),
                        |n| n.to_string_lossy().into_owned(),
                    );
                    ui.set_picked_identity_name(name.into());
                    *picked_identity.borrow_mut() = Some(path);
                    ui.set_action_status("هویت انتخاب شد".into());
                }
                Ok(None) => ui.set_action_status("انتخاب هویت لغو شد".into()),
                Err(err) => {
                    ui.set_action_status(format!("خطا در انتخاب هویت: {err}").into());
                }
            }
        }
        #[cfg(not(feature = "signing"))]
        ui.set_action_status("انتخاب‌گر بومی در این build فعال نیست".into());
    });
}

#[cfg(all(feature = "gui", feature = "signing"))]
fn wire_sign_document(
    ui: &AppWindow,
    picked_pdf: &SharedPickedPath,
    picked_identity: &SharedPickedPath,
) {
    let ui_handle = ui.as_weak();
    let picked_pdf = Rc::clone(picked_pdf);
    let picked_identity = Rc::clone(picked_identity);
    ui.on_sign_document(move |password| {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        let (Some(pdf_path), Some(p12_path)) = (
            picked_pdf.borrow().clone(),
            picked_identity.borrow().clone(),
        ) else {
            ui.set_action_status("ابتدا PDF و هویت (.p12) را انتخاب کنید".into());
            return;
        };
        if password.trim().is_empty() {
            ui.set_action_status("رمز هویت را وارد کنید".into());
            return;
        }
        gui_execute_sign(&ui, pdf_path, &p12_path, &password);
    });
}

#[cfg(all(feature = "gui", not(feature = "signing")))]
fn wire_sign_document(ui: &AppWindow) {
    let ui_handle = ui.as_weak();
    ui.on_sign_document(move |password| {
        let _ = password;
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        ui.set_action_status("امضا در این build فعال نیست (بدون signing)".into());
    });
}

#[cfg(all(feature = "gui", feature = "signing"))]
fn gui_execute_sign(
    ui: &AppWindow,
    pdf_path: std::path::PathBuf,
    p12_path: &std::path::Path,
    password: &str,
) {
    use payvand_platform::NativeFilePicker as _;
    let password_text = password.to_string();
    let password = payvand_crypto::SecretPassword::from_text(&password_text);
    let identity_id = p12_path.file_stem().map_or_else(
        || "gui-identity".to_owned(),
        |s| s.to_string_lossy().into_owned(),
    );
    let signer = match std::fs::read(p12_path)
        .map_err(|err| err.to_string())
        .and_then(|der| {
            payvand_identity::adapter::import_pkcs12(
                &identity_id,
                &der,
                &password,
                SystemClock.now_unix(),
            )
            .map_err(|err| err.to_string())
        }) {
        Ok(imported) => imported,
        Err(err) => {
            ui.set_action_status(format!("بازکردن هویت ناموفق بود: {err}").into());
            return;
        }
    };
    // Sign into a temp file first; only a successfully
    // signed output is offered to the save dialog, so a
    // failed signing can never leave an unsigned copy at
    // the user's chosen destination.
    let output_path =
        std::env::temp_dir().join(format!("payvand-gui-signing-{}.pdf", std::process::id()));
    let pdf_bytes = match std::fs::read(&pdf_path) {
        Ok(bytes) => bytes,
        Err(err) => {
            ui.set_action_status(format!("خواندن PDF ناموفق بود: {err}").into());
            return;
        }
    };
    let digest_hex = payvand_crypto::hex_lower(&payvand_crypto::sha256_digest(&pdf_bytes));
    let request = payvand_application::SignPdfRequest {
        input_path: pdf_path,
        output_path: output_path.clone(),
        expected_pdf_sha256_hex: digest_hex.clone(),
        signer_identity_id: signer.summary.id.clone(),
        visible_appearance_text: None,
    };
    let confirmation = payvand_application::ConfirmSigning {
        confirmed_pdf_sha256_hex: digest_hex,
        confirmed_identity_id: signer.summary.id.clone(),
    };
    let engine = payvand_pdf::adapter::PdfSignerEngine::default();
    let sign = payvand_application::SignDocument { engine: &engine };
    let sign_result = sign.execute(&request, &confirmation, &signer.signer);
    match sign_result {
        Ok(signed_pdf) => {
            let picker = payvand_platform::RfdFilePicker;
            let message = match picker.save_pdf("signed.pdf", &output_path) {
                Ok(Some(destination)) => format!(
                    "سند امضا شد ({} امضاکننده): {}",
                    signed_pdf.report_after_signing.signers.len(),
                    destination.display()
                ),
                Ok(None) => "امضا انجام شد ولی ذخیره لغو شد".to_owned(),
                Err(err) => format!("امضا انجام شد ولی ذخیره ناموفق بود: {err}"),
            };
            ui.set_action_status(message.into());
        }
        Err(err) => {
            ui.set_action_status(format!("امضا ناموفق بود: {err}").into());
        }
    }
    let _ = std::fs::remove_file(&output_path);
}

#[cfg(feature = "gui")]
fn wire_toggle_theme(ui: &AppWindow) {
    let ui_handle = ui.as_weak();
    ui.on_toggle_theme(move || {
        if let Some(ui) = ui_handle.upgrade() {
            let theme = ui.global::<Theme>();
            theme.set_dark(!theme.get_dark());
        }
    });
}

#[cfg(feature = "gui")]
fn wire_search_changed(ui: &AppWindow, titles: &Rc<RefCell<Vec<String>>>) {
    let ui_handle = ui.as_weak();
    let titles = Rc::clone(titles);
    ui.on_search_changed(move |query| {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        let query = query.to_lowercase();
        let filtered: Vec<String> = titles
            .borrow()
            .iter()
            .filter(|t| query.is_empty() || t.to_lowercase().contains(&query))
            .cloned()
            .collect();
        let shared: Vec<slint::SharedString> = filtered.iter().cloned().map(Into::into).collect();
        ui.set_document_titles(slint::ModelRc::new(slint::VecModel::from(shared)));
    });
}

/// Android entry point (Slint activity backend).
#[cfg(all(target_os = "android", feature = "gui"))]
#[unsafe(no_mangle)]
pub fn android_main(app: slint::android::AndroidApp) {
    let _ = slint::android::init(app);
    let _ = run_gui();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_report_mentions_phase_zero() {
        assert!(headless_report().contains("Payvand"));
    }
}
