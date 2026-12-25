# Payvand Architecture Decision Records

## ADR-0001 — Rust as the application language

**Status:** Accepted

All application/domain/security/PDF/storage/platform code is Rust. This is required for a small native application with predictable resource use and no heavy managed runtime.

## ADR-0002 — Slint instead of WebView-based UI

**Status:** Accepted, subject to Phase 0 target validation

Slint provides one compiled native UI codebase for desktop and mobile and avoids HTML/CSS/JavaScript/WebView runtimes. UI declarations use the `.slint` DSL; application logic remains Rust.

Trade-off: Slint renders custom controls rather than using the OS's native widget toolkit. This preserves the supplied visual reference consistently. OS-native services such as dialogs, safe areas, file import/export, and lifecycle integration should be implemented through platform adapters.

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


## ADR-0009 — Open-source license and private development repository

**Status:** Provisional; owner confirmation required before first public binary distribution

The user wants an open-source core while keeping the GitHub repository private during development. If the chosen Slint and PDF-signing dependencies are used under GPL-compatible licenses, the provisional application license is GPL-3.0-or-later. A private repository does not remove source obligations when distributing binaries. If proprietary distribution is later required, replace GPL dependencies or obtain a suitable alternative license before release.

## ADR-0010 — ZED Pay archive is a visual-only reference

**Status:** Accepted

Only the palette, typography, compact layout, component behavior, and responsive navigation patterns are reused. The payment/donation data model and web implementation are explicitly excluded. Payvand must ship its own logo and brand artwork.
