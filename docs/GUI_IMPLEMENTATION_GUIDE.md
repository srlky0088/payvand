# Payvand — GUI Implementation Guide for Coding Agents

This document turns docs/GUI_ARCHITECTURE.md into an incremental engineering plan. The G0 feasibility shells have now been added on agent/native-gui-g0; their current evidence and limitations are listed in docs/GUI_STATUS.md. It remains intentionally strict about visual QA because a successful build does not prove that a usable interface works.

## 1. First task: inventory, do not rewrite

Before coding:

1. Read the root AGENTS.md and all linked product/core/security/UI/build documents.
2. Inspect the complete Cargo workspace, feature flags, adapters, tests, lockfile, release profile and current main branch.
3. Run the existing core test suite and record the baseline.
4. Confirm the repository has no active GUI implementation before scaffolding a replacement.
5. Record actual gaps between current path-oriented I/O and Android Storage Access Framework requirements.
6. Produce a short implementation plan and a list of any blockers. Preserve current CLI/core behavior.

Do not delete or refactor working core crates simply to make the GUI architecture look cleaner.

## 2. Phase G0 — Native feasibility spikes

Build the smallest real window on all three targets before creating product screens.

### Linux spike
- gtk4-rs application starts and exits cleanly.
- Shows a native GTK window, Persian label, text input and button.
- Runs on X11 (including Mabox/Openbox) and Wayland.
- GTK is dynamically linked and visible in ldd; no web runtime or bundled toolkit.
- Test Persian shaping, mixed BiDi text and keyboard input.

### Windows spike
- Rust executable creates a standard HWND window with native controls.
- Uses the normal Windows message loop, Unicode input and a native file picker.
- Has Per-Monitor-V2 DPI awareness and no additional runtime installation.
- Test Persian/Latin text, right-to-left layout, keyboard focus and IME.

### Android spike
- Java Activity displays built-in Android Views on an arm64 emulator and a physical device.
- Loads the Rust cdylib through JNI and calls one harmless engine operation.
- Handles Activity recreation, rotation, process death/resume, keyboard/IME, status/navigation insets and back navigation.
- Opens and creates a test document through the Storage Access Framework.
- Confirm the Rust engine does not block the main thread.

### G0 evidence required
- Exact commands, tool versions, OS versions and commit SHA.
- Screenshot from each actual running app.
- A short screen recording or interaction log for key controls.
- ldd/readelf output for Linux; dependency inspection for Windows; APK Analyzer/zip contents for Android.
- Binary and package size in bytes.
- Idle CPU and memory measurement, with method and observation window.
- RTL test text and test results.
- Known failures, not hidden.

Do not proceed to full UI construction until all three spikes are viable or a documented technical blocker is accepted by the owner.

## 3. Phase G1 — UI foundation and navigation

Create the app shell and a small set of reusable native helpers. Keep each helper thin; do not build a custom cross-platform widget framework.

Required shared concepts:
- navigation destination and route state;
- theme preference (system/light/dark);
- Persian/English technical-value display with RTL/LTR isolation;
- typed loading, empty, success and error states;
- bounded background job state/progress/cancellation;
- confirmation state for security-sensitive actions;
- accessibility labels and semantic role.

The GTK and Win32 front ends should keep event loops native. Android should use Activity lifecycle and Java executors or an appropriately bounded executor for background calls. Do not create a permanent worker for every screen.

No screen may contain fake counts, placeholder actions or buttons that silently do nothing.

## 4. Phase G2 — Real vertical slice

Implement one complete, useful journey:

1. Launch to a first-run state.
2. Load local metadata.
3. Show a truthful empty dashboard when no data exists.
4. Create or import a digital identity using the existing Rust use-case.
5. Show the identity's public subject and full fingerprint in an LTR-isolated value.
6. Close and reopen the app; metadata remains correct.
7. No private key/password appears in logs or UI diagnostics.

Then implement one document flow:
- create a general-purpose document;
- list and open it;
- revise it into a new revision;
- import a PDF;
- show its exact hash before signing.

Use the actual application layer. UI-only mock objects are permitted only in isolated visual tests and must never be shown as production data.

## 5. Phase G3 — Signing, verification and evidence UX

Implement the security-sensitive screens only after engine integration works:

- explicit identity selection;
- P12 password prompt only at the moment of unlock;
- clear explanation that the password is not saved;
- exact document revision/hash confirmation immediately before signing;
- signing progress without blocking the UI;
- no success toast until the Rust engine has returned success and the output artifact has been committed;
- per-dimension verification results (integrity, CMS, chain, identity trust, revocation, timestamp, revisions);
- Unknown, Unavailable and NotChecked must remain visually distinct from Valid;
- evidence export that structurally excludes private keys/passwords.

