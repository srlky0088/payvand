# Payvand Architecture Decision Records

## ADR-0001 — Rust as the application language

**Status:** Accepted

All application/domain/security/PDF/storage/platform code is Rust. This is required for a small native application with predictable resource use and no heavy managed runtime.

## ADR-0002 — Native per-platform GUI (2026-12-29)

**Status:** Accepted

Active GUI targets are Windows x86_64, Linux x86_64 (Arch Linux first-class), and Android arm64-v8a. Use Rust + GTK 4 on Linux, Rust + Win32 native controls on Windows, and a thin Java Activity/View shell with a Rust JNI bridge on Android. Keep the existing application/domain/security/PDF engine in Rust.

Slint, egui, Iced, Makepad, WebView, Electron, Tauri, Qt, Flutter, WinUI 3, .NET and Jetpack Compose are not part of this architecture. macOS/iOS are deferred. See docs/adr/0002-native-platform-ui.md and docs/GUI_ARCHITECTURE.md for the binding technical decision.

The G0 shells prove native window creation, Persian input, file-picker invocation and Android JNI loading only. They are not the finished product UI; see docs/GUI_STATUS.md.

## ADR-0003 — The document is the primary domain object

**Status:** Accepted

Payvand is not limited to financial contracts. Agreement, commitment, request, consent, declaration, notice, and other documents are first-class. Financial fields are optional extensions only.

## ADR-0004 — File-based identity using PKCS#12

**Status:** Accepted for MVP

Users own password-protected `.p12`/`.pfx` key files. Use strong modern encryption parameters and reject silent legacy fallback. Hardware-backed keys may be added later behind the same signing interface.

## ADR-0005 — PAdES-compatible PDF signatures

**Status:** Accepted

Use a standard implementation behind `PdfSignatureEngine`. Do not implement CMS/ByteRange/PAdES manually. Validate independently and preserve prior signatures using incremental updates.

## ADR-0006 — Strict application-size and performance budget

**Status:** Accepted

Aim for less than 10 MiB native application payload, with per-target measurements. No large bundled runtime, no embedded browser, no daemon, no polling, no unneeded default dependencies. Do not sacrifice security or supported platforms to satisfy a misleading size metric.

## ADR-0007 — Arch Linux package is release-critical

**Status:** Accepted

Build `pkg.tar.zst` on an Arch environment and validate with `makepkg` plus clean-install smoke tests. An Ubuntu binary is not an Arch package.

## ADR-0008 — UI reference is visual only

**Status:** Accepted

Reuse the dark/emerald palette, Persian RTL typography, compact cards, right-side desktop navigation, bottom mobile navigation, forms, status pills, and dialog patterns from the user-provided ZED Pay reference. Do not copy its donation/payment domain or web implementation.


## ADR-0009 — GPL-3.0-only project license and public repository

**Status:** Project license accepted; repository visibility confirmed Public by the owner on 2026-12-29

The GitHub repository is intentionally Public. The project is licensed GPL-3.0-only as recorded in `docs/LICENSING.md` and the root `LICENSE`. Before distributing binaries, verify the complete direct/transitive dependency license report and include corresponding source and notices as required by the applicable licenses. If proprietary distribution is ever desired, record a new decision and replace or separately license GPL-incompatible components before distribution.

## ADR-0010 — ZED Pay archive is a visual-only reference

**Status:** Accepted

Only the palette, typography, compact layout, component behavior, and responsive navigation patterns are reused. The payment/donation data model and web implementation are explicitly excluded. Payvand must ship its own logo and brand artwork.
