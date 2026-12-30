# Phase G0 — initial repository inventory

**Status:** In progress — all three G0 source spikes are present. Linux GTK release build and Rust formatting have passed in GitHub Actions; the current end-to-end run is still executing. Windows compilation and Android APK build are gated on Linux/test/lockfile completion. Real target-device and RTL review remain outstanding.
**Base:** `main` at `6cf6cd7db498079d3bd7592f5f3f24963e3a2778`
**Working branch:** `work/native-gui-g0`

## 1. Repository facts confirmed

- The workspace now contains G0 source spikes for GTK/Linux, Win32/Windows, and Android Java Views + Rust JNI, plus two initial CI workflows. These are feasibility samples, not production GUI screens or release packages.
- Existing core crates and their dependency direction match the architecture document: domain, application/use-cases, crypto, identity, PDF, PDF creation, evidence, storage, platform ports, localization, and CLI.
- The workspace is Rust edition 2024, uses a committed Cargo.lock and a stable rust-toolchain channel.
- Existing application use-cases are synchronous. Platform composition roots must run expensive PDF, crypto and storage work off the UI thread.
- Existing file/PDF use-cases are path-oriented. Android SAF `content://` URIs cannot be passed directly as filesystem paths; a bounded descriptor/stream adapter and temporary-file policy are required before Android document workflows can ship.
- The current `payvand-platform` optional `rfd` picker is not an Android picker and must not be treated as one.
- The existing PDF signing, identity, verification and evidence logic must be reused through application ports; no GUI-specific crypto implementation is justified.

## 2. Binding architecture

- Linux: Rust + GTK 4 / gtk4-rs, dynamic GTK system dependency.
- Windows: Rust + Win32 native controls and windows-rs.
- Android: Java Activity/Views + narrow Rust JNI cdylib; Android SAF for user documents.
- No Slint, cross-platform GUI toolkit, browser runtime, WebView, Electron, Tauri, Qt, .NET, Compose, Material Components, or Kotlin UI runtime.
- macOS/iOS remain deferred.

## 3. Work started on this branch

- Added `.github/workflows/core-ci.yml` for formatting, Clippy and workspace tests.
- Added `.github/workflows/native-gui-g0.yml` with Linux GTK, Windows Win32 and Android arm64 build jobs.
- Linux G0 has a Persian RTL GTK 4 window, text-input interaction and a GTK native PDF file chooser.
- Windows G0 has native Win32 controls and a native PDF file-open dialog.
- Android G0 has native Android Views, Persian RTL input, a Rust JNI call into the existing `ListIdentities` use-case, and a Storage Access Framework PDF-open/read smoke path.
- Removed an ad-hoc Java PDF writer from the Android G0 sample. PDF generation must continue to use the existing Rust PDF creation engine, not a second PDF implementation in the UI.
- Corrected a Rust Clippy finding in the JNI bridge and rustfmt findings in the Win32 source.
- GitHub Actions run 52706786753 was observed in progress for commit `64b0816809b81f305df6b965dd3f084188f634f8`. A subsequent Android-only cleanup commit is `8663df6a6f9d4ab0b75e4f4226ad1183be78a86b`; it removes the ad-hoc PDF writer. The latest commit has not yet been confirmed by a completed workflow run.

The three platform builds, tests, and runtime checks remain unverified until GitHub Actions completes successfully.

## 4. G0 evidence still missing

The following are **not yet completed**:

- GTK4 launch on Arch/Mabox X11 and Wayland (only an Xvfb smoke test is planned in CI so far).
- Win32 app launch and visual/interaction review on Windows x86_64.
- Android APK install/launch and JNI call on arm64 emulator and physical device.
- Actual target screenshots, RTL/BiDi review, dependency inspection, size, CPU and memory measurements.
- Passing Clippy and test baseline after the lockfile is reconciled.

A source commit or cross-compile alone will not satisfy these gates.

## 5. Implementation risks to resolve during G0

1. Confirm toolchain and crate versions against the pinned Rust stable toolchain and current platform SDKs before adding dependencies.
2. Keep GTK dynamically linked and verify the actual Arch runtime dependency set with `ldd`, `readelf` and `namcap`.
3. Keep Win32 unsafe calls narrow and documented; test Unicode, RTL, IME, DPI and accessibility on Windows.
4. Keep JNI as a narrow, versioned boundary. Catch panics at the boundary, avoid Rust pointers/references crossing JNI, and keep Java presentation-only.
5. Design Android document I/O around ContentResolver/ParcelFileDescriptor and bounded temporary copies; do not model content URIs as PathBuf.
6. Audit licenses and update THIRD-PARTY-NOTICES.md before adding any dependency that ships in a release.
7. Do not promise sub-10-MiB package size before measuring the actual PE/ELF/APK and their installed/runtime dependencies.

## 6. Repository visibility

The GitHub repository metadata reports visibility as **public**, and the owner has explicitly confirmed that public visibility is intentional. Never commit keystores, signing credentials, private keys, passwords, customer documents, or other secrets.

## 7. Next G0 actions

1. Obtain a passing core baseline run.
2. Add the three minimal native vertical slices on this branch.
3. Build and exercise them on their real target environments.
4. Attach screenshots, logs and measurement artifacts.
5. Do not begin full product-screen implementation until the G0 acceptance gates in ADR-0002 and GUI_IMPLEMENTATION_GUIDE.md pass or the owner explicitly accepts a documented blocker.
