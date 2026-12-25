# Payvand

Payvand (پیوند) is an offline-first, native, cross-platform Rust application for creating, signing, exchanging, and verifying general-purpose electronic documents.

## Non-negotiable constraints
- Application and domain logic in **Rust**.
- Native compiled GUI using **Slint** + Rust; no WebView, Electron, Tauri, browser runtime, HTML, CSS, JavaScript, or local HTTP server.
- Targets: Windows, Linux (Arch Linux is release-critical), macOS, Android, and iOS.
- Offline by default: no mandatory account, central server, telemetry, cloud storage, or network connection.
- Documents are general-purpose: agreements, commitments, undertakings, requests, consents, declarations, notices, and other documents. Financial information is optional.
- Aim for a stripped application payload below **10 MiB per target** and near-zero idle CPU. Measure every artifact; never make unsupported size/performance claims.
- Reuse the visual language in the supplied ZED Pay reference archive only. Do not copy its web application, source code, payment domain, or WebView implementation.

## Read before implementation
1. `AGENTS.md`
2. `docs/SPEC.md`
3. `docs/ARCHITECTURE.md`
4. `docs/SECURITY.md`
5. `docs/UI_UX.md`
6. `docs/BUILD_AND_RELEASE.md`
7. `docs/LICENSING.md`

The complete agent handoff bundle also includes the four UI reference screenshots and expanded Persian documentation. Extract the supplied `Payvand_Agent_Handoff.zip` at the repository root before implementation so `docs/ui-reference/` is present.

## First milestone
Do not scaffold the full product immediately. Complete Phase 0 first: prove Slint native builds on all five target families, prove encrypted PKCS#12 handling, prove PAdES signing and multi-signer incremental updates with a pure-Rust candidate, verify independently, and record actual binary/package sizes and resource measurements.
