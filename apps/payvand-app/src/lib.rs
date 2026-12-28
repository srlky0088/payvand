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
#[cfg(feature = "gui")]
type SharedPickedPath = Rc<RefCell<Option<std::path::PathBuf>>>;

#[cfg(feature = "gui")]
type SharedIdentityCache = Rc<RefCell<Vec<payvand_domain::RegisteredIdentity>>>;

/// Honest capability report (headless mode and `--help`).
#[must_use]
pub fn headless_report() -> String {
    let now = SystemClock.now_unix();
    format!(
        "پیوند — Payvand {}\nوضعیت: هسته دامنه/کاربرد و رابط گرافیکی آماده؛ امضای PAdES و بررسی اصالت در buildهای دارای قابلیت signing فعال‌اند.\nزمان سیستم (Unix): {}\nنوع سند نمونه: {}",
        env!("CARGO_PKG_VERSION"),
        payvand_localization::format_int_fa(now),
        payvand_domain::DocumentKind::Agreement.key()
    )
}

/// Bundled Vazirmatn weights (SIL OFL 1.1), shared with
/// payvand-pdf-create's PDF text embedding. Registered with the
/// renderer at GUI startup so Persian text renders identically on
/// systems without Vazirmatn installed (and on Android, which has
/// no user font directories). Without this, text falls back to
/// whatever the OS provides — on minimal installs that means
/// missing-glyph boxes for Persian.
#[cfg(feature = "gui")]
const VAZIRMATN_REGULAR: &[u8] =
    include_bytes!("../../../crates/payvand-pdf-create/assets/fonts/Vazirmatn-Regular.ttf");
#[cfg(feature = "gui")]
const VAZIRMATN_MEDIUM: &[u8] =
    include_bytes!("../../../crates/payvand-pdf-create/assets/fonts/Vazirmatn-Medium.ttf");
#[cfg(feature = "gui")]
const VAZIRMATN_BOLD: &[u8] =
    include_bytes!("../../../crates/payvand-pdf-create/assets/fonts/Vazirmatn-Bold.ttf");

/// Register the bundled Vazirmatn weights with Slint's font
/// collection and make them the generic sans-serif fallback.
/// Must run before the first window is created on desktop; on
/// Android the platform is initialized first (by `android_main`),
/// so registration goes into the live shared collection instead.
#[cfg(feature = "gui")]
fn gui_register_bundled_fonts() {
    use slint::fontique_012::fontique;
    fn register_into(collection: &mut fontique::Collection) {
        let mut family_ids = Vec::new();
        for data in [VAZIRMATN_REGULAR, VAZIRMATN_MEDIUM, VAZIRMATN_BOLD] {
            let blob = fontique::Blob::new(std::sync::Arc::new(data.to_vec()));
            let fonts = collection.register_fonts(blob, None);
            family_ids.extend(fonts.iter().map(|(family_id, _)| *family_id));
        }
        collection.set_generic_families(fontique::GenericFamily::SansSerif, family_ids.into_iter());
    }
    let mut collection = fontique::Collection::new(fontique::CollectionOptions {
        system_fonts: true,
        ..Default::default()
    });
    register_into(&mut collection);
    if slint::fontique_012::set_shared_collection(collection).is_err() {
        // Platform already initialized (Android): register into
        // the live shared collection, whose clone shares storage
        // with the renderer.
        let mut live = slint::fontique_012::shared_collection();
        register_into(&mut live);
    }
}

/// Run the Slint GUI. Desktop/iOS entry point (called from the binary);
/// Android calls it through `android_main`.
///
/// # Errors
/// [`slint::PlatformError`] when the platform window cannot be created
/// or the event loop fails.
#[cfg(feature = "gui")]
pub fn run_gui() -> Result<(), slint::PlatformError> {
    gui_register_bundled_fonts();
    let ui = AppWindow::new()?;

    let titles: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));

    #[cfg(feature = "signing")]
    let picked_pdf: SharedPickedPath = Rc::new(RefCell::new(None));
    let picked_identity: SharedPickedPath = Rc::new(RefCell::new(None));

    // Phase 2 initial models: document templates + signatures placeholder.
    let template_titles: Vec<slint::SharedString> = payvand_domain::builtin_templates()
        .iter()
        .map(|template| slint::SharedString::from(template.title))
        .collect();
    ui.set_template_titles(slint::ModelRc::new(slint::VecModel::from(template_titles)));
    // Phase 6: document-kind selector options, Settings metadata.
    let kind_options: Vec<slint::SharedString> = GUI_DOC_KINDS
        .iter()
        .map(|kind| slint::SharedString::from(payvand_localization::kind_label(kind)))
        .collect();
    ui.set_doc_kind_options(slint::ModelRc::new(slint::VecModel::from(kind_options)));
    ui.set_app_version(env!("CARGO_PKG_VERSION").into());
    #[cfg(feature = "signing")]
    {
        ui.set_build_flavor("کامل — امضا، بررسی اصالت و ذخیره‌سازی محلی فعال است".into());
        ui.set_database_path(gui_db_path().display().to_string().into());
    }
    #[cfg(not(feature = "signing"))]
    ui.set_build_flavor("پایه — بدون signing؛ امضا و بررسی اصالت غیرفعال‌اند".into());
    ui.set_signature_lines(slint::ModelRc::new(slint::VecModel::from(vec![
        slint::SharedString::from("هنوز سندی بررسی نشده است. از صفحه «بررسی اصالت» شروع کنید."),
    ])));
    // Load persisted documents at startup so the library and the
    // overview counters reflect the store, not an empty session.
    #[cfg(feature = "signing")]
    {
        use payvand_application::DocumentStore as _;
        if let Ok(store) = payvand_storage::SqliteDocumentStore::open(gui_db_path())
            && let Ok(documents) = store.list_documents()
        {
            *titles.borrow_mut() = documents.iter().map(|d| d.title.clone()).collect();
            gui_publish_titles(&ui, &titles);
            gui_set_dashboard(&ui, &documents);
        }
    }
    let identity_cache: SharedIdentityCache = Rc::new(RefCell::new(Vec::new()));
    wire_navigate(&ui, &identity_cache);
    wire_create_document(&ui, &titles);
    wire_open_document(&ui);
    wire_verify_document(&ui);
    wire_apply_template(&ui);
    #[cfg(feature = "signing")]
    wire_show_identity_qr(&ui, &picked_identity);
    #[cfg(not(feature = "signing"))]
    wire_show_identity_qr(&ui);
    wire_trusted_contacts(&ui);
    wire_export_evidence(&ui);
    wire_revise_document(&ui);
    wire_identity_registry(&ui, &picked_identity, &identity_cache);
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
    wire_refresh_preview(&ui);

    ui.run()
}

