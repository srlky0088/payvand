//! Page layouts and their event wiring. Each action calls `Session`.

use crate::widgets::{self, button, heading, hint, page_box, row_box, scrolled, text};
use crate::{dialogs, unique_id, Ui};
use gtk::prelude::*;
use payvand_app_services::{DocumentDto, ParticipantSpec, SignerChoiceDto, TemplateDto};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

/// Document kinds: (core key, Persian label, plain-language purpose).
pub const KINDS: &[(&str, &str, &str)] = &[
    ("agreement", "قرارداد", "توافق دوطرفه یا چندطرفه که همه امضاکنندگان به آن متعهد می‌شوند."),
    ("commitment", "تعهدنامه", "تعهد یک‌طرفه یک شخص به انجام کاری در زمان یا شرایط مشخص."),
    ("request", "درخواست", "درخواست رسمی از یک شخص یا نهاد."),
    ("consent", "رضایت‌نامه", "اعلام رضایت صریح برای یک اقدام یا پردازش داده."),
    ("declaration", "اظهارنامه", "بیان واقعیت‌ها یا وضعیتی به‌صورت رسمی از سوی امضاکننده."),
    ("notice", "اخطاریه / اعلام", "اطلاع‌رسانی رسمی به یک یا چند نفر."),
    ("minutes", "صورت‌جلسه", "ثبت تصمیم‌ها و مذاکرات یک جلسه."),
];

/// Participant roles: (core key, Persian label, what the role means).
pub const ROLES: &[(&str, &str, &str)] = &[
    (
        "signer",
        "امضاکننده",
        "امضا می‌کند و در ترتیب امضا قرار می‌گیرد. هویت او را از فهرست انتخاب کنید؛ امضا فقط با همان هویت شمرده می‌شود.",
    ),
    ("author", "نویسنده", "سند را تنظیم کرده است؛ در ترتیب امضا نیست."),
    ("witness", "شاهد", "شاهد است؛ در ترتیب امضا نیست و امضای او الزامی نیست."),
    ("recipient", "گیرنده", "سند به او ابلاغ می‌شود؛ در ترتیب امضا نیست."),
];

fn kind_help(key: &str) -> String {
    KINDS
        .iter()
        .find(|(k, _, _)| *k == key)
        .map_or_else(String::new, |(_, label, desc)| format!("{label}: {desc}"))
}

fn role_label(key: &str) -> &'static str {
    ROLES
        .iter()
        .find(|(k, _, _)| *k == key)
        .map_or("امضاکننده", |(_, label, _)| *label)
}

fn role_help(key: &str) -> &'static str {
    ROLES
        .iter()
        .find(|(k, _, _)| *k == key)
        .map_or("", |(_, _, desc)| *desc)
}

// ---------------------------------------------------------------------------
// Stateful widget groups
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct Detail {
    pub heading: gtk::Label,
    pub info: gtk::Label,
    pub body: gtk::Label,
    pub participants: gtk::ListBox,
    pub plan: gtk::Label,
    pub last_output: gtk::Label,
}

impl Detail {
    pub fn new() -> Self {
        Self {
            heading: heading("سند"),
            info: text(""),
            body: text(""),
            participants: widgets::new_list(),
            plan: text(""),
            last_output: hint(""),
        }
    }
}

/// One participant row in the new-document form.
#[derive(Clone)]
pub struct PRow {
    pub id: u64,
    pub container: gtk::Box,
    pub name: gtk::Entry,
    pub role: gtk::ComboBoxText,
    /// Identity the participant must sign with ("" = none). Keyed by fingerprint.
    pub identity: gtk::ComboBoxText,
}

/// Identities offered to a participant. Empty on a registry read error.
pub fn signer_choices(ui: &Ui) -> Vec<SignerChoiceDto> {
    ui.session.signer_choices().unwrap_or_default()
}

#[derive(Clone)]
pub struct Form {
    pub heading: gtk::Label,
    pub intro: gtk::Label,
    pub kind: gtk::ComboBoxText,
    pub kind_help: gtk::Label,
    pub title: gtk::Entry,
    pub subject: gtk::Entry,
    pub body: gtk::TextView,
    pub rows_box: gtk::Box,
    pub rows: Rc<RefCell<Vec<PRow>>>,
    pub next_row: Rc<Cell<u64>>,
    pub participants_note: gtk::Label,
    pub amount: gtk::Entry,
    pub currency: gtk::Entry,
    pub terms: gtk::Entry,
    /// `Some(id)` while editing an existing document (creates a revision).
    pub editing: Rc<RefCell<Option<String>>>,
}

