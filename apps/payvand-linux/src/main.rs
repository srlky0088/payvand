//! Payvand GTK 4 front end for Linux x86_64.
//!
//! Presentation and OS integration only. Every document, trust, identity,
//! signing and evidence operation goes through `payvand-app-services`
//! (`Session`); no cryptography or document logic lives in this crate
//! (ADR-0002).
//!
//! The interface is right-to-left for Persian. Latin segments (PDF,
//! SHA-256, fingerprints) are shaped and ordered by Pango's bidi algorithm.

mod dialogs;
mod pages;
mod widgets;

use gtk::glib;
use gtk::prelude::*;
use payvand_app_services::{DocumentDto, IdentityDto, Session, TemplateDto, TrustedContactDto};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const APP_ID: &str = "ir.payvand.Payvand";

/// Command-line options. GTK's own option parser is bypassed with
/// `run_with_args`, so these flags never clash with toolkit options.
struct Args {
    db: PathBuf,
    /// Quit automatically after this many milliseconds (headless CI runs).
    exit_after_ms: Option<u64>,
    /// Page to show at startup (used by CI to capture each screen).
    page: Option<String>,
    /// Dialog to open at startup (CI screenshots): new-identity, add-trust, sign.
    dialog: Option<String>,
    /// Create a demo identity and document in an empty library (CI only).
    seed_demo: bool,
}

fn default_db_path() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("payvand").join("library.json")
}

fn parse_args() -> Args {
    let mut db = default_db_path();
    let mut exit_after_ms = None;
    let mut page = None;
    let mut dialog = None;
    let mut seed_demo = false;
    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--db" => {
                if let Some(path) = iter.next() {
                    db = PathBuf::from(path);
                }
            }
            "--exit-after-ms" => exit_after_ms = iter.next().and_then(|v| v.parse().ok()),
            "--page" => page = iter.next(),
            "--dialog" => dialog = iter.next(),
            "--seed-demo" => seed_demo = true,
            _ => {}
        }
    }
    Args {
        db,
        exit_after_ms,
        page,
        dialog,
        seed_demo,
    }
}

/// Sidebar entries: (stack page name, label, icon).
const NAV: &[(&str, &str, &str)] = &[
    ("home", "خانه", "go-home-symbolic"),
    ("documents", "اسناد", "folder-documents-symbolic"),
    ("templates", "الگوها", "view-grid-symbolic"),
    ("identities", "هویت‌های امضا", "dialog-password-symbolic"),
    ("trust", "فهرست اعتماد", "emblem-shared-symbolic"),
    ("verify", "بررسی و شواهد", "system-search-symbolic"),
    ("help", "راهنما", "dialog-information-symbolic"),
];

const STYLE: &str = include_str!("style.css");

