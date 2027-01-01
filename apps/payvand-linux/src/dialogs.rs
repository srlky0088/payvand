//! Modal dialogs. Each one collects input, calls `Session`, and reports the
//! core's answer. Nothing here decides signing or trust by itself.

use crate::widgets::{self, button, field, heading, hint, wide};
use crate::{unique_id, Ui};
use gtk::prelude::*;
use payvand_app_services::{file_sha256_hex, DocumentDto, IdentityDto};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// Signing order: the signer names and their bound identity fingerprints, in order.
fn signing_order(doc: &DocumentDto) -> (Vec<String>, Vec<Option<String>>) {
    let signers: Vec<_> = doc
        .participants
        .iter()
        .filter(|p| p.role_label == "امضاکننده")
        .collect();
    (
        signers.iter().map(|p| p.name.clone()).collect(),
        signers.iter().map(|p| p.identity_fingerprint.clone()).collect(),
    )
}

/// Sign a document as the selected identity. Each signer takes the previous
/// signed PDF as input, so the order matters.
pub fn sign(ui: &Ui, doc: &DocumentDto) {
    let identities = match ui.session.list_identities() {
        Ok(items) => items,
        Err(err) => {
            ui.set_status(&format!("خطا در خواندن هویت‌ها: {err}"));
            return;
        }
    };
    if identities.is_empty() {
        ui.set_status("برای امضا ابتدا یک هویت بسازید یا وارد کنید (صفحهٔ «هویت‌های امضا»)");
        ui.show("identities");
        return;
    }
    let (order, order_fingerprints) = signing_order(doc);
    let (window, grid) = widgets::dialog(&ui.window, "امضای سند");

    let intro = heading(&format!("امضای «{}»", doc.title));
    wide(&grid, 0, &intro);
    let plan_text = if order.is_empty() {
        "این سند امضاکننده ندارد. ابتدا در «سند جدید» طرف با نقش «امضاکننده» اضافه کنید.".to_owned()
    } else {
        format!(
            "ترتیب امضا: {}\nهر نفر با هویت خودش امضا می‌کند؛ ورودی هر امضا، PDF امضای قبلی است.",
            order.join(" ← ")
        )
    };
    wide(&grid, 1, &hint(&plan_text));

    // Input PDF: the latest signed output if any, otherwise the user picks one.
    let input = Rc::new(RefCell::new(ui.last_output.borrow().get(&doc.id).cloned()));
    let input_label = widgets::hint(&match input.borrow().as_ref() {
        Some(path) => format!("ورودی (آخرین امضا): {}", path.display()),
        None => "ورودی: هنوز PDF ساخته نشده. ابتدا از صفحهٔ سند «خروجی PDF» را بزنید، سپس فایل را انتخاب کنید.".to_owned(),
    });
    let input_pick = button("انتخاب PDF ورودی…", false);
    wide(&grid, 2, &input_label);
    wide(&grid, 3, &input_pick);

    let hash_label = hint("اثر انگشت SHA-256 فایل ورودی: —");
    wide(&grid, 4, &hash_label);

    // Identity selector and warning about signing order.
    let identity_combo = gtk::ComboBoxText::new();
    for identity in &identities {
        identity_combo.append(Some(&identity.id), &identity.subject_name);
    }
    identity_combo.set_active(Some(0));
    field(&grid, 5, "هویت امضا", &identity_combo);
    let order_warning = hint("");
    order_warning.set_visible(false);
    wide(&grid, 6, &order_warning);

    let password = widgets::password_entry("رمز کلید (فقط برای همین امضا)");
    field(&grid, 7, "رمز هویت", &password);

    let reason = widgets::entry("مثلاً: تأیید مفاد قرارداد");
    reason.set_text(&doc.title);
    field(&grid, 8, "دلیل امضا", &reason);
    let timestamp = widgets::entry("اختیاری: نشانی سرویس زمان‌مهر (RFC 3161)");
    field(&grid, 9, "زمان‌مهر", &timestamp);
    let visible = gtk::CheckButton::with_label("نمایش امضا در صفحه (قابل مشاهده)");
    wide(&grid, 10, &visible);

    let confirm = gtk::CheckButton::with_label(
        "محتوای PDF ورودی را بررسی کرده‌ام و امضا می‌کنم",
    );
    wide(&grid, 11, &confirm);

    let actions = widgets::row_box();
    let sign_btn = button("امضا و ذخیره", true);
    let cancel = button("انصراف", false);
    actions.append(&sign_btn);
    actions.append(&cancel);
    wide(&grid, 12, &actions);

    // Update the hash and the order warning whenever the inputs change.
    let refresh_hash = {
        let input = input.clone();
        let hash_label = hash_label.clone();
        let identity_combo = identity_combo.clone();
        let order_warning = order_warning.clone();
        let identities = identities.clone();
        let order_fingerprints = order_fingerprints.clone();
        move || {
            match input.borrow().as_ref() {
                Some(path) => match file_sha256_hex(path) {
                    Ok(hex) => hash_label.set_text(&format!("اثر انگشت SHA-256 فایل ورودی: {hex}")),
                    Err(err) => hash_label.set_text(&format!("خواندن فایل ورودی انجام نشد: {err}")),
                },
                None => hash_label.set_text("اثر انگشت SHA-256 فایل ورودی: —"),
            }
            let chosen = identity_combo
                .active_id()
                .and_then(|id| identities.iter().find(|i| i.id == id.as_str()));
            let warning = match chosen {
                Some(identity)
                    if !order_fingerprints.is_empty()
                        && !order_fingerprints.iter().any(|fp| {
                            fp.as_deref()
                                .is_some_and(|fp| fp.eq_ignore_ascii_case(&identity.fingerprint_sha256_hex))
                        }) =>
                {
                    format!(
                        "هشدار: این هویت («{}») به هیچ امضاکنندهٔ این سند متصل نیست؛ امضای آن در وضعیت سند شمرده نمی‌شود.",
                        identity.subject_name
                    )
                }
                _ => String::new(),
            };
            order_warning.set_visible(!warning.is_empty());
            order_warning.set_text(&warning);
        }
    };
    refresh_hash();
    {
        let refresh = refresh_hash.clone();
        identity_combo.connect_changed(move |_| refresh());
    }

    {
        let input = input.clone();
        let input_label = input_label.clone();
        let refresh = refresh_hash.clone();
        let parent = window.clone();
        input_pick.connect_clicked(move |_| {
            let input = input.clone();
            let input_label = input_label.clone();
            let refresh = refresh.clone();
            widgets::choose_file(
                &parent,
                "PDF ورودی امضا",
                gtk::FileChooserAction::Open,
                "انتخاب",
                &["*.pdf", "*.PDF"],
                None,
                move |path| {
                    input_label.set_text(&format!("ورودی: {}", path.display()));
                    *input.borrow_mut() = Some(path);
                    refresh();
                },
            );
        });
    }

    {
        let window = window.clone();
        cancel.connect_clicked(move |_| window.close());
    }

    let ui_sign = ui.clone();
    let doc_id = doc.id.clone();
    let identities_sign = identities.clone();
    let win = window.clone();
    sign_btn.connect_clicked(move |_| {
        let Some(input_path) = input.borrow().clone() else {
            ui_sign.set_status("ابتدا PDF ورودی را انتخاب کنید");
            return;
        };
        let Some(identity) = identity_combo
            .active_id()
            .and_then(|id| identities_sign.iter().find(|i| i.id == id.as_str()).cloned())
        else {
            ui_sign.set_status("هویت امضا انتخاب نشده است");
            return;
        };
        let pass = password.text().to_string();
        if pass.is_empty() {
            ui_sign.set_status("رمز هویت را وارد کنید");
            return;
        }
        if !confirm.is_active() {
            ui_sign.set_status("برای امضا، تأیید بررسی محتوا را تیک بزنید");
            return;
        }
        let expected = match file_sha256_hex(&input_path) {
            Ok(hex) => hex,
            Err(err) => {
                ui_sign.set_status(&format!("{err}"));
                return;
            }
        };
        let output = PathBuf::from(input_path.with_file_name(format!(
            "{}-signed-{}.pdf",
            input_path.file_stem().and_then(|s| s.to_str()).unwrap_or("document"),
            &expected[..8]
        )));
        let reason_text = reason.text().to_string();
        let ts = timestamp.text().to_string();
        let ts_opt = if ts.trim().is_empty() { None } else { Some(ts) };
        let result = ui_sign.session.sign_pdf(
            &input_path,
            &output,
            &identity.id,
            &PathBuf::from(&identity.p12_path),
            &pass,
            &expected,
            Some(reason_text.as_str()).filter(|s| !s.is_empty()),
            Some(identity.subject_name.as_str()),
            None,
            visible.is_active(),
            ts_opt.as_deref(),
            Some(doc_id.as_str()),
        );
        match result {
            Ok(res) => {
                ui_sign.last_output.borrow_mut().insert(doc_id.clone(), output.clone());
                let status = res
                    .document_status_label
                    .clone()
                    .unwrap_or_else(|| "—".to_owned());
                ui_sign.set_status(&format!(
                    "امضا ثبت شد: {} · وضعیت سند: {} · امضاهای قبلی: {} · SHA-256 خروجی: {}",
                    res.overall_label, status, res.existing_signers, res.output_sha256_hex
                ));
                crate::pages::refresh_detail(&ui_sign);
                crate::reload_documents(&ui_sign);
                win.close();
            }
            Err(err) => ui_sign.set_status(&format!("امضا انجام نشد: {err}")),
        }
    });

    window.present();
}