impl Form {
    pub fn new() -> Self {
        let body = gtk::TextView::new();
        body.set_wrap_mode(gtk::WrapMode::WordChar);
        body.set_top_margin(6);
        body.set_left_margin(6);
        body.set_right_margin(6);
        body.set_bottom_margin(6);
        Self {
            heading: heading("سند جدید"),
            intro: hint(
                "سند را تنظیم کنید. برای امضا، هر امضاکننده را در «طرف‌های سند» با نوع «امضاکننده» اضافه کنید.",
            ),
            kind: gtk::ComboBoxText::new(),
            kind_help: hint(""),
            title: widgets::entry("مثلاً: قرارداد همکاری"),
            subject: widgets::entry("موضوع کوتاه سند"),
            body,
            rows_box: gtk::Box::new(gtk::Orientation::Vertical, 6),
            rows: Rc::new(RefCell::new(Vec::new())),
            next_row: Rc::new(Cell::new(1)),
            participants_note: hint(
                "ترتیب امضا همان ترتیب ردیف‌هاست. هر امضاکننده را به هویتش متصل کنید؛ تطبیق بر اساس نام انجام نمی‌شود.",
            ),
            amount: widgets::entry("مبلغ (اختیاری)"),
            currency: widgets::entry("واحد پول (اختیاری)"),
            terms: widgets::entry("شرایط پرداخت (اختیاری)"),
            editing: Rc::new(RefCell::new(None)),
        }
    }

    pub fn clear(&self) {
        *self.editing.borrow_mut() = None;
        self.heading.set_text("سند جدید");
        self.kind.set_sensitive(true);
        self.kind.set_active_id(Some("agreement"));
        self.title.set_text("");
        self.subject.set_text("");
        self.body.buffer().set_text("");
        self.amount.set_text("");
        self.currency.set_text("");
        self.terms.set_text("");
        self.clear_rows();
        self.kind_help.set_text(&kind_help("agreement"));
    }

    fn clear_rows(&self) {
        for row in self.rows.borrow_mut().drain(..) {
            self.rows_box.remove(&row.container);
        }
    }

    pub fn load_template(&self, template: &TemplateDto) {
        self.clear();
        self.kind.set_active_id(Some(&template.kind_key));
        self.title.set_text(&template.title);
        self.subject.set_text(&template.subject);
        self.body.buffer().set_text(&template.body);
        self.kind_help.set_text(&kind_help(&template.kind_key));
        self.heading.set_text(&format!("سند جدید از الگو: {}", template.title));
    }

    pub fn load_document(&self, doc: &DocumentDto, choices: &[SignerChoiceDto]) {
        self.clear();
        *self.editing.borrow_mut() = Some(doc.id.clone());
        self.heading.set_text(&format!("ویرایش سند: {}", doc.title));
        // Kind and participants are fixed at creation; edits create a revision.
        self.kind.set_active_id(Some(&doc.kind_key));
        self.kind.set_sensitive(false);
        self.title.set_text(&doc.title);
        self.subject.set_text(&doc.subject);
        self.body.buffer().set_text(&doc.body);
        if let Some(fin) = &doc.financial {
            self.amount.set_text(&fin.amount);
            self.currency.set_text(&fin.currency);
            self.terms.set_text(&fin.terms);
        }
        self.kind_help.set_text(&kind_help(&doc.kind_key));
        for participant in &doc.participants {
            let key = ROLES
                .iter()
                .find(|(_, label, _)| *label == participant.role_label)
                .map_or("signer", |(key, _, _)| *key);
            add_row(
                self,
                &participant.name,
                key,
                participant.identity_fingerprint.as_deref(),
                choices,
            );
        }
        for row in self.rows.borrow().iter() {
            row.name.set_sensitive(false);
            row.role.set_sensitive(false);
            row.identity.set_sensitive(false);
        }
        self.participants_note
            .set_text("طرف‌های سند پس از ساخت ثابت‌اند. برای تغییر طرف‌ها سند جدید بسازید.");
    }
}