/// Colours come from the active GTK theme, so dark themes (Dracula, Adwaita
/// dark, ...) stay readable. A fallback is used only when a theme does not
/// define the colour.
fn install_style(window: &gtk::ApplicationWindow) {
    let context = window.style_context();
    let pick = |name: &str, fallback: &str| -> String {
        match context.lookup_color(name) {
            Some(c) => format!(
                "rgba({},{},{},{:.3})",
                (c.red() * 255.0).round() as u8,
                (c.green() * 255.0).round() as u8,
                (c.blue() * 255.0).round() as u8,
                c.alpha()
            ),
            None => fallback.to_owned(),
        }
    };
    let defines = format!(
        "@define-color app_bg {};\n@define-color app_surface {};\n@define-color app_fg {};\n@define-color app_accent {};\n",
        pick("window_bg_color", "#f3f5f8"),
        pick("view_bg_color", "#ffffff"),
        pick("window_fg_color", "#1b2a3a"),
        pick("accent_bg_color", "#1d4f7c"),
    );
    let provider = gtk::CssProvider::new();
    provider.load_from_data(&format!("{defines}{STYLE}"));
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// Refresh the home-page counters from the loaded lists.
pub fn update_stats(ui: &Ui) {
    let counts = [
        ui.doc_items.borrow().len(),
        ui.identity_items.borrow().len(),
        ui.trust_items.borrow().len(),
    ];
    for (label, count) in ui.stat_values.iter().zip(counts) {
        label.set_text(&count.to_string());
    }
}

fn main() -> glib::ExitCode {
    if std::env::args().any(|arg| arg == "--version") {
        println!("payvand {}", env!("CARGO_PKG_VERSION"));
        return glib::ExitCode::SUCCESS;
    }
    let args = parse_args();
    let session = match Session::open(&args.db) {
        Ok(session) => session,
        Err(err) => {
            eprintln!("payvand: {err}");
            return glib::ExitCode::FAILURE;
        }
    };
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let exit_after_ms = args.exit_after_ms;
    let page = args.page.clone();
    let dialog = args.dialog.clone();
    let seed_demo = args.seed_demo;
    app.connect_activate(move |app| {
        build_window(app, &session, exit_after_ms, page.as_deref(), dialog.as_deref(), seed_demo)
    });
    app.run_with_args::<&str>(&["payvand"])
}

/// Shared application state. GTK objects are reference-counted handles, so
/// cloning `Ui` is cheap and every handler owns a copy.
#[derive(Clone)]
pub struct Ui {
    pub session: Session,
    pub window: gtk::ApplicationWindow,
    pub stack: gtk::Stack,
    pub status: gtk::Label,

    pub doc_list: gtk::ListBox,
    pub doc_items: Rc<RefCell<Vec<DocumentDto>>>,
    pub selected_doc: Rc<RefCell<Option<String>>>,

    pub template_list: gtk::ListBox,
    pub template_items: Rc<RefCell<Vec<TemplateDto>>>,

    pub identity_list: gtk::ListBox,
    pub identity_items: Rc<RefCell<Vec<IdentityDto>>>,
    pub selected_identity: Rc<RefCell<Option<IdentityDto>>>,

    pub trust_list: gtk::ListBox,
    pub trust_items: Rc<RefCell<Vec<TrustedContactDto>>>,
    pub selected_trust: Rc<RefCell<Option<String>>>,

    /// Last signed output per document id, so the next signer can pick it up.
    pub last_output: Rc<RefCell<HashMap<String, PathBuf>>>,

    pub detail: pages::Detail,
    pub form: pages::Form,
    pub verify: pages::Verify,
    /// Home-page counters: documents, identities, trusted contacts.
    pub stat_values: Rc<Vec<gtk::Label>>,
}

impl Ui {
    pub fn set_status(&self, message: &str) {
        self.status.set_text(message);
    }

    /// Reload every list from the session. Cheap for a local library.
    pub fn refresh_lists(&self) {
        reload_documents(self);
        reload_templates(self);
        reload_identities(self);
        reload_trust(self);
        update_stats(self);
    }

    pub fn show(&self, page: &str) {
        self.stack.set_visible_child_name(page);
    }

    /// Fresh copy of the currently selected document, if any.
    pub fn current_doc(&self) -> Option<DocumentDto> {
        let id = self.selected_doc.borrow().clone()?;
        self.session
            .list_documents()
            .ok()?
            .into_iter()
            .find(|doc| doc.id == id)
    }
}

fn build_window(
    app: &gtk::Application,
    session: &Session,
    exit_after_ms: Option<u64>,
    page: Option<&str>,
    dialog: Option<&str>,
    seed_demo: bool,
) {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("پیوند")
        .default_width(1180)
        .default_height(760)
        .build();
    window.set_direction(gtk::TextDirection::Rtl);
    window.set_default_size(1240, 800);
    install_style(&window);

    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_hexpand(true);
    stack.set_vexpand(true);

    let status = gtk::Label::new(None);
    widgets::rtl_label(&status);
    status.set_wrap(true);
    status.set_selectable(true);
    widgets::pad(&status, 8);

    let detail = pages::Detail::new();
    let form = pages::Form::new();
    let verify = pages::Verify::new();

    let ui = Ui {
        session: session.clone(),
        window: window.clone(),
        stack: stack.clone(),
        status: status.clone(),
        doc_list: widgets::new_list(),
        doc_items: Rc::new(RefCell::new(Vec::new())),
        selected_doc: Rc::new(RefCell::new(None)),
        template_list: widgets::new_list(),
        template_items: Rc::new(RefCell::new(Vec::new())),
        identity_list: widgets::new_list(),
        identity_items: Rc::new(RefCell::new(Vec::new())),
        selected_identity: Rc::new(RefCell::new(None)),
        trust_list: widgets::new_list(),
        trust_items: Rc::new(RefCell::new(Vec::new())),
        selected_trust: Rc::new(RefCell::new(None)),
        last_output: Rc::new(RefCell::new(HashMap::new())),
        detail,
        form,
        verify,
        stat_values: Rc::new(
            (0..3)
                .map(|_| {
                    let label = gtk::Label::new(Some("0"));
                    label.set_xalign(1.0);
                    label
                })
                .collect(),
        ),
    };

    pages::build_all(&ui);

    // Header bar with the app title (right-to-left, native window chrome).
    let title = gtk::Label::new(Some("پیوند"));
    title.add_css_class("app-title");
    let header = gtk::HeaderBar::new();
    header.set_direction(gtk::TextDirection::Rtl);
    header.set_title_widget(Some(&title));
    window.set_titlebar(Some(&header));

    // Navigation sidebar on the right edge: icon + label rows that stay in
    // sync with the stack in both directions.
    let nav = gtk::ListBox::new();
    nav.add_css_class("nav");
    nav.set_selection_mode(gtk::SelectionMode::Single);
    nav.set_direction(gtk::TextDirection::Rtl);
    let mut nav_rows: Vec<(String, gtk::ListBoxRow)> = Vec::new();
    for &(page, label, icon) in NAV {
        let row = gtk::ListBoxRow::new();
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        line.set_direction(gtk::TextDirection::Rtl);
        widgets::pad(&line, 10);
        let image = gtk::Image::from_icon_name(icon);
        image.set_pixel_size(18);
        let text = gtk::Label::new(Some(label));
        text.set_xalign(1.0);
        text.set_hexpand(true);
        line.append(&image);
        line.append(&text);
        row.set_child(Some(&line));
        nav.append(&row);
        nav_rows.push((page.to_owned(), row));
    }
    let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 0);
    sidebar.add_css_class("sidebar");
    sidebar.set_direction(gtk::TextDirection::Rtl);
    sidebar.set_size_request(232, -1);
    let brand = gtk::Label::new(Some("پیوند · امضای محلی"));
    brand.add_css_class("sidebar-brand");
    brand.set_xalign(1.0);
    sidebar.append(&brand);
    sidebar.append(&nav);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.set_direction(gtk::TextDirection::Rtl);
    content.set_hexpand(true);
    content.append(&stack);
    status.add_css_class("status-bar");
    content.append(&status);

    let split = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    split.set_direction(gtk::TextDirection::Rtl);
    split.append(&sidebar);
    split.append(&content);
    window.set_child(Some(&split));

    // Sidebar selection -> stack.
    let stack_nav = stack.clone();
    let rows_nav = nav_rows.clone();
    nav.connect_row_selected(move |_, row| {
        if let Some(row) = row {
            if let Some((page, _)) = rows_nav.iter().find(|(_, r)| r == row) {
                stack_nav.set_visible_child_name(page);
            }
        }
    });
    // Stack -> sidebar (covers buttons that switch pages).
    let nav_sync = nav.clone();
    let rows_sync = nav_rows.clone();
    stack.connect_visible_child_name_notify(move |stack| {
        let current = stack.visible_child_name().map(|n| n.to_string());
        if let Some(current) = current {
            if let Some((_, row)) = rows_sync.iter().find(|(page, _)| *page == current) {
                if nav_sync.selected_row().as_ref() != Some(row) {
                    nav_sync.select_row(Some(row));
                }
            }
        }
    });

    // Keep lists fresh whenever a page is shown.
    let ui_nav = ui.clone();
    stack.connect_visible_child_name_notify(move |_| ui_nav.refresh_lists());

    if seed_demo {
        seed_demo_library(&ui.session);
    }
    ui.refresh_lists();
    ui.set_status("آماده است. برای شروع، «راهنما» را ببینید.");

    if let Some(page) = page {
        ui.show(page);
    }
    window.present();
    // Open after the main window is mapped, so the dialog stacks on top.
    if let Some(name) = dialog {
        open_dialog_for_test(&ui, name);
    }

    if let Some(ms) = exit_after_ms {
        let app = app.clone();
        glib::timeout_add_local_once(Duration::from_millis(ms), move || app.quit());
    }
}

