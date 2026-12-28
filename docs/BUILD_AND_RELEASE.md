# Payvand — Build, performance, Arch package, GitHub Releases

## 1. Target matrix
| OS | Target | Release |
|---|---|---|
| Arch Linux | x86_64 GNU/Linux | native pkg.tar.zst via makepkg — critical |
| Generic Linux | x86_64 GNU/Linux | tar.zst with declared system-library dependencies |
| Windows | x86_64 MSVC | portable ZIP and/or MSI |
| macOS | Apple Silicon; Intel if feasible | signed/notarized app/DMG or ZIP |
| Android | arm64-v8a | APK and AAB; split ABI when appropriate |
| iOS | arm64 device | IPA/Xcode archive with Apple credentials; simulator build for CI |

Do not label Ubuntu-built binaries as Arch packages. Arch package must be built and verified in an Arch environment.

## 2. Size target
Target: <10 MiB for stripped native executable/payload wherever feasible. Report separately:
- stripped executable/native libraries;
- packaged app size;
- compressed download size;
- OS-provided/shared dependencies;
- bundled assets/fonts/icons.

Do not imply a signed iOS IPA including metadata is <10 MiB unless measured. iOS packaging/signing differs from a desktop binary.

If over budget, use cargo-bloat or equivalent, feature tree, linker map, assets report, runtime dependency inspection. Remove unnecessary features/renderers/fonts. Never remove cryptography, validation, Persian shaping, or required target support to hit a vanity limit.

## 3. Cargo release profile candidate
[profile.release]
opt-level = "s"
lto = "thin"
codegen-units = 1
strip = "symbols"
debug = 0
incremental = false
panic = "abort"

Benchmark opt-level z and fat LTO separately. Do not assume Native AOT exists or is useful for Rust. Use static/dynamic linking intentionally. Do not use UPX by default.

Use default-features = false where practical; enable only required Slint renderer/backend and PDF features. Inspect cargo tree -e features. Pin toolchain and Cargo.lock.

## 4. Performance budgets (provisional; measure and report)
- idle CPU <0.1% of one core averaged over five minutes, excluding OS compositor;
- zero network calls at idle/startup;
- desktop idle RSS target <50 MiB without PDF loaded;
- mobile idle memory target <60 MiB where meaningful;
- cold first window target <1 s on a defined baseline machine;
- no UI freeze during large PDF parsing, hashing, signing, or preview;
- bounded worker threads and page cache.
Publish exact hardware, OS, artifact, renderer, cold/warm condition, PDF size/pages, and measurement method. These are goals, not universal guarantees.

## 5. Arch Linux — first-class
- Build on Arch runner/container/VM in GitHub Actions.
- Generate PKGBUILD, .SRCINFO, .pkg.tar.zst via makepkg.
- Declare exact runtime depends, optional depends, license, provides/conflicts.
- Inspect dynamic dependencies using ldd/readelf/objdump; test clean install.
- Support X11 and Wayland where selected Winit/Slint config allows.
- No GTK/Qt/Java/Node/Electron/browser runtime requirement unless an explicitly documented native integration requires one; prefer portal or minimal dependency.
- Ship executable, .desktop, icon, license/notices, required assets.
- No daemon, service, autostart, or background agent.
- Test clean Arch plus an Arch-based desktop such as Manjaro/Mabox.

## 6. GitHub workflows
.github/workflows/
  ci.yml
  cross-platform-build.yml
  release.yml
  security.yml
  dependency-review.yml

PR CI:
- cargo fmt --all -- --check
- cargo clippy --workspace --all-targets -- -D warnings
- cargo test --workspace --locked
- cargo check for target-specific crates
- cargo audit
- cargo deny check
- license/notice check
- PDF/crypto/RTL/interop tests
- native Linux build
- Arch package smoke test
- no WebView/browser dependency check
- size regression report

Release:
- tag vMAJOR.MINOR.PATCH;
- protected tags only;
- full test suite;
- build all platform artifacts;
- SHA256SUMS, SPDX/CycloneDX SBOM, license notices, changelog;
- sign artifacts where supported;
- upload to private GitHub Release.

