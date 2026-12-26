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

## First milestone
Do not scaffold the full product immediately. Complete Phase 0 first: prove Slint native builds on all five target families, prove encrypted PKCS#12 handling, prove PAdES signing and multi-signer incremental updates with a pure-Rust candidate, verify independently, and record actual binary/package sizes and resource measurements.

## Current status (Phase 0 in progress)

The Rust core workspace is scaffolded and builds/tests offline with the
standard library only: domain model, application use-cases and ports,
Persian localization/layout (ZWNJ-safe), identity/PKCS#12 policy,
public-only evidence manifests, metadata storage, and a diagnostic CLI.

```sh
cargo test --workspace
cargo run -p payvand-cli -- documents create --db /tmp/meta.json \
  --id demo-1 --title "قرارداد نمونه" --kind agreement \
  --participant "علی رضایی:signer"
cargo run -p payvand-cli -- documents list --db /tmp/meta.json
```

Slint GUI sources live in `apps/payvand-app/ui/`. The real Phase 0
adapters are wired behind feature flags (`payvand-app --features gui`,
`payvand-cli --features signing`: PKCS#12 create/import, PAdES
single/second-signer signing, verification, Persian PDF generation)
and proven by CI (five-target checks, Poppler `pdfsig` cross-check,
Arch `makepkg` clean-install smoke) — see
[docs/PHASE0_REPORT.md](docs/PHASE0_REPORT.md). Default builds without
those features still fail closed on signing; no capability is claimed
before it is measured. If crates.io is blocked
on your network, configure the mirror at
https://mirror.rasanegaar.com/guides/crates.html in your local
`~/.cargo/config.toml` (machine config, intentionally not committed).

## License

Payvand is free software under the **GNU General Public License
v3.0 only** (see [LICENSE](LICENSE)). Third-party components keep
their own licenses — see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)
and [docs/LICENSING.md](docs/LICENSING.md). The combined binary is
distributed under GPL-3.0 terms because Slint is taken under its
GPL-3.0-only option and `pdf_signer` under GPL-3.0-or-later.