#[cfg(feature = "gui")]
fn wire_navigate(ui: &AppWindow, identity_cache: &SharedIdentityCache) {
    let ui_handle = ui.as_weak();
    let identity_cache = Rc::clone(identity_cache);
    ui.on_navigate(move |page| {
        if let Some(ui) = ui_handle.upgrade() {
            ui.set_selected_page(page);
            #[cfg(feature = "signing")]
            if page == 6 {
                refresh_trusted_contacts(&ui);
            }
            if page == 5 {
                refresh_registered_identities(&ui, &identity_cache);
            }
        }
    });
}

/// Overview counters derived from stored document statuses:
/// pending = still awaiting signature, completed = fully signed,
/// warnings = partially signed or rejected (needs attention).
#[cfg(all(feature = "gui", feature = "signing"))]
fn gui_set_dashboard(ui: &AppWindow, documents: &[payvand_domain::Document]) {
    use payvand_domain::DocumentStatus;
    let count = |predicate: &dyn Fn(&DocumentStatus) -> bool| {
        i32::try_from(
            documents
                .iter()
                .filter(|document| predicate(&document.status))
                .count(),
        )
        .unwrap_or(i32::MAX)
    };
    ui.set_pending_signatures(count(&|status| {
        matches!(
            status,
            DocumentStatus::Draft | DocumentStatus::ReadyForSignature
        )
    }));
    ui.set_completed_signatures(count(&|status| {
        matches!(status, DocumentStatus::FullySigned)
    }));
    ui.set_verification_warnings(count(&|status| {
        matches!(
            status,
            DocumentStatus::PartiallySigned | DocumentStatus::Rejected
        )
    }));
}

#[cfg(feature = "gui")]
fn gui_publish_titles(ui: &AppWindow, titles: &Rc<RefCell<Vec<String>>>) {
    let all = titles.borrow();
    let count = i32::try_from(all.len()).unwrap_or(i32::MAX);
    let shared: Vec<slint::SharedString> = all
        .iter()
        .map(|s| slint::SharedString::from(s.as_str()))
        .collect();
    ui.set_document_titles(slint::ModelRc::new(slint::VecModel::from(shared)));
    ui.set_document_count(count);
}

/// Built-in document kinds offered in the new-document segmented
/// control, in display order. Index 0 is `DocumentKind::Agreement`,
/// the historical default, so existing flows are unchanged.
#[cfg(any(feature = "gui", test))]
const GUI_DOC_KINDS: [payvand_domain::DocumentKind; 7] = [
    payvand_domain::DocumentKind::Agreement,
    payvand_domain::DocumentKind::Commitment,
    payvand_domain::DocumentKind::Request,
    payvand_domain::DocumentKind::Consent,
    payvand_domain::DocumentKind::Declaration,
    payvand_domain::DocumentKind::Notice,
    payvand_domain::DocumentKind::Minutes,
];

/// Map a segmented-control index to a document kind. Out-of-range
/// indexes (including negatives from an unset control) fall back
/// to Agreement rather than failing document creation.
#[cfg(any(feature = "gui", test))]
fn gui_kind_for_index(index: i32) -> payvand_domain::DocumentKind {
    let index = usize::try_from(index).unwrap_or(0);
    GUI_DOC_KINDS
        .get(index)
        .cloned()
        .unwrap_or(payvand_domain::DocumentKind::Agreement)
}

/// Inverse of [`gui_kind_for_index`]; kinds outside the built-in
/// list (e.g. custom names) map to the Agreement slot.
#[cfg(any(feature = "gui", test))]
fn gui_kind_index(kind: &payvand_domain::DocumentKind) -> i32 {
    GUI_DOC_KINDS
        .iter()
        .position(|candidate| candidate.key() == kind.key())
        .map_or(0, |position| i32::try_from(position).unwrap_or(0))
}

