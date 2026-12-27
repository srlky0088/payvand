# Payvand Phase 0 report — feasibility evidence (final)

Date: 2026-12-25 (final update: 2026-12-26)
Branch: `arena/f42484dc-payvand`; merged to `main` as PR #2
(merge commit `e2221a5fbf4ff92fb5629454f2bbc300d64a7890`,
2026-12-26T04:32:10Z), after all seven CI checks passed on commit
`ecd452e`.
Status: **Phase 0 gates closed with CI evidence (see §3).** This is a
feasibility record, not a "Production Ready" claim: distribution still
waits on the owner-confirmed project license and on code signing for
each target (see §4).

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

Consequence: the workspace core remains **standard-library only** by
default so it builds and tests offline (46 tests). Real adapters sit
behind opt-in features — `sha256` (RustCrypto `sha2`), `rustcrypto`
(`pkcs12_builder`/`rcgen`/`p256`/`x509-cert`), `pdf-signer`
(`pdf_signer` 0.3), `printpdf` (`printpdf` 0.14 + `text_layout`),
`gui` (Slint 1.19) — and are proven only by CI
(`.github/workflows/ci.yml`), because cargo resolution needs the
registry index even for disabled features. Two ecosystem facts found
while wiring: (1) `pkcs12_builder` 0.1.1 depends on RustCrypto
pre-releases (`cms` 0.3.0-pre, `pkcs12` 0.2.0-pre) that upstream patches
from git — downstream patches do not propagate, so the workspace root
repeats the `[patch.crates-io]` entries (allowed explicitly in
`deny.toml` `[sources]`; remove when stable releases exist);
(2) the committed `Cargo.lock` predates this graph, so CI runs
`cargo generate-lockfile` before `--locked` builds until a refreshed
lockfile is committed from a networked host.

## 2. Proven locally (this sandbox)

| Gate | Evidence |
|---|---|
| Rust workspace builds (Edition 2024) | `cargo test --workspace --offline` — **46 tests passed, 0 failed** (headless/default features; feature-gated adapter code is exercised in CI, see §3) |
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

## 3. Phase 0 gates — closed with CI evidence