/// Add one participant row. Removing a row drops it from the form.
pub fn add_row(
    form: &Form,
    name: &str,
    role_key: &str,
    fingerprint: Option<&str>,
    choices: &[SignerChoiceDto],
) {
    let id = form.next_row.get();
    form.next_row.set(id + 1);
    let container = row_box();
    let name_entry = widgets::entry("نام طرف");
    name_entry.set_text(name);
    name_entry.set_hexpand(true);
    let role = gtk::ComboBoxText::new();
    for &(key, label, _) in ROLES {
        role.append(Some(key), label);
    }
    role.set_active_id(Some(role_key));
    role.set_tooltip_text(Some(role_help(role_key)));
    let identity = gtk::ComboBoxText::new();
    identity.append(Some(""), "بدون هویت");
    for choice in choices {
        identity.append(Some(&choice.fingerprint_sha256_hex), &choice.label);
    }
    // A bound identity that is no longer offered stays visible, not silently dropped.
    if let Some(fp) = fingerprint {
        if !choices.iter().any(|c| c.fingerprint_sha256_hex == fp) {
            identity.append(Some(fp), "هویت در این دستگاه نیست");
        }
    }
    identity.set_active_id(Some(fingerprint.unwrap_or("")));
    identity.set_tooltip_text(Some(
        "هویتی که این طرف با آن امضا می‌کند. امضا فقط با همین اثرانگشت شمرده می‌شود.",
    ));
    let remove = button("حذف", false);
    container.append(&name_entry);
    container.append(&role);
    container.append(&identity);
    container.append(&remove);
    form.rows_box.append(&container);

    let row = PRow {
        id,
        container: container.clone(),
        name: name_entry.clone(),
        role: role.clone(),
        identity: identity.clone(),
    };
    form.rows.borrow_mut().push(row);

    let form_remove = form.clone();
    remove.connect_clicked(move |_| {
        let mut rows = form_remove.rows.borrow_mut();
        if let Some(pos) = rows.iter().position(|r| r.id == id) {
            let removed = rows.remove(pos);
            form_remove.rows_box.remove(&removed.container);
        }
    });
    let role_for_tip = role.clone();
    role.connect_changed(move |combo| {
        if let Some(key) = combo.active_id() {
            role_for_tip.set_tooltip_text(Some(role_help(key.as_str())));
        }
    });
}

#[derive(Clone)]
pub struct Verify {
    pub file_label: gtk::Label,
    pub roots_label: gtk::Label,
    pub use_trust: gtk::CheckButton,
    pub output: gtk::TextBuffer,
    pub pdf: Rc<RefCell<Option<PathBuf>>>,
    pub roots: Rc<RefCell<Option<PathBuf>>>,
}

impl Verify {
    pub fn new() -> Self {
        Self {
            file_label: text("هنوز فایلی انتخاب نشده است"),
            roots_label: hint("زنجیره گواهی: بدون فایل ریشه، فقط امضا و یکپارچگی بررسی می‌شود"),
            use_trust: gtk::CheckButton::with_label("استفاده از فهرست اعتماد محلی"),
            output: gtk::TextBuffer::new(None::<&gtk::TextTagTable>),
            pdf: Rc::new(RefCell::new(None)),
            roots: Rc::new(RefCell::new(None)),
        }
    }
}

// ---------------------------------------------------------------------------
// Page builders
// ---------------------------------------------------------------------------

pub fn build_all(ui: &Ui) {
    ui.stack.add_titled(&home_page(ui), Some("home"), "خانه");
    ui.stack.add_titled(&help_page(ui), Some("help"), "راهنما");
    ui.stack.add_titled(&documents_page(ui), Some("documents"), "اسناد");
    ui.stack.add_titled(&detail_page(ui), Some("detail"), "جزئیات سند");
    ui.stack.add_titled(&form_page(ui), Some("new"), "سند جدید");
    ui.stack.add_titled(&templates_page(ui), Some("templates"), "الگوها");
    ui.stack.add_titled(&identities_page(ui), Some("identities"), "هویت‌های امضا");
    ui.stack.add_titled(&trust_page(ui), Some("trust"), "فهرست اعتماد");
    ui.stack.add_titled(&verify_page(ui), Some("verify"), "بررسی و شواهد");
}

/// Landing page: counters, the main actions, and a three-step start.
fn home_page(ui: &Ui) -> gtk::Box {
    let page = page_box();
    page.add_css_class("home");
    let hero = gtk::Box::new(gtk::Orientation::Vertical, 4);
    hero.set_direction(gtk::TextDirection::Rtl);
    let greeting = heading("خوش آمدید");
    greeting.add_css_class("hero-title");
    hero.append(&greeting);
    hero.append(&hint(
        "اسناد PDF فارسی را روی همین رایانه بسازید، امضا کنید و بررسی کنید. داده‌ها روی دستگاه شما می‌مانند.",
    ));
    page.append(&hero);

    let stats = row_box();
    let captions = ["سند", "هویت امضا", "مخاطب مورداعتماد"];
    for (label, caption) in ui.stat_values.iter().zip(captions) {
        let card = gtk::Box::new(gtk::Orientation::Vertical, 4);
        card.add_css_class("stat-card");
        card.set_direction(gtk::TextDirection::Rtl);
        card.set_hexpand(true);
        label.add_css_class("stat-value");
        label.set_halign(gtk::Align::Fill);
        let name = hint(caption);
        name.set_xalign(1.0);
        card.append(label);
        card.append(&name);
        stats.append(&card);
    }
    page.append(&stats);

    let actions = row_box();
    let new_doc = button("سند جدید", true);
    let sign = button("امضای سند", false);
    let verify = button("بررسی PDF", false);
    let identity = button("ساخت هویت امضا", false);
    for widget in [&new_doc, &sign, &verify, &identity] {
        actions.append(widget);
    }
    page.append(&actions);
    let go = |btn: &gtk::Button, target: &'static str| {
        let ui = ui.clone();
        btn.connect_clicked(move |_| {
            if target == "new" {
                ui.form.clear();
            }
            ui.show(target);
        });
    };
    go(&new_doc, "new");
    go(&sign, "documents");
    go(&verify, "verify");
    go(&identity, "identities");

    let steps = gtk::Box::new(gtk::Orientation::Vertical, 8);
    steps.add_css_class("card");
    steps.set_direction(gtk::TextDirection::Rtl);
    steps.append(&heading("شروع کار"));
    for (number, line) in [
        ("۱", "یک هویت امضا بسازید یا فایل PKCS#12 خود را وارد کنید."),
        ("۲", "سند را بنویسید و طرف‌های امضاکننده را اضافه کنید."),
        ("۳", "پس از امضای همه، PDF را بررسی کنید یا بسته شواهد بسازید."),
    ] {
        let row = row_box();
        let badge = gtk::Label::new(Some(number));
        badge.add_css_class("step-badge");
        let text_label = text(line);
        text_label.set_hexpand(true);
        row.append(&badge);
        row.append(&text_label);
        steps.append(&row);
    }
    page.append(&steps);

    let scroller = scrolled(&page);
    let outer = page_box();
    outer.append(&scroller);
    outer
}

