//! Payvand GTK 4 front end for Linux x86_64.
//!
//! Presentation and OS integration only. Every document, trust, identity
//! and signature operation goes through `payvand-app-services::Session`;
//! no cryptography or document logic lives in this crate (ADR-0002).
//!
//! The interface is laid out right-to-left for Persian. Mixed LTR segments
//! (PDF, SHA-256, fingerprints) are rendered by Pango's bidi algorithm.

use gtk::glib;
use gtk::prelude::*;
use payvand_app_services::{DocumentDto, Session, TemplateDto, VerifyReportDto};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const APP_ID: &str = "ir.payvand.Payvand";

/// Command-line options. GTK's own option parser is bypassed with
/// `run_with_args`, so these flags never clash with toolkit options.
struct Args {
    db: PathBuf,
    /// Quit automatically after this many milliseconds (used by the
    /// headless smoke test in CI). `None` for normal interactive use.
    exit_after_ms: Option<u64>,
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
    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--db" => {
                if let Some(path) = iter.next() {
                    db = PathBuf::from(path);
                }
            }
            "--exit-after-ms" => exit_after_ms = iter.next().and_then(|v| v.parse().ok()),
            _ => {}
        }
    }
    Args { db, exit_after_ms }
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
    app.connect_activate(move |app| build_window(app, &session, exit_after_ms));
    app.run_with_args::<&str>(&["payvand"])
}

/// Widgets and state shared by the event handlers. GTK objects are
/// reference-counted handles, so cloning `Ui` is cheap.
#[derive(Clone)]
struct Ui {
    session: Session,
    window: gtk::ApplicationWindow,
    stack: gtk::Stack,
    status: gtk::Label,
    documents: gtk::ListBox,
    templates: gtk::ListBox,
    template_items: Rc<RefCell<Vec<TemplateDto>>>,
    identities: gtk::ListBox,
    trust: gtk::ListBox,
    form: Form,
    verify_out: gtk::TextBuffer,
    verify_trust: gtk::CheckButton,
}

#[derive(Clone)]
struct Form {
    kind_key: Rc<RefCell<String>>,
    title: gtk::Entry,
    subject: gtk::Entry,
    participant: gtk::Entry,
    body: gtk::TextView,
}

fn pad(widget: &impl IsA<gtk::Widget>, px: i32) {
    widget.set_margin_top(px);
    widget.set_margin_bottom(px);
    widget.set_margin_start(px);
    widget.set_margin_end(px);
}

fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_child(Some(child));
    scroller.set_vexpand(true);
    scroller.set_hexpand(true);
    scroller
}

fn page_box() -> gtk::Box {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 8);
    pad(&page, 16);
    page
}

fn heading(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(1.0);
    label.add_css_class("title-2");
    label
}

/// A two-line list row: bold title above a dimmed subtitle.
fn list_row(title: &str, subtitle: &str) -> gtk::ListBoxRow {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 2);
    pad(&column, 8);
    let title_label = gtk::Label::new(Some(title));
    title_label.set_xalign(1.0);
    title_label.set_wrap(true);
    title_label.add_css_class("heading");
    let subtitle_label = gtk::Label::new(Some(subtitle));
    subtitle_label.set_xalign(1.0);
    subtitle_label.set_wrap(true);
    subtitle_label.add_css_class("dim-label");
    column.append(&title_label);
    column.append(&subtitle_label);
    let row = gtk::ListBoxRow::new();
    row.set_child(Some(&column));
    row
}

fn new_list() -> gtk::ListBox {
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    list.add_css_class("boxed-list");
    list
}

fn clear_list(list: &gtk::ListBox) {
    while let Some(row) = list.row_at_index(0) {
        list.remove(&row);
    }
}

fn set_status(ui: &Ui, message: &str) {
    ui.status.set_text(message);
}

/// Unique-enough document id: wall-clock nanoseconds in hex.
fn new_document_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("doc-{nanos:x}")
}

