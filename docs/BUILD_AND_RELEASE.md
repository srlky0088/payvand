# Payvand — Native GUI Build and Release Guide

**Current scope:** Windows x86_64, Linux x86_64 (Arch Linux release-critical), Android arm64-v8a. macOS/iOS are deferred.

This document describes the intended GUI/release pipeline. Do not report a release as available until the application and packaging files have actually been implemented, built and tested.

## 1. Build-tool prerequisites vs application runtime

Keep these categories separate.

| Target | Build/CI tools | End-user runtime |
|---|---|---|
| Linux | Rust stable, pkg-config, GTK 4 development package, C build tools used by Cargo dependencies | GTK 4 and its transitive system libraries |
| Arch | Arch Linux, base-devel, Rust/Cargo, pkgconf, gtk4 headers | Arch dependency packages, at minimum gtk4 |
| Windows | Rust MSVC target, Visual Studio Build Tools/Windows SDK on builder | Windows system APIs; no .NET, WebView2 or Windows App Runtime |
| Android | JDK supported by pinned AGP, Gradle wrapper, Android SDK platform/build tools, pinned NDK, Rust target, cargo-ndk | Android platform framework plus the packaged Rust arm64 shared library |

A user must not have to install Rust, JDK, Gradle, Android SDK/NDK, pkg-config or a C compiler to run a released application.

## 2. Cargo targets and application packages

Planned package names (keep consistent once created):

| Package | Cargo/Gradle target | Output |
|---|---|---|
| Linux GUI | payvand-linux, x86_64-unknown-linux-gnu | target/release/payvand |
| Windows GUI | payvand-windows, x86_64-pc-windows-msvc | payvand.exe |
| Android bridge | payvand-android-bridge, aarch64-linux-android | libpayvand_android_bridge.so |
| Android shell | Gradle :app | APK with arm64-v8a native library |

Keep the existing CLI available as a diagnostic/developer tool unless the owner explicitly decides otherwise. Do not substitute the CLI for the GUI release.

## 3. Local build commands

These commands become valid after the corresponding app/bridge packages are implemented. Do not add fake package stubs merely to make commands appear to exist.

### Linux

~~~bash
sudo pacman -S --needed rust cargo gtk4 pkgconf base-devel
pkg-config --modversion gtk4
cargo build --release --locked -p payvand-linux
~~~

On Debian/Ubuntu builders use the distro's GTK 4 development package and pkg-config. The executable is dynamically linked; inspect with:

~~~bash
file target/release/payvand
readelf -d target/release/payvand
ldd target/release/payvand
~~~

Do not bundle GTK/GLib into the application tarball.

### Arch package

Build inside a real Arch Linux environment:

~~~bash
sudo pacman -Syu --needed base-devel rust cargo gtk4 pkgconf
cd packaging/arch
makepkg --syncdeps --cleanbuild --force
~~~

The exact commands may evolve with the PKGBUILD, but the release artifact must be made by makepkg in Arch, as a non-root builder. Never rename an Ubuntu/Debian package or binary to look like an Arch package.

The PKGBUILD must:
- declare accurate runtime depends (at least gtk4; verify with ldd and namcap);
- build the GUI against the committed Cargo.lock using --locked;
- install the application to /usr/bin;
- install a desktop entry, icon and license/notices;
- avoid daemons, services, autostart and privileged helpers;
- not download prebuilt opaque binaries;
- make network source/checksum policy explicit and reproducible.

Run namcap on the produced package and perform a clean install/uninstall test in an Arch VM/container. Test again on current Arch and the user's Mabox/Manjaro environment where possible.

### Windows

Build on a Windows runner with the MSVC Rust target and Windows SDK:

~~~powershell
rustup target add x86_64-pc-windows-msvc
cargo build --release --locked -p payvand-windows --target x86_64-pc-windows-msvc
~~~

Package the executable, license, third-party notices and concise installation/readme text into a portable ZIP. Prefer OS-provided DLLs; inspect PE imports and do not include arbitrary DLLs copied from the build machine. If a tested installer is later added, it is an additional artifact, not a prerequisite for the first portable release.

### Android arm64-v8a

Pin the JDK, Android Gradle Plugin, Gradle wrapper, compileSdk/build-tools and NDK versions in project files. Use cargo-ndk or an equivalently pinned build helper to build the Rust JNI cdylib for aarch64-linux-android. The resulting library must be copied into the app's jniLibs/arm64-v8a directory or supplied through an equivalent reproducible Gradle task.

Typical build sequence:

~~~bash
rustup target add aarch64-linux-android
cargo ndk -t arm64-v8a -o apps/payvand-android/app/src/main/jniLibs \
  build --release --locked -p payvand-android-bridge
cd apps/payvand-android
./gradlew --no-daemon --stacktrace :app:assembleRelease
~~~

Use compileSdk/targetSdk 36 for the initial implementation, re-check official Android policy before every release, and retain minSdk 26 unless device testing justifies a different floor. The current Google Play policy published for 31 August 2026 requires new apps and updates to target Android 16 / API 36 or newer.

