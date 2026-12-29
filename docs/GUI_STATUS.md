# Payvand GUI and release status

**Current stage:** G0 native feasibility implementation  
**Active targets:** Windows x86_64, Linux x86_64 / Arch Linux, Android arm64-v8a

The G0 applications are thin feasibility shells:
- Linux: GTK 4 window, Persian entry, Rust localization call and native file chooser.
- Windows: Win32 window, native controls, DPI-awareness request and common file chooser.
- Android: Java Activity/Views, Persian input, SAF picker, and a real JNI call into the Rust localization crate.

G0 does not constitute a complete Payvand GUI. It does not yet expose the full document, identity, signing, verification, trust-contact, or evidence workflows.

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
- Five-minute idle CPU, memory, startup and whole-package size measurements.
- Security, license, dependency, SBOM, checksum and release review.

No production GitHub Release should be published while this document says G0.