/// Create a new self-signed identity (encrypted keystore in the library).
pub fn new_identity(ui: &Ui) {
    let (window, grid) = widgets::dialog(&ui.window, "ساخت هویت امضا");
    wide(
        &grid,
        0,
        &hint("یک کلید امضای جدید با رمز شما ساخته می‌شود. رمز را فراموش نکنید؛ بازیابی نمی‌شود."),
    );
    let name = widgets::entry("نام شما، همان‌طور که در سند آمده است");
    field(&grid, 1, "نام", &name);
    let pass = widgets::password_entry("رمز کلید");
    field(&grid, 2, "رمز", &pass);
    let pass2 = widgets::password_entry("تکرار رمز");
    field(&grid, 3, "تکرار رمز", &pass2);
    let actions = widgets::row_box();
    let create = button("ساخت", true);
    let cancel = button("انصراف", false);
    actions.append(&create);
    actions.append(&cancel);
    wide(&grid, 4, &actions);
    {
        let w = window.clone();
        cancel.connect_clicked(move |_| w.close());
    }
    let ui_c = ui.clone();
    let w = window.clone();
    create.connect_clicked(move |_| {
        let n = name.text().trim().to_string();
        let p = pass.text().to_string();
        if n.is_empty() {
            ui_c.set_status("نام را وارد کنید");
            return;
        }
        if p.is_empty() {
            ui_c.set_status("رمز نمی‌تواند خالی باشد");
            return;
        }
        if p != pass2.text().as_str() {
            ui_c.set_status("رمز و تکرار آن یکی نیستند");
            return;
        }
        let id = unique_id("id");
        match ui_c.session.create_identity(&id, &n, &p) {
            Ok(identity) => {
                ui_c.set_status(&format!("هویت «{}» ساخته شد", identity.subject_name));
                crate::reload_identities(&ui_c);
                w.close();
            }
            Err(err) => ui_c.set_status(&format!("ساخت هویت انجام نشد: {err}")),
        }
    });
    window.present();
}

