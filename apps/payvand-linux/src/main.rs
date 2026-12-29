use gtk::prelude::*;
use gtk::{
    Application, ApplicationWindow, Box as GtkBox, Button, ComboBoxText, CssProvider, Entry,
    FileChooserAction, FileChooserNative, Label, ListBox, ListBoxRow, Orientation, ResponseType,
    ScrolledWindow, TextBuffer, TextDirection, TextView, WrapMode,
};
use payvand_runtime::PayvandRuntime;
use std::path::PathBuf;
use std::rc::Rc;

const APP_ID: &str = "io.github.srlky0088.Payvand";

fn main() {
    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_window);
    app.run();
}

fn default_data_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
        })
        .unwrap_or_else(std::env::temp_dir);
    base.join("payvand")
}

fn label(text: &str, css_class: Option<&str>) -> Label {
    let value = Label::new(Some(text));
    value.set_xalign(1.0);
    value.set_wrap(true);
    value.set_direction(TextDirection::Rtl);
    if let Some(css_class) = css_class {
        value.add_css_class(css_class);
    }
    value
}

// A GTK screen composition is necessarily a long-lived widget/event wiring scope.
// Keep the exception local to this composition function; helpers below own data operations.
#[allow(clippy::too_many_lines)]
fn build_window(app: &Application) {
    install_theme();

    let runtime = match PayvandRuntime::open(default_data_dir()) {
        Ok(runtime) => Rc::new(runtime),
        Err(error) => {
            eprintln!("Payvand local runtime could not start: {error}");
            return;
        }
    };

    let window = ApplicationWindow::builder()
        .application(app)
        .title("پیوند")
        .default_width(980)
        .default_height(720)
        .build();
    window.set_direction(TextDirection::Rtl);

    let page = GtkBox::new(Orientation::Vertical, 18);
    page.set_margin_top(28);
    page.set_margin_bottom(28);
    page.set_margin_start(28);
    page.set_margin_end(28);
    page.add_css_class("payvand-page");
    page.set_direction(TextDirection::Rtl);

    page.append(&label("پیوند", Some("payvand-title")));
    page.append(&label(
        "ایجاد و نگهداری اسناد الکترونیکی؛ محلی و آفلاین",
        Some("payvand-subtitle"),
    ));

    let form = GtkBox::new(Orientation::Vertical, 10);
    form.add_css_class("payvand-panel");
    form.set_direction(TextDirection::Rtl);

    form.append(&label("نوع سند", None));
    let kind = ComboBoxText::new();
    kind.set_direction(TextDirection::Rtl);
    kind.append(Some("agreement"), "توافق‌نامه / قرارداد");
    kind.append(Some("commitment"), "تعهدنامه");
    kind.append(Some("request"), "درخواست");
    kind.append(Some("consent"), "رضایت‌نامه");
    kind.append(Some("declaration"), "اظهارنامه");
    kind.append(Some("notice"), "اطلاعیه");
    kind.append(Some("minutes"), "صورت‌جلسه");
    kind.append(Some("other"), "سایر");
    kind.set_active_id(Some("agreement"));
    form.append(&kind);

    form.append(&label("عنوان سند", None));
    let title_entry = Entry::builder()
        .placeholder_text("عنوان سند را وارد کنید")
        .hexpand(true)
        .build();
    title_entry.set_direction(TextDirection::Rtl);
    gtk::prelude::EditableExt::set_alignment(&title_entry, 1.0);
    form.append(&title_entry);

    form.append(&label("موضوع", None));
    let subject_entry = Entry::builder()
        .placeholder_text("موضوع یا توضیح کوتاه")
        .hexpand(true)
        .build();
    subject_entry.set_direction(TextDirection::Rtl);
    gtk::prelude::EditableExt::set_alignment(&subject_entry, 1.0);
    form.append(&subject_entry);

    form.append(&label("متن سند", None));
    let body = TextView::new();
    body.set_direction(TextDirection::Rtl);
    body.set_wrap_mode(WrapMode::WordChar);
    body.set_left_margin(8);
    body.set_right_margin(8);
    body.set_top_margin(8);
    body.set_bottom_margin(8);
    body.set_size_request(-1, 120);
    let body_buffer: TextBuffer = body.buffer();
    let body_scroll = ScrolledWindow::builder()
        .min_content_height(120)
        .child(&body)
        .build();
    form.append(&body_scroll);

    let action_row = GtkBox::new(Orientation::Horizontal, 10);
    action_row.set_halign(gtk::Align::End);
    action_row.set_direction(TextDirection::Rtl);
    let save_button = Button::with_label("ذخیرهٔ سند");
    save_button.add_css_class("suggested-action");
    let refresh_button = Button::with_label("نوسازی فهرست");
    action_row.append(&save_button);
    action_row.append(&refresh_button);
    form.append(&action_row);
    page.append(&form);

    let status = label("اسناد فقط در فضای محلی کاربر ذخیره می‌شوند.", Some("payvand-status"));
    status.set_selectable(true);
    page.append(&status);

    page.append(&label("اسناد ذخیره‌شده", Some("payvand-section-title")));
    let document_list = ListBox::new();
    document_list.set_selection_mode(gtk::SelectionMode::None);
    document_list.set_direction(TextDirection::Rtl);
    let list_scroll = ScrolledWindow::builder()
        .min_content_height(180)
        .vexpand(true)
        .child(&document_list)
        .build();
    page.append(&list_scroll);

    let open_button = Button::with_label("انتخاب PDF برای بررسی");
    open_button.set_halign(gtk::Align::End);
    let status_for_picker = status.clone();
    let window_for_picker = window.clone();
    open_button.connect_clicked(move |_| {
        let chooser = FileChooserNative::new(
            Some("انتخاب سند PDF"),
            Some(&window_for_picker),
            FileChooserAction::Open,
            Some("باز کردن"),
            Some("انصراف"),
        );
        let status_after_dialog = status_for_picker.clone();
        chooser.connect_response(move |dialog, response| {
            if response == ResponseType::Accept {
                if let Some(file) = dialog.file() {
                    let display = file
                        .basename()
                        .map_or_else(|| "سند انتخاب شد".to_owned(), |name| name.to_string_lossy().to_string());
                    status_after_dialog.set_text(&format!(
                        "فایل انتخاب شد: {display} — مرحلهٔ import هنوز پیاده‌سازی نشده است."
                    ));
                }
            } else {
                status_after_dialog.set_text("انتخاب فایل لغو شد.");
            }
            dialog.destroy();
        });
        chooser.show();
    });
    page.append(&open_button);

    let runtime_for_save = Rc::clone(&runtime);
    let title_for_save = title_entry.clone();
    let subject_for_save = subject_entry.clone();
    let body_for_save = body_buffer.clone();
    let kind_for_save = kind.clone();
    let list_for_save = document_list.clone();
    let status_for_save = status.clone();
    save_button.connect_clicked(move |_| {
        let title = title_for_save.text();
        let subject = subject_for_save.text();
        let start = body_for_save.start_iter();
        let end = body_for_save.end_iter();
        let body_text = body_for_save.text(&start, &end, true);
        let kind_key = kind_for_save
            .active_id()
            .map_or_else(|| "other".to_owned(), |value| value.to_string());

        match runtime_for_save.create_document(
            title.as_str(),
            subject.as_str(),
            body_text.as_str(),
            &kind_key,
        ) {
            Ok(document) => {
                status_for_save.set_text(&format!("سند ذخیره شد؛ شناسه: {}", document.id));
                title_for_save.set_text("");
                subject_for_save.set_text("");
                body_for_save.set_text("");
                refresh_documents(&runtime_for_save, &list_for_save, &status_for_save);
            }
            Err(error) => status_for_save.set_text(&format!("ذخیرهٔ سند انجام نشد: {error}")),
        }
    });

    let runtime_for_refresh = Rc::clone(&runtime);
    let list_for_refresh = document_list.clone();
    let status_for_refresh = status.clone();
    refresh_button.connect_clicked(move |_| {
        refresh_documents(&runtime_for_refresh, &list_for_refresh, &status_for_refresh);
    });

    refresh_documents(&runtime, &document_list, &status);
    window.set_child(Some(&page));
    window.present();
}