fn build_window(app: &gtk::Application, session: &Session, exit_after_ms: Option<u64>) {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("پیوند")
        .default_width(1100)
        .default_height(720)
        .build();
    // Persian UI: the whole widget tree lays out right-to-left.
    window.set_direction(gtk::TextDirection::Rtl);

    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_hexpand(true);

    let status = gtk::Label::new(None);
    status.set_xalign(1.0);
    status.set_wrap(true);
    status.set_selectable(true);
    pad(&status, 6);

    let documents = new_list();
    let templates = new_list();
    let identities = new_list();
    let trust = new_list();
    let verify_out = gtk::TextBuffer::new(None::<&gtk::TextTagTable>);

    let form = Form {
        kind_key: Rc::new(RefCell::new("agreement".to_owned())),
        title: gtk::Entry::new(),
        subject: gtk::Entry::new(),
        participant: gtk::Entry::new(),
        body: gtk::TextView::new(),
    };

    let ui = Ui {
        session: session.clone(),
        window: window.clone(),
        stack: stack.clone(),
        status: status.clone(),
        documents: documents.clone(),
        templates: templates.clone(),
        template_items: Rc::new(RefCell::new(Vec::new())),
        identities: identities.clone(),
        trust: trust.clone(),
        form: form.clone(),
        verify_out: verify_out.clone(),
        verify_trust: gtk::CheckButton::with_label("استفاده از فهرست اعتماد محلی"),
    };
    ui.verify_trust.set_active(true);

    stack.add_titled(&documents_page(&ui), Some("documents"), "اسناد");
    stack.add_titled(&templates_page(&ui), Some("templates"), "الگوها");
    stack.add_titled(&new_document_page(&ui), Some("new"), "سند جدید");
    stack.add_titled(&identities_page(&ui), Some("identities"), "هویت‌ها");
    stack.add_titled(&trust_page(&ui), Some("trust"), "فهرست اعتماد");
    stack.add_titled(&verify_page(&ui), Some("verify"), "بررسی امضا");

    let sidebar = gtk::StackSidebar::new();
    sidebar.set_stack(&stack);
    sidebar.set_size_request(200, -1);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&stack);
    content.append(&status);
    stack.set_hexpand(true);

    let split = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    split.append(&sidebar);
    split.append(&content);

    window.set_child(Some(&split));

    reload_documents(&ui);
    reload_templates(&ui);
    reload_identities(&ui);
    reload_trust(&ui);
    set_status(&ui, "آماده است");

    window.present();

    if let Some(ms) = exit_after_ms {
        let app = app.clone();
        glib::timeout_add_local_once(Duration::from_millis(ms), move || app.quit());
    }
}

fn documents_page(ui: &Ui) -> gtk::Box {
    let page = page_box();
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let title = heading("اسناد");
    title.set_hexpand(true);
    let refresh = gtk::Button::with_label("به‌روزرسانی");
    let new_doc = gtk::Button::with_label("سند جدید");
    new_doc.add_css_class("suggested-action");
    header.append(&title);
    header.append(&refresh);
    header.append(&new_doc);
    page.append(&header);
    page.append(&scrolled(&ui.documents));

    let ui_refresh = ui.clone();
    refresh.connect_clicked(move |_| reload_documents(&ui_refresh));
    let ui_new = ui.clone();
    new_doc.connect_clicked(move |_| {
        clear_form(&ui_new.form);
        ui_new.stack.set_visible_child_name("new");
    });
    page
}

fn templates_page(ui: &Ui) -> gtk::Box {
    let page = page_box();
    page.append(&heading("الگوهای آماده"));
    page.append(&scrolled(&ui.templates));
    let hint = gtk::Label::new(Some("برای ساخت سند از یک الگو، روی آن کلیک کنید."));
    hint.set_xalign(1.0);
    page.append(&hint);

    let ui_activate = ui.clone();
    ui.templates.connect_row_activated(move |_, row| {
        let index = row.index();
        if index < 0 {
            return;
        }
        let template = ui_activate
            .template_items
            .borrow()
            .get(index as usize)
            .cloned();
        if let Some(template) = template {
            fill_form(&ui_activate.form, &template);
            ui_activate.stack.set_visible_child_name("new");
            set_status(&ui_activate, "الگو بارگذاری شد؛ متن را ویرایش و ذخیره کنید");
        }
    });
    page
}

fn new_document_page(ui: &Ui) -> gtk::Grid {
    let grid = gtk::Grid::new();
    grid.set_row_spacing(8);
    grid.set_column_spacing(12);
    pad(&grid, 16);
    grid.attach(&heading("سند جدید"), 0, 0, 2, 1);

    ui.form.title.set_hexpand(true);
    ui.form.subject.set_hexpand(true);
    ui.form.participant.set_hexpand(true);
    ui.form.participant.set_placeholder_text(Some("نام طرف امضاکننده (اختیاری)"));
    ui.form.body.set_wrap_mode(gtk::WrapMode::WordChar);
    ui.form.body.set_vexpand(true);
    let body_scroll = scrolled(&ui.form.body);
    body_scroll.set_min_content_height(260);

    grid.attach(&gtk::Label::new(Some("عنوان")), 1, 1, 1, 1);
    grid.attach(&ui.form.title, 0, 1, 1, 1);
    grid.attach(&gtk::Label::new(Some("موضوع")), 1, 2, 1, 1);
    grid.attach(&ui.form.subject, 0, 2, 1, 1);
    grid.attach(&gtk::Label::new(Some("امضاکننده")), 1, 3, 1, 1);
    grid.attach(&ui.form.participant, 0, 3, 1, 1);
    grid.attach(&gtk::Label::new(Some("متن سند")), 1, 4, 1, 1);
    grid.attach(&body_scroll, 0, 4, 1, 1);

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let save = gtk::Button::with_label("ذخیره سند");
    save.add_css_class("suggested-action");
    let cancel = gtk::Button::with_label("انصراف");
    actions.append(&save);
    actions.append(&cancel);
    grid.attach(&actions, 0, 5, 2, 1);

    let ui_save = ui.clone();
    save.connect_clicked(move |_| save_document(&ui_save));
    let ui_cancel = ui.clone();
    cancel.connect_clicked(move |_| ui_cancel.stack.set_visible_child_name("documents"));
    grid
}

