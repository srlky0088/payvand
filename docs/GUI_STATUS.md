# Payvand GUI and release status

**Current stage:** G0 native feasibility implementation  
**Active targets:** Windows x86_64, Linux x86_64 / Arch Linux, Android arm64-v8a

The G0 applications are thin feasibility shells:
- Linux: GTK 4 window, Persian entry, Rust localization call and native file chooser.
- Windows: Win32 window, native controls, DPI-awareness request and common file chooser.
- Android: Java Activity/Views, Persian input, SAF picker, and a real JNI call into the Rust localization crate.

G0 does not constitute a complete Payvand GUI. It does not yet expose the full document, identity, signing, verification, trust-contact, or evidence workflows.

## CI evidence (2026-12-29)

The GitHub Actions run on commit `b8f19e240f0ae94f58df9ae665fb27eb84077267`
(`Native GUI G0 and cross-platform CI`, run
[52524429750](https://github.com/srlky0088/payvand/actions/runs/52524429750))
produced these verified results:

| Target | Build | Package / launch evidence | Result |
|---|---|---|---|
| Linux x86_64 | GTK4 build, core tests, Clippy and dependency policy passed | GTK window stayed alive under Xvfb; screenshot, ldd report, SBOM, checksums and tar.zst uploaded | Passed G0 CI |
| Windows x86_64 | Win32 executable compiled | Process launched with a nonzero main-window handle; screenshot, portable ZIP, SBOM and checksum uploaded | Passed G0 CI |
| Arch Linux x86_64 | Native build via `makepkg` in an Arch Linux container | `namcap`, pacman install/query/uninstall test passed; pkg.tar.zst uploaded | Passed G0 CI |
| Android arm64-v8a | Rust JNI library and debug APK built | APK size report created in runner but artifact upload did not run | Build passed; artifact not retained by that run |
| Android x86_64 emulator | Rust JNI library and emulator APK built | Emulator never registered with adb; UI assertion and screenshot did not run | Blocked by emulator boot, not by APK build |

The Android emulator log identifies Android Emulator `37.3.10.0` and reports:
`Software CPU emulation (-accel off) is not supported. A hardware CPU accelerator is required (or set ANDROID_I_WANT_MY_TCG=yes to force TCG software emulation).`
The follow-up workflow sets that explicit TCG opt-in, attempts to make KVM accessible, and increases the boot timeout. The rerun result is still pending and must be recorded before Android G0 is called passed.

### Measured G0 artifact sizes (commit b8f19e2)

| Item | Bytes | Notes |
|---|---:|---|
| Linux executable | 372,392 | Stripped GTK4-linked executable |
| Linux tar.zst | 274,931 | Application payload only; GTK remains a system runtime dependency |
| Arch pkg.tar.zst | 281,345 | Package manager reported installed size 532.32 KiB |
| Windows executable | 131,072 | PE executable |
| Windows portable ZIP | 354,940 | Includes executable, Vazirmatn font and notices |

Windows launch snapshot after approximately 3 seconds: working set 16,281,600 bytes; private bytes 2,265,088 bytes. This is a startup snapshot, not a five-minute idle benchmark.

Linux snapshot after approximately 7 seconds: RSS 238,848 KiB and process-average CPU 11.7%. This is an early startup snapshot, not a settled idle measurement; it currently exceeds the desktop memory target and requires a proper five-minute measurement and investigation.

These results describe feasibility shells only. They are not measurements of the completed Payvand application and do not demonstrate final performance targets.

## Evidence states

For each platform, CI reports the following independently:
1. Build
2. Package
3. Install / launch smoke
4. UI/JNI interaction smoke
5. Persian RTL visual review
6. Physical device / OS test
7. Size and runtime measurements

An unavailable or untested state must not be reported as a pass.

## Remaining production gates

- Complete domain use-case integration for documents and identities.
- Safe Android SAF and content URI I/O adapter; existing PDF interfaces are path-oriented.
- COM IFileOpenDialog/IFileSaveDialog Windows integration (the G0 common file dialog is an initial native smoke only).
- GTK/Win32/Android accessibility, keyboard, touch, theme and full Persian BiDi verification.
- Multi-screen GUI implementation; current screens are only G0 shells.
- Release-grade Android signing with an owner-provided persistent keystore and protected GitHub secrets.
- Clean Arch package install/uninstall and Mabox/Manjaro smoke.
- Independent PAdES interoperability and complete app workflow tests.
- Five-minute settled idle CPU/RSS/PSS, startup and whole-package size measurements on all three platforms.
- Security, license, dependency, SBOM, checksum and release review.

No production GitHub Release should be published while this document says G0.