/// Maximum laid-out lines shown in the PDF preview pane; the pane
/// is a confirmation aid, not a full document view.
#[cfg(any(feature = "gui", test))]
const GUI_PREVIEW_MAX_LINES: usize = 16;

/// Keep only the first preview lines (see [`GUI_PREVIEW_MAX_LINES`]).
#[cfg(any(feature = "gui", test))]
fn gui_preview_take(mut lines: Vec<String>) -> Vec<String> {
    lines.truncate(GUI_PREVIEW_MAX_LINES);
    lines
}

/// Recompute the laid-out PDF text preview for the document being
/// edited (signing builds use the real deterministic layout).
#[cfg(all(feature = "gui", feature = "signing"))]
fn gui_refresh_preview(ui: &AppWindow, body: &str) {
    let title = ui.get_new_doc_title().to_string();
    let title = if title.trim().is_empty() {
        "پیش‌نمایش".to_owned()
    } else {
        title
    };
    let lines = match payvand_domain::Document::new(
        "gui-preview",
        title,
        ui.get_new_doc_subject().to_string(),
        gui_kind_for_index(ui.get_new_doc_kind()),
        body,
        Vec::new(),
        SystemClock.now_unix(),
    ) {
        Ok(document) => payvand_pdf_create::layout_document(&document, 48).lines,
        Err(_) => body.lines().map(str::to_owned).collect(),
    };
    let shared: Vec<slint::SharedString> = gui_preview_take(lines)
        .into_iter()
        .map(Into::into)
        .collect();
    ui.set_preview_lines(slint::ModelRc::new(slint::VecModel::from(shared)));
}

/// Preview fallback for builds without the PDF stack: raw body
/// lines, capped the same way.
#[cfg(all(feature = "gui", not(feature = "signing")))]
fn gui_refresh_preview(ui: &AppWindow, body: &str) {
    let shared: Vec<slint::SharedString> =
        gui_preview_take(body.lines().map(str::to_owned).collect())
            .into_iter()
            .map(Into::into)
            .collect();
    ui.set_preview_lines(slint::ModelRc::new(slint::VecModel::from(shared)));
}

#[cfg(feature = "gui")]
fn wire_refresh_preview(ui: &AppWindow) {
    let ui_handle = ui.as_weak();
    ui.on_refresh_preview(move |body| {
        if let Some(ui) = ui_handle.upgrade() {
            gui_refresh_preview(&ui, &body);
        }
    });
}

#[cfg(feature = "gui")]
fn gui_attach_financial(ui: &AppWindow, doc: &mut payvand_domain::Document) {
    let amount = ui.get_new_doc_amount().to_string();
    let currency = ui.get_new_doc_currency().to_string();
    let terms_text = ui.get_new_doc_terms().to_string();
    if let Ok(financial) = payvand_domain::FinancialTerms::new(amount, currency, terms_text) {
        doc.financial = Some(financial);
    }
}

/// Persist a just-created document in the SQLite store (signing
/// builds). Returns `(persist_failed, titles_refreshed)`; the caller
/// falls back to pushing the local title only when both are false.
#[cfg(all(feature = "gui", feature = "signing"))]
fn gui_persist_document(
    ui: &AppWindow,
    titles: &Rc<RefCell<Vec<String>>>,
    doc: &payvand_domain::Document,
) -> (bool, bool) {
    use payvand_application::DocumentStore as _;
    let store = match payvand_storage::SqliteDocumentStore::open(gui_db_path()) {
        Ok(store) => store,
        Err(err) => {
            ui.set_verification_summary(format!("خطا در ذخیره سند در پایگاه‌داده: {err}").into());
            return (true, false);
        }
    };
    let editing_id = ui.get_editing_doc_id().to_string();
    let was_editing = !editing_id.trim().is_empty();
    let persisted: Result<payvand_domain::Document, String> = if was_editing {
        payvand_application::ReviseDocument { store: &store }
            .execute(
                &editing_id,
                &doc.title,
                &doc.subject,
                &doc.body,
                doc.financial.clone(),
                SystemClock.now_unix(),
            )
            .map_err(|err| err.to_string())
    } else {
        store.save_document(doc).map(|()| doc.clone())
    };
    match persisted {
        Ok(saved_doc) => {
            ui.set_editing_doc_id("".into());
            let mut titles_refreshed = false;
            if let Ok(documents) = store.list_documents() {
                *titles.borrow_mut() = documents.iter().map(|d| d.title.clone()).collect();
                gui_publish_titles(ui, titles);
                gui_set_dashboard(ui, &documents);
                titles_refreshed = true;
            }
            ui.set_verification_summary(
                if was_editing {
                    format!("نسخه جدید ذخیره شد: {}", saved_doc.id)
                } else {
                    "سند ذخیره شد".to_owned()
                }
                .into(),
            );
            (false, titles_refreshed)
        }
        Err(err) => {
            ui.set_verification_summary(format!("خطا در ذخیره سند در پایگاه‌داده: {err}").into());
            (true, false)
        }
    }
}