fn help_page(ui: &Ui) -> gtk::Box {
    let page = page_box();
    page.append(&heading("راهنمای پیوند"));
    page.append(&hint(
        "پیوند اسناد PDF فارسی را به‌صورت محلی می‌سازد، امضا می‌کند و بررسی می‌کند. داده‌ها روی همین رایانه می‌مانند.",
    ));

    let steps = text(
        "۱. هویت امضا بسازید: از صفحه «هویت‌های امضا» یک هویت بسازید (کلید خصوصی رمزدار روی رایانه ذخیره می‌شود).\n\
         ۲. اعتماد را ثبت کنید: اثر انگشت گواهی هر طرف مقابل را از کانال مستقل (حضوری یا تلفنی) بگیرید و در «فهرست اعتماد» ثبت کنید.\n\
         ۳. سند بسازید: از «سند جدید» یا «الگوها» شروع کنید و طرف‌های سند را با نقش «امضاکننده» اضافه کنید.\n\
         ۴. ساخت PDF: در جزئیات سند، دکمهٔ خروجی PDF را بزنید.\n\
         ۵. به ترتیب امضا کنید: هر امضاکننده با هویت خودش امضا می‌کند. ورودی هر امضا، خروجی امضای قبلی است.\n\
         ۶. بررسی و شواهد: امضاها را بررسی کنید و در صورت نیاز بسته شواهد (ZIP بدون کلید خصوصی) بسازید.",
    );
    page.append(&steps);

    page.append(&heading("انواع سند"));
    for (_, label, desc) in KINDS {
        page.append(&text(&format!("• {label}: {desc}")));
    }

    page.append(&heading("نقش‌ها"));
    for (_, label, desc) in ROLES {
        page.append(&text(&format!("• {label}: {desc}")));
    }

    page.append(&heading("وضعیت سند"));
    page.append(&text(
        "پیش‌نویس: هنوز امضایی ندارد. امضاشدهٔ جزئی: بخشی از امضاکنندگان امضا کرده‌اند. امضاشدهٔ کامل: همهٔ امضاکنندگان امضا کرده‌اند. وضعیت بر اساس بررسی خود فایل محاسبه می‌شود.",
    ));

    let shortcuts = row_box();
    for (label, target, primary) in [
        ("ساخت هویت امضا", "identities", true),
        ("فهرست اعتماد", "trust", false),
        ("سند جدید", "new", false),
        ("بررسی امضا", "verify", false),
    ] {
        let btn = button(label, primary);
        let ui = ui.clone();
        btn.connect_clicked(move |_| ui.show(target));
        shortcuts.append(&btn);
    }
    page.append(&shortcuts);

    let scroller = scrolled(&page);
    let outer = page_box();
    outer.append(&scroller);
    outer
}

fn documents_page(ui: &Ui) -> gtk::Box {
    let page = page_box();
    page.append(&heading("اسناد"));
    page.append(&hint("همهٔ اسناد این کتابخانه. برای دیدن جزئیات، روی سند کلیک کنید."));

    let actions = row_box();
    let new_doc = button("سند جدید", true);
    let refresh = button("به‌روزرسانی", false);
    actions.append(&new_doc);
    actions.append(&refresh);
    page.append(&actions);
    page.append(&scrolled(&ui.doc_list));

    let ui_new = ui.clone();
    new_doc.connect_clicked(move |_| {
        ui_new.form.clear();
        ui_new.show("new");
    });
    let ui_refresh = ui.clone();
    refresh.connect_clicked(move |_| crate::reload_documents(&ui_refresh));

    let ui_open = ui.clone();
    ui.doc_list.connect_row_activated(move |_, row| {
        let index = row.index();
        if index < 0 {
            return;
        }
        let id = ui_open.doc_items.borrow().get(index as usize).map(|d| d.id.clone());
        if let Some(id) = id {
            *ui_open.selected_doc.borrow_mut() = Some(id);
            refresh_detail(&ui_open);
            ui_open.show("detail");
        }
    });
    page
}

