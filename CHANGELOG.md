# Changelog

All notable changes to Payvand are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project aims to follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Accepted ADR-0002 for separate native Windows/Win32, Linux/GTK 4 and
  Android Java Views + Rust/JNI front ends. The former Slint GUI decision
  and macOS/iOS scope are superseded; the Rust core remains unchanged.
- Restored the native GUI architecture, implementation gates, Persian-first
  UI design system and three-platform build/release guides. These are plans,
  not claims that GUI applications or release artifacts already exist.
- Added an initial read-only-permission Rust core baseline workflow on the
  native GUI working branch; its result must be observed before treating
  the baseline as passing.

### Removed

- Repository scope reduced to the Rust core engine and its CLI
  (`apps/payvand-cli`) by maintainer decision on 2026-12-28. The
  Slint GUI application (`apps/payvand-app`), Android/iOS
  packaging, Arch packaging, all GitHub Actions workflows, and
  the UI/release documentation have been removed from this
  repository. The published v1.0.0–v1.0.3 GitHub releases and
  tags were deleted as part of the same cleanup. The core
  crates, their tests, and the specification/security documents
  are unchanged; see `docs/ARCHITECTURE.md` for the full
  architecture of what remains.

## [1.0.3] — 2026-12-28

### Changed

- Complete responsive UI overhaul following the ZED Pay reference
  (docs/UI_UX.md). One layout tree now adapts by window width on
  every platform (Android/Linux/Windows/macOS share it): below
  720px the app uses the mobile chrome — compact top bar with
  Android status-bar safe-area padding, floating bottom
  navigation clear of the gesture area, and the "بیشتر" bottom
  sheet; at 720px and above it shows the right-hand RTL
  navigation rail. Page content is capped at a readable measure
  and centered, and cards/rows/buttons keep their natural height
  instead of stretching to fill the window — fixes the clipped
  header, the huge empty gap, and the tall empty metric cards
  reported on Android/Linux/Windows. The overview gains a hero
  with trust badges, a 4-up metric grid on desktop (2×2 on
  phones), verification status, and quick-action cards; touch
  targets are now at least 44px.

## [1.0.2] — 2026-12-28

### Fixed

- GUI text rendering no longer depends on system fonts: the
  Vazirmatn family (Regular/Medium/Bold, SIL OFL 1.1 — the same
  assets the PDF generator embeds) is now bundled into the app and
  registered with the renderer at startup. Fixes missing-glyph
  boxes for Persian on minimal installs and on Android.
- Android: the APK previously crashed immediately at launch
  (`UnsatisfiedLinkError` — the native library `DT_NEEDED`ed
  `libc++_shared.so`, which was not bundled; found via an
  emulator launch smoke test with logcat evidence). Root cause,
  found by bisecting the emulator failure chain: NDK r27's
  `libc++_shared.so` no longer exports `__hash_memory` (still
  referenced via Skia), so the library is now linked statically
  (`-static-libstdc++` via `CARGO_ENCODED_RUSTFLAGS`, which
  ndk-build preserves) plus a small local shim provides the
  symbol; the release build fails if either regresses. The
  adaptive-icon foreground also initially pointed at
  `@mipmap/ic_launcher` itself, causing a recursive-drawable
  crash — now `@mipmap/ic_launcher_foreground`. The data directory also now resolves to the
  app-private internal storage (`AndroidApp::internal_data_path`)
  instead of the unwritable relative `./.payvand`, and is created
  on first run (SQLite store + identity registry persist
  correctly). The APK now carries a launcher icon
  (`@mipmap/ic_launcher`, adaptive icon included) and the Persian
  app label "پیوند".
- Layout: the page scroll area now always fills the window
  height (`vertical-stretch`), overview metric labels wrap instead
  of clipping on narrow windows, long document titles wrap instead
  of overflowing into the row action, and the document-kind
  segmented control wraps and shrinks its font on narrow screens
  instead of clipping labels.

### Added

- Prebuilt Arch Linux package (`payvand-linux-arch-x86_64.pkg.tar.zst`
  + `.SRCINFO` + checksum) in the release assets — installable
  directly with `pacman -U`, registering the app in desktop menus
  with its icon (previously users had to run makepkg themselves).