#[cfg(feature = "gui")]
fn wire_create_document(ui: &AppWindow, titles: &Rc<RefCell<Vec<String>>>) {
    let ui_handle = ui.as_weak();
    let titles = Rc::clone(titles);
    ui.on_create_document(move |title, subject, body| {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        // Unique id from a nanosecond stamp: deriving it from the
        // title count collided after restarts with persisted titles
        // and silently upserted over an existing document.
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or((0, 0), |d| (d.as_secs(), d.subsec_nanos()));
        let document = payvand_domain::Document::new(
            format!("gui-{}-{}", stamp.0, stamp.1),
            title.to_string(),
            subject.to_string(),
            gui_kind_for_index(ui.get_new_doc_kind()),
            body.to_string(),
            Vec::new(),
            SystemClock.now_unix(),
        );
        match document {
            Ok(mut doc) => {
                gui_attach_financial(&ui, &mut doc);
                #[cfg(feature = "signing")]
                let (persist_failed, titles_refreshed) = gui_persist_document(&ui, &titles, &doc);
                #[cfg(not(feature = "signing"))]
                let (persist_failed, titles_refreshed) = (false, false);
                let should_push = !persist_failed && !titles_refreshed;
                if should_push {
                    titles.borrow_mut().push(doc.title.clone());
                    gui_publish_titles(&ui, &titles);
                }
                #[cfg(feature = "signing")]
                if should_push {
                    ui.set_verification_summary("سند ذخیره شد".into());
                }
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
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        #[cfg(feature = "signing")]
        {
            use payvand_application::DocumentStore as _;
            let found = payvand_storage::SqliteDocumentStore::open(gui_db_path())
                .and_then(|store| store.list_documents())
                .ok()
                .and_then(|documents| documents.into_iter().find(|d| d.title == title.as_str()));
            match found {
                Some(document) => {
                    ui.set_action_status(
                        format!(
                            "باز شد: {} — وضعیت: {} — ویرایش {}",
                            document.id,
                            document.status.key(),
                            payvand_localization::format_int_fa(i64::from(document.revision))
                        )
                        .into(),
                    );
                }
                None => ui.set_action_status("سند یافت نشد".into()),
            }
        }
        #[cfg(not(feature = "signing"))]
        ui.set_verification_summary(format!("باز شد: {title}").into());
    });
}

#[cfg(all(feature = "gui", feature = "signing"))]
fn wire_revise_document(ui: &AppWindow) {
    let ui_handle = ui.as_weak();
    ui.on_revise_document(move |title| {
        use payvand_application::DocumentStore as _;
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        let store = match payvand_storage::SqliteDocumentStore::open(gui_db_path()) {
            Ok(store) => store,
            Err(err) => {
                ui.set_action_status(format!("خطا در پایگاه‌داده: {err}").into());
                return;
            }
        };
        let documents = match store.list_documents() {
            Ok(documents) => documents,
            Err(err) => {
                ui.set_action_status(format!("خطا در پایگاه‌داده: {err}").into());
                return;
            }
        };
        let Some(document) = documents.into_iter().find(|d| d.title == title.as_str()) else {
            ui.set_action_status("سند یافت نشد".into());
            return;
        };
        ui.set_new_doc_title(document.title.as_str().into());
        ui.set_new_doc_subject(document.subject.as_str().into());
        ui.set_new_doc_body(document.body.as_str().into());
        if let Some(terms) = &document.financial {
            ui.set_new_doc_amount(terms.amount.as_str().into());
            ui.set_new_doc_currency(terms.currency.as_str().into());
            ui.set_new_doc_terms(terms.terms.as_str().into());
        } else {
            ui.set_new_doc_amount("".into());
            ui.set_new_doc_currency("".into());
            ui.set_new_doc_terms("".into());
        }
        ui.set_editing_doc_id(document.id.as_str().into());
        gui_refresh_preview(&ui, &document.body);
        ui.set_selected_page(2);
        ui.set_action_status("در حال ویرایش — ذخیره، نسخه جدید می‌سازد".into());
    });
}

#[cfg(all(feature = "gui", not(feature = "signing")))]
fn wire_revise_document(ui: &AppWindow) {
    let ui_handle = ui.as_weak();
    ui.on_revise_document(move |_| {
        if let Some(ui) = ui_handle.upgrade() {
            ui.set_action_status("ویرایش سند در این build فعال نیست (بدون signing)".into());
        }
    });
}

/// Local data directory (SQLite store + identity registry).
/// `PAYVAND_DATA_DIR` wins (Android sets it from the app-private
/// internal storage in `android_main`); desktop defaults to
/// `./.payvand`. The directory is created best-effort so a first
/// run on a fresh system can open the store instead of silently
/// running without persistence.
#[cfg(all(feature = "gui", feature = "signing"))]
fn gui_data_dir() -> std::path::PathBuf {
    let dir = std::env::var_os("PAYVAND_DATA_DIR").map_or_else(
        || std::path::PathBuf::from(".payvand"),
        std::path::PathBuf::from,
    );
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(all(feature = "gui", feature = "signing"))]
fn gui_db_path() -> std::path::PathBuf {
    gui_data_dir().join("documents.sqlite3")
}

/// Unique temp file path (pid + sub-second stamp) so GUI staging
/// files cannot collide with leftovers from earlier runs.
#[cfg(all(feature = "gui", feature = "signing"))]
fn gui_temp_path(prefix: &str, extension: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.subsec_nanos());
    std::env::temp_dir().join(format!(
        "{prefix}-{}-{nanos}.{extension}",
        std::process::id()
    ))
}

/// Write bytes to a fresh file, refusing to follow/truncate an
/// existing one.
#[cfg(all(feature = "gui", feature = "signing"))]
fn gui_write_new(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(bytes)
}

/// Persian label for a per-signer overall verification status,
/// derived with the same predicates the report aggregation uses:
/// invalid dimension wins, then unknown, otherwise verified.
#[cfg(all(feature = "gui", feature = "signing"))]
fn gui_overall_status_fa(signer: &payvand_domain::SignerVerification) -> &'static str {
    if signer.has_invalid_dimension() {
        "نامعتبر"
    } else if signer.has_unknown_dimension() {
        "ناتمام"
    } else {
        "تأییدشده"
    }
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
            let db_path = gui_db_path();
            let trust_store = payvand_storage::SqliteTrustStore::open(&db_path).ok();
            let verify = payvand_application::VerifyDocument {
                engine: &engine,
                trust_store: trust_store
                    .as_ref()
                    .map(|store| store as &dyn payvand_application::TrustStore),
            };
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
                    let trusted = report
                        .signers
                        .iter()
                        .filter(|signer| signer.trust != payvand_domain::TrustLevel::SelfAsserted)
                        .count();
                    let text = format!(
                        "نتیجه بررسی: {status} — امضاکننده: {} — CMS معتبر: {} — اعتماد محلی: {}",
                        report.signers.len(),
                        valid,
                        trusted
                    );
                    ui.set_verification_summary(text.clone().into());
                    ui.set_action_status(text.into());
                    let lines: Vec<slint::SharedString> = report
                        .signers
                        .iter()
                        .map(|signer| {
                            format!(
                                "{} — {} — {}",
                                signer.subject_name,
                                payvand_localization::trust_label(signer.trust),
                                gui_overall_status_fa(signer)
                            )
                            .into()
                        })
                        .collect();
                    // Always replace: a report with zero signers
                    // must clear lines from a previous verification.
                    ui.set_signature_lines(slint::ModelRc::new(slint::VecModel::from(lines)));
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
    // the user's chosen destination. Signing goes through
    // AppendSignature so sequential signing is safe: the
    // picked PDF is verified first and an identity that
    // already signed it is refused (managed-document plan
    // tracking is wired in the CLI; GUI document linking is
    // part of the Phase 6 UI work).
    let output_path = gui_temp_path("payvand-gui-signing", "pdf");
    let pdf_bytes = match std::fs::read(&pdf_path) {
        Ok(bytes) => bytes,
        Err(err) => {
            ui.set_action_status(format!("خواندن PDF ناموفق بود: {err}").into());
            return;
        }
    };
    let digest_hex = payvand_crypto::hex_lower(&payvand_crypto::sha256_digest(&pdf_bytes));
    let reason = ui.get_sign_reason().to_string();
    let location = ui.get_sign_location().to_string();
    let request = payvand_application::SignPdfRequest {
        input_path: pdf_path,
        output_path: output_path.clone(),
        expected_pdf_sha256_hex: digest_hex.clone(),
        signer_identity_id: signer.summary.id.clone(),
        visible_appearance_text: (!reason.trim().is_empty()).then_some(reason),
        signer_name: Some(signer.summary.subject_name.clone()),
        sign_location: (!location.trim().is_empty()).then_some(location),
        visible_appearance: ui.get_sign_visible(),
        timestamp_url: None,
    };
    let confirmation = payvand_application::ConfirmSigning {
        confirmed_pdf_sha256_hex: digest_hex,
        confirmed_identity_id: signer.summary.id.clone(),
    };
    let engine = payvand_pdf::adapter::PdfSignerEngine::default();
    let append = payvand_application::AppendSignature {
        engine: &engine,
        store: None,
    };
    let sign_result = append.execute(None, false, &request, &confirmation, &signer.signer);
    match sign_result {
        Ok(outcome) => {
            let picker = payvand_platform::RfdFilePicker;
            let message = match picker.save_pdf("signed.pdf", &output_path) {
                Ok(Some(destination)) => format!(
                    "سند امضا شد ({} امضاکننده؛ {} مورد پیشین): {}",
                    outcome.signed.report_after_signing.signers.len(),
                    outcome.existing_signers,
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
fn wire_apply_template(ui: &AppWindow) {
    let ui_handle = ui.as_weak();
    ui.on_apply_template(move |index| {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        if let Some(template) = payvand_domain::builtin_templates().get(index) {
            ui.set_new_doc_title(template.title.into());
            ui.set_new_doc_subject(template.subject.into());
            ui.set_new_doc_body(template.body.into());
            ui.set_new_doc_kind(gui_kind_index(&template.kind));
            gui_refresh_preview(&ui, template.body);
        }
    });
}

#[cfg(all(feature = "gui", feature = "signing"))]
fn refresh_trusted_contacts(ui: &AppWindow) {
    let Ok(store) = payvand_storage::SqliteTrustStore::open(gui_db_path()) else {
        return;
    };
    let list_use_case = payvand_application::ListTrustedContacts { store: &store };
    let Ok(contacts) = list_use_case.execute() else {
        return;
    };
    let lines: Vec<slint::SharedString> = contacts
        .iter()
        .map(|contact| {
            format!(
                "{} — {}",
                contact.subject_name,
                payvand_localization::trust_label(contact.trust)
            )
            .into()
        })
        .collect();
    ui.set_trusted_contacts(slint::ModelRc::new(slint::VecModel::from(lines)));
}

#[cfg(all(feature = "gui", feature = "signing"))]
fn wire_trusted_contacts(ui: &AppWindow) {
    refresh_trusted_contacts(ui);
    let ui_handle = ui.as_weak();
    ui.on_add_trusted_contact(move |fingerprint, name| {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        let store = match payvand_storage::SqliteTrustStore::open(gui_db_path()) {
            Ok(store) => store,
            Err(err) => {
                ui.set_action_status(format!("خطا در پایگاه‌داده: {err}").into());
                return;
            }
        };
        let add_use_case = payvand_application::TrustContactByFingerprint { store: &store };
        match add_use_case.execute(
            &fingerprint,
            &name,
            payvand_domain::TrustLevel::FingerprintMatched,
            "",
            SystemClock.now_unix(),
        ) {
            Ok(contact) => {
                ui.set_action_status(format!("اعتماد ثبت شد: {}", contact.subject_name).into());
            }
            Err(err) => {
                ui.set_action_status(format!("ثبت اعتماد ناموفق بود: {err}").into());
            }
        }
        refresh_trusted_contacts(&ui);
    });
    let ui_handle = ui.as_weak();
    ui.on_revoke_trusted_contact(move |fingerprint| {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        let store = match payvand_storage::SqliteTrustStore::open(gui_db_path()) {
            Ok(store) => store,
            Err(err) => {
                ui.set_action_status(format!("خطا در پایگاه‌داده: {err}").into());
                return;
            }
        };
        let revoke_use_case = payvand_application::RevokeTrustedContact { store: &store };
        match revoke_use_case.execute(&fingerprint) {
            Ok(()) => ui.set_action_status("اعتماد محلی لغو شد".into()),
            Err(err) => ui.set_action_status(format!("لغو اعتماد ناموفق بود: {err}").into()),
        }
        refresh_trusted_contacts(&ui);
    });
}

#[cfg(all(feature = "gui", not(feature = "signing")))]
fn wire_trusted_contacts(ui: &AppWindow) {
    let ui_handle = ui.as_weak();
    ui.on_add_trusted_contact(move |_, _| {
        if let Some(ui) = ui_handle.upgrade() {
            ui.set_action_status(
                "مخاطبان مورد اعتماد در این build فعال نیست (بدون signing)".into(),
            );
        }
    });
    let ui_handle = ui.as_weak();
    ui.on_revoke_trusted_contact(move |_| {
        if let Some(ui) = ui_handle.upgrade() {
            ui.set_action_status(
                "مخاطبان مورد اعتماد در این build فعال نیست (بدون signing)".into(),
            );
        }
    });
}

#[cfg(all(feature = "gui", feature = "signing"))]
fn wire_show_identity_qr(ui: &AppWindow, picked_identity: &SharedPickedPath) {
    let ui_handle = ui.as_weak();
    let picked_identity = Rc::clone(picked_identity);
    ui.on_show_identity_qr(move |password| {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        let Some(p12_path) = picked_identity.borrow().clone() else {
            ui.set_action_status("ابتدا هویت (.p12) را انتخاب کنید".into());
            return;
        };
        if password.trim().is_empty() {
            ui.set_action_status("رمز هویت را وارد کنید".into());
            return;
        }
        let password = payvand_crypto::SecretPassword::from_text(&password);
        let identity_id = p12_path.file_stem().map_or_else(
            || "gui-identity".to_owned(),
            |stem| stem.to_string_lossy().into_owned(),
        );
        let imported = std::fs::read(&p12_path)
            .map_err(|err| err.to_string())
            .and_then(|der| {
                payvand_identity::adapter::import_pkcs12(
                    &identity_id,
                    &der,
                    &password,
                    SystemClock.now_unix(),
                )
                .map_err(|err| err.to_string())
            });
        match imported {
            Ok(imported) => {
                let fingerprint_hex = payvand_crypto::hex_lower(imported.signer.fingerprint());
                let qr = payvand_identity::share::identity_share_payload(&fingerprint_hex)
                    .and_then(|payload| payvand_identity::share::identity_qr_rgba(&payload, 6));
                match qr {
                    Some((width, height, rgba)) => {
                        let mut buffer =
                            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(width, height);
                        for (index, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
                            let base = index * 4;
                            *pixel = slint::Rgba8Pixel {
                                r: rgba[base],
                                g: rgba[base + 1],
                                b: rgba[base + 2],
                                a: rgba[base + 3],
                            };
                        }
                        ui.set_identity_qr_image(slint::Image::from_rgba8(buffer));
                        ui.set_identity_fingerprint(
                            payvand_crypto::format_fingerprint_sha256(
                                imported.signer.fingerprint(),
                            )
                            .into(),
                        );
                        ui.set_action_status("کد هویت آماده اشتراک‌گذاری است".into());
                    }
                    None => ui.set_action_status("ساخت QR ناموفق بود".into()),
                }
            }
            Err(err) => {
                ui.set_action_status(format!("بازکردن هویت ناموفق بود: {err}").into());
            }
        }
    });
}

#[cfg(all(feature = "gui", not(feature = "signing")))]
fn wire_show_identity_qr(ui: &AppWindow) {
    let ui_handle = ui.as_weak();
    ui.on_show_identity_qr(move |_| {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        ui.set_action_status("نمایش QR هویت در این build فعال نیست (بدون signing)".into());
    });
}

#[cfg(all(feature = "gui", feature = "signing"))]
fn wire_export_evidence(ui: &AppWindow) {
    let ui_handle = ui.as_weak();
    ui.on_export_evidence(move || {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        let pdf_path = ui.get_picked_pdf_path().to_string();
        if pdf_path.trim().is_empty() {
            ui.set_action_status("ابتدا یک فایل PDF انتخاب کنید".into());
            return;
        }
        let engine = payvand_pdf::adapter::PdfSignerEngine::default();
        let trust_store = payvand_storage::SqliteTrustStore::open(gui_db_path()).ok();
        let export = payvand_application::ExportEvidenceBundle {
            engine: &engine,
            trust_store: trust_store
                .as_ref()
                .map(|store| store as &dyn payvand_application::TrustStore),
        };
        match export.execute(
            std::path::Path::new(&pdf_path),
            None,
            SystemClock.now_unix(),
        ) {
            Ok(zip) => {
                let temp_path = gui_temp_path("payvand-gui-evidence", "zip");
                match gui_write_new(&temp_path, &zip) {
                    Ok(()) => {
                        use payvand_platform::NativeFilePicker as _;
                        let picker = payvand_platform::RfdFilePicker;
                        let message = match picker.save_pdf("payvand-evidence.zip", &temp_path) {
                            Ok(Some(destination)) => {
                                format!("بسته شواهد ذخیره شد: {}", destination.display())
                            }
                            Ok(None) => "صدور بسته شواهد لغو شد".to_owned(),
                            Err(err) => format!("ذخیره بسته شواهد ناموفق بود: {err}"),
                        };
                        ui.set_action_status(message.into());
                    }
                    Err(err) => {
                        ui.set_action_status(format!("نوشتن بسته شواهد ناموفق بود: {err}").into());
                    }
                }
                let _ = std::fs::remove_file(&temp_path);
            }
            Err(err) => {
                ui.set_action_status(format!("صدور بسته شواهد ناموفق بود: {err}").into());
            }
        }
    });
}

#[cfg(all(feature = "gui", not(feature = "signing")))]
fn wire_export_evidence(ui: &AppWindow) {
    let ui_handle = ui.as_weak();
    ui.on_export_evidence(move || {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        ui.set_action_status("خروجی شواهد در این build فعال نیست (بدون signing)".into());
    });
}

#[cfg(all(feature = "gui", feature = "signing"))]
fn gui_registry_path() -> std::path::PathBuf {
    gui_data_dir().join("identities.json")
}

#[cfg(all(feature = "gui", feature = "signing"))]
fn refresh_registered_identities(ui: &AppWindow, cache: &SharedIdentityCache) {
    let registry = payvand_storage::JsonFileIdentityRegistry::new(gui_registry_path());
    let list_use_case = payvand_application::ListIdentities { store: &registry };
    let Ok(identities) = list_use_case.execute() else {
        return;
    };
    let labels: Vec<slint::SharedString> = identities
        .iter()
        .map(|identity| format!("{} — {}", identity.id, identity.subject_name).into())
        .collect();
    *cache.borrow_mut() = identities;
    ui.set_registered_identity_labels(slint::ModelRc::new(slint::VecModel::from(labels)));
}

#[cfg(all(feature = "gui", not(feature = "signing")))]
fn refresh_registered_identities(ui: &AppWindow, cache: &SharedIdentityCache) {
    cache.borrow_mut().clear();
    ui.set_registered_identity_labels(slint::ModelRc::default());
}

#[cfg(feature = "gui")]
fn wire_identity_registry(
    ui: &AppWindow,
    picked_identity: &SharedPickedPath,
    cache: &SharedIdentityCache,
) {
    refresh_registered_identities(ui, cache);
    let ui_handle = ui.as_weak();
    let picked_for_registry = Rc::clone(picked_identity);
    let cache_pick = Rc::clone(cache);
    ui.on_pick_registered_identity(move |index| {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let identities = cache_pick.borrow();
        let Some(identity) = identities.get(index) else {
            return;
        };
        let path = std::path::PathBuf::from(&identity.p12_path);
        let file_name = path.file_name().map_or_else(
            || identity.id.clone(),
            |name| name.to_string_lossy().into_owned(),
        );
        *picked_for_registry.borrow_mut() = Some(path);
        ui.set_picked_identity_name(file_name.into());
        ui.set_action_status("هویت ثبت‌شده انتخاب شد".into());
    });
    wire_register_identity(ui, picked_identity, cache);
}

#[cfg(all(feature = "gui", feature = "signing"))]
fn wire_register_identity(
    ui: &AppWindow,
    picked_identity: &SharedPickedPath,
    cache: &SharedIdentityCache,
) {
    let ui_handle = ui.as_weak();
    let picked_identity = Rc::clone(picked_identity);
    let cache = Rc::clone(cache);
    ui.on_register_current_identity(move |password| {
        let Some(ui) = ui_handle.upgrade() else {
            return;
        };
        let Some(p12_path) = picked_identity.borrow().clone() else {
            ui.set_action_status("ابتدا هویت (.p12) را انتخاب کنید".into());
            return;
        };
        if password.trim().is_empty() {
            ui.set_action_status("رمز هویت را وارد کنید".into());
            return;
        }
        let password = payvand_crypto::SecretPassword::from_text(&password);
        let identity_id = p12_path.file_stem().map_or_else(
            || "gui-identity".to_owned(),
            |stem| stem.to_string_lossy().into_owned(),
        );
        let imported = std::fs::read(&p12_path)
            .map_err(|err| err.to_string())
            .and_then(|der| {
                payvand_identity::adapter::import_pkcs12(
                    &identity_id,
                    &der,
                    &password,
                    SystemClock.now_unix(),
                )
                .map_err(|err| err.to_string())
            });
        match imported {
            Ok(imported) => {
                let registry = payvand_storage::JsonFileIdentityRegistry::new(gui_registry_path());
                let register_use_case = payvand_application::RegisterIdentity { store: &registry };
                let registered = register_use_case.execute(
                    &identity_id,
                    &imported.summary.subject_name,
                    &payvand_crypto::hex_lower(imported.signer.fingerprint()),
                    &p12_path.to_string_lossy(),
                    SystemClock.now_unix(),
                );
                match registered {
                    Ok(identity) => {
                        refresh_registered_identities(&ui, &cache);
                        ui.set_action_status(
                            format!("هویت ثبت شد: {}", identity.subject_name).into(),
                        );
                    }
                    Err(err) => {
                        ui.set_action_status(format!("ثبت هویت ناموفق بود: {err}").into());
                    }
                }
            }
            Err(err) => {
                ui.set_action_status(format!("بازکردن هویت ناموفق بود: {err}").into());
            }
        }
    });
}

#[cfg(all(feature = "gui", not(feature = "signing")))]
fn wire_register_identity(
    ui: &AppWindow,
    _picked_identity: &SharedPickedPath,
    _cache: &SharedIdentityCache,
) {
    let ui_handle = ui.as_weak();
    ui.on_register_current_identity(move |_| {
        if let Some(ui) = ui_handle.upgrade() {
            ui.set_action_status("ثبت هویت در این build فعال نیست (بدون signing)".into());
        }
    });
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
/// NDK r27's libc++ no longer exports `__hash_memory` from
/// `libc++_shared.so` (and the static archive does not define
/// it either), but a linked object still references
/// `std::__ndk1::__hash_memory`, so `dlopen` fails at launch
/// with "cannot locate symbol". Provide the symbol locally;
/// only intra-process hash-table consistency is required.
#[cfg(all(target_os = "android", feature = "gui"))]
#[unsafe(no_mangle)]
pub extern "C" fn _ZNSt6__ndk113__hash_memoryEPKvm(
    data: *const core::ffi::c_void,
    len: usize,
) -> usize {
    let bytes: &[u8] = if data.is_null() {
        &[]
    } else {
        // SAFETY: the C++ caller passes a valid buffer of `len` bytes.
        unsafe { core::slice::from_raw_parts(data.cast::<u8>(), len) }
    };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    usize::try_from(h).unwrap_or(usize::MAX)
}

#[cfg(all(target_os = "android", feature = "gui"))]
#[unsafe(no_mangle)]
pub fn android_main(app: slint::android::AndroidApp) {
    // Android processes have no writable working directory (the
    // relative `.payvand` default would land in `/` and fail), so
    // point the data dir at the app-private internal storage
    // before anything touches the stores.
    if let Some(path) = app.internal_data_path() {
        // SAFETY: set before any other thread reads the
        // environment; the GUI is single-threaded at startup.
        unsafe { std::env::set_var("PAYVAND_DATA_DIR", &path) };
    }
    let _ = slint::android::init(app);
    let _ = run_gui();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_report_mentions_payvand() {
        assert!(headless_report().contains("Payvand"));
    }

    #[test]
    fn gui_kind_index_round_trip() {
        for (position, kind) in GUI_DOC_KINDS.iter().enumerate() {
            let index = i32::try_from(position).unwrap_or(-1);
            assert_eq!(gui_kind_for_index(index).key(), kind.key());
            assert_eq!(gui_kind_index(kind), index);
        }
    }

    #[test]
    fn gui_kind_fallbacks_to_agreement() {
        assert_eq!(gui_kind_for_index(-1).key(), "agreement");
        assert_eq!(gui_kind_for_index(99).key(), "agreement");
        let custom = payvand_domain::DocumentKind::Custom("سفارشی".to_owned());
        assert_eq!(gui_kind_index(&custom), 0);
    }

    #[test]
    fn gui_preview_take_caps_lines() {
        let lines: Vec<String> = (0..40).map(|value| value.to_string()).collect();
        assert_eq!(gui_preview_take(lines).len(), GUI_PREVIEW_MAX_LINES);
        assert_eq!(gui_preview_take(Vec::new()), Vec::<String>::new());
    }
}
