# Payvand

Payvand (پیوند) is an offline-first, native, cross-platform Rust application for creating, signing, exchanging, and verifying general-purpose electronic documents.

## Non-negotiable constraints
- Application and domain logic in **Rust**.
- Native compiled GUI using **Slint** + Rust; no WebView, Electron, Tauri, browser runtime, HTML, CSS, JavaScript, or local HTTP server.
- Targets: Windows, Linux (Arch Linux is release-critical), macOS, Android, and iOS.
- Offline by default: no mandatory account, central server, telemetry, cloud storage, or network connection.
- Documents are general-purpose: agreements, commitments, undertakings, requests, consents, declarations, notices, and other documents. Financial information is optional.
- Aim for a stripped application payload below **10 MiB per target** and near-zero idle CPU. Measure every artifact; never make unsupported size/performance claims.
- Reuse the visual language in the user-provided ZED Pay reference archive only. Do not copy its web application, source code, payment domain, or WebView implementation.

## Read before implementation
1. `AGENTS.md`
2. `docs/SPEC.md`
3. `docs/ARCHITECTURE.md`
4. `docs/SECURITY.md`
5. `docs/UI_UX.md`
6. `docs/BUILD_AND_RELEASE.md`
7. `docs/LICENSING.md`
8. `docs/REFERENCES.md`

## UI reference assets
The repository contains a committed [UI reference contact sheet](docs/ui-reference/ui-reference-overview.jpg), an asset guide (`docs/ui-reference/README.md`), and the complete extracted design specification and exact color/layout tokens in `docs/UI_UX.md`. The original desktop and mobile screenshots are supplied in the separate `Payvand_Agent_Handoff.zip` handoff bundle; provide that ZIP to the coding agent as a reference attachment when visual comparison is needed. The screenshots are visual references only. The Payvand app must not contain web UI code or a WebView.

## Status — v1.0.0

**First stable release (v1.0.1 added the Android APK; v1.0.2 bundles fonts, fixes Android startup, and ships a prebuilt Arch package).** All phases are complete: domain and
application core, PKCS#12 identities, PAdES signing (including
sequential multi-signer incremental signing), independent
verification with evidence bundles (embedded signer certificates),
Persian ZWNJ-safe PDF layout, and the native RTL Slint GUI —
desktop sidebar layout, mobile bottom navigation, Ctrl+K command
palette, keyboard-accessible controls with focus rings, dark/light
themes. Payvand is fully offline: no accounts, servers, telemetry
or network calls. See [CHANGELOG.md](CHANGELOG.md) for the full
feature list.

## Download

Release artifacts are published on the
[GitHub Releases page](https://github.com/srlky0088/payvand/releases):
Linux x86_64 (tar.zst), Windows x86_64 (ZIP) and macOS ARM64 (ZIP)
builds of `payvand-cli` and `payvand-app`, an Android arm64 APK
(test-signed in CI for sideloading via `adb install`), plus a
CycloneDX SBOM and `SHA256SUMS`. Arch Linux users can install the
prebuilt `payvand-linux-arch-x86_64.pkg.tar.zst` with `pacman -U`
(it registers Payvand in the application menu), or build from
[`packaging/arch/PKGBUILD`](packaging/arch/PKGBUILD) with `makepkg -si`.

> Platform code-signing certificates are not configured yet, so the
> downloadable binaries are **unsigned**. Verify them against
> `SHA256SUMS` before use (`docs/BUILD_AND_RELEASE.md` §8).

## Building from source

The Rust core workspace builds and tests offline. The GUI needs
the `gui` feature; real signing/verification adapters are in the
`signing` feature (`payvand-app --features signing`,
`payvand-cli --features signing`). Default builds without those
features fail closed on signing — no capability is claimed before
it is measured. CI proves five-target checks, a Poppler `pdfsig`
cross-check and the Arch `makepkg` clean-install smoke — see
[docs/PHASE0_REPORT.md](docs/PHASE0_REPORT.md).

```sh
cargo test --workspace
cargo run -p payvand-cli -- documents create --db /tmp/meta.json \
  --id demo-1 --title "قرارداد نمونه" --kind agreement \
  --participant "علی رضایی:signer"
cargo run -p payvand-cli -- documents list --db /tmp/meta.json
cargo run -p payvand-app --features signing
```

Slint GUI sources live in `apps/payvand-app/ui/`. If crates.io is
blocked on your network, configure the mirror at
https://mirror.rasanegaar.com/guides/crates.html in your local
`~/.cargo/config.toml` (machine config, intentionally not committed).

## License

Payvand is free software under the **GNU General Public License
v3.0 only** (see [LICENSE](LICENSE)). Third-party components keep
their own licenses — see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)
and [docs/LICENSING.md](docs/LICENSING.md). The combined binary is
distributed under GPL-3.0 terms because Slint is taken under its
GPL-3.0-only option and `pdf_signer` under GPL-3.0-or-later.
