use gtk::prelude::*;
use gtk::{
    Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, Entry,
    FileChooserAction, FileChooserNative, Label, Orientation, ResponseType, TextDirection,
};
use payvand_domain::DocumentKind;
use payvand_localization::kind_label;

const APP_ID: &str = "io.github.srlky0088.Payvand";

fn main() {
    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_window);
    app.run();
}

fn build_window(app: &Application) {
    install_theme();

    let window = ApplicationWindow::builder()
        .application(app)
        .title("پیوند")
        .default_width(820)
        .default_height(600)
        .build();
    window.set_direction(TextDirection::Rtl);

    let page = GtkBox::new(Orientation::Vertical, 18);
    page.set_margin_top(28);
    page.set_margin_bottom(28);
    page.set_margin_start(28);
    page.set_margin_end(28);
    page.add_css_class("payvand-page");
    page.set_direction(TextDirection::Rtl);

    let title = Label::new(Some("پیوند"));
    title.add_css_class("payvand-title");
    title.set_xalign(1.0);

    let subtitle = Label::new(Some(
        "ایجاد، امضا و بررسی اسناد الکترونیکی؛ به‌صورت محلی و آفلاین",
    ));
    subtitle.add_css_class("payvand-subtitle");
    subtitle.set_xalign(1.0);
    subtitle.set_wrap(true);

    let form_title = Label::new(Some("عنوان آزمایشی سند"));
    form_title.set_xalign(1.0);
    let entry = Entry::builder()
        .placeholder_text("عنوان سند را وارد کنید")
        .hexpand(true)
        .build();
    entry.set_direction(TextDirection::Rtl);
    gtk::prelude::EntryExt::set_alignment(&entry, 1.0);

    let status = Label::new(Some("نمونه اولیه رابط بومی لینوکس آماده است."));
    status.add_css_class("payvand-status");
    status.set_xalign(1.0);
    status.set_selectable(true);
    status.set_wrap(true);

    let actions = GtkBox::new(Orientation::Horizontal, 10);
    actions.set_halign(gtk::Align::End);
    actions.set_direction(TextDirection::Rtl);

    let core_button = Button::with_label("آزمایش هسته Rust");
    core_button.add_css_class("suggested-action");
    let status_for_core = status.clone();
    core_button.connect_clicked(move |_| {
        let label = kind_label(&DocumentKind::Agreement);
        status_for_core.set_text(&format!("هسته محلی فعال است؛ برچسب نوع سند: {label}"));
    });

    let open_button = Button::with_label("باز کردن PDF");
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
                    match file.path() {
                        Some(path) => {
                            status_after_dialog.set_text(&format!(
                                "فایل انتخاب‌شده: {}",
                                path.display()
                            ));
                        }
                        None => status_after_dialog
                            .set_text("ارائه‌دهنده فایل، مسیر محلی در اختیار برنامه نگذاشت."),
                    }
                }
            } else {
                status_after_dialog.set_text("انتخاب فایل لغو شد.");
            }
            dialog.destroy();
        });
        chooser.show();
    });

    actions.append(&core_button);
    actions.append(&open_button);

    page.append(&title);
    page.append(&subtitle);
    page.append(&form_title);
    page.append(&entry);
    page.append(&actions);
    page.append(&status);

    window.set_child(Some(&page));
    window.present();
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