/// Import an existing PKCS#12 identity. Legacy or unknown ciphers need an
/// explicit consent checkbox; the core decides whether the import is allowed.
pub fn import_identity(ui: &Ui) {
    let ui_pick = ui.clone();
    widgets::choose_file(
        &ui.window,
        "فایل PKCS#12 (.p12 / .pfx)",
        gtk::FileChooserAction::Open,
        "انتخاب",
        &["*.p12", "*.pfx", "*.P12", "*.PFX"],
        None,
        move |path| {
            let (window, grid) = widgets::dialog(&ui_pick.window, "وارد کردن هویت");
            wide(&grid, 0, &hint(&format!("فایل: {}", path.display())));
            let pass = widgets::password_entry("رمز فایل");
            field(&grid, 1, "رمز", &pass);
            let consent = gtk::CheckButton::with_label(
                "اگر فایل قدیمی یا رمزنگاری ناشناخته است: تأیید می‌کنم که این کلید متعلق به من است",
            );
            wide(&grid, 2, &consent);
            let actions = widgets::row_box();
            let import = button("وارد کردن", true);
            let cancel = button("انصراف", false);
            actions.append(&import);
            actions.append(&cancel);
            wide(&grid, 3, &actions);
            {
                let w = window.clone();
                cancel.connect_clicked(move |_| w.close());
            }
            let ui_i = ui_pick.clone();
            let w = window.clone();
            import.connect_clicked(move |_| {
                let p = pass.text().to_string();
                if p.is_empty() {
                    ui_i.set_status("رمز فایل را وارد کنید");
                    return;
                }
                let id = unique_id("id");
                match ui_i.session.import_identity(&id, &path, &p, consent.is_active()) {
                    Ok(identity) => {
                        ui_i.set_status(&format!("هویت «{}» وارد شد", identity.subject_name));
                        crate::reload_identities(&ui_i);
                        w.close();
                    }
                    Err(err) => ui_i.set_status(&format!("واردسازی انجام نشد: {err}")),
                }
            });
            window.present();
        },
    );
}

