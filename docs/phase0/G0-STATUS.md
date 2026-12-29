# Phase G0 — initial repository inventory

**Status:** In progress — inventory completed; native spikes not yet built or exercised.
**Base:** `main` at `6cf6cd7db498079d3bd7592f5f3f24963e3a2778`
**Working branch:** `work/native-gui-g0`

## 1. Repository facts confirmed

- The workspace currently contains the Rust core and CLI only. There are no GTK, Win32, Android Activity, JNI bridge, Gradle app, packaging, or release workflow sources.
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

- Added `.github/workflows/core-ci.yml` to establish a reproducible baseline for formatting, Clippy, default-feature tests and all-feature tests. It uses a full-SHA-pinned checkout action and read-only repository permissions.
- The workflow file is present on this branch. At the time of this report, GitHub's workflow-run listing returned no run for the commit. Therefore no test result is claimed.

## 4. G0 evidence still missing

The following are **not yet completed**:

- GTK4 native window build and launch on Arch/Mabox X11 and Wayland.
- Win32 native window build and launch on Windows x86_64.
- Android Activity + JNI load/call on arm64 emulator and physical device.
- Actual screenshots, interaction logs, RTL/BiDi review, dependency inspection, size, CPU and memory measurements.
- Baseline Rust CI result.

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

The GitHub repository metadata currently reports visibility as **public**. This report does not change repository visibility. Confirm whether public visibility is intentional before placing any non-public material, signing configuration, or sensitive project data in the repository.

## 7. Next G0 actions

1. Obtain a passing core baseline run.
2. Add the three minimal native vertical slices on this branch.
3. Build and exercise them on their real target environments.
4. Attach screenshots, logs and measurement artifacts.
5. Do not begin full product-screen implementation until the G0 acceptance gates in ADR-0002 and GUI_IMPLEMENTATION_GUIDE.md pass or the owner explicitly accepts a documented blocker.