pub fn refresh_detail(ui: &Ui) {
    let detail = &ui.detail;
    let Some(doc) = ui.current_doc() else {
        detail.heading.set_text("سندی انتخاب نشده است");
        detail.info.set_text("از فهرست «اسناد» یک سند را انتخاب کنید.");
        detail.body.set_text("");
        crate::widgets::clear_list(&detail.participants);
        detail.plan.set_text("");
        detail.last_output.set_text("");
        return;
    };
    detail.heading.set_text(&doc.title);
    detail.info.set_text(&format!(
        "نوع: {}\nوضعیت: {}\nنسخه: {}\nموضوع: {}",
        doc.kind_label,
        doc.status_label,
        doc.revision,
        if doc.subject.is_empty() { "—" } else { doc.subject.as_str() }
    ));
    detail.body.set_text(&doc.body);

    crate::widgets::clear_list(&detail.participants);
    let mut signers = Vec::new();
    for participant in &doc.participants {
        let note = if participant.role_label == "امضاکننده" {
            if participant.identity_fingerprint.is_some() {
                "در ترتیب امضا؛ هویت متصل است"
            } else {
                "در ترتیب امضا؛ هویت متصل نیست، امضای او شمرده نمی‌شود"
            }
        } else {
            "در ترتیب امضا نیست"
        };
        detail
            .participants
            .append(&crate::widgets::list_row(&participant.name, &format!("{} · {note}", participant.role_label)));
        if participant.role_label == "امضاکننده" {
            signers.push(participant.name.clone());
        }
    }
    if doc.participants.is_empty() {
        detail.participants.append(&crate::widgets::list_row(
            "طرفی ثبت نشده است",
            "برای امضا، سند جدید را با طرف‌های امضاکننده بسازید",
        ));
    }
    detail.plan.set_text(&if signers.is_empty() {
        "ترتیب امضا: هنوز امضاکننده‌ای تعریف نشده است.".to_owned()
    } else {
        format!(
            "ترتیب امضا: {}. هر امضاکننده، خروجی امضای قبلی را به‌عنوان ورودی انتخاب می‌کند.",
            signers.join(" ← ")
        )
    });

    let last = ui.last_output.borrow().get(&doc.id).cloned();
    detail.last_output.set_text(&match last {
        Some(path) => format!("آخرین خروجی امضا: {}", path.display()),
        None => "هنوز امضایی برای این سند ثبت نشده است.".to_owned(),
    });
}

fn detail_page(ui: &Ui) -> gtk::Box {
    let page = page_box();
    let detail = &ui.detail;
    page.append(&detail.heading);
    page.append(&detail.info);

    let actions = row_box();
    let edit = button("ویرایش (نسخه جدید)", false);
    let export = button("خروجی PDF", false);
    let sign = button("امضا", true);
    let verify = button("بررسی امضاها", false);
    let back = button("بازگشت به اسناد", false);
    for widget in [&sign, &export, &edit, &verify, &back] {
        actions.append(widget);
    }
    page.append(&actions);

    let body_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    body_box.set_direction(gtk::TextDirection::Rtl);
    body_box.append(&heading("متن سند"));
    body_box.append(&scrolled(&detail.body));
    body_box.set_vexpand(true);

    let people_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    people_box.set_direction(gtk::TextDirection::Rtl);
    people_box.append(&heading("طرف‌های سند و ترتیب امضا"));
    people_box.append(&detail.plan);
    people_box.append(&detail.participants);
    people_box.append(&detail.last_output);

    let split = gtk::Paned::new(gtk::Orientation::Vertical);
    split.set_start_child(Some(&body_box));
    split.set_end_child(Some(&people_box));
    split.set_resize_start_child(true);
    split.set_vexpand(true);
    page.append(&split);

    let ui_edit = ui.clone();
    edit.connect_clicked(move |_| {
        if let Some(doc) = ui_edit.current_doc() {
            let choices = signer_choices(&ui_edit);
            ui_edit.form.load_document(&doc, &choices);
            ui_edit.show("new");
        }
    });
    let ui_export = ui.clone();
    export.connect_clicked(move |_| {
        let Some(doc) = ui_export.current_doc() else { return };
        let suggested = format!("{}.pdf", doc.id);
        let ui_pick = ui_export.clone();
        let doc_id = doc.id.clone();
        widgets::choose_file(
            &ui_export.window,
            "ذخیرهٔ PDF سند",
            gtk::FileChooserAction::Save,
            "ذخیره",
            &["*.pdf"],
            Some(&suggested),
            move |path| match ui_pick.session.export_document_pdf(&doc_id, &path) {
                Ok(out) => ui_pick.set_status(&format!(
                    "PDF ساخته شد: {} · SHA-256: {}",
                    out.out_path, out.sha256_hex
                )),
                Err(err) => ui_pick.set_status(&format!("خروجی PDF انجام نشد: {err}")),
            },
        );
    });
    let ui_sign = ui.clone();
    sign.connect_clicked(move |_| {
        if let Some(doc) = ui_sign.current_doc() {
            dialogs::sign(&ui_sign, &doc);
        }
    });
    let ui_verify = ui.clone();
    verify.connect_clicked(move |_| {
        if let Some(doc) = ui_verify.current_doc() {
            let last = ui_verify.last_output.borrow().get(&doc.id).cloned();
            if let Some(path) = last {
                *ui_verify.verify.pdf.borrow_mut() = Some(path.clone());
                ui_verify.verify.file_label.set_text(&path.display().to_string());
            }
        }
        ui_verify.show("verify");
    });
    let ui_back = ui.clone();
    back.connect_clicked(move |_| ui_back.show("documents"));
    page
}