/// CI helper: one demo signer identity and one two-signer agreement, so the
/// signing dialog has real content to show. Runs only on an empty library.
fn seed_demo_library(session: &Session) {
    let Ok(docs) = session.list_documents() else { return };
    if !docs.is_empty() {
        return;
    }
    let _ = session.create_identity("demo-identity", "Ali Rezaei", "demo-pass-2026");
    let _ = session.create_document(
        "demo-agreement",
        "قرارداد همکاری نمونه",
        "همکاری در توسعهٔ نرم‌افزار",
        "agreement",
        "طرفین متعهد می‌شوند کار مشترک را طبق شرایط زیر انجام دهند.",
        &[
            ("Ali Rezaei".to_owned(), "signer".to_owned()),
            ("Sara Ahmadi".to_owned(), "signer".to_owned()),
            ("Reza Karimi".to_owned(), "witness".to_owned()),
        ],
        Some(("1200".to_owned(), "EUR".to_owned(), "پرداخت در ۳۰ روز".to_owned())),
    );
    let _ = session.add_trusted_contact(&"a".repeat(64), "Sara Ahmadi", "نمونه");
}

/// Open one dialog directly (used by CI screenshots).
fn open_dialog_for_test(ui: &Ui, name: &str) {
    match name {
        "new-identity" => dialogs::new_identity(ui),
        "add-trust" => dialogs::add_trust(ui),
        "sign" => {
            if let Some(doc) = ui.session.list_documents().ok().and_then(|d| d.into_iter().next()) {
                *ui.selected_doc.borrow_mut() = Some(doc.id.clone());
                dialogs::sign(ui, &doc);
            }
        }
        _ => {}
    }
}

