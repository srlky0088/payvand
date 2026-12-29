# Payvand GUI and release status

**Current stage:** G0 native feasibility implementation  
**Active targets:** Windows x86_64, Linux x86_64 / Arch Linux, Android arm64-v8a

The G0 applications are thin feasibility shells:
- Linux: GTK 4 window, Persian entry, Rust localization call and native file chooser.
- Windows: Win32 window, native controls, DPI-awareness request and common file chooser.
- Android: Java Activity/Views, Persian input, SAF picker, and a real JNI call into the Rust localization crate.

G0 does not constitute a complete Payvand GUI. It does not yet expose the full document, identity, signing, verification, trust-contact, or evidence workflows.

## CI evidence (2026-12-29)

The GitHub Actions run on commit `a754256867baa1fbcfd78998f344f9ae6e2b9606`
(`Native GUI G0 and cross-platform CI`,
[run 52590387020](https://github.com/srlky0088/payvand/actions/runs/52590387020))
completed with **success for all four jobs**:

| Target | Verified evidence | CI result |
|---|---|---|
| Linux x86_64 | GTK 4 build; Rust workspace tests and Clippy; dependency policy; app stayed open under Xvfb; screenshot, ldd report, tar.zst, SBOM and checksums uploaded | Passed |
| Windows x86_64 | Win32 executable built; app launched with a valid window handle; screenshot, portable ZIP, SBOM and checksum uploaded | Passed |
| Arch Linux x86_64 | Real `makepkg` build inside Arch Linux; `namcap`; Pacman install/query/uninstall smoke; package, metadata and checksum uploaded | Passed |
| Android arm64-v8a | Rust JNI library and arm64 APK cross-built; APK is debug-signed and test-only | Build/package passed |
| Android x86_64 API 36 emulator | APK installed and launched; UI hierarchy contained the successful JNI message; screenshot and `dumpsys meminfo` uploaded | Passed emulator smoke |

**Android scope caveat:** the successful UI smoke ran on an x86_64 API 36 emulator using an x86_64 JNI library. The required arm64-v8a JNI library and APK were built separately, but this run did not install the arm64 APK on a physical arm64 phone. That remains an explicit device-release gate. Android APKs in this run are debug-signed test artifacts; no persistent release keystore was configured.

### Measured G0 artifact sizes (commit a754256)

| Item | Bytes | Notes |
|---|---:|---|
| Linux executable | 372,392 | Stripped GTK4-linked executable |
| Linux tar.zst | 274,967 | Application payload; GTK remains a system runtime dependency |
| Arch pkg.tar.zst | 281,360 | Package metadata reports installed size 532.38 KiB; built with makepkg |
| Windows executable | 131,072 | PE executable |
| Windows portable ZIP | 354,743 | Includes executable, Vazirmatn font and license notices |
| Android arm64 debug APK | 1,270,380 | Test-only APK; debug signature is ephemeral |
| Android x86_64 emulator APK | 1,296,865 | Test-only emulator artifact |

### Initial process snapshots (not five-minute idle benchmarks)

- Windows runner, after approximately 3 seconds: working set 16,277,504 bytes; private bytes 2,289,664 bytes; process CPU time 0.046875 seconds.
- Linux Xvfb runner, after approximately 7 seconds: RSS 238,040 KiB and process-average CPU 11.9%. This is an early GTK startup snapshot and requires investigation; it is not settled idle usage.
- Android x86_64 emulator, at approximately 52 seconds system uptime: TOTAL PSS 36,996 KiB, TOTAL RSS 156,816 KiB, and one `top` sample showed 0.0% CPU. This is a startup snapshot, not an average over five idle minutes.

All these measurements describe the G0 feasibility shells, not the finished Payvand application. The Linux RSS figure includes shared GTK/GLib/Pango mappings; the next performance workflow records both RSS and PSS. No sub-10-MiB or near-zero-idle target is claimed as achieved.

GitHub Actions evidence and artifacts:
[Run 52590387020](https://github.com/srlky0088/payvand/actions/runs/52590387020).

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
