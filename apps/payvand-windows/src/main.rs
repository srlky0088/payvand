#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod native {
    use std::mem::{size_of, zeroed};
    use std::path::PathBuf;
    use std::ptr::null;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicIsize, Ordering};

    use payvand_domain::DocumentKind;
    use payvand_localization::kind_label;
    use payvand_runtime::PayvandRuntime;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BN_CLICKED, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DispatchMessageW,
        ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_RIGHT, ES_WANTRETURN, GetMessageW,
        GetWindowTextLengthW, GetWindowTextW, IDC_ARROW, LoadCursorW, PostQuitMessage,
        RegisterClassW, SetWindowTextW, ShowWindow, SW_SHOW, TranslateMessage, WM_COMMAND,
        WM_DESTROY, WNDCLASSW, WS_BORDER, WS_CHILD, WS_EX_LAYOUTRTL, WS_EX_RTLREADING,
        WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
    };

    const WINDOW_CLASS: &[u16] = &[80, 97, 121, 118, 97, 110, 100, 78, 97, 116, 105, 118, 101, 0];
    const ID_CORE_CHECK: usize = 1001;
    const ID_OPEN_PDF: usize = 1002;
    const ID_CREATE_DOCUMENT: usize = 1003;
    const ID_REFRESH_DOCUMENTS: usize = 1004;
    const SS_RIGHT_STYLE: u32 = 2;

    static STATUS_HWND: AtomicIsize = AtomicIsize::new(0);
    static TITLE_HWND: AtomicIsize = AtomicIsize::new(0);
    static SUBJECT_HWND: AtomicIsize = AtomicIsize::new(0);
    static BODY_HWND: AtomicIsize = AtomicIsize::new(0);
    static DOCUMENTS_HWND: AtomicIsize = AtomicIsize::new(0);
    static RUNTIME: OnceLock<PayvandRuntime> = OnceLock::new();

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn set_text(hwnd_value: &AtomicIsize, text: &str) {
        let hwnd = hwnd_value.load(Ordering::Relaxed) as HWND;
        if hwnd != 0 {
            let buffer = wide(text);
            // SAFETY: hwnd is a child control owned by this process, and the
            // UTF-16 buffer is NUL terminated and alive for the call.
            unsafe { SetWindowTextW(hwnd, buffer.as_ptr()) };
        }
    }

    fn edit_text(hwnd_value: &AtomicIsize) -> String {
        let hwnd = hwnd_value.load(Ordering::Relaxed) as HWND;
        if hwnd == 0 {
            return String::new();
        }

        // SAFETY: hwnd is an EDIT control created by this process.
        let length = unsafe { GetWindowTextLengthW(hwnd) };
        if length <= 0 {
            return String::new();
        }
        let mut buffer = vec![0_u16; length as usize + 1];
        // SAFETY: buffer is writable, sized for the text and terminating NUL.
        let copied = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
        String::from_utf16_lossy(&buffer[..copied.max(0) as usize])
    }

    fn data_directory() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Payvand")
    }

    fn refresh_documents() {
        let Some(runtime) = RUNTIME.get() else {
            set_text(&DOCUMENTS_HWND, "موتور محلی برنامه آماده نیست.");
            return;
        };
        match runtime.documents_summary() {
            Ok(summary) => set_text(&DOCUMENTS_HWND, &summary),
            Err(error) => set_text(&DOCUMENTS_HWND, &format!("خواندن اسناد ناموفق بود: {error}")),
        }
    }

    pub fn run() {
        // SAFETY: this is called before creating any HWND in the process.
        // Failure is non-fatal when a manifest or host already set DPI mode.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }

        // SAFETY: a null module name asks Windows for the current executable module.
        let instance = unsafe { GetModuleHandleW(null()) };
        if instance == 0 {
            return;
        }

        let mut class: WNDCLASSW = unsafe { zeroed() };
        class.style = CS_HREDRAW | CS_VREDRAW;
        class.lpfnWndProc = Some(window_proc);
        class.hInstance = instance;
        // SAFETY: IDC_ARROW is a predefined system cursor resource.
        class.hCursor = unsafe { LoadCursorW(0, IDC_ARROW) };
        class.hbrBackground = (COLOR_WINDOW + 1) as HBRUSH;
        class.lpszClassName = WINDOW_CLASS.as_ptr();

        // SAFETY: class points to a live, fully initialized WNDCLASSW.
        if unsafe { RegisterClassW(&class) } == 0 {
            return;
        }

        let title = wide("پیوند");
        // SAFETY: all pointers remain valid for the duration of CreateWindowExW.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                WINDOW_CLASS.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                100,
                80,
                900,
                760,
                0,
                0,
                instance,
                null(),
            )
        };
        if window == 0 {
            return;
        }

        create_children(window, instance);

        match PayvandRuntime::open(data_directory()) {
            Ok(runtime) => {
                let _ = RUNTIME.set(runtime);
                set_text(&STATUS_HWND, "فضای ذخیره‌سازی محلی آماده است.");
                refresh_documents();
            }
            Err(error) => set_text(&STATUS_HWND, &format!("راه‌اندازی ذخیره‌سازی ناموفق بود: {error}")),
        }

        // SAFETY: window is a valid HWND returned by CreateWindowExW.
        unsafe {
            ShowWindow(window, SW_SHOW);
        }

        let mut message: windows_sys::Win32::UI::WindowsAndMessaging::MSG = unsafe { zeroed() };
        loop {
            // SAFETY: the message loop owns a properly initialized MSG on this thread.
            let result = unsafe { GetMessageW(&mut message, 0, 0, 0) };
            if result <= 0 {
                break;
            }
            // SAFETY: message was populated by GetMessageW.
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    fn create_children(parent: HWND, instance: windows_sys::Win32::Foundation::HINSTANCE) {
        let label_class = wide("STATIC");
        let heading = wide("پیوند — ایجاد و مدیریت اسناد");
        // SAFETY: native child-control creation with live wide-string buffers.
        let _heading = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                label_class.as_ptr(),
                heading.as_ptr(),
                WS_CHILD | WS_VISIBLE | SS_RIGHT_STYLE,
                24, 20, 800, 36,
                parent, 0, instance, null(),
            )
        };

        let title_label = wide("عنوان سند");
        let _title_label = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                label_class.as_ptr(),
                title_label.as_ptr(),
                WS_CHILD | WS_VISIBLE | SS_RIGHT_STYLE,
                24, 68, 800, 24,
                parent, 0, instance, null(),
            )
        };

        let edit_class = wide("EDIT");
        let title_edit = wide("");
        let title = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                edit_class.as_ptr(),
                title_edit.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | (ES_RIGHT | ES_AUTOHSCROLL) as u32,
                24, 94, 800, 34,
                parent, 0, instance, null(),
            )
        };
        TITLE_HWND.store(title as isize, Ordering::Relaxed);

        let subject_label = wide("موضوع");
        let _subject_label = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                label_class.as_ptr(),
                subject_label.as_ptr(),
                WS_CHILD | WS_VISIBLE | SS_RIGHT_STYLE,
                24, 140, 800, 24,
                parent, 0, instance, null(),
            )
        };
        let empty = wide("");
        let subject = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                edit_class.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | (ES_RIGHT | ES_AUTOHSCROLL) as u32,
                24, 166, 800, 34,
                parent, 0, instance, null(),
            )
        };
        SUBJECT_HWND.store(subject as isize, Ordering::Relaxed);

        let body_label = wide("متن سند");
        let _body_label = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                label_class.as_ptr(),
                body_label.as_ptr(),
                WS_CHILD | WS_VISIBLE | SS_RIGHT_STYLE,
                24, 210, 800, 24,
                parent, 0, instance, null(),
            )
        };
        let body = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                edit_class.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | WS_VSCROLL
                    | (ES_RIGHT | ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
                24, 238, 800, 110,
                parent, 0, instance, null(),
            )
        };
        BODY_HWND.store(body as isize, Ordering::Relaxed);

        let button_class = wide("BUTTON");
        let create_text = wide("ذخیرهٔ سند");
        let create_button = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                button_class.as_ptr(),
                create_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                24, 368, 180, 42,
                parent, ID_CREATE_DOCUMENT as _, instance, null(),
            )
        };

        let refresh_text = wide("نوسازی فهرست");
        let _refresh_button = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                button_class.as_ptr(),
                refresh_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                218, 368, 180, 42,
                parent, ID_REFRESH_DOCUMENTS as _, instance, null(),
            )
        };

        let core_text = wide("آزمایش هسته Rust");
        let _core_button = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                button_class.as_ptr(),
                core_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                412, 368, 180, 42,
                parent, ID_CORE_CHECK as _, instance, null(),
            )
        };

        let picker_text = wide("باز کردن PDF");
        let _picker_button = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                button_class.as_ptr(),
                picker_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                606, 368, 180, 42,
                parent, ID_OPEN_PDF as _, instance, null(),
            )
        };

        let status_text = wide("برای شروع، یک سند بسازید.");
        let status = unsafe {
            CreateWindowExW(
                WS_EX_RTLREADING,
                label_class.as_ptr(),
                status_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | SS_RIGHT_STYLE,
                24, 426, 800, 36,
                parent, 0, instance, null(),
            )
        };
        STATUS_HWND.store(status as isize, Ordering::Relaxed);

        let list_text = wide("اسناد ذخیره‌شده");
        let list = unsafe {
            CreateWindowExW(
                WS_EX_RTLREADING,
                label_class.as_ptr(),
                list_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | SS_RIGHT_STYLE,
                24, 474, 800, 210,
                parent, 0, instance, null(),
            )
        };
        DOCUMENTS_HWND.store(list as isize, Ordering::Relaxed);

        let _ = (create_button, size_of::<OPENFILENAMEW>());
    }

    unsafe extern "system" fn window_proc(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_COMMAND => {
                let command_id = (wparam & 0xFFFF) as usize;
                let notification = ((wparam >> 16) & 0xFFFF) as u32;
                if notification == BN_CLICKED && command_id == ID_CORE_CHECK {
                    set_text(
                        &STATUS_HWND,
                        &format!("هسته Rust فعال است؛ نوع سند: {}", kind_label(&DocumentKind::Agreement)),
                    );
                    0
                } else if notification == BN_CLICKED && command_id == ID_CREATE_DOCUMENT {
                    let Some(runtime) = RUNTIME.get() else {
                        set_text(&STATUS_HWND, "فضای ذخیره‌سازی آماده نیست.");
                        return 0;
                    };
                    let title = edit_text(&TITLE_HWND);
                    let subject = edit_text(&SUBJECT_HWND);
                    let body = edit_text(&BODY_HWND);
                    match runtime.create_document(&title, &subject, &body, "agreement") {
                        Ok(document) => {
                            set_text(&STATUS_HWND, &format!("سند ذخیره شد؛ شناسه: {}", document.id));
                            set_text(&TITLE_HWND, "");
                            set_text(&SUBJECT_HWND, "");
                            set_text(&BODY_HWND, "");
                            refresh_documents();
                        }
                        Err(error) => set_text(&STATUS_HWND, &format!("ذخیرهٔ سند ناموفق بود: {error}")),
                    }
                    0
                } else if notification == BN_CLICKED && command_id == ID_REFRESH_DOCUMENTS {
                    refresh_documents();
                    0
                } else if notification == BN_CLICKED && command_id == ID_OPEN_PDF {
                    let status = STATUS_HWND.load(Ordering::Relaxed) as HWND;
                    if status != 0 {
                        let mut file_buffer = [0u16; 32_768];
                        let filter = wide("فایل‌های PDF (*.pdf)");
                        let pattern = wide("*.pdf");
                        let mut filter_pair = Vec::new();
                        filter_pair.extend_from_slice(&filter[..filter.len() - 1]);
                        filter_pair.push(0);
                        filter_pair.extend_from_slice(&pattern[..pattern.len() - 1]);
                        filter_pair.push(0);
                        filter_pair.push(0);

                        let mut dialog: OPENFILENAMEW = unsafe { zeroed() };
                        dialog.lStructSize = size_of::<OPENFILENAMEW>() as u32;
                        dialog.hwndOwner = window;
                        dialog.lpstrFilter = filter_pair.as_ptr();
                        dialog.lpstrFile = file_buffer.as_mut_ptr();
                        dialog.nMaxFile = file_buffer.len() as u32;
                        dialog.nFilterIndex = 1;
                        dialog.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST;

                        // SAFETY: all OPENFILENAMEW pointers reference live buffers
                        // until GetOpenFileNameW returns.
                        let selected = unsafe { GetOpenFileNameW(&mut dialog) } != 0;
                        if selected {
                            let end = file_buffer
                                .iter()
                                .position(|value| *value == 0)
                                .unwrap_or(file_buffer.len());
                            let path = String::from_utf16_lossy(&file_buffer[..end]);
                            set_text(&STATUS_HWND, &format!("فایل انتخاب‌شده: \u{2066}{path}\u{2069}"));
                        } else {
                            set_text(&STATUS_HWND, "انتخاب فایل لغو شد.");
                        }
                    }
                    0
                } else {
                    // SAFETY: this is an ordinary unhandled WM_COMMAND message.
                    unsafe { DefWindowProcW(window, message, wparam, lparam) }
                }
            }
            WM_DESTROY => {
                // SAFETY: posts the standard quit message to this UI thread.
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => {
                // SAFETY: all other messages are handled by the system default procedure.
                unsafe { DefWindowProcW(window, message, wparam, lparam) }
            }
        }
    }
}

#[cfg(windows)]
fn main() {
    native::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("payvand-windows can only be built for a Windows target");
}