fn form_page(ui: &Ui) -> gtk::Box {
    let form = &ui.form;
    let page = page_box();
    page.append(&form.heading);
    page.append(&form.intro);

    for &(key, label, _) in KINDS {
        form.kind.append(Some(key), label);
    }
    form.kind.set_active_id(Some("agreement"));
    form.kind_help.set_text(&kind_help("agreement"));
    let help = form.kind_help.clone();
    form.kind.connect_changed(move |combo| {
        if let Some(key) = combo.active_id() {
            help.set_text(&kind_help(key.as_str()));
        }
    });

    let grid = gtk::Grid::new();
    grid.set_row_spacing(8);
    grid.set_column_spacing(12);
    widgets::field(&grid, 0, "نوع سند", &form.kind);
    widgets::field(&grid, 1, "عنوان", &form.title);
    widgets::field(&grid, 2, "موضوع", &form.subject);
    // Fields take two grid rows each (caption + widget); keep the hint clear of them.
    grid.attach(&form.kind_help, 0, 6, 1, 1);
    page.append(&grid);

    let people_head = row_box();
    let people_title = heading("طرف‌های سند");
    people_title.set_hexpand(true);
    let add = button("افزودن طرف", false);
    people_head.append(&people_title);
    people_head.append(&add);
    page.append(&people_head);
    page.append(&form.participants_note);
    page.append(&form.rows_box);
    let ui_add = ui.clone();
    add.connect_clicked(move |_| {
        let choices = signer_choices(&ui_add);
        add_row(&ui_add.form, "", "signer", None, &choices);
    });

    page.append(&heading("متن سند"));
    page.append(&scrolled(&form.body));

    let fin = row_box();
    fin.append(&form.amount);
    fin.append(&form.currency);
    fin.append(&form.terms);
    page.append(&hint("بخش مالی اختیاری است؛ فقط در صورت نیاز پر کنید."));
    page.append(&fin);

    let actions = row_box();
    let save = button("ذخیرهٔ سند", true);
    let cancel = button("انصراف", false);
    actions.append(&save);
    actions.append(&cancel);
    page.append(&actions);

    let ui_save = ui.clone();
    save.connect_clicked(move |_| save_form(&ui_save));
    let ui_cancel = ui.clone();
    cancel.connect_clicked(move |_| ui_cancel.show("documents"));

    let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    outer.set_direction(gtk::TextDirection::Rtl);
    outer.append(&scrolled(&page));
    outer
}

