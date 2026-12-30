#[cfg(target_os = "linux")]
mod native {
    use gtk::prelude::*;
    use gtk::{
        Application, ApplicationWindow, Box as GtkBox, Button, Entry, FileChooserAction,
        FileChooserNative, FileFilter, Label, Orientation, ResponseType, TextDirection,
    };
    use payvand_domain::DocumentKind;
    use payvand_localization::kind_label;

    const APP_ID: &str = "org.payvand.PayvandLinux";

    pub fn run() {
        let app = Application::builder().application_id(APP_ID).build();
        app.connect_activate(build_ui);
        let _ = app.run();
    }

    fn build_ui(app: &Application) {
        let window = ApplicationWindow::builder()
            .application(app)
            .title("Payvand — Native Linux G0")
            .default_width(460)
            .default_height(300)
            .build();

        let content = GtkBox::new(Orientation::Vertical, 14);
        content.set_margin_top(24);
        content.set_margin_bottom(24);
        content.set_margin_start(24);
        content.set_margin_end(24);
        content.set_direction(TextDirection::Rtl);

        let heading = Label::new(Some("پیوند — رابط بومی لینوکس"));
        heading.set_xalign(1.0);
        heading.set_wrap(true);

        let sample_kind = kind_label(&DocumentKind::Request);
        let hint = Label::new(Some(&format!(
            "نوع سند نمونه: {sample_kind} — GTK 4 / Rust"
        )));
        hint.set_xalign(1.0);
        hint.set_wrap(true);

        let entry = Entry::new();
        entry.set_direction(TextDirection::Rtl);
        entry.set_placeholder_text(Some("برای آزمایش نوشتار فارسی تایپ کنید…"));
        entry.set_activates_default(true);

        let result = Label::new(Some("آمادهٔ آزمایش"));
        result.set_xalign(1.0);
        result.set_wrap(true);

        let pick_pdf = Button::with_label("انتخاب PDF با لینوکس");
        pick_pdf.connect_clicked({
            let window = window.clone();
            let result = result.clone();
            move |_| {
                let dialog = FileChooserNative::builder()
                    .title("انتخاب سند PDF")
                    .action(FileChooserAction::Open)
                    .accept_label("انتخاب")
                    .cancel_label("لغو")
                    .transient_for(&window)
                    .build();
                let filter = FileFilter::new();
                filter.set_name(Some("اسناد PDF"));
                filter.add_mime_type("application/pdf");
                filter.add_pattern("*.pdf");
                dialog.add_filter(&filter);
                dialog.connect_response({
                    let result = result.clone();
                    move |dialog, response| {
                        if response == ResponseType::Accept {
                            if let Some(file) = dialog.file() {
                                result.set_text(&format!("سند انتخاب شد: {}", file.uri()));
                            }
                        }
                        dialog.destroy();
                    }
                });
                dialog.show();
            }
        });

        let button = Button::with_label("بررسی ورودی");
        button.connect_clicked({
            let entry = entry.clone();
            let result = result.clone();
            move |_| {
                let value = entry.text();
                if value.trim().is_empty() {
                    result.set_text("ابتدا یک متن آزمایشی وارد کنید.");
                } else {
                    result.set_text("ورودی دریافت شد؛ کنترل بومی GTK فعال است.");
                }
            }
        });

        content.append(&heading);
        content.append(&hint);
        content.append(&entry);
        content.append(&pick_pdf);
        content.append(&button);
        content.append(&result);
        window.set_child(Some(&content));
        window.present();
    }
}

#[cfg(target_os = "linux")]
fn main() {
    native::run();
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("payvand-linux is only available on Linux targets");
}
