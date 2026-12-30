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
            _ => {}
        }
    }
    Args {
        db,
        exit_after_ms,
        page,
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
    app.connect_activate(move |app| build_window(app, &session, exit_after_ms, page.as_deref()));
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

fn build_window(app: &gtk::Application, session: &Session, exit_after_ms: Option<u64>, page: Option<&str>) {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("پیوند")
        .default_width(1180)
        .default_height(760)
        .build();
    window.set_direction(gtk::TextDirection::Rtl);

    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_hexpand(true);
    stack.set_vexpand(true);

    let status = gtk::Label::new(None);
    status.set_halign(gtk::Align::Start);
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
    };

    pages::build_all(&ui);

    // Sidebar (navigation) and content. The row is explicitly right-to-left:
    // the sidebar sits on the right edge, as Persian readers expect.
    let sidebar = gtk::StackSidebar::new();
    sidebar.set_stack(&stack);
    sidebar.set_size_request(230, -1);
    sidebar.set_direction(gtk::TextDirection::Rtl);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.set_direction(gtk::TextDirection::Rtl);
    content.set_hexpand(true);
    content.append(&stack);
    content.append(&status);

    let split = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    split.set_direction(gtk::TextDirection::Rtl);
    split.append(&sidebar);
    split.append(&content);
    window.set_child(Some(&split));

    // Keep lists fresh whenever a page is shown.
    let ui_nav = ui.clone();
    stack.connect_visible_child_name_notify(move |_| ui_nav.refresh_lists());

    ui.refresh_lists();
    ui.set_status("آماده است. برای شروع، «راهنما» را ببینید.");

    if let Some(page) = page {
        ui.show(page);
    }
    window.present();

    if let Some(ms) = exit_after_ms {
        let app = app.clone();
        glib::timeout_add_local_once(Duration::from_millis(ms), move || app.quit());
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