fn identities_page(ui: &Ui) -> gtk::Box {
    let page = page_box();
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let title = heading("هویت‌های امضا");
    title.set_hexpand(true);
    let refresh = gtk::Button::with_label("به‌روزرسانی");
    header.append(&title);
    header.append(&refresh);
    page.append(&header);
    page.append(&scrolled(&ui.identities));
    let note = gtk::Label::new(Some(
        "کلید خصوصی و رمزعبور هرگز در این پنجره نمایش یا ذخیره نمی‌شوند.",
    ));
    note.set_xalign(1.0);
    note.set_wrap(true);
    page.append(&note);
    let ui_refresh = ui.clone();
    refresh.connect_clicked(move |_| reload_identities(&ui_refresh));
    page
}

fn trust_page(ui: &Ui) -> gtk::Box {
    let page = page_box();
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let title = heading("فهرست اعتماد محلی");
    title.set_hexpand(true);
    let refresh = gtk::Button::with_label("به‌روزرسانی");
    header.append(&title);
    header.append(&refresh);
    page.append(&header);
    page.append(&scrolled(&ui.trust));
    let note = gtk::Label::new(Some(
        "اعتماد محلی بر اساس اثر انگشت گواهی است؛ اعتبارسنجی CA انجام نمی‌شود.",
    ));
    note.set_xalign(1.0);
    note.set_wrap(true);
    page.append(&note);
    let ui_refresh = ui.clone();
    refresh.connect_clicked(move |_| reload_trust(&ui_refresh));
    page
}

fn verify_page(ui: &Ui) -> gtk::Box {
    let page = page_box();
    page.append(&heading("بررسی امضای PDF"));
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let choose = gtk::Button::with_label("انتخاب فایل PDF…");
    choose.add_css_class("suggested-action");
    actions.append(&ui.verify_trust);
    actions.append(&choose);
    page.append(&actions);

    let output = gtk::TextView::with_buffer(&ui.verify_out);
    output.set_editable(false);
    output.set_cursor_visible(false);
    output.set_wrap_mode(gtk::WrapMode::WordChar);
    output.set_monospace(false);
    page.append(&scrolled(&output));

    let ui_choose = ui.clone();
    choose.connect_clicked(move |_| open_pdf_chooser(&ui_choose));
    page
}

fn reload_documents(ui: &Ui) {
    clear_list(&ui.documents);
    match ui.session.list_documents() {
        Ok(docs) => {
            if docs.is_empty() {
                let row = list_row("هنوز سندی ثبت نشده است", "از «سند جدید» یا «الگوها» شروع کنید");
                ui.documents.append(&row);
            }
            for doc in &docs {
                ui.documents.append(&document_row(doc));
            }
        }
        Err(err) => set_status(ui, &format!("خطا در خواندن اسناد: {err}")),
    }
}

fn document_row(doc: &DocumentDto) -> gtk::ListBoxRow {
    let subtitle = format!(
        "{} · {} · نسخه {}",
        doc.kind_label, doc.status_label, doc.revision
    );
    list_row(&doc.title, &subtitle)
}

fn reload_templates(ui: &Ui) {
    clear_list(&ui.templates);
    let items = ui.session.templates();
    for template in &items {
        ui.templates
            .append(&list_row(&template.title, &template.kind_label));
    }
    *ui.template_items.borrow_mut() = items;
}

fn reload_identities(ui: &Ui) {
    clear_list(&ui.identities);
    match ui.session.list_identities() {
        Ok(items) if items.is_empty() => ui.identities.append(&list_row(
            "هویتی ثبت نشده است",
            "برای امضا ابتدا یک هویت بسازید یا وارد کنید",
        )),
        Ok(items) => {
            for identity in &items {
                ui.identities
                    .append(&list_row(&identity.subject_name, &identity.id));
            }
        }
        Err(err) => set_status(ui, &format!("خطا در خواندن هویت‌ها: {err}")),
    }
}