- CI: an Android emulator smoke job installs the APK, launches it,
  asserts the process stays alive, and archives a screenshot +
  logcat as evidence, so a non-starting Android build fails CI
  instead of shipping unnoticed.

## [1.0.1] — 2026-12-28

### Added

- Android arm64 APK (`payvand-android-arm64.apk`) in the release
  assets, built with cargo-apk (NativeActivity manifest generated
  from `apps/payvand-app/Cargo.toml` metadata, `android_main` entry
  point verified in the packaged library). Minimum Android 8.0
  (API 26). The APK is signed with a throwaway key generated during
  the release build, so it can be sideloaded for testing with
  `adb install`; it is **not** Play-Store signed, and because the
  key is regenerated per release, uninstall the previous build
  before installing a new one. An AAB for Google Play needs the
  Gradle/cargo-ndk route with a real upload key — see
  `docs/BUILD_AND_RELEASE.md` §10.

## [1.0.0] — 2026-12-28

First stable release. All planned phases (0–7) are complete: core
domain/application layers, PKCS#12 identities, PAdES signing and
verification, evidence bundles, Persian PDF layout, the native RTL
Slint GUI, packaging and release automation.

### Added

- **Documents (domain + CLI + GUI):** general-purpose documents
  (agreement, commitment, request, consent, declaration, notice,
  minutes, custom kinds), revisions with supersession, optional
  participants and optional financial terms, built-in templates,
  SQLite-backed storage.
- **Identities:** encrypted PKCS#12 create/import and unlock, local
  identity registry, certificate fingerprint (SHA-256) QR sharing,
  trusted contacts by externally compared fingerprint.
- **PAdES signing:** single-signer and sequential multi-signer
  incremental signing, human-readable signing confirmation (exact PDF
  digest + identity pinning), optional visible appearance
  (reason/location), optional RFC 3161 timestamp.
- **Independent verification:** CMS signature checks, an independent
  SHA-256 `messageDigest` integrity cross-check, certificate validity
  windows and optional chain building against PEM trust roots,
  conservative timestamp trust, revision policy. Per-signer dimensions
  (integrity, CMS, chain, revocation, timestamp, revisions) aggregate
  to `Verified` / `Incomplete` / `Failed`. Revocation is reported as
  `NotChecked` (no positive revocation verdict is available), so a
  fully `Verified` overall status requires positive evidence on every
  dimension. Cross-checked against Poppler `pdfsig` in CI.
- **Evidence bundles:** portable ZIP with the signed PDF,
  `manifest.json` (schema v2, including overall status and document
  revision linkage), `report.json`, `signers.json`, and the embedded
  signer certificates (`certificates/signer-<index>.der`).
- **CLI (`payvand-cli`):** document lifecycle, identity management,
  sign/verify with `--roots` (PEM trust roots) and
  `verify --expect-sha256` digest pinning, evidence export, trusted
  contacts.
- **Persian document generation:** deterministic ZWNJ-safe text
  layout (words are never split at نیم‌فاصله) rendered to PDF with
  embedded Vazirmatn.
- **Native GUI (`payvand-app`, Slint — no WebView):** RTL desktop
  layout with right navigation rail; overview metrics; document
  library and editor with templates, document-kind selector and
  live laid-out PDF preview; verify & sign page with native file
  pickers; signature/verification results per signer; identities
  page with fingerprint QR; trusted-contacts page with revoke
  confirmation dialog; settings page (build facts, theme, shortcuts).
  Ctrl+K command palette, mobile floating bottom navigation with a
  "more" bottom sheet, toast notifications, keyboard focus rings
  and accessible labels on every control, dark/light themes.
- **Offline-first:** no accounts, no servers, no telemetry, no
  network calls; all data stays in local SQLite/JSON stores.
- **Packaging & CI:** Arch Linux PKGBUILD (makepkg clean-install
  verified in CI), cross-platform compile checks (Linux, Windows,
  macOS, Android, iOS simulator), security/license/SBOM automation.

### Release artifacts

Unsigned builds (no platform code-signing certificates configured
yet) for Linux x86_64 (`.tar.zst`), Windows x86_64 (`.zip`) and
macOS ARM64 (`.zip`), each with SHA-256 checksums, plus a CycloneDX
SBOM generated from `Cargo.lock`. Verify downloads against
`SHA256SUMS` before use. See `docs/BUILD_AND_RELEASE.md` §8/§11.
