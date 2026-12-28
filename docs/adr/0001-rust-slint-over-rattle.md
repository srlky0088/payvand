# ADR-0001: Original Rust + Slint decision; do not adopt Rattle for Payvand

- Status: Superseded in part by ADR-0002 (2026-12-29); Rust core decision remains accepted
- Date: 2026-12-25
- Decision owners: Payvand project owner
- Scope: implementation language and GUI toolkit

## Context

Payvand requires production-oriented native builds for Windows, Linux (with Arch Linux first-class), macOS, Android, and iOS. It also handles private signing keys, untrusted PDFs, cryptographic signatures, and long-lived legal evidence. The UI must be compiled and native without WebView/browser runtimes.

The request to consider "Rattle" may refer to either:
1. Anthropic's `anthropics/rattle`: a Rust-like dependently typed programming language with contracts/proofs written in AnTT.
2. Rattle Native: a separate experimental desktop GUI project using TSX and a Rust runtime.

These are not equivalent products and neither is a mature cross-platform replacement for the existing Payvand stack.

## Evidence considered

### Anthropic Rattle
The upstream repository describes Rattle as a research preview, not maintained and not accepting contributions. It explicitly says it is not security audited and should not be used for production deployment or verification of untrusted/malicious code. The upstream security section says Rattle and AnTT have known holes and instructs users not to use them for production. It currently supports only x86-64 Linux, and the language and standard library are incomplete. Its proof boundary has important assumptions: the frontend lowering to MIR is trusted, the bootstrap depends on AnTT, FFI contracts are axioms, and its proofs do not cover the real processor/kernel environment fully.

Official sources:
- https://github.com/anthropics/rattle
- https://github.com/anthropics/rattle/blob/main/rattle/README.md
- https://github.com/anthropics/rattle/blob/main/AGENTS.md

### Rattle Native
The separate `rattlenative` crate describes itself as a native desktop app framework using TSX with a Rust runtime, and says its runtime is under active development and must be built from source. It is not evidence of production readiness or of Android/iOS support:
- https://crates.io/crates/rattlenative
- https://docs.rs/rattlenative/latest/rattlenative/

## Decision

Keep the Payvand production architecture:
- Rust stable, Edition 2024 for application/domain/security/PDF/storage/platform code.
- Slint + Rust for the compiled native GUI.
- No WebView, browser runtime, Tauri, Electron, HTML/CSS/JavaScript, or local HTTP server.
- Preserve the five-platform target matrix and Arch Linux first-class build.

Do not switch the application or its security-critical core to Anthropic Rattle or Rattle Native at this stage.

## Rationale

1. **Production risk:** Anthropic explicitly advises against production use due to known security holes and lack of security audit.
2. **Platform mismatch:** Anthropic Rattle's current compiler target is x86-64 Linux only, which excludes Windows, macOS, Android, and iOS.
3. **Incomplete ecosystem:** Rattle has an incomplete language/standard library and no normal package registry; adopting it would require replacing or bridging the existing Cargo/tooling ecosystem.
4. **FFI boundary:** Its own documentation says FFI contracts are axioms and the theorem does not cover resulting foreign code. Payvand necessarily relies on platform APIs, PDF libraries, renderers, and OS integration, so much of its security-relevant surface would remain outside the proof.
5. **GUI mismatch:** Rattle is a programming language, not a mature cross-platform GUI toolkit. Rattle Native is a separate experimental desktop project, not the required five-platform production GUI framework.
6. **Security depends on the whole system:** A formally checked language cannot automatically prove the correctness of cryptographic libraries, PDF parsing, UI consent, OS integration, signing key custody, or legal identity. Independent testing and audited dependencies remain necessary.

## Consequences

- Existing Rust + Slint constraints remain in force.
- Agent instructions explicitly prohibit opportunistic migration to Rattle/Rattle Native.
- We may revisit this ADR only after upstream production readiness, independent audit, complete support for all required targets, a credible package ecosystem, and successful Phase 0 PoCs.
- We can adopt formal-methods ideas now: explicit invariants, preconditions/postconditions, property-based tests, fuzzing, differential testing, and independent verification of security-critical workflows.

## Revisit criteria

A future proposal must demonstrate, not merely claim:
- maintained stable release and security audit;
- support for Windows, Linux, macOS, Android, and iOS (or a precise interoperable FFI story);
- complete compiler/language/library and reproducible toolchain;
- audited proof checker and sound end-to-end proof boundary;
- practical GUI and PDF/crypto library integration;
- reproducible builds and measured package/resource performance;
- no regression in interoperability, privacy, security, or Arch packaging.


## Supersession note (2026-12-29)

ADR-0002 supersedes the Slint GUI choice and the former five-platform GUI scope. Rust remains the application/domain/security core. The active UI targets are now Windows x86_64, Linux x86_64 (Arch first-class), and Android arm64-v8a, each with a platform-native front end. This document remains the historical record of why Rattle was not adopted; its decision not to use Anthropic Rattle or Rattle Native remains in force.