fn save_form(ui: &Ui) {
    let form = &ui.form;
    let title = form.title.text().to_string();
    let subject = form.subject.text().to_string();
    let buffer = form.body.buffer();
    let body = buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), false)
        .to_string();
    let financial = Some((
        form.amount.text().to_string(),
        form.currency.text().to_string(),
        form.terms.text().to_string(),
    ));
    let editing = form.editing.borrow().clone();
    match editing {
        Some(id) => match ui.session.revise_document(&id, &title, &subject, &body, financial) {
            Ok(doc) => {
                *ui.selected_doc.borrow_mut() = Some(doc.id.clone());
                ui.set_status(&format!("نسخه جدید ذخیره شد (نسخهٔ {})", doc.revision));
                refresh_detail(ui);
                ui.show("detail");
            }
            Err(err) => ui.set_status(&format!("ذخیره نشد: {err}")),
        },
        None => {
            let kind = form
                .kind
                .active_id()
                .map_or_else(|| "agreement".to_owned(), |k| k.to_string());
            let participants: Vec<ParticipantSpec> = form
                .rows
                .borrow()
                .iter()
                .filter_map(|row| {
                    let name = row.name.text().trim().to_string();
                    if name.is_empty() {
                        return None;
                    }
                    let role_key = row
                        .role
                        .active_id()
                        .map_or_else(|| "signer".to_owned(), |r| r.to_string());
                    let identity_fingerprint = row
                        .identity
                        .active_id()
                        .map(|fp| fp.to_string())
                        .filter(|fp| !fp.is_empty());
                    Some(ParticipantSpec {
                        name,
                        role_key,
                        identity_fingerprint,
                    })
                })
                .collect();
            let id = unique_id("doc");
            match ui.session.create_document_with_participants(
                &id,
                &title,
                &subject,
                &kind,
                &body,
                &participants,
                financial,
            ) {
                Ok(doc) => {
                    *ui.selected_doc.borrow_mut() = Some(doc.id.clone());
                    ui.set_status(&format!("سند «{}» ساخته شد", doc.title));
                    refresh_detail(ui);
                    ui.show("detail");
                }
                Err(err) => ui.set_status(&format!("ساخت سند انجام نشد: {err}")),
            }
        }
    }
}

fn templates_page(ui: &Ui) -> gtk::Box {
    let page = page_box();
    page.append(&heading("الگوهای آماده"));
    page.append(&hint(
        "یک الگو را انتخاب کنید تا متن و نوع آن در فرم «سند جدید» قرار گیرد. سپس طرف‌های سند را اضافه کنید.",
    ));
    page.append(&scrolled(&ui.template_list));
    let ui_pick = ui.clone();
    ui.template_list.connect_row_activated(move |_, row| {
        let index = row.index();
        if index < 0 {
            return;
        }
        let template = ui_pick.template_items.borrow().get(index as usize).cloned();
        if let Some(template) = template {
            ui_pick.form.load_template(&template);
            ui_pick.show("new");
            ui_pick.set_status("الگو بارگذاری شد؛ طرف‌های سند را اضافه و ذخیره کنید");
        }
    });
    page
}

fn identities_page(ui: &Ui) -> gtk::Box {
    let page = page_box();
    page.append(&heading("هویت‌های امضا"));
    page.append(&hint(
        "هویت، کلید امضای شماست. «ساخت» یک کلید تازه می‌سازد؛ «وارد کردن» یک فایل PKCS#12 موجود را می‌پذیرد. کلید خصوصی و رمزعبور هرگز در برنامه ذخیره نمی‌شوند.",
    ));
    page.append(&scrolled(&ui.identity_list));

    let actions = row_box();
    let create = button("ساخت هویت جدید", true);
    let import = button("وارد کردن فایل PKCS#12", false);
    let share = button("اشتراک‌گذاری هویت انتخاب‌شده", false);
    let remove = button("حذف ثبت هویت انتخاب‌شده", false);
    for widget in [&create, &import, &share, &remove] {
        actions.append(widget);
    }
    page.append(&actions);
    page.append(&hint(
        "حذف ثبت فقط فهرست را پاک می‌کند؛ فایل کلید روی دیسک دست‌نخورده می‌ماند.",
    ));

    let selection = ui.identity_list.clone();
    let ui_select = ui.clone();
    selection.set_selection_mode(gtk::SelectionMode::Single);
    ui.identity_list.connect_row_selected(move |_, row| {
        let index = row.map(|r| r.index());
        *ui_select.selected_identity.borrow_mut() = match index {
            Some(i) if i >= 0 => ui_select.identity_items.borrow().get(i as usize).cloned(),
            _ => None,
        };
    });

    let ui_create = ui.clone();
    create.connect_clicked(move |_| dialogs::new_identity(&ui_create));
    let ui_import = ui.clone();
    import.connect_clicked(move |_| dialogs::import_identity(&ui_import));
    let ui_share = ui.clone();
    share.connect_clicked(move |_| {
        let selected = ui_share.selected_identity.borrow().clone();
        match selected {
            Some(identity) => dialogs::share_identity(&ui_share, &identity),
            None => ui_share.set_status("ابتدا یک هویت را از فهرست انتخاب کنید"),
        }
    });
    let ui_remove = ui.clone();
    remove.connect_clicked(move |_| {
        let selected = ui_remove.selected_identity.borrow().clone();
        match selected {
            Some(identity) => match ui_remove.session.unregister_identity(&identity.id) {
                Ok(()) => {
                    ui_remove.set_status("ثبت هویت حذف شد؛ فایل کلید دست‌نخورده ماند");
                    crate::reload_identities(&ui_remove);
                }
                Err(err) => ui_remove.set_status(&format!("حذف انجام نشد: {err}")),
            },
            None => ui_remove.set_status("ابتدا یک هویت را انتخاب کنید"),
        }
    });
    page
}