Build only arm64-v8a initially. Do not include x86/x86_64/armeabi-v7a ABIs without a product requirement and test coverage.

### Android signing

A production APK needs a persistent project release keystore. Store the keystore and passwords only in protected GitHub Actions secrets/environment, never in the repository or ordinary artifacts.

Suggested secret names:
- ANDROID_KEYSTORE_BASE64
- ANDROID_KEYSTORE_PASSWORD
- ANDROID_KEY_ALIAS
- ANDROID_KEY_PASSWORD

If secrets are unavailable, build an explicitly labelled unsigned APK artifact for review only. Do not label it as a production-installable release and do not create a new debug key on every workflow run. A stable signing identity is required for seamless upgrades.

## 4. Release files

Initial release set:

| File | Meaning |
|---|---|
| payvand-linux-x86_64.tar.zst | Linux executable + desktop entry/icon/docs; GTK remains a declared system dependency |
| payvand-<version>-x86_64.pkg.tar.zst | Real Arch package built with makepkg |
| payvand-windows-x86_64.zip | Windows portable application |
| payvand-android-arm64-v8a.apk | Signed release APK when signing secrets are configured |

Do not describe the generic Linux archive as universal across all distributions. State its build baseline, tested distributions and required GTK/GLib ABI.

Every release also includes:
- SHA256SUMS and per-artifact hashes;
- SPDX or CycloneDX SBOM;
- direct and transitive dependency/license report;
- source commit SHA, Rust/Gradle/NDK/SDK versions and build environment;
- changelog/release notes;
- executable, compressed package and installed payload sizes;
- runtime dependency list;
- test matrix listing built, installed, launched and physically tested targets separately.

## 5. GitHub Actions layout

Implement workflows in small increments:

### ci.yml
On pull_request and push to main:
- cargo fmt --all -- --check;
- cargo clippy --workspace --all-targets --locked -- -D warnings;
- cargo test --workspace --locked and feature adapter tests;
- Linux GUI compile and headless smoke where reliable;
- Windows GUI compile/test on windows-latest;
- Android Java/Gradle lint and Rust bridge build;
- license/dependency/security checks;
- ensure forbidden UI runtimes are not introduced.

### build-release.yml
On a trusted v* tag and manual dispatch:
- Linux release build and tar.zst package;
- Arch job in a real Arch Linux image/container, invoking makepkg as non-root;
- Windows release build and portable ZIP;
- Android arm64 Rust cdylib + Gradle APK build and optional protected signing;
- collect artifacts, generate checksums/SBOM/notices, and attach to GitHub Release.

### security.yml
On schedule and pull requests:
- cargo audit / cargo deny or equivalent;
- dependency review;
- license allow/deny checks;
- secret scanning;
- workflow permission and action-pin checks;
- build provenance or attestations when supported.

Do not start all platform release workflows before their corresponding smoke tests exist.

## 6. GitHub Actions security requirements

- Pin every third-party action to a full commit SHA and include a comment naming the upstream action/version.
- Set least privilege at workflow/job level. CI jobs normally need contents: read only.
- Only a protected release job may receive contents: write.
- No release secrets in pull_request from forks or untrusted branches.
- Use a protected release environment for Android signing.
- Do not echo secrets or write them to logs.
- Do not run untrusted PR code in a privileged workflow.
- Use concurrency cancellation for superseded CI jobs.
- Keep dependency downloads locked/cached without making caches a trust boundary.
- Generate artifacts from the tagged commit, not from an unreviewed working tree.

## 7. Size and runtime reporting

The 10 MiB objective is a preferred target, not a hard correctness requirement. Record separately:
- stripped PE/ELF/native .so bytes;
- ZIP/tar.zst/APK download bytes;
- installed application payload;
- operating-system shared libraries not included in the payload;
- Android DEX/resources/arm64 .so contribution;
- peak and steady-state memory;
- idle CPU over five minutes after startup settling;
- cold-start time with hardware/OS details.

Do not use UPX by default. Do not disable cryptographic checks, PDF limits, RTL support, accessibility or error handling to lower size. If GTK's system libraries are large, report them as runtime dependencies rather than pretending they are part of the app payload or trying to statically duplicate them.

## 8. Release acceptance checklist

- [ ] Core test suite passes unchanged.
- [ ] GUI tests and platform-specific smoke tests pass.
- [ ] Persian RTL, mixed BiDi and Vazirmatn are tested on each OS.
- [ ] Actual screenshots are reviewed for each platform and responsive size.
- [ ] Windows install/launch/uninstall or portable launch tested.
- [ ] Linux tarball tested on declared baseline.
- [ ] Arch package built by makepkg and installed in a clean Arch environment.
- [ ] Android APK installed/launched on arm64 emulator and a physical device.
- [ ] Android APK signature verified and upgrade path tested, when signed.
- [ ] No internet request occurs at startup.
- [ ] No unnecessary permissions, background service or autostart.
- [ ] Dependencies and licenses documented.
- [ ] SHA256SUMS and SBOM validate.
- [ ] Size/CPU/RAM/startup measurements attached.
- [ ] Known limitations stated; no untested platform represented as complete.