/// Show the public share payload for an identity (never the private key).
/// The other party adds the fingerprint to their trust list after checking
/// it over an independent channel.
pub fn share_identity(ui: &Ui, identity: &IdentityDto) {
    let (window, grid) = widgets::dialog(&ui.window, "اشتراک‌گذاری هویت");
    wide(
        &grid,
        0,
        &hint("این متن فقط اطلاعات عمومی دارد. اثر انگشت را از کانال دیگری (تلفن/حضوری) هم تأیید کنید."),
    );
    wide(&grid, 1, &heading(&identity.subject_name));
    wide(&grid, 2, &widgets::text(&format!("اثر انگشت: {}", identity.fingerprint_sha256_hex)));
    let pass = widgets::password_entry("رمز کلید برای تولید متن اشتراک");
    wide(&grid, 3, &pass);
    let actions = widgets::row_box();
    let make = button("تولید متن اشتراک", true);
    let cancel = button("بستن", false);
    actions.append(&make);
    actions.append(&cancel);
    wide(&grid, 4, &actions);
    let output = gtk::TextView::new();
    output.set_editable(false);
    output.set_wrap_mode(gtk::WrapMode::WordChar);
    let scroller = widgets::scrolled(&output);
    scroller.set_size_request(-1, 160);
    wide(&grid, 5, &scroller);
    let copy = button("کپی در کلیپ‌بورد", false);
    wide(&grid, 6, &copy);
    {
        let w = window.clone();
        cancel.connect_clicked(move |_| w.close());
    }
    let ui_m = ui.clone();
    let id_entry = identity.clone();
    let out = output.clone();
    make.connect_clicked(move |_| {
        match ui_m
            .session
            .identity_share(&id_entry.id, &PathBuf::from(&id_entry.p12_path), &pass.text())
        {
            Ok(share) => out.buffer().set_text(&share.share_payload),
            Err(err) => ui_m.set_status(&format!("تولید متن اشتراک انجام نشد: {err}")),
        }
    });
    let ui_copy = ui.clone();
    copy.connect_clicked(move |_| {
        let buffer = output.buffer();
        let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
        if widgets::copy_to_clipboard(&text) {
            ui_copy.set_status("متن اشتراک در کلیپ‌بورد است");
        }
    });
    window.present();
}

