# Payvand — Native GUI Architecture

**Status:** Accepted by ADR-0002 (2026-12-29)  
**Active targets:** Windows x86_64, Linux x86_64 (Arch first), Android arm64-v8a  
**Core language:** Rust  
**UI model:** separate operating-system-native front ends over one shared Rust engine

## 1. Decision summary

Payvand will not use one cross-platform GUI toolkit. Each target gets the UI system supplied by that operating system:

| Platform | Front end | UI API | Runtime GUI dependency |
|---|---|---|---|
| Linux x86_64 | Rust | GTK 4 via gtk4-rs | GTK 4 and its GLib/GDK/Pango stack, dynamically provided by the OS/package manager |
| Windows x86_64 | Rust | Win32 + common controls + COM | Windows system DLLs only; no .NET or Windows App Runtime |
| Android arm64-v8a | Java (thin shell) + Rust | Android Activity and built-in View widgets | Android framework; Rust core shared library bundled in APK |

This is a deliberate trade: platform-specific UI code is accepted in exchange for real native controls, system integration, accessibility and reduced runtime baggage. The domain, cryptography, PDF, signing, verification, storage policy and application use-cases remain shared Rust code.

The Rust core and CLI remain the source of truth. The G0 branch now contains feasibility shells under apps/payvand-linux, apps/payvand-windows and apps/payvand-android, plus crates/payvand-android-bridge. These shells demonstrate native window creation, Persian text entry, native file selection and the Android JNI path; they are not yet the complete Payvand UI.

## 2. Boundaries

~~~text
                    Existing shared Rust engine
       ┌────────────────────────────────────────────────┐
       │ payvand-domain                                 │
       │ payvand-application (use-cases + ports)         │
       │ payvand-crypto / identity / pdf / evidence     │
       │ payvand-storage / localization / platform      │
       └──────────────────────────┬─────────────────────┘
                                  │
             ┌────────────────────┼──────────────────────┐
             │                    │                      │
      Linux composition    Windows composition    Android JNI bridge
      + GTK4 widgets       + Win32 controls        + narrow DTO/API
             │                    │                      │
         GTK4/GDK              Win32/COM             Java Activity/Views
             │                    │                      │
          Linux OS             Windows OS              Android OS
~~~

Suggested application layout (adapt names only when the repository has a clear reason):

~~~text
apps/
  payvand-linux/              GTK4 executable, Linux composition root
  payvand-windows/            Win32 executable, Windows composition root
  payvand-android/
    app/                      Java Android app module, resources and Gradle wrapper
crates/
  payvand-android-bridge/     cdylib/JNI boundary; Android-only target
  payvand-...                 existing domain/application/adapters unchanged
packaging/
  arch/                       PKGBUILD, desktop entry, icon
  linux/                      tar.zst layout and install notes
  windows/                    portable ZIP layout and optional installer config
docs/
  GUI_ARCHITECTURE.md
  GUI_IMPLEMENTATION_GUIDE.md
  UI_UX.md
  BUILD_AND_RELEASE.md
~~~

Do not create all folders as empty scaffolding. Add each target only when its Phase 0 vertical slice is ready.

### 2.1 Dependency rules

- The domain crate must remain unaware of every UI toolkit and platform API.
- Application use-cases remain the only entry point for product operations.
- Platform-specific composition roots construct adapters, stores, services and use-cases.
- GTK/Win32/Java code is presentation and OS integration only.
- Android Java must not implement cryptography, parse PDF signatures, or own document-domain rules.
- The Android bridge must translate a small set of explicit calls and typed results. Do not expose arbitrary Rust objects or raw pointers to Java.
- Keep UI DTOs at the boundary. Do not serialize the entire domain model simply to move it across JNI.
- Keep each platform's native event loop. Do not introduce Tokio just to drive a GUI. Use bounded worker threads or the platform's supported asynchronous task APIs.

## 3. Linux: Rust + GTK 4

Use gtk4-rs, with GTK 4 supplied as a shared system library. GTK/GDK supports Linux window-system backends including Wayland and X11; the app must be tested on both where practical. The Arch/Mabox X11 environment is a first-class smoke-test target.

Requirements:

- Use GtkApplication, GtkApplicationWindow, GTK 4 widgets, Gio actions and GDK facilities.
- Use native GTK widgets for forms, lists, menus, dialogs, keyboard focus and accessibility.
- Use GtkFileChooserNative or the GTK-supported portal path for file selection. Do not keep the old generic rfd dependency merely for convenience if GTK already owns the UI.
- Do not require libadwaita. It may be evaluated only through a separate ADR and measured dependency review.
- Do not statically bundle GTK/GLib into the executable. Link dynamically and declare runtime dependencies in package metadata.
- GTK's CSS provider may be used for a small, static local theme stylesheet. This is toolkit styling, not web CSS: no DOM, HTML, JavaScript, browser, network stylesheet, or CSS framework.
- Use GLib main-context callbacks and asynchronous APIs; do not poll with timers.
- Avoid custom drawing when a standard GTK widget can provide the required interaction and accessibility.
- Keep a build-time pkg-config/GTK development prerequisite separate from the user's runtime package dependency.

Arch package runtime dependency should at minimum declare gtk4; add other direct runtime libraries only when actual linkage requires them. Use namcap and ldd/readelf to verify the package. Do not copy GTK shared libraries into the application archive.

## 4. Windows: Rust + Win32

Use Microsoft's windows-rs bindings (the windows crate, or windows-sys when the raw API is genuinely smaller) with only the required feature namespaces.

Requirements:

- Create a normal desktop process and HWND top-level window.
- Prefer OS common controls for buttons, edit fields, lists, menus, tab/navigation and standard interactions.
- Use COM IFileOpenDialog/IFileSaveDialog or the supported Windows picker APIs for production file selection. The G0 proof uses the native common-dialog GetOpenFileNameW API only as a minimal picker smoke; replace it with COM before calling the Windows integration complete.
- Use the Windows message loop; do not add a second polling/event framework.
- Add an application manifest enabling Common Controls v6 and Per-Monitor-V2 DPI awareness.
- Use Unicode wide APIs. Verify Persian glyph shaping, BiDi reading order, IME input, selection and caret behavior with real text.
- Apply RTL layout/read order using documented window/control styles and layout direction. Isolate technical values as LTR runs.
- Use UI Automation-compatible controls and meaningful accessible names.
- Use system-provided fonts where suitable; use the licensed bundled Vazirmatn font only where required for consistent Persian rendering.
- Keep unsafe Win32/COM calls in a narrow platform module with SAFETY comments and error conversion.
- Do not use WinUI 3, Windows App SDK, WebView2, WPF, WinForms, .NET, or an extra desktop runtime.
- Do not depend on undocumented Windows dark-mode APIs. Follow the system theme where the native controls support it; any custom-painted surface must be minimal, keyboard-accessible and contrast-tested. Native text/edit controls should remain native.

The first Windows vertical slice should use standard native controls. Do not build a custom widget/rendering toolkit.

## 5. Android: Java Views + Rust JNI

Use the Android SDK's built-in Activity and View system, with Java source for the thin UI shell. The G0 Activity currently proves view creation, Persian input, SAF picker invocation, and a real Rust JNI localization call. This intentionally avoids Kotlin stdlib, Jetpack Compose, Material Components, and third-party UI frameworks.

Initial target configuration:

- ABI: arm64-v8a only.
- minSdk: 26 unless a documented compatibility requirement justifies lower.
- compileSdk and targetSdk: 36 as of this decision; re-check current Android/Google Play requirements before each release.
- Java source/target compatibility and JDK must be pinned to versions supported by the selected Android Gradle Plugin.
- Use platform Activity, View, TextView, EditText, Button, LinearLayout, FrameLayout, ScrollView and built-in dialogs. Prefer small reusable Java view helpers over another UI dependency.
- Use native Android lifecycle, window insets, keyboard/IME, back navigation, accessibility and system share mechanisms.
- Use the Storage Access Framework (ACTION_OPEN_DOCUMENT / ACTION_CREATE_DOCUMENT) for user-selected PDFs and P12 files. A content:// URI is not a filesystem path.
- Keep the data store in the app-private directory. Retain URI permissions only when the user explicitly chooses to keep a document linked.
- No INTERNET permission in the initial offline-only manifest. Add it only with a documented, opt-in TSA/OCSP/CRL feature.
- No background service, foreground service, boot receiver, WorkManager, push SDK, analytics, or telemetry in the MVP.

The Android native library is built from the existing Rust workspace for aarch64-linux-android and packaged as:

~~~text
app/src/main/jniLibs/arm64-v8a/libpayvand_android_bridge.so
~~~

Create a small crate (suggested name payvand-android-bridge) with crate-type cdylib and JNI exports. It delegates to existing application use-cases. The bridge must:

- accept explicit arguments and return typed success/error results;
- never leak a panic across JNI (catch and map panics at the boundary);
- never expose Rust-owned references/pointers as Java objects;
- bound input sizes and processing time;
- avoid returning secret key bytes or P12 passwords;
- keep password lifetime as short as possible and clear temporary buffers where practical;
- not log document contents, paths unnecessarily, passwords, or key material.

### 5.1 Android document I/O

The core currently has path-oriented operations. Do not pass content:// strings into PathBuf APIs and hope they work.

Before shipping the Android UI, add a deliberate I/O port that can operate on seekable readers/writers or file descriptors where the existing PDF/signing libraries permit it. Use ContentResolver and ParcelFileDescriptor. If a provider gives a non-seekable descriptor, copy the bounded file into app-private temporary storage using a unique file, restrictive permissions and guaranteed cleanup; never publish partial output as success. P12 files remain password-encrypted while copied. Never create plaintext private-key temp files.

The exact adapter must be proven with Android's document provider and Downloads provider on a real device/emulator. Do not assume all URI providers behave like local files.

### 5.2 Java/Rust boundary

Prefer a small and explicit JNI API, not a generic "execute JSON command" bridge. Methods should express operations such as list documents, create document, import PDF, create identity, sign, verify and export evidence. Return immutable result DTOs/statuses. Long-running operations must execute away from the Android main thread, report progress through lifecycle-safe callbacks, and be cancellable where safe.

## 6. Shared behavior and presentation

All platforms must call the same Rust use-cases and respect the same domain invariants. UI layout may differ by platform:

- Desktop: right-side RTL navigation, compact top toolbar, central work area, keyboard shortcuts.
- Android: native top app bar/back navigation, vertically stacked content, bottom navigation with up to four primary destinations, secondary destinations in a native bottom sheet/dialog.
- Do not force a desktop sidebar or four-column dashboard onto a narrow phone.
- Do not strive for pixel-identical controls. Respect platform conventions while sharing tokens, labels, actions, semantics and screen structure.
- Never present dummy dashboard figures. A first-run dashboard shows meaningful empty states until actual data exists.
- Keep status dimensions separate: signature integrity, CMS validity, certificate trust, revocation, timestamp and later PDF revisions.

## 7. Offline, performance and binary-size model

No process should perform network activity at startup. No polling loops, busy waits, permanent network clients, idle animations, or unnecessary background services.

Use event-driven UI and bounded worker pools. CPU-heavy operations (PDF parsing/rendering, cryptography, large import/export) must never run on the UI thread.

The 10 MiB target is a stretch goal that must be measured independently for each deliverable:

| Measurement | What is counted |
|---|---|
| Executable size | PE/ELF file or Android .so, stripped release bytes |
| Download size | compressed ZIP/tar.zst/APK bytes |
| Installed app payload | files installed by the package, excluding OS-provided libraries |
| Runtime dependencies | GTK/GLib or Windows/Android libraries supplied by the platform |
| Memory | RSS on Linux/Windows; PSS and native/Java heap on Android |
| Idle CPU | average process CPU over a defined 5-minute no-input observation |

Do not claim a "sub-10-MB app" based on only the main executable while omitting its shared libraries or bundled resources. Do not strip required security, font, RTL, accessibility or error handling to reach a number.

Initial optimization goals, not guaranteed results:
- desktop idle CPU average below 0.1% of one logical CPU over five minutes;
- desktop RSS target below 50 MiB after settling;
- Android PSS target below 60 MiB after settling;
- minimal cold start, measured on defined hardware;
- record actual result, platform, device/VM, OS version, package and measurement method.

## 8. Release target matrix

| Platform | Build target | Deliverable | Required runtime |
|---|---|---|---|
| Linux x86_64 | x86_64-unknown-linux-gnu | payvand-linux-x86_64.tar.zst | GTK 4 system packages |
| Arch Linux x86_64 | Arch native build | payvand-<version>-x86_64.pkg.tar.zst | Arch dependency resolution, at least gtk4 |
| Windows x86_64 | x86_64-pc-windows-msvc | payvand-windows-x86_64.zip | supported Windows system APIs |
| Android arm64-v8a | aarch64-linux-android | payvand-android-arm64-v8a.apk | Android framework; no third-party UI runtime |

A cross-compiled binary is not a real-device test. A successful package build is not an installation test. Each release must report which environments were actually exercised.