Security:
- pin third-party Actions by full commit SHA;
- least privilege GITHUB_TOKEN;
- no secrets in PR/fork builds;
- protected release environment for signing;
- never echo secrets;
- never execute unverified remote scripts.

## 7. Arch GitHub Actions job
Use a pinned Arch Linux container image or controlled Arch VM runner. Install pinned build dependencies. Run makepkg --syncdeps --cleanbuild --clean --noconfirm, namcap PKGBUILD, namcap package, clean install/smoke test, upload .pkg.tar.zst and .SRCINFO.

Arch is rolling: record image digest/package versions; run update compatibility separately.

## 8. Platform signing
- Windows signing requires a configured code-signing certificate.
- macOS distribution outside local development requires Apple Developer signing/notarization credentials.
- Android signing uses protected upload keystore secrets; never commit.
- iOS signed device IPA/App Store archive requires Apple certificate, provisioning profile, bundle ID, and protected secrets. Without these, build/test unsigned artifacts only and state that no distributable signed IPA exists.

## 9. Clean install smoke tests
Arch clean VM/container; Linux clean environment; Windows clean VM; macOS supported clean OS; Android arm64 emulator and device; iOS simulator and physical device when signing secrets/device exist. Each test must launch app and complete P12 import, sample sign, and verify where platform capability allows.

## 10. Release outputs
payvand-linux-arch-x86_64.pkg.tar.zst
payvand-linux-x86_64.tar.zst
payvand-windows-x86_64.zip
payvand-macos-aarch64.dmg (when signed)
payvand-android-arm64.apk
payvand-android.aab
payvand-ios-arm64.ipa (only when correctly signed)

Every release contains checksums, SBOM, license report, changelog, supported OS versions, install steps, measured size/dependency report.

Status as of v1.0.2 (2026-12-28): the Release workflow publishes
`payvand-linux-x86_64.tar.zst`, `payvand-windows-x86_64.zip`,
`payvand-macos-aarch64.zip`, `payvand-android-arm64.apk` and the
prebuilt Arch package `payvand-linux-arch-x86_64.pkg.tar.zst`
(+ `.SRCINFO`), each with a `.sha256` file, a combined
`SHA256SUMS`, and the CycloneDX SBOM. The Android build is
additionally launch-smoke-tested on an emulator in CI (process
liveness + screenshot evidence). The APK is built with cargo-apk from the
`[package.metadata.android]` table in `apps/payvand-app/Cargo.toml`
(generated NativeActivity manifest; `android_main` verified in the
packaged `.so` during CI) and signed with a throwaway key generated
per release build — sideload-testable via `adb install`, not a
Play Store upload signature (a new key per release also means
uninstalling the previous build before updating). An AAB needs the
Gradle/cargo-ndk route with a real upload key. iOS remains
compile-checked only (simulator target in CI): a distributable IPA
needs an Xcode project plus the signing identity/provisioning of
§8, and none is claimed. Desktop artifacts are unsigned (§8).

## 11. Cutting a release

1. Bump `version` in the workspace `Cargo.toml`, every `payvand-*`
   package `version` in `Cargo.lock`, and `pkgver` in
   `packaging/arch/PKGBUILD` to the same `X.Y.Z`.
2. Add the `CHANGELOG.md` entry for `X.Y.Z`.
3. Land it via PR with the full CI matrix green (fmt/clippy/test,
   Arch smoke, Windows/macOS GUI checks, cross-platform checks).
4. Tag the merge commit and push the tag:
   `git tag vX.Y.Z <merge-commit> && git push origin vX.Y.Z`.
5. The Release workflow builds the platform artifacts + SBOM,
   assembles `SHA256SUMS`, and publishes the GitHub Release.
6. Verify the published assets and checksums before announcing.
   Artifacts stay unsigned until platform signing secrets exist
   (§8); never describe them as signed.
