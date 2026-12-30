#[cfg(target_os = "windows")]
mod native {
    use std::error::Error;
    use std::io;
    use std::mem::zeroed;
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BS_PUSHBUTTON, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DispatchMessageW,
        ES_AUTOHSCROLL, ES_RIGHT, GetMessageW, IDC_ARROW, LoadCursorW, MB_ICONINFORMATION, MB_OK,
        MSG, MessageBoxW, PostQuitMessage, RegisterClassW, SS_RIGHT, SW_SHOW, ShowWindow,
        TranslateMessage, UpdateWindow, WM_COMMAND, WM_DESTROY, WNDCLASSW, WS_BORDER, WS_CHILD,
        WS_EX_LAYOUTRTL, WS_EX_RTLREADING, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE,
    };

    const BUTTON_ID: usize = 1001;
    const PICK_PDF_BUTTON_ID: usize = 1002;

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open_pdf_dialog(hwnd: HWND) {
        let filter: Vec<u16> = "PDF files (*.pdf)\0*.pdf\0All files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = wide("انتخاب سند PDF");
        let mut selected = vec![0u16; 32_768];
        // SAFETY: OPENFILENAMEW is a plain C ABI structure; zero initializes optional fields.
        let mut dialog: OPENFILENAMEW = unsafe { zeroed() };
        dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        dialog.hwndOwner = hwnd;
        dialog.lpstrFilter = filter.as_ptr();
        dialog.lpstrFile = selected.as_mut_ptr();
        dialog.nMaxFile = selected.len() as u32;
        dialog.lpstrTitle = title.as_ptr();
        dialog.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST;

        // SAFETY: All buffers and the dialog structure remain alive and writable
        // for the duration of the system common-dialog call.
        let opened = unsafe { GetOpenFileNameW(&mut dialog) };
        if opened == 0 {
            return;
        }

        let end = selected
            .iter()
            .position(|value| *value == 0)
            .unwrap_or(selected.len());
        let path = String::from_utf16_lossy(&selected[..end]);
        let message = wide(&format!("فایل انتخاب‌شده:\n{path}"));
        let caption = wide("Payvand");
        // SAFETY: UTF-16 buffers are null-terminated and live through MessageBoxW.
        unsafe {
            MessageBoxW(
                hwnd,
                message.as_ptr(),
                caption.as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if message == WM_COMMAND && (wparam & 0xffff) == PICK_PDF_BUTTON_ID {
            open_pdf_dialog(hwnd);
            return 0;
        }

        if message == WM_COMMAND && (wparam & 0xffff) == BUTTON_ID {
            let text = wide("این پیام از یک کنترل بومی Win32 ارسال شده است.");
            let caption = wide("Payvand");
            // SAFETY: Both strings are null-terminated UTF-16 buffers that remain alive
            // for the duration of MessageBoxW, and hwnd is the live parent window.
            unsafe {
                MessageBoxW(
                    hwnd,
                    text.as_ptr(),
                    caption.as_ptr(),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            return 0;
        }

        if message == WM_DESTROY {
            // SAFETY: PostQuitMessage only posts WM_QUIT to this thread's message queue.
            unsafe { PostQuitMessage(0) };
            return 0;
        }

        // SAFETY: Unhandled messages are delegated unchanged to the OS default procedure.
        unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
    }

    pub fn run() -> Result<(), Box<dyn Error>> {
        // SAFETY: A null module name asks Windows for the current executable module.
        let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
        if instance.is_null() {
            return Err(io::Error::last_os_error().into());
        }

        let class_name = wide("PayvandNativeWindow");
        let window_title = wide("Payvand — Native Win32 G0");
        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
            hbrBackground: 6usize as _, // COLOR_WINDOW + 1 (system brush handle),
            lpszClassName: class_name.as_ptr(),
            ..unsafe { zeroed() }
        };

        // SAFETY: class_name and all class fields remain valid for this call.
        if unsafe { RegisterClassW(&class) } == 0 {
            return Err(io::Error::last_os_error().into());
        }

        // SAFETY: All strings are null-terminated UTF-16; optional handles/parameters are null.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYOUTRTL | WS_EX_RTLREADING,
                class_name.as_ptr(),
                window_title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                520,
                320,
                null_mut(),
                null_mut(),
                instance,
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return Err(io::Error::last_os_error().into());
        }

        let static_class = wide("STATIC");
        let edit_class = wide("EDIT");
        let button_class = wide("BUTTON");
        let heading = wide("پیوند — رابط بومی ویندوز");
        let placeholder = wide("برای آزمایش نوشتار فارسی تایپ کنید");
        let button_text = wide("آزمایش پنجرهٔ بومی");

        // SAFETY: Each child uses a live parent HWND and null-terminated UTF-16 strings.
        let label = unsafe {
            CreateWindowExW(
                WS_EX_RTLREADING,
                static_class.as_ptr(),
                heading.as_ptr(),
                WS_CHILD | WS_VISIBLE | SS_RIGHT,
                24,
                24,
                440,
                42,
                hwnd,
                null_mut(),
                instance,
                std::ptr::null(),
            )
        };
        let edit = unsafe {
            CreateWindowExW(
                WS_EX_RTLREADING,
                edit_class.as_ptr(),
                placeholder.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | ES_RIGHT | ES_AUTOHSCROLL,
                24,
                82,
                440,
                34,
                hwnd,
                null_mut(),
                instance,
                std::ptr::null(),
            )
        };
        let button = unsafe {
            CreateWindowExW(
                WS_EX_RTLREADING,
                button_class.as_ptr(),
                button_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
                24,
                140,
                220,
                38,
                hwnd,
                BUTTON_ID as _,
                instance,
                std::ptr::null(),
            )
        };

        let pick_button_text = wide("انتخاب PDF با Windows");
        let pick_button = unsafe {
            CreateWindowExW(
                WS_EX_RTLREADING,
                button_class.as_ptr(),
                pick_button_text.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
                24,
                194,
                220,
                38,
                hwnd,
                PICK_PDF_BUTTON_ID as _,
                instance,
                std::ptr::null(),
            )
        };

        if label.is_null() || edit.is_null() || button.is_null() || pick_button.is_null() {
            return Err(io::Error::last_os_error().into());
        }

        // SAFETY: hwnd is a valid window created above.
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
        }

        let mut message: MSG = unsafe { zeroed() };
        loop {
            // SAFETY: message points to writable storage; null HWND retrieves thread messages.
            let status = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
            if status == -1 {
                return Err(io::Error::last_os_error().into());
            }
            if status == 0 {
                break;
            }
            // SAFETY: message was populated by GetMessageW.
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }

        Ok(())
    }
}

#[cfg(target_os = "windows")]
fn main() {
    if let Err(error) = native::run() {
        eprintln!("Payvand Win32 startup failed: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("payvand-windows is only available on Windows targets");
}