fn refresh_documents(runtime: &PayvandRuntime, list: &ListBox, status: &Label) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }

    match runtime.list_documents() {
        Ok(documents) if documents.is_empty() => {
            let item = label("هنوز سندی ایجاد نشده است.", None);
            let row = ListBoxRow::new();
            row.set_child(Some(&item));
            list.append(&row);
        }
        Ok(documents) => {
            for document in documents.iter().rev() {
                let item = label(
                    &format!(
                        "{}\n{}  •  نسخه {}  •  {}",
                        document.title,
                        payvand_localization::kind_label(&document.kind),
                        document.revision,
                        payvand_localization::status_label(document.status)
                    ),
                    Some("payvand-document-row"),
                );
                item.set_margin_top(8);
                item.set_margin_bottom(8);
                item.set_margin_start(12);
                item.set_margin_end(12);
                let row = ListBoxRow::new();
                row.set_child(Some(&item));
                list.append(&row);
            }
        }
        Err(error) => status.set_text(&format!("خواندن فهرست اسناد ناموفق بود: {error}")),
    }
}

#[allow(deprecated)]
fn install_theme() {
    let Some(display) = gtk::gdk::Display::default() else {
        return;
    };

    let provider = CssProvider::new();
    provider.load_from_data(include_str!("../resources/payvand.css"));
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}
