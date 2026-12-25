# Payvand Phase 0 report — feasibility evidence and open gates

Date: 2026-12-25
Branch: `arena/f42484dc-payvand`
Status: **Phase 0 partially proven locally; production gates open.**
Nothing in this report may be read as "Production Ready" or as a claim
that PAdES signing or the Slint GUI works on any target yet.

## 1. Environment used for local evidence

- Debian 12 (bookworm), x86_64, sandbox with restricted outbound network.
- Rust obtained through the npm registry packages
  `@toolchain-bin/{rustc,cargo,rust-std,rustfmt}-1.99.0-x86_64-unknown-linux-gnu`
  because `static.rust-lang.org`, `crates.io`, and `deb.debian.org` are
  unreachable from the sandbox. `rustc 1.99.0 (b940084d7 2026-09-28)`.
- crates.io access re-checked from the sandbox: `https://index.crates.io`
  and `https://crates.io` return connection failures (HTTP 000 / TLS
  `SSL_ERROR_SYSCALL`). The user-provided mirror
  `https://mirror.rasanegaar.com/` (crates guide: configure
  `~/.cargo/config.toml` with a `[source.rasanegaar]` replacement and/or
  `RUSTUP_DIST_SERVER=https://mirror.rasanegaar.com/rustup`) is likewise
  unreachable from this sandbox IP (TLS handshake reset). It remains the
  recommended route on a workstation inside Iran; it is **not** committed
  as machine config in this repo.

