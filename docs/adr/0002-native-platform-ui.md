# ADR-0002: Native platform-specific UI for Windows, Linux and Android

- **Status:** Accepted
- **Date:** 2026-12-29
- **Supersedes:** ADR-0001 GUI toolkit decision and its five-platform scope only
- **Decision owner:** Project owner
- **Core architecture:** Rust remains accepted and unchanged

## Context

The owner spent substantial time on the Slint UI, but the delivered screens had severe responsive/mobile layout defects despite successful builds. The owner prefers a truly native UI per operating system, low runtime dependencies, near-zero idle CPU and a preferred sub-10-MiB release payload.

The current main branch contains the Rust core and CLI; the earlier GUI implementation was removed. This is the right point to establish a clear, testable native UI architecture without changing the engine.

The active product scope is now Windows x86_64, Linux x86_64 (Arch Linux first-class), and Android arm64-v8a. macOS and iOS are deferred.

## Decision

Use independent platform-native front ends over the same Rust application/domain engine:

1. **Linux:** Rust + GTK 4 using gtk4-rs. GTK 4 is dynamically linked and installed as a system runtime dependency. Support X11 and Wayland; test Arch/Mabox X11.
2. **Windows:** Rust + Win32 native controls/common controls/COM using Microsoft's windows-rs bindings. Do not add .NET, WinUI 3 or Windows App Runtime.
3. **Android:** thin Java Activity/View front end using Android's built-in UI framework, with the existing Rust engine exposed through a small JNI cdylib. Avoid Kotlin stdlib, Jetpack Compose and Material Components in the initial build.

All document/domain logic, use-cases, cryptography, PKCS#12, PDF/PAdES, verification, evidence and persistence policy remain in Rust. Android Java is a presentation and platform-integration shell only.

## Explicit non-goals

- Slint, egui, Iced, Makepad or another single cross-platform GUI framework.
- WebView, WebView2, Electron, Tauri, Wry, browser UI or local HTTP server.
- Qt, Flutter, .NET, WPF, WinForms, WinUI 3/Windows App SDK.
- Jetpack Compose, Material Components, third-party Android widget frameworks.
- macOS/iOS implementation until the owner reopens scope.

A minimal local GtkCssProvider stylesheet is permitted for styling GTK widgets; it does not create a web runtime or web application.

## Rationale

- Each front end uses the operating system's native widget/lifecycle/accessibility and file integration APIs.
- The Linux runtime remains explicit and shared: GTK 4 and system libraries, rather than bundling a second copy into the executable.
- Windows controls and dialogs are supplied by Windows itself, avoiding an extra app runtime.
- Android's Java framework Views are supplied by Android; a thin Java shell avoids bundling a Kotlin/Compose UI stack.
- The Rust engine remains reusable and independently testable.
- Platform differences are deliberate. Visual consistency comes from shared semantics, typography, spacing and color tokens, not from pretending every OS has identical controls.

## Consequences and trade-offs

- UI code is maintained separately for three platforms.
- GTK 4 adds a real Linux runtime dependency. The Arch package must declare it; a generic Linux archive is not self-contained.
- Android requires a JNI bridge and a deliberate Storage Access Framework I/O adapter; content:// URIs cannot be treated as filesystem paths.
- Win32 provides low runtime overhead but requires disciplined Unicode, BiDi, DPI and accessibility work.
- The preferred 10-MiB target may not be achievable for every package, especially the Android APK containing the Rust engine. Actual size must be measured and disclosed.
- Native widget appearance will differ by OS. The project will preserve its identity through shared tokens and layout semantics while respecting each platform's conventions.

## Acceptance gates before full implementation

1. A minimal real GTK 4 window runs on Arch/Mabox X11 and a Wayland environment.
2. A minimal Win32 window runs on a supported Windows x64 environment with Unicode input and a native picker.
3. A Java Activity loads the Rust JNI library on an arm64 Android emulator and physical phone.
4. Persian RTL, mixed-direction text and font fallback are demonstrated on all three.
5. Idle CPU, memory, executable and package size are measured.
6. Linux dynamic dependencies, Windows PE imports and Android APK contents are recorded.
7. Existing core tests and security invariants remain green.

## Revisit criteria

Reopen this decision only with a working proof-of-concept, current upstream evidence, measured package/runtime costs, Persian/BiDi results, licensing review and an owner-approved ADR. Do not switch frameworks based only on screenshots, marketing claims or a successful hello-world build.
