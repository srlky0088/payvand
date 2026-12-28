# Payvand — mandatory agent instructions

Before changing code, read these files in this order:

1. README.md
2. docs/SPEC.md
3. docs/PAYVAND_SPEC_FA.md
4. docs/ARCHITECTURE.md
5. docs/SECURITY.md
6. docs/LICENSING.md and THIRD-PARTY-NOTICES.md
7. docs/adr/0002-native-platform-ui.md
8. docs/GUI_ARCHITECTURE.md
9. docs/GUI_IMPLEMENTATION_GUIDE.md
10. docs/UI_UX.md
11. docs/BUILD_AND_RELEASE.md

The native GUI documents and ADR-0002 are authoritative for GUI technology and active platform scope. ADR-0001 is historical and is superseded only for GUI technology/platform scope. The Rust core architecture remains in force.

## Current product scope

Build Payvand for these platforms only:

- Windows x86_64
- Linux x86_64, with Arch Linux as a release-critical target
- Android arm64-v8a

macOS and iOS are deferred. Do not spend time creating Apple targets, workflows, packages, or code unless the owner reopens that scope.

## Binding UI architecture

Payvand uses separate native front ends over the existing Rust core:

- Linux: Rust + GTK 4 using gtk4-rs.
- Windows: Rust + Win32 native controls/APIs using Microsoft's windows-rs bindings.
- Android: a deliberately thin Java Activity/View front end using Android's built-in UI framework; business logic, document processing, cryptography, signing, verification, persistence policy, and domain rules remain in Rust and are exposed through a small JNI bridge.

Do not reintroduce Slint. Do not replace it with a single cross-platform toolkit. Do not add a browser or web runtime.

Forbidden UI/runtime stacks include WebView/WebView2, Electron, Tauri, Wry, React, Flutter, Qt, .NET, WinUI 3/Windows App SDK, Jetpack Compose, Material Components, Makepad, egui, Iced, Node.js, a local HTTP server, and any web application. Do not add Kotlin solely for the UI; the Android shell is Java + Android SDK Views to avoid a Kotlin runtime dependency. GTK's own small, local GtkCssProvider stylesheet is allowed only for GTK widget styling; it is not a web frontend and must not introduce a browser.

Use only native platform APIs and native controls:
- GTK widgets and GDK's system windowing backends on Linux.
- Win32 HWND controls, common controls, COM file pickers, and supported Windows APIs on Windows.
- Android Activity/View widgets, the Storage Access Framework, and Android lifecycle APIs on Android.

Keep runtime dependencies minimal. Build tools (Rust toolchain, JDK, Android SDK/NDK, Gradle, GTK development headers, Windows SDK) are developer/CI prerequisites, not application runtime dependencies. Do not bundle GTK into the Linux archive or add a runtime framework to Windows/Android merely to simplify development.

## Protect the existing Rust engine

The existing Rust workspace is the product's source of truth. Start by inspecting the actual repository and current tests. Do not assume the former GUI exists: the current main branch contains the Rust core and CLI, while the GUI is not yet implemented.

- Keep domain and use-case crates independent of GTK, Win32, Android, JNI, and UI code.
- Reuse the current application use-cases and adapters. Do not duplicate signing, PDF, crypto, identity, document, or trust logic in front ends.
- UI code converts user actions into application use-cases and renders returned state. It must not reimplement business rules.
- Add a dedicated Android bridge crate/library (cdylib) for JNI. Keep JNI types and Android-specific code outside domain/application crates.
- Do not pass Rust-owned pointers, references, or complex Rust structs across JNI. Define a narrow, versioned bridge contract with explicit ownership and error handling.
- Android content:// URIs are not filesystem paths. Use Android ContentResolver/Storage Access Framework and a deliberate file/stream/descriptor adapter. Never fake a content URI as PathBuf.
- Keep secrets out of logs, command-line arguments, clipboard, crash reports, and UI diagnostics. Never persist P12 passwords or plaintext private keys.
- Use bounded background workers for PDF/crypto. Never block a platform UI thread. No idle polling loops, permanent network clients, or continuous animation.
- Isolate unavoidable unsafe code at FFI/platform boundaries and document every unsafe block with a SAFETY comment.

## Implementation order

Follow the gates in docs/GUI_IMPLEMENTATION_GUIDE.md. Start with a minimal vertical slice, not all screens at once:

1. Build and launch a blank native window/activity on all three target families.
2. Render Persian RTL and Vazirmatn correctly.
3. Build the dashboard/navigation shell with real empty states and no fabricated metrics.
4. Add one real end-to-end use-case (document listing or identity listing) through the Rust engine.
5. Add the remaining screens in small, reviewable increments.
6. Only after visual QA and functionality pass, implement packaging and release workflows.

Do not declare a platform complete because cargo check passes. It must launch on the real target or an appropriate emulator/VM, accept input, show correct RTL, pass its smoke tests, and produce a captured QA artifact.

## UI quality is a release requirement

For every screen, test:
- narrow and wide layouts, resizing, high DPI and display scaling;
- Persian joining, ZWNJ, punctuation, mixed Persian/Latin, LTR hashes/paths/URLs, selection and cursor movement;
- keyboard, focus order, shortcuts and screen-reader/accessibility names;
- Android status/navigation bars, edge-to-edge insets, keyboard/IME resize and touch target size;
- empty, loading, error, disabled, confirmation and long-content states;
- dark/light theme, contrast and reduced motion.

Capture screenshots from the actual application on each platform. Inspect them visually. A successful build, a nonblank screenshot, or OCR alone is not visual QA. No overlapping controls, clipped labels, four narrow metric columns on a phone, stretched empty cards, or navigation under system bars.

No fake data or inert controls. Hide features that are not implemented. Dashboard figures must come from real local data.

## Builds and releases

Follow docs/BUILD_AND_RELEASE.md. Required release artifacts:

- Linux x86_64: dynamically linked tar.zst archive with GTK 4 declared as a system dependency.
- Arch Linux x86_64: real pkg.tar.zst built by makepkg inside an Arch Linux environment.
- Windows x86_64: portable ZIP; optional installer only after its install/uninstall path is tested.
- Android arm64-v8a: APK. A release APK must be signed with the project's persistent release keystore before it is described as installable/updatable. If the owner has not supplied signing secrets, publish or retain an explicitly labelled unsigned build artifact; never use an ephemeral debug key as the production signing identity.

Each release must include SHA-256 checksums, SBOM, dependency/license report, version/build metadata, and exact platform test status. Pin GitHub Actions to full commit SHAs, grant least-privilege permissions, and keep signing secrets unavailable to pull requests and forks.

The sub-10-MB target is an optimization goal, not permission to remove security, Persian shaping, accessibility, or platform correctness. Measure executable bytes, compressed download, installed application payload, and OS runtime dependencies separately. Never claim a target was met without a recorded measurement.

## Change discipline

- Keep Cargo.lock committed and use --locked in CI/release builds.
- Record new architecture decisions in docs/adr/.
- Update THIRD-PARTY-NOTICES.md and licensing analysis before adding a distributed dependency.
- Avoid unrelated core refactors while implementing the GUI.
- Do not add telemetry, analytics, crash uploads, automatic sync, autostart, daemons, or background services.
- Never commit keys, passwords, certificates containing private keys, Android keystores, signing files, or personal documents.
- Do not force-push or rewrite main. Use small commits or a reviewable PR.
- Report blockers and test limitations honestly. Do not mark a job, platform, or release complete when it has not been built and exercised.