Destructive/replacement actions require confirmation and must preserve the original document on failure.

## 6. Platform-specific implementation rules

### GTK 4
- Prefer GTK's built-in widgets and layout containers.
- Use GtkBox, GtkGrid, GtkStack, GtkListView/appropriate model widgets and native dialogs when they fit.
- Set RTL direction on the correct container and verify child direction; do not merely right-align text and call it RTL.
- Use Pango text rendering through GTK; verify Persian shaping and mixed LTR segments.
- Use GTK CSS only for small, static widget styling. No CSS framework or generated web layout.
- Do not block the GLib main context while awaiting disk, PDF, crypto or database work.

### Win32
- Prefer common controls and OS dialogs.
- Treat the window procedure as a boundary: copy/validate inputs, dispatch to application work, and return quickly.
- Use Unicode APIs consistently; do not mix ANSI APIs.
- Handle WM_DPICHANGED, size changes, keyboard navigation, focus, IME and accessibility.
- Avoid undocumented dark-mode exports. Any custom-painted region must be small, tested at multiple scales and have an accessible keyboard equivalent.

### Android
- Use Activity + standard View hierarchy; no Compose, WebView or external UI toolkit.
- Apply layoutDirection/textDirection using locale-aware Android APIs, and test with Persian as the device locale as well as an English device locale.
- Apply WindowInsets for system bars and IME. The content must never sit underneath system navigation or status bars.
- Use scrollable single-column content on phones; never shrink a four-column desktop dashboard into narrow phone columns.
- Use SAF and ContentResolver for user documents; never assume a content:// URI is a path.
- Respect lifecycle cancellation. Never retain an Activity in a static field or Rust global.
- Request only permissions that are demonstrably required. The initial app does not need INTERNET or broad storage permissions.

## 7. Visual QA — mandatory every screen

Capture actual screenshots at these minimum cases:

**Desktop**
- 1280×900
- 1366×768
- 1920×1080 with 125% or 150% scaling
- a narrow window around 800×650
- GTK on Mabox/Openbox X11 and one Wayland environment
- Windows 10/11 versions declared in release support

**Android**
- 360×800 logical viewport
- 390×844 logical viewport
- a larger 432×960 viewport
- API 26 minimum-supported emulator and API 36 current-target emulator
- one physical arm64 phone before release
- Persian locale and English locale
- keyboard open, dialogs open, navigation gesture mode and three-button navigation

For every capture, inspect:
- no overlap, clipping, horizontal overflow or text truncation;
- cards use natural height and do not stretch into large empty columns;
- small screens use a real mobile layout rather than a scaled desktop layout;
- content respects system bars and keyboard insets;
- fonts, Persian shaping, punctuation and mixed-direction text are correct;
- focus, disabled/error/loading/empty states are legible;
- dark and light palettes meet contrast requirements.

Automated checks may validate dimensions, screenshot presence, accessibility tree and known labels, but a human visual review is still required. OCR alone is not enough.

## 8. Resource and binary-size verification

For each release candidate, record:
- stripped executable/ELF/PE and Android .so sizes;
- compressed release artifact size;
- installed application payload;
- dynamic runtime libraries;
- startup time (cold and warm, clearly separated);
- steady-state RSS/PSS and Java/native heap;
- average idle CPU over five minutes after startup settling;
- peak memory and time for representative PDF/signature tasks.

Linux:
- use stat, file, readelf -d, ldd, /usr/bin/time -v, pidstat or equivalent;
- report GTK/GLib libraries as system dependencies, not part of the executable.

Windows:
- use dumpbin /DEPENDENTS or an equivalent PE dependency inspection;
- measure process working set/private bytes and CPU with Windows performance tools.

Android:
- inspect APK with apkanalyzer or Android Studio APK Analyzer;
- measure PSS/native/Java heap using adb shell dumpsys meminfo;
- measure CPU while idle with Android profiling/adb tools.

Do not run a busy polling benchmark inside the app. No animation should be running during the idle test.

## 9. Definition of GUI done

A platform is done only when:
1. Release build succeeds with the committed lock/configuration.
2. App installs and launches on the target.
3. Core workflows call real Rust use-cases.
4. Persian RTL and mixed BiDi pass on target.
5. UI automation/manual interaction passes.
6. Screenshots have been visually reviewed at required sizes.
7. Accessibility/focus/keyboard/touch behavior is verified.
8. The app does not block the UI during slow work.
9. Security, offline behavior and permission checks pass.
10. Package dependencies and license notices are correct.
11. Size, startup, CPU and memory reports are attached.
12. Known limitations are disclosed.

"Build succeeded" and "GUI complete" are separate status fields. Never conflate them.
