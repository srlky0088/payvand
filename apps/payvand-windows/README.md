# Payvand native Windows front end

The G0 shell uses Win32 window creation, Unicode STATIC/EDIT/BUTTON controls,
the normal Windows message loop, the system DPI-awareness API and the
Windows common file dialog. The core/domain/localization logic remains Rust.

Build with the MSVC Rust target:

    rustup target add x86_64-pc-windows-msvc
    cargo build --release -p payvand-windows --target x86_64-pc-windows-msvc

This is a feasibility shell, not the finished Payvand product UI.