pub fn unique_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{prefix}-{nanos:x}")
}

pub fn reload_documents(ui: &Ui) {
    widgets::clear_list(&ui.doc_list);
    match ui.session.list_documents() {
        Ok(docs) => {
            if docs.is_empty() {
                ui.doc_list.append(&widgets::list_row(
                    "هنوز سندی ساخته نشده است",
                    "از «سند جدید» یا «الگوها» شروع کنید",
                ));
            }
            for doc in &docs {
                let subtitle = format!("{} · {} · نسخه {}", doc.kind_label, doc.status_label, doc.revision);
                ui.doc_list.append(&widgets::list_row(&doc.title, &subtitle));
            }
            *ui.doc_items.borrow_mut() = docs;
        }
        Err(err) => ui.set_status(&format!("خطا در خواندن اسناد: {err}")),
    }
}

pub fn reload_templates(ui: &Ui) {
    widgets::clear_list(&ui.template_list);
    let items = ui.session.templates();
    for template in &items {
        ui.template_list
            .append(&widgets::list_row(&template.title, &format!("نوع: {}", template.kind_label)));
    }
    *ui.template_items.borrow_mut() = items;
}

pub fn reload_identities(ui: &Ui) {
    widgets::clear_list(&ui.identity_list);
    match ui.session.list_identities() {
        Ok(items) => {
            if items.is_empty() {
                ui.identity_list.append(&widgets::list_row(
                    "هنوز هویتی ندارید",
                    "برای امضا، ابتدا یک هویت بسازید یا فایل PKCS#12 موجود را وارد کنید",
                ));
            }
            for identity in &items {
                let subtitle = format!("اثر انگشت: {}", short_fingerprint(&identity.fingerprint_sha256_hex));
                ui.identity_list
                    .append(&widgets::list_row(&identity.subject_name, &subtitle));
            }
            *ui.identity_items.borrow_mut() = items;
        }
        Err(err) => ui.set_status(&format!("خطا در خواندن هویت‌ها: {err}")),
    }
}

pub fn reload_trust(ui: &Ui) {
    widgets::clear_list(&ui.trust_list);
    match ui.session.list_trusted_contacts() {
        Ok(items) => {
            if items.is_empty() {
                ui.trust_list.append(&widgets::list_row(
                    "مخاطب مورداعتمادی ثبت نشده است",
                    "اعتماد با تطبیق اثر انگشت گواهی ثبت می‌شود",
                ));
            }
            for contact in &items {
                let subtitle = format!(
                    "{} · {}",
                    contact.trust_label,
                    short_fingerprint(&contact.fingerprint_sha256_hex)
                );
                ui.trust_list
                    .append(&widgets::list_row(&contact.subject_name, &subtitle));
            }
            *ui.trust_items.borrow_mut() = items;
        }
        Err(err) => ui.set_status(&format!("خطا در خواندن فهرست اعتماد: {err}")),
    }
}

/// First and last bytes of a fingerprint, for compact display. The full
/// value is shown where verification needs it.
pub fn short_fingerprint(hex: &str) -> String {
    if hex.len() <= 16 {
        return hex.to_owned();
    }
    format!("{}…{}", &hex[..8], &hex[hex.len() - 8..])
}