Consequence: the workspace core is deliberately **standard-library only**
so it builds and tests offline. External adapters (Slint, `pdf_signer`,
`printpdf`, `sha2`/PKCS#12 stack, `rusqlite`) are gated behind the CI
jobs in `.github/workflows/ci.yml` and must not be reported as proven
until those jobs pass with locked dependencies.

## 2. Proven locally (this sandbox)

| Gate | Evidence |
|---|---|
| Rust workspace builds (Edition 2024) | `cargo test --workspace --offline` — **45 tests passed, 0 failed** (domain 9, application 4, crypto 4, localization 4, identity 5, pdf 2, pdf-create 4, platform 2, storage 6, evidence 3, CLI unit 3, CLI e2e 1 — exact per-crate counts in test output) |
| Formatting applied | `rustfmt --edition 2024` over all sources (`cargo fmt` subcommand itself is unavailable in the npm-assembled toolchain; CI runs `cargo fmt --all -- --check`) |
| Release binaries built | `cargo build --release --offline` finished; stripped due to release profile (`strip = "symbols"`) |
| `payvand-cli` size | 398,280 bytes = **0.38 MiB** |
| `payvand-app` (headless core) size | 324,552 bytes = **0.31 MiB** |
| Cold startup (`version` command) | avg **1.5 ms**, min 1.3 ms, max 2.0 ms over 10 runs (short-lived CLI process; not a GUI first-window measurement) |
| Peak child RSS | ≈ **10.2 MiB** (`ru_maxrss` of spawned children; includes process-spawn overhead — indicative only, not an idle-GUI RSS claim) |
| Persian document flow | CLI created a Persian agreement document with a signer participant, listed it, and printed the laid-out text (title, kind, participants with Persian role label, body) — see `apps/payvand-cli/tests/cli.rs` |
| ZWNJ-safe wrapping | Unit tests prove words containing ZWNJ (نیم‌فاصله) are never split and lines respect width |
| Evidence manifest | Canonical JSON produced by CLI; malformed hashes rejected; no secret-bearing fields exist in the type |
| Verification honesty | Domain tests prove unknown/unavailable/not-checked revocation ⇒ `Incomplete`, never `Verified`; invalid CMS ⇒ `Failed` |
| Signing confirmation | Use-case tests prove signing is refused on revision-hash or identity mismatch, and refused when post-sign re-validation fails |

These sizes are for the **headless core binaries only**. They must never
be quoted as the size of the Slint application, an Arch package, or any
mobile artifact.

### GitHub Actions evidence (PR #1, branch `arena/f42484dc-payvand`)

All six checks green on the PR (runs 51838751226 / 51838751292):

- `fmt / clippy / test (Linux)` — pass: `cargo fmt --check`,
  `cargo clippy -- -D warnings`, `cargo test --locked`, release build.
- `Phase 0 target builds` — pass: `cargo check` of the nine core crates
  for `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`,
  `aarch64-apple-darwin`, `aarch64-linux-android`, `aarch64-apple-ios`.
  This proves the pure-Rust core compiles for every target family; it
  does **not** prove GUI/native builds (no Slint/PDF deps wired yet).
- `Arch package smoke build` — pass: core release build inside an Arch
  Linux container plus PKGBUILD/desktop/icon presence checks. Full
  `makepkg` from a tagged tarball remains a release gate.
- `cargo audit` — pass (pinned prebuilt `cargo-audit` binary;
  the `rustsec/audit-check` action hung fetching the advisory DB and
  was replaced).
- `cargo deny (licenses / bans / sources)` — pass with the minimal
  schema in `deny.toml` (GPL-3.0-or-later provisional per ADR-0009).

## 3. Not proven — Phase 0 gates still open

| Gate (docs/BUILD_AND_RELEASE.md) | State |
|---|---|
| Slint native build/renderers on Windows, Linux/Arch, macOS, Android, iOS | **Open.** `.slint` sources exist (`apps/payvand-app/ui/`) but no `slint` crate dependency is wired yet; CI `phase0-gates` job checks core crates for all five target families |
| Encrypted PKCS#12 create/import (PBES2/AES-256, no legacy fallback) | **Open.** Policy layer done (`payvand-identity`); real PKCS#12/X.509 adapter pending |
| PAdES signing + second-signer incremental update | **Open.** `UnavailablePdfEngine` fails closed; `pdf_signer` candidate must pass audit + interop in CI |
| Independent verification (EU DSS) | **Open.** Requires signed fixtures from the real adapter |
| Persian PDF generation (`printpdf` + Vazirmatn subset) | **Open.** Text layout done in `payvand-pdf-create`; PDF encoding/shaping gate pending |
| Clipboard/file-picker/share/safe-area platform adapters | **Open.** Ports + unavailable stub done |
| Clippy in sandbox | **Passed locally** after installing `clippy-driver` from the same npm toolchain packages (`cargo clippy --workspace --all-targets -- -D warnings`, zero warnings); CI runs the same gate |
| Arch `makepkg` clean-install smoke test | **Open.** PKGBUILD/desktop/icon authored; CI smoke-builds core in an Arch container; full makepkg belongs to the release job on a tagged tarball |
| Windows/macOS/Android/iOS artifacts and signing | **Open.** No credentials in sandbox; nothing signed or claimed |
| `dependency-review` action | **Disabled.** GitHub dependency-graph diff API returns Forbidden for this private repository (observed in CI run 51837723407); `cargo deny` covers licenses/bans/sources meanwhile |

## 4. Next steps (in order)

1. On a machine with crates.io (or the rasanegaar mirror) access, add
   locked dependencies behind the existing ports: `slint` (Winit
   backend, renderer minimal per target), RustCrypto `sha2`/`p256`/
   `x509-cert`/`pkcs12` (verify exact crates/licenses), `pdf_signer`,
   `printpdf` (`text_layout`), `hayro` (preview only, optional),
   `rusqlite` (bundled off, minimal features). Regenerate `Cargo.lock`,
   run `cargo audit` + `cargo deny check`, update `THIRD-PARTY-NOTICES.md`.
2. Make CI green: fmt, clippy `-D warnings`, tests, five-target
   `cargo check`, then real per-target GUI builds; record **measured**
   sizes/RSS/startup per target in this report.
3. Phase 0 crypto/PDF PoC in CI: create ECDSA P-256 identity → export
   modern-encryption P12 → sign sample PDF → append second signature
   incrementally → re-validate all → verify independently with EU DSS;
   publish fixtures and results.
4. Replace `UnavailablePdfEngine`/stub picker/`UnavailableHasher` with
   the gated adapters; keep fail-closed behavior on any unsupported PDF.
5. Font: bundle Vazirmatn only after license verification + subsetting;
   test shaping with printpdf fixtures (ZWNJ, ی/ک Arabic forms, Latin).
6. Arch: run `makepkg` in Arch CI from the tagged tarball, `namcap`
   checks, clean-install smoke test; only then emit `.pkg.tar.zst`.
7. Confirm the project `LICENSE` with the owner (provisional
   GPL-3.0-or-later per ADR-0009) before any binary distribution.

## 5. Salvage note

Branch `salvage/handoff-docs` content (DECISIONS, Persian spec,
technical architecture, UI/UX reference, decoded ZED Pay screenshots)
was merged into this branch without copying any ZED Pay web code.
The original remote branch should be deleted only after this merge is
accepted upstream; `arena/686b5550-payvand` does not exist on origin.