fn trust_page(ui: &Ui) -> gtk::Box {
    let page = page_box();
    page.append(&heading("فهرست اعتماد محلی"));
    page.append(&hint(
        "اعتماد یعنی: اثر انگشت گواهی این شخص را از کانال مستقل گرفته و تطبیق داده‌ایم. اثر انگشت را از او بگیرید (بخش «اشتراک‌گذاری هویت») و فقط پس از تطبیق ثبت کنید. اعتبارسنجی مرجع صدور گواهی انجام نمی‌شود.",
    ));
    page.append(&scrolled(&ui.trust_list));

    let actions = row_box();
    let add = button("افزودن اعتماد", true);
    let revoke = button("لغو اعتماد انتخاب‌شده", false);
    actions.append(&add);
    actions.append(&revoke);
    page.append(&actions);

    ui.trust_list.set_selection_mode(gtk::SelectionMode::Single);
    let ui_select = ui.clone();
    ui.trust_list.connect_row_selected(move |_, row| {
        let index = row.map(|r| r.index());
        *ui_select.selected_trust.borrow_mut() = match index {
            Some(i) if i >= 0 => ui_select
                .trust_items
                .borrow()
                .get(i as usize)
                .map(|c| c.fingerprint_sha256_hex.clone()),
            _ => None,
        };
    });

    let ui_add = ui.clone();
    add.connect_clicked(move |_| dialogs::add_trust(&ui_add));
    let ui_revoke = ui.clone();
    revoke.connect_clicked(move |_| {
        let selected = ui_revoke.selected_trust.borrow().clone();
        match selected {
            Some(fp) => match ui_revoke.session.revoke_trusted_contact(&fp) {
                Ok(()) => {
                    ui_revoke.set_status("اعتماد لغو شد");
                    crate::reload_trust(&ui_revoke);
                }
                Err(err) => ui_revoke.set_status(&format!("لغو انجام نشد: {err}")),
            },
            None => ui_revoke.set_status("ابتدا یک مخاطب را انتخاب کنید"),
        }
    });
    page
}

fn verify_page(ui: &Ui) -> gtk::Box {
    let page = page_box();
    let verify = &ui.verify;
    page.append(&heading("بررسی امضا و بسته شواهد"));
    page.append(&hint(
        "یک PDF را انتخاب کنید تا امضاها، یکپارچگی، زنجیره گواهی و زمان‌مهر بررسی شوند. بسته شواهد فقط شامل داده‌های عمومی است.",
    ));

    let pick = button("انتخاب فایل PDF…", true);
    let roots_pick = button("فایل ریشه‌های گواهی (اختیاری)…", false);
    let run = button("بررسی", true);
    let evidence = button("ساخت بسته شواهد…", false);
    let row = row_box();
    for widget in [&pick, &run, &evidence] {
        row.append(widget);
    }
    row.append(&verify.use_trust);
    page.append(&row);
    page.append(&verify.file_label);
    let roots_row = row_box();
    roots_row.append(&roots_pick);
    roots_row.append(&verify.roots_label);
    page.append(&roots_row);

    let output = gtk::TextView::with_buffer(&verify.output);
    output.set_editable(false);
    output.set_cursor_visible(false);
    output.set_wrap_mode(gtk::WrapMode::WordChar);
    output.set_top_margin(8);
    output.set_left_margin(8);
    output.set_right_margin(8);
    page.append(&scrolled(&output));

    let ui_pick = ui.clone();
    pick.connect_clicked(move |_| {
        let ui_set = ui_pick.clone();
        widgets::choose_file(
            &ui_pick.window,
            "انتخاب فایل PDF",
            gtk::FileChooserAction::Open,
            "باز کردن",
            &["*.pdf", "*.PDF"],
            None,
            move |path| {
                ui_set.verify.file_label.set_text(&path.display().to_string());
                *ui_set.verify.pdf.borrow_mut() = Some(path);
            },
        );
    });
    let ui_roots = ui.clone();
    roots_pick.connect_clicked(move |_| {
        let ui_set = ui_roots.clone();
        widgets::choose_file(
            &ui_roots.window,
            "فایل PEM ریشه‌های گواهی",
            gtk::FileChooserAction::Open,
            "باز کردن",
            &["*.pem", "*.crt", "*.cer"],
            None,
            move |path| {
                ui_set.verify.roots_label.set_text(&format!("ریشه‌ها: {}", path.display()));
                *ui_set.verify.roots.borrow_mut() = Some(path);
            },
        );
    });
    let ui_run = ui.clone();
    run.connect_clicked(move |_| dialogs::run_verify(&ui_run));
    let ui_evidence = ui.clone();
    evidence.connect_clicked(move |_| dialogs::evidence(&ui_evidence));
    page
}
