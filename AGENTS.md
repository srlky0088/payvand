# Payvand — mandatory instructions for coding agents

Build Payvand (پیوند), a private-by-default native cross-platform app for creating, signing, exchanging, and verifying general documents. These instructions override older DCS, .NET, Avalonia, React, Tauri, Electron, WebView, or web-stack instructions.

## Hard constraints
- Use Rust for all application, domain, security, PDF, storage, and platform logic.
- GUI: Slint with Rust. Slint UI declarations are compiled into the native application. This is not HTML, CSS, JavaScript, or a browser.
- Forbidden: WebView, Electron, Tauri, browser runtime, HTML/CSS/JavaScript, local HTTP server, Node, Python, .NET, Qt, or a heavy managed runtime.
- **Do not migrate Payvand to Anthropic Rattle or Rattle Native.** ADR-0001 documents the evidence and decision. Reconsider only through a new ADR and after every revisit criterion in that document is proven.
- Targets: Windows, Linux (Arch Linux is release-critical), macOS, Android arm64, iOS arm64.
- Use native OS window/event integration and native file/document pickers, lifecycle, share sheets, safe areas, and menus through platform adapters where feasible.
- Slint controls are custom-rendered rather than literally Win32/GTK/AppKit/UIKit widgets. Be truthful about that trade-off. The app is a compiled native executable with no WebView.
- Offline by default: no mandatory account, central server, telemetry, cloud storage, daemon, or startup network activity.
- Size goal: stripped executable/application payload below 10 MiB per platform where achievable. Measure; never fake the metric or remove security/platform support to meet it.
- Idle CPU near zero: event-driven UI, no polling loops, permanent network client, or looping animation.

## Product scope
Document is the core object, not payment or finance. Support agreements/contracts, commitments/undertakings, requests, consents, declarations, notices, minutes, and user-defined types. Financial sections are optional extensions only.

## Required UI reference
Follow docs/UI_UX.md and the supplied design screenshots:
- near-black background, dark charcoal surfaces, thin borders;
- emerald accent #24EA87;
- Vazirmatn and Persian-first RTL;
- compact forms/cards, right-side desktop navigation;
- floating rounded mobile bottom navigation and More sheet;
- status pills, dialogs, restrained transitions, light theme.
Reuse visual language only. Do not copy ZED Pay's donation/payment domain or React/HTML/CSS/JavaScript implementation.

## Security rules
- Use standard PKCS#12, X.509, CMS, PAdES, RFC 3161, OCSP/CRL formats as applicable. Never invent cryptographic algorithms or signature formats.
- Self-signed certificate names are self-asserted; they do not prove civil identity.
- Never store plaintext private keys or passwords on disk, in logs, reports, QR, PDF, evidence bundles, or CI artifacts.
- Never write decrypted key material to a temporary file.
- A P12 password is not protection against malware running as the same user; disclose this.
- Verify and report document integrity, CMS signature validity, signer identity/trust, certificate chain/revocation, timestamp, and later PDF revisions separately.
- Unknown/unavailable/not checked must never be shown as valid.
- Use incremental PDF updates for additional signatures and re-validate all earlier signatures.
- Never destructively rewrite, flatten, or rasterize signed PDFs.
- Treat imported PDFs as hostile: impose file/page/object/decompression/recursion/memory/time limits. Never execute PDF JavaScript or fetch external resources automatically.
- Never promise zero vulnerabilities, unhackable software, or universal legal enforceability.

## Engineering
- Inspect repository and docs before editing.
- Phase 0 feasibility gates in docs/BUILD_AND_RELEASE.md are mandatory before broad scaffolding.
- Pin stable Rust toolchain, Edition 2024, Cargo.lock, explicit features, small dependencies, reproducible release settings.
- No crypto, ASN.1, CMS, X.509, PKCS#12, ByteRange, or PAdES primitives written from scratch.
- Domain crates must not depend on Slint, PDF engine, SQLite, OS APIs, or network.
- UI files contain presentation only; use Rust use-cases/ViewModels for business logic.
- Avoid unsafe outside isolated FFI/platform adapters. Every unsafe block needs SAFETY comment, review, and tests.
- All CPU-heavy PDF/hash/crypto tasks run off UI thread using a bounded worker pool.
- No Tokio/async runtime unless a measured feature requires it.
- Pin GitHub Actions by full commit SHA; use least-privilege permissions.
- Keep repository private. Use feature branches and PRs; never force-push or rewrite main.
- Record architecture deviations as ADRs.

## Required phases
0. Prove native Slint builds/renderers on Windows, Linux/Arch, macOS, Android, iOS; prove encrypted P12; prove PAdES signing and second-signature incremental update; independently verify; measure size, CPU, RSS, startup.
1. Establish Cargo workspace/domain.
2. Identity/P12/key handling and fingerprint QR exchange.
3. General document create/import and Persian PDF generation.
4. PAdES single/multi-signature workflow.
5. Detailed local verification and evidence bundle.
6. UI/UX parity and accessibility.
7. GitHub Actions, Arch package, platform packaging, security hardening, releases.

## Definition of done
A milestone is complete only when locked build, fmt, clippy, unit/integration tests, PDF interoperability, security tests, RTL tests, target build, clean-environment smoke test, artifact size report, dependency/license report, SBOM, and updated docs pass. Never mark a stub or untested platform complete.
