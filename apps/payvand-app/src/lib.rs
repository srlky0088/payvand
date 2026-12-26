//! Payvand application composition root.
//!
//! Without the `gui` feature this crate is a headless core reporter.
//! With `gui`, the Slint UI in `ui/` is compiled natively (no `WebView`)
//! and wired to the page's callbacks. Android uses the activity
//! backend (`android_main`); desktop/iOS use winit via the binary.

use payvand_platform::{Clock as _, SystemClock};
#[cfg(feature = "gui")]
use std::cell::RefCell;
#[cfg(feature = "gui")]
use std::rc::Rc;

#[cfg(feature = "gui")]
slint::include_modules!();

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
    use slint::ComponentHandle as _;

    let ui = AppWindow::new()?;

    let titles: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));

    {
        let ui_handle = ui.as_weak();
        ui.on_navigate(move |page| {
            if let Some(ui) = ui_handle.upgrade() {
                ui.set_selected_page(page);
            }
        });
    }

    {
        let ui_handle = ui.as_weak();
        let titles = Rc::clone(&titles);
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
                    let mut all = titles.borrow_mut();
                    all.push(doc.title.clone());
                    let count = i32::try_from(all.len()).unwrap_or(i32::MAX);
                    let shared: Vec<slint::SharedString> = all
                        .iter()
                        .map(|s| slint::SharedString::from(s.as_str()))
                        .collect();
                    ui.set_document_titles(slint::ModelRc::new(slint::VecModel::from(shared)));
                    ui.set_document_count(count);
                    ui.set_verification_summary("سند ذخیره شد (حافظه موقت فاز صفر)".into());
                }
                Err(err) => {
                    ui.set_verification_summary(format!("خطا در ساخت سند: {err}").into());
                }
            }
        });
    }

    {
        let ui_handle = ui.as_weak();
        ui.on_open_document(move |title| {
            if let Some(ui) = ui_handle.upgrade() {
                ui.set_verification_summary(format!("باز شد: {title}").into());
            }
        });
    }

    {
        let ui_handle = ui.as_weak();
        ui.on_verify_document(move |path| {
            if let Some(ui) = ui_handle.upgrade() {
                // Phase 0 GUI wiring: cryptographic verification lives in
                // the CLI (`payvand-cli verify`) behind the same engine
                // port. The GUI surface is proved here; engine hookup is
                // a Phase 1 task, reported honestly instead of faked.
                ui.set_verification_summary(
                    format!("بررسی فایل انجام نشد (موتور در رابط گرافیکی فاز ۱): {path}").into(),
                );
            }
        });
    }

    {
        let ui_handle = ui.as_weak();
        ui.on_toggle_theme(move || {
            if let Some(ui) = ui_handle.upgrade() {
                let theme = ui.global::<Theme>();
                theme.set_dark(!theme.get_dark());
            }
        });
    }

    {
        let ui_handle = ui.as_weak();
        let titles = Rc::clone(&titles);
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
            let shared: Vec<slint::SharedString> =
                filtered.iter().cloned().map(Into::into).collect();
            ui.set_document_titles(slint::ModelRc::new(slint::VecModel::from(shared)));
        });
    }

    ui.run()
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