fn reload_trust(ui: &Ui) {
    clear_list(&ui.trust);
    match ui.session.list_trusted_contacts() {
        Ok(items) if items.is_empty() => ui.trust.append(&list_row(
            "مخاطب مورد اعتمادی ثبت نشده است",
            "اعتماد فقط با تطبیق اثر انگشت گواهی ثبت می‌شود",
        )),
        Ok(items) => {
            for contact in &items {
                let subtitle = format!("{} · {}", contact.trust_label, contact.trust_key);
                ui.trust.append(&list_row(&contact.subject_name, &subtitle));
            }
        }
        Err(err) => set_status(ui, &format!("خطا در خواندن فهرست اعتماد: {err}")),
    }
}

fn clear_form(form: &Form) {
    *form.kind_key.borrow_mut() = "agreement".to_owned();
    form.title.set_text("");
    form.subject.set_text("");
    form.participant.set_text("");
    form.body.buffer().set_text("");
}

fn fill_form(form: &Form, template: &TemplateDto) {
    *form.kind_key.borrow_mut() = template.kind_key.clone();
    form.title.set_text(&template.title);
    form.subject.set_text(&template.subject);
    form.participant.set_text("");
    form.body.buffer().set_text(&template.body);
}

fn save_document(ui: &Ui) {
    let title = ui.form.title.text().to_string();
    let subject = ui.form.subject.text().to_string();
    let participant = ui.form.participant.text().trim().to_string();
    let buffer = ui.form.body.buffer();
    let body = buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), false)
        .to_string();
    let kind = ui.form.kind_key.borrow().clone();
    let participants: Vec<(String, String)> = if participant.is_empty() {
        Vec::new()
    } else {
        vec![(participant, "signer".to_owned())]
    };
    let id = new_document_id();
    match ui
        .session
        .create_document(&id, &title, &subject, &kind, &body, &participants, None)
    {
        Ok(doc) => {
            reload_documents(ui);
            ui.stack.set_visible_child_name("documents");
            set_status(ui, &format!("سند «{}» ذخیره شد", doc.title));
        }
        Err(err) => set_status(ui, &format!("ذخیره نشد: {err}")),
    }
}

fn open_pdf_chooser(ui: &Ui) {
    let dialog = gtk::FileChooserNative::new(
        Some("انتخاب فایل PDF"),
        Some(&ui.window),
        gtk::FileChooserAction::Open,
        Some("باز کردن"),
        Some("انصراف"),
    );
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("PDF"));
    filter.add_pattern("*.pdf");
    filter.add_pattern("*.PDF");
    dialog.add_filter(&filter);
    dialog.set_modal(true);

    // The response handler keeps a handle to the dialog so it stays alive
    // while the native chooser is open.
    let keep_alive = dialog.clone();
    let ui_response = ui.clone();
    dialog.connect_response(move |_, response| {
        let _ = &keep_alive;
        if response != gtk::ResponseType::Accept {
            return;
        }
        let path = keep_alive.file().and_then(|file| file.path());
        if let Some(path) = path {
            verify_file(&ui_response, &path);
        } else {
            set_status(&ui_response, "فقط فایل‌های محلی پشتیبانی می‌شوند");
        }
    });
    dialog.show();
}

fn verify_file(ui: &Ui, path: &Path) {
    set_status(ui, "در حال بررسی امضا…");
    let use_trust = ui.verify_trust.is_active();
    match ui.session.verify_pdf(path, use_trust) {
        Ok(report) => {
            ui.verify_out.set_text(&format_report(path, &report));
            set_status(ui, "بررسی امضا کامل شد");
        }
        Err(err) => {
            ui.verify_out.set_text(&format!("بررسی انجام نشد: {err}"));
            set_status(ui, "بررسی امضا انجام نشد");
        }
    }
}

fn format_report(path: &Path, report: &VerifyReportDto) -> String {
    let mut out = format!(
        "فایل: {}\nوضعیت کلی: {}\nتعداد امضاکننده: {}\n",
        path.display(),
        report.overall_label,
        report.signers.len()
    );
    for signer in &report.signers {
        out.push_str(&format!(
            "\n— امضاکننده {}: {}\n  اعتماد: {}\n  یکپارچگی: {}\n  CMS: {}\n  زنجیره گواهی: {}\n  ابطال: {}\n  زمان‌مهر: {}\n  بازبینی‌ها: {}\n",
            signer.signer_index + 1,
            signer.subject_name,
            signer.trust_label,
            signer.integrity_label,
            signer.cms_label,
            signer.chain_label,
            signer.revocation_label,
            signer.timestamp_label,
            signer.revisions_label,
        ));
    }
    out
}
