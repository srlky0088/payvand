# Payvand Architecture Decision Records

## ADR-0001 — Rust as the application language

**Status:** Accepted

All application/domain/security/PDF/storage/platform code is Rust. The Android presentation shell is deliberately thin Java and delegates product logic to the Rust engine through a narrow JNI boundary.

## ADR-0002 — Native platform-specific UI

**Status:** Accepted — see [docs/adr/0002-native-platform-ui.md](adr/0002-native-platform-ui.md)

- Linux x86_64: Rust + GTK 4 / gtk4-rs.
- Windows x86_64: Rust + Win32 native controls / windows-rs.
- Android arm64-v8a: Java Activity/Views + Rust JNI bridge.
- macOS and iOS are deferred.
- No Slint, WebView, Electron, Tauri, Qt, .NET, Flutter, Compose, Material Components, or other cross-platform UI runtime.

ADR-0002 supersedes the former Slint decision and five-platform GUI scope in ADR-0001. The Rust core decision remains accepted.

## ADR-0003 — The document is the primary domain object

**Status:** Accepted

Payvand is not limited to financial contracts. Agreement, commitment, request, consent, declaration, notice, minutes, and other documents are first-class. Financial fields are optional extensions only.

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

## ADR-0009 — Open-source license and repository visibility

**Status:** GPL-3.0-only project license accepted; repository visibility is currently reported by GitHub as public

The project license is GPL-3.0-only as recorded in docs/LICENSING.md. Repository visibility is an independent GitHub setting and must not be inferred from the license. Confirm visibility with the owner before adding non-public material.

## ADR-0010 — ZED Pay archive is a visual-only reference

**Status:** Accepted

Only the palette, typography, compact layout, component behavior, and responsive navigation patterns are reused. The payment/donation data model and web implementation are explicitly excluded. Payvand must ship its own logo and brand artwork.
