#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod native {
    use std::mem::{size_of, zeroed};
    use std::ptr::null;
    use std::sync::atomic::{AtomicIsize, Ordering};

    use payvand_domain::DocumentKind;
    use payvand_localization::kind_label;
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
        ES_AUTOHSCROLL, ES_RIGHT, GetMessageW, IDC_ARROW, LoadCursorW, PostQuitMessage,
        RegisterClassW, SW_SHOW, SetWindowTextW, ShowWindow, TranslateMessage, UpdateWindow,
        WM_COMMAND, WM_DESTROY, WNDCLASSW, WS_CHILD, WS_EX_LAYOUTRTL, WS_EX_RTLREADING,
        WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    const WINDOW_CLASS: &[u16] = &[
        80, 97, 121, 118, 97, 110, 100, 78, 97, 116, 105, 118, 101, 0,
    ];
    const ID_CORE_CHECK: usize = 1001;
    const ID_OPEN_PDF: usize = 1002;
    const SS_RIGHT_STYLE: u32 = 2;
    static STATUS_HWND: AtomicIsize = AtomicIsize::new(0);

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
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

        // SAFETY: zeroed is a valid starting state for WNDCLASSW; all fields
        // used by RegisterClassW are assigned before the call.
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
                100,
                760,
                500,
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

        // SAFETY: window is a valid HWND returned by CreateWindowExW.
        unsafe {
            ShowWindow(window, SW_SHOW);
            UpdateWindow(window);
        }

        // SAFETY: the message loop owns a properly initialized MSG on this thread.
        let mut message: windows_sys::Win32::UI::WindowsAndMessaging::MSG = unsafe { zeroed() };
        loop {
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
        let label_text = wide("نمونه رابط بومی ویندوز");
        let label_class = wide("STATIC");
        // SAFETY: native child-control creation with live wide-string buffers.
        let _heading = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                label_class.as_ptr(),
                label_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | SS_RIGHT_STYLE,
                24,
                28,
                670,
                34,
                parent,
                0,
                instance,
                null(),
            )
        };

        let hint_text = wide("عنوان سند");
        // SAFETY: native child-control creation with live wide-string buffers.
        let _hint = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                label_class.as_ptr(),
                hint_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | SS_RIGHT_STYLE,
                24,
                90,
                670,
                25,
                parent,
                0,
                instance,
                null(),
            )
        };

        let edit_class = wide("EDIT");
        // SAFETY: standard Unicode EDIT control; it is owned by parent.
        let _edit = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                edit_class.as_ptr(),
                wide("").as_ptr(),
                WS_CHILD | WS_VISIBLE | (ES_RIGHT as u32) | (ES_AUTOHSCROLL as u32),
                24,
                120,
                670,
                34,
                parent,
                0,
                instance,
                null(),
            )
        };

        let button_class = wide("BUTTON");
        let core_text = wide("آزمایش هسته Rust");
        // SAFETY: standard Unicode BUTTON control with a stable numeric command id.
        let _core_button = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                button_class.as_ptr(),
                core_text.as_ptr(),
                WS_CHILD | WS_VISIBLE,
                24,
                184,
                200,
                42,
                parent,
                ID_CORE_CHECK as _,
                instance,
                null(),
            )
        };

        let picker_text = wide("باز کردن PDF");
        // SAFETY: standard Unicode BUTTON control with a stable numeric command id.
        let _picker_button = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                button_class.as_ptr(),
                picker_text.as_ptr(),
                WS_CHILD | WS_VISIBLE,
                240,
                184,
                200,
                42,
                parent,
                ID_OPEN_PDF as _,
                instance,
                null(),
            )
        };

        let status_class = wide("STATIC");
        let status_text = wide("برای شروع، یکی از عملیات‌ها را انتخاب کنید.");
        // SAFETY: standard Unicode STATIC control used for status text.
        let status = unsafe {
            CreateWindowExW(
                WS_EX_RTLREADING,
                status_class.as_ptr(),
                status_text.as_ptr(),
                WS_CHILD | WS_VISIBLE,
                24,
                260,
                670,
                56,
                parent,
                0,
                instance,
                null(),
            )
        };
        STATUS_HWND.store(status as isize, Ordering::Relaxed);
    }

    unsafe extern "system" fn window_proc(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_COMMAND => {
                let command_id = (wparam & 0xFFFF) as usize;
                let notification = ((wparam >> 16) & 0xFFFF) as u16;
                if notification == BN_CLICKED && command_id == ID_CORE_CHECK {
                    let text = wide(&format!(
                        "هسته Rust فعال است؛ نوع سند: {}",
                        kind_label(&DocumentKind::Agreement)
                    ));
                    let status = STATUS_HWND.load(Ordering::Relaxed) as HWND;
                    if status != 0 {
                        // SAFETY: status is a child HWND created by this process;
                        // SetWindowTextW copies the NUL-terminated UTF-16 text.
                        unsafe { SetWindowTextW(status, text.as_ptr()) };
                    }
                    0
                } else if notification == BN_CLICKED && command_id == ID_OPEN_PDF {
                    let status = STATUS_HWND.load(Ordering::Relaxed) as HWND;
                    if status != 0 {
                        // SAFETY: the picker owns a local, writable UTF-16 buffer
                        // for the full duration of the common-dialog call.
                        let mut file_buffer = [0u16; 32_768];
                        let filter = wide("فایل‌های PDF (*.pdf)");
                        let pattern = wide("*.pdf");
                        let mut filter_pair = Vec::new();
                        filter_pair.extend_from_slice(&filter[..filter.len() - 1]);
                        filter_pair.push(0);
                        filter_pair.extend_from_slice(&pattern[..pattern.len() - 1]);
                        filter_pair.push(0);
                        filter_pair.push(0);

                        // SAFETY: zeroed is a valid base for OPENFILENAMEW;
                        // every pointer field used by the API is initialized below.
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
                            let message = wide(&format!("فایل انتخاب‌شده: \u{2066}{path}\u{2069}"));
                            // SAFETY: message is a live NUL-terminated UTF-16 buffer.
                            unsafe { SetWindowTextW(status, message.as_ptr()) };
                        } else {
                            let cancelled = wide("انتخاب فایل لغو شد.");
                            // SAFETY: cancelled is a live NUL-terminated UTF-16 buffer.
                            unsafe { SetWindowTextW(status, cancelled.as_ptr()) };
                        }
                    }
                    0
                } else {
                    // SAFETY: this is an ordinary unhandled WM_COMMAND message.
                    unsafe { DefWindowProcW(window, message, wparam, _lparam) }
                }
            }
            WM_DESTROY => {
                // SAFETY: posts the standard quit message to this UI thread.
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => {
                // SAFETY: all other messages are handled by the system default procedure.
                unsafe { DefWindowProcW(window, message, wparam, _lparam) }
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