/// Trust a contact by fingerprint. Only use a fingerprint you verified
/// through an independent channel.
pub fn add_trust(ui: &Ui) {
    let (window, grid) = widgets::dialog(&ui.window, "افزودن اعتماد");
    wide(
        &grid,
        0,
        &hint("اثر انگشت گواهی را از شخص مقابل، از کانال مستقل (حضوری/تلفنی) گرفته باشید. اعتماد بدون تطبیق اثر انگشت خطرناک است."),
    );
    let fp = widgets::entry("۶۴ نویسهٔ هگزادسیمال SHA-256");
    field(&grid, 1, "اثر انگشت", &fp);
    let name = widgets::entry("نام شخص");
    field(&grid, 2, "نام", &name);
    let note = widgets::entry("یادداشت (اختیاری)");
    field(&grid, 3, "یادداشت", &note);
    let actions = widgets::row_box();
    let add = button("ثبت اعتماد", true);
    let cancel = button("انصراف", false);
    actions.append(&add);
    actions.append(&cancel);
    wide(&grid, 4, &actions);
    {
        let w = window.clone();
        cancel.connect_clicked(move |_| w.close());
    }
    let ui_a = ui.clone();
    let w = window.clone();
    add.connect_clicked(move |_| {
        match ui_a.session.add_trusted_contact(
            fp.text().trim(),
            name.text().trim(),
            note.text().trim(),
        ) {
            Ok(contact) => {
                ui_a.set_status(&format!("«{}» به فهرست اعتماد افزوده شد", contact.subject_name));
                crate::reload_trust(&ui_a);
                w.close();
            }
            Err(err) => ui_a.set_status(&format!("ثبت اعتماد انجام نشد: {err}")),
        }
    });
    window.present();
}

/// Verify the selected PDF and show every signer with its trust and integrity.
pub fn run_verify(ui: &Ui) {
    let Some(path) = ui.verify.pdf.borrow().clone() else {
        ui.set_status("ابتدا یک فایل PDF انتخاب کنید");
        return;
    };
    let roots = ui.verify.roots.borrow().clone();
    let use_trust = ui.verify.use_trust.is_active();
    match ui.session.verify_pdf_with_roots(&path, use_trust, roots.as_deref()) {
        Ok(report) => {
            let mut text = format!(
                "وضعیت کلی: {}\nSHA-256 فایل: {}\nتعداد امضا: {}\n",
                report.overall_label,
                report.document_sha256_hex,
                report.signers.len()
            );
            if report.signers.is_empty() {
                text.push_str("\nاین فایل هیچ امضایی ندارد.\n");
            }
            for signer in &report.signers {
                text.push_str(&format!(
                    "\n#{} {}\n  اثر انگشت: {}\n  اعتماد: {}\n  یکپارچگی: {}\n  CMS: {}\n",
                    signer.signer_index + 1,
                    signer.subject_name,
                    signer.fingerprint_sha256_hex,
                    signer.trust_label,
                    signer.integrity_label,
                    signer.cms_label
                ));
            }
            text.push_str(
                "\nنکته: «خوداظهاری» یعنی نام امضاکننده توسط خود او ادعا شده است؛ تا وقتی اثر انگشت او را از کانال مستقل تطبیق نداده‌اید، هویتش تأیید نشده است.",
            );
            ui.verify.output.set_text(&text);
            ui.set_status("بررسی انجام شد");
        }
        Err(err) => ui.set_status(&format!("بررسی انجام نشد: {err}")),
    }
}

/// Export the public evidence bundle (ZIP, no private keys) for a PDF.
pub fn evidence(ui: &Ui) {
    let Some(pdf) = ui.verify.pdf.borrow().clone() else {
        ui.set_status("ابتدا یک فایل PDF انتخاب کنید");
        return;
    };
    let suggested = format!(
        "{}-evidence.zip",
        pdf.file_stem().and_then(|s| s.to_str()).unwrap_or("document")
    );
    let ui_s = ui.clone();
    widgets::choose_file(
        &ui.window,
        "ذخیرهٔ بسته شواهد",
        gtk::FileChooserAction::Save,
        "ذخیره",
        &["*.zip"],
        Some(&suggested),
        move |out| match ui_s.session.export_evidence(&pdf, &out, None) {
            Ok(res) => ui_s.set_status(&format!("بسته شواهد ساخته شد: {} ({} بایت)", res.out_path, res.bytes)),
            Err(err) => ui_s.set_status(&format!("ساخت بسته شواهد انجام نشد: {err}")),
        },
    );
}
