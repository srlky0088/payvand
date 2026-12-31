//! Small GTK helpers shared by pages and dialogs. Presentation only.

use gtk::prelude::*;
use std::path::PathBuf;

/// Uniform inner padding in pixels.
pub fn pad(widget: &impl IsA<gtk::Widget>, px: i32) {
    widget.set_margin_top(px);
    widget.set_margin_bottom(px);
    widget.set_margin_start(px);
    widget.set_margin_end(px);
}

/// Persian (RTL) label: fills the row and right-aligns its text, so the
/// line start is the right edge. Start/End alignment is not used because it
/// was not reliable for these labels under GTK 4.14.
pub fn rtl_label(label: &gtk::Label) {
    label.set_halign(gtk::Align::Fill);
    label.set_xalign(1.0);
    label.set_justify(gtk::Justification::Right);
}

/// Wrapping text label aligned to the start edge (the right edge in RTL).
pub fn text(content: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(content));
    rtl_label(&label);
    label.set_wrap(true);
    label.set_selectable(true);
    label
}

/// Dimmed explanatory paragraph. Not selectable, so it never shows a
/// text-selection highlight inside forms.
pub fn hint(content: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(content));
    rtl_label(&label);
    label.set_wrap(true);
    label.add_css_class("dim-label");
    label
}

pub fn heading(content: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(content));
    rtl_label(&label);
    label.add_css_class("title-2");
    label
}

pub fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_child(Some(child));
    scroller.set_vexpand(true);
    scroller.set_hexpand(true);
    scroller
}

pub fn page_box() -> gtk::Box {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 10);
    pad(&page, 18);
    page.set_direction(gtk::TextDirection::Rtl);
    page
}

pub fn row_box() -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.set_direction(gtk::TextDirection::Rtl);
    row
}

/// A styled button; `primary` marks the main action of a page or dialog.
pub fn button(label: &str, primary: bool) -> gtk::Button {
    let button = gtk::Button::with_label(label);
    if primary {
        button.add_css_class("suggested-action");
    }
    button
}

/// Two-line list row: bold title above a dimmed subtitle.
pub fn list_row(title: &str, subtitle: &str) -> gtk::ListBoxRow {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 2);
    column.set_direction(gtk::TextDirection::Rtl);
    pad(&column, 8);
    let title_label = gtk::Label::new(Some(title));
    title_label.set_halign(gtk::Align::Start);
    title_label.set_wrap(true);
    title_label.add_css_class("heading");
    let subtitle_label = gtk::Label::new(Some(subtitle));
    subtitle_label.set_halign(gtk::Align::Start);
    subtitle_label.set_wrap(true);
    subtitle_label.add_css_class("dim-label");
    column.append(&title_label);
    column.append(&subtitle_label);
    let row = gtk::ListBoxRow::new();
    row.set_child(Some(&column));
    row
}

pub fn new_list() -> gtk::ListBox {
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    list.add_css_class("boxed-list");
    list.set_direction(gtk::TextDirection::Rtl);
    list
}

pub fn clear_list(list: &gtk::ListBox) {
    while let Some(row) = list.row_at_index(0) {
        list.remove(&row);
    }
}

/// Modal dialog transient for `parent`, with a padded single-column body.
/// Form rows are addressed by a logical index: each row uses two grid rows
/// (caption, then field), so callers only pass distinct indices.
pub fn dialog(parent: &impl IsA<gtk::Window>, title: &str) -> (gtk::Window, gtk::Grid) {
    let window = gtk::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .default_width(540)
        .build();
    window.set_direction(gtk::TextDirection::Rtl);
    window.add_css_class("dialog-window");
    let grid = gtk::Grid::new();
    grid.set_row_spacing(10);
    grid.set_column_spacing(0);
    grid.add_css_class("dialog-body");
    pad(&grid, 22);
    window.set_child(Some(&grid));
    (window, grid)
}

/// Labelled form row: caption above the field, both full width.
pub fn field(grid: &gtk::Grid, row: i32, label: &str, widget: &impl IsA<gtk::Widget>) {
    let caption = gtk::Label::new(Some(label));
    caption.set_halign(gtk::Align::Fill);
    caption.set_xalign(1.0);
    caption.add_css_class("field-label");
    grid.attach(&caption, 0, row * 2, 1, 1);
    widget.set_hexpand(true);
    grid.attach(widget, 0, row * 2 + 1, 1, 1);
}

/// Full-width widget (one grid row per logical index).
pub fn wide(grid: &gtk::Grid, row: i32, widget: &impl IsA<gtk::Widget>) {
    widget.set_hexpand(true);
    grid.attach(widget, 0, row * 2, 1, 1);
}

pub fn entry(placeholder: &str) -> gtk::Entry {
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some(placeholder));
    entry
}

pub fn password_entry(placeholder: &str) -> gtk::PasswordEntry {
    let entry = gtk::PasswordEntry::new();
    entry.set_show_peek_icon(true);
    entry.set_placeholder_text(Some(placeholder));
    entry
}

/// Open a native file chooser (GtkFileChooserNative, which uses the desktop
/// portal when available). `on_pick` runs only on Accept with a local path.
pub fn choose_file(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    action: gtk::FileChooserAction,
    accept_label: &str,
    patterns: &[&str],
    suggested_name: Option<&str>,
    on_pick: impl Fn(PathBuf) + 'static,
) {
    let dialog = gtk::FileChooserNative::new(
        Some(title),
        Some(parent),
        action,
        Some(accept_label),
        Some("انصراف"),
    );
    dialog.set_modal(true);
    if !patterns.is_empty() {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(title));
        for pattern in patterns {
            filter.add_pattern(pattern);
        }
        dialog.add_filter(&filter);
    }
    if let Some(name) = suggested_name {
        dialog.set_current_name(name);
    }
    // Keep a handle so the dialog outlives the signal emission.
    let keep_alive = dialog.clone();
    dialog.connect_response(move |_, response| {
        if response != gtk::ResponseType::Accept {
            return;
        }
        if let Some(path) = keep_alive.file().and_then(|file| file.path()) {
            on_pick(path);
        }
    });
    dialog.show();
}

/// Copy text to the system clipboard (the share payload is meant to be sent).
pub fn copy_to_clipboard(text: &str) -> bool {
    match gtk::gdk::Display::default() {
        Some(display) => {
            display.clipboard().set_text(text);
            true
        }
        None => false,
    }
}