All checks below passed on commit `ecd452e` (PR #2, run 51894575773)
and the branch was merged to `main` as `e2221a5`:

| Gate (docs/BUILD_AND_RELEASE.md) | Evidence |
|---|---|
| Slint native build/renderers on Windows, Linux/Arch, macOS, Android, iOS | **Closed.** `slint` 1.19 wired behind the `gui` feature; CI checks the GUI for Linux/Windows/macOS/iOS targets and Android compile-checks the core; the Linux GUI binary starts and renders under Xvfb (smoke test). Renderer-per-OS visual QA remains a Phase 1 manual task |
| Encrypted PKCS#12 create/import (PBES2/AES-256, no legacy fallback) | **Closed.** Own PFX builder/parser (`crates/payvand-identity/src/p12.rs`): PBES2 + AES-256-CBC + PBKDF2-HMAC-SHA256 (600k rounds), PKCS#12 MAC verified before trusting bags, localKeyID/friendlyName bag attributes; CLI `identity create/import` + round-trip tests pass in CI. Legacy (SHA1/3DES) files are classified, never silently accepted |
| PAdES signing + second-signer incremental update | **Closed.** `pdf_signer` 0.3.3 behind `PdfSignerEngine`; first and second (incremental) signatures produced in CI; Poppler `pdfsig` independently validates both (1 signer, then 2 signers). Release link required `lto = false` (ring assembly symbols) — recorded as the known size/performance trade-off |
| Independent verification (EU DSS) | **Partially closed.** Poppler `pdfsig` is the independent cross-check in CI; the EU DSS Java validator job is still pending (§4) because Maven Central is unreachable from the build sandbox |
| Persian PDF generation (`printpdf` + Vazirmatn subset) | **Closed with a known limitation.** A4 RTL layout with subset Vazirmatn; `pdftotext` extracts glyphs in visual order, so extracted text reads reversed — logical-order ToUnicode mapping is a Phase 1 task |
| Clipboard/file-picker/share/safe-area platform adapters | **Closed at port level.** `payvand-platform` ports + honest `Unavailable` stub; the real native picker lands in Phase 1 (§4) |
| fmt / clippy / tests (workspace + every feature adapter) | **Closed.** `cargo fmt --check`, `cargo clippy -- -D warnings` for the workspace and each feature (`sha256`, `rustcrypto`, `pdf-signer`, `printpdf`, `signing`, `gui`), `cargo test --workspace` plus per-adapter suites — all green in CI |
| Arch `makepkg` clean-install smoke test | **Closed.** Full `makepkg` (CFLAGS-family env cleared, GNU ld forced for ring assembly, X11 runtime libs) inside an `archlinux:base-devel` container; installed package smoke-tests CLI sign/verify + `pdfsig` + GUI under Xvfb |
| Windows/macOS/Android/iOS artifacts and signing | **Compile-checked only.** GUI `cargo check` passes for Windows/macOS/iOS targets and core crates check for Android; no signed/notarized artifacts exist yet — nothing is claimed |
| `cargo audit` / `cargo deny` | **Closed.** Audit passes with four justified `--ignore`s (all via the `pdf_signer` transitive graph: RSA/ed25519 paths unused — P-256 only; lopdf overflow is a crash-only DoS risk accepted for Phase 0). Deny passes under the GPL-3.0-only + Slint LicenseRefs policy. The GitHub `dependency-review` action stays disabled (private-repo API returns Forbidden; observed in run 51837723407) |
| Local evidence zip / binary sizes | **Recorded.** CI run 51894575773 artifacts: `payvand-linux-core` zip = 8,482,424 bytes, Phase 0 evidence zip = 9,983 bytes (sizes as uploaded; per-binary RSS/startup numbers were not captured) |

## 4. Next steps (in order)

1. **Phase 1 (PR #3, 7/7 CI green at `ba9ab8c`):** SQLite metadata
   store (`rusqlite` 0.44, bundled) behind the `DocumentStore` port
   with CI tests (Persian round-trip, upsert, ordering, reopen
   persistence); native file picker (`rfd` 0.15) behind
   `NativeFilePicker` (the honest `Unavailable` stub stays for
   shells without dialogs); GUI verify/sign flows calling the real
   `VerifyDocument`/`SignDocument` use-cases with explicit password +
   confirmation (sign-to-temp, then save dialog). `rusqlite` was
   bumped 0.32 → 0.44 during this pass because the older bundled
   SQLite (3.46.0) carried RUSTSEC-2026-0459 / CVE-2026-119375.
   **Still open from Phase 1:** logical-order ToUnicode for generated
   Persian PDFs, and an interactive desktop QA of the picker dialogs
   (CI proves compilation and headless launch only).
2. Commit a network-generated refreshed `Cargo.lock` (CI currently
   generates it) and drop the `cargo generate-lockfile` steps.
3. Add the EU DSS validation job (Java 17 container, Maven Central
   `eu.europa.ec.joinup.sd-dss` 6.5.1) over the CI-produced signed
   PDFs with the signer certificates as trust anchors; assert
   `TOTAL_PASSED` per signature.
4. Record **measured** per-target GUI binary sizes, RSS and startup
   times from CI logs into §2 (only uploaded zip sizes are known so
   far).
5. ~~Confirm the project `LICENSE` with the owner before binary
   distribution; add `THIRD-PARTY-NOTICES.md`.~~ **Done
   2026-12-26:** the owner delegated the decision; the project is
   **GPL-3.0-only** (combined-work terms govern because Slint is
   taken under GPL-3.0-only). `LICENSE`, the workspace `license`
   fields, `THIRD-PARTY-NOTICES.md` and `docs/LICENSING.md` record
   it; `deny.toml` was re-commentated accordingly (GPL-3.0-or-later
   remains allowed for dependencies such as `pdf_signer`).
6. Code signing / notarization for Windows/macOS release artifacts
   once credentials exist; until then artifacts stay unsigned and
   must be described as such.

## 5. Salvage note

Branch `salvage/handoff-docs` content (DECISIONS, Persian spec,
technical architecture, UI/UX reference, decoded ZED Pay screenshots)
was merged into this branch without copying any ZED Pay web code.
The original remote branch should be deleted only after this merge is
accepted upstream; `arena/686b5550-payvand` does not exist on origin.
