# Payvand — Core Architecture

Implementation documentation for the Rust core engine in this
repository: every crate, layer, interface, data flow, and
engineering constraint, as built. The product specification is
[`SPEC.md`](SPEC.md); the security model is
[`SECURITY.md`](SECURITY.md); the Persian product specification
is [`PAYVAND_SPEC_FA.md`](PAYVAND_SPEC_FA.md).

## 1. Scope of this repository

This repository contains the shared **Payvand core engine** and
three platform-specific native UI front ends. The core is the
Rust workspace that creates general documents, manages PKCS#12
identities, signs PDFs (PAdES/CMS), verifies signatures across
eight independently reported dimensions, manages local
fingerprint trust, and exports evidence bundles. `apps/payvand-cli`
remains a diagnostic/operational command-line front end.

On 2026-12-28 the former Slint UI and old release implementation
were removed. ADR-0002 now defines the replacement architecture:
Linux uses GTK 4, Windows uses Win32, and Android uses Java
Activity/Views with a narrow Rust JNI bridge. The current native
front ends are G0 feasibility spikes, not feature-complete
applications. macOS and iOS are deferred. The G0 report records
what has actually built and what still needs target-device proof.

## 2. Principles and invariants

1. **Offline by default.** No account, server, telemetry, or
   startup network activity. Optional network functions
   (RFC 3161 timestamping on signing; chain/revocation data on
   verification) happen only on explicit user action.
2. **No hand-rolled cryptography.** Hashing, signing, CMS,
   X.509, and PKCS#12 are performed by maintained libraries
   (RustCrypto ecosystem, `pdf_signer`, `printpdf`, `rcgen`,
   `p256`) behind project-owned traits. Payvand code never
   constructs ASN.1/CMS/ByteRange structures itself.
3. **Fail closed.** Without the relevant feature flag, signing
   and verification adapters return `EngineUnavailable` rather
   than fabricating results. Unknown is never silently
   promoted to valid (see §6).
4. **Signed bytes are immutable.** Signing appends via
   incremental PDF updates; a signed revision is never
   rewritten. Editing a signed document creates a new revision.
5. **Metadata only in the store.** SQLite/JSON stores hold
   document metadata, trust contacts, and identity registry
   records. PDF bytes and `.p12` files remain ordinary
   user-controlled files. Passwords are never persisted.
6. **Secrets never leak.** Passwords live in `SecretPassword`
   (zeroized on drop, no `Debug`/`Display`); errors and logs
   carry no passwords, key material, or document text.
7. **Acyclic, inward dependencies.** The domain crate depends
   on nothing; adapters depend on the application port traits;
   front ends depend on use-cases. See §4.

## 3. Workspace layout

```text
payvand/
├── Cargo.toml               workspace, edition 2024, GPL-3.0-only
├── Cargo.lock               pinned dependency graph
├── rust-toolchain.toml      stable toolchain pin
├── rustfmt.toml
├── LICENSE                  GPL-3.0-only
├── THIRD-PARTY-NOTICES.md   direct dependency licenses
├── CHANGELOG.md
├── README.md                entry point and quick start
├── apps/
│   ├── payvand-cli/         diagnostic/operational CLI
│   ├── payvand-linux/       GTK 4 native frontend
│   ├── payvand-windows/     Win32 native frontend
│   └── payvand-android/     Java Views Activity + Gradle app
│
│   (Android Rust JNI boundary is in crates/payvand-android-bridge)
├── crates/
│   ├── payvand-domain/      pure domain model (no dependencies)
│   ├── payvand-application/ use-cases and ports
│   ├── payvand-crypto/      secret handling, fingerprints, SHA-256
│   ├── payvand-identity/    PKCS#12 policy + RustCrypto adapter, QR share
│   ├── payvand-pdf/         PAdES sign/verify port boundary + limits
│   ├── payvand-pdf-create/  deterministic Persian layout + printpdf adapter
│   ├── payvand-evidence/    evidence bundle manifest
│   ├── payvand-storage/     JSON + SQLite metadata stores
│   ├── payvand-platform/    OS ports (file picker, clock)
│   └── payvand-localization/ Persian strings and text helpers
└── docs/                    SPEC, this file, SECURITY, ADR, ...
```

## 4. Layering and dependency rules

```text
apps/payvand-cli ──────────────┐
apps/payvand-linux (GTK4) ─────┤
apps/payvand-windows (Win32) ──┤
apps/payvand-android (Java/JNI)┤
                               ▼
                    payvand-application (use-cases + ports)
                      │            ▲
                      ▼            │ implements ports
                 payvand-domain   │
                      ▲            │
        ┌─────────────┴────────────┴─────────────────┐
        │ payvand-crypto   payvand-identity           │
        │ payvand-pdf      payvand-pdf-create         │
        │ payvand-storage  payvand-platform           │
        └─────────────────────────────────────────────┘
```

Actual crate dependencies (path dependencies):

| Crate | Depends on |
|---|---|
| `payvand-domain` | *(nothing)* |
| `payvand-crypto` | *(nothing; `sha2` behind `sha256`)* |
| `payvand-evidence` | `payvand-domain` |
| `payvand-localization` | `payvand-domain` |
| `payvand-application` | `payvand-domain`, `payvand-crypto` (`sha256`), `payvand-evidence` |
| `payvand-identity` | `payvand-domain`, `payvand-crypto`, `payvand-application` (optional) |
| `payvand-pdf` | `payvand-domain`, `payvand-application`, `payvand-crypto` (optional, `sha256`) |
| `payvand-pdf-create` | `payvand-domain`, `payvand-localization` |
| `payvand-storage` | `payvand-domain`, `payvand-application`, `payvand-evidence` |
| `payvand-platform` | *(nothing; `rfd` behind `native-picker`)* |
| `payvand-cli` | `payvand-application`, `payvand-domain`, `payvand-crypto`, `payvand-evidence`, `payvand-localization`, `payvand-pdf-create`, `payvand-platform`; `payvand-identity` + `payvand-pdf` behind `signing` |
| `payvand-linux` | GTK4, `payvand-domain`, `payvand-localization` (G0 sample only) |
| `payvand-windows` | `windows-sys` on Windows targets only (G0 sample only) |
| `payvand-android-bridge` | `payvand-application`, `payvand-storage` (G0 JNI smoke only); platform-independent Activity is Java in `apps/payvand-android` |

Rules:

- `payvand-domain` must never depend on storage, PDF, crypto,
  OS, or network code. It defines the vocabulary everything
  else speaks.
- Adapters (`identity`, `pdf`, `storage`, `platform`) implement
  the port traits of `payvand-application`; they are the only
  crates that touch real cryptography, files, or the OS.
- Front ends call use-cases only; they never construct
  cryptographic objects directly.

## 5. Crate reference

### 5.1 `payvand-domain` — pure domain model

No dependencies. Defines:

- **Documents:** `Document`, `DocumentKind` (Agreement,
  Commitment, Request, Consent, Declaration, Notice, Minutes,
  Custom), `Participant` + `ParticipantRole` (Author, Signer,
  Witness, Recipient, Custom), `DocumentStatus` (lifecycle
  including signed/revision states), `FinancialTerms` (optional
  amount/currency/terms — never mandatory), `DocumentTemplate`.
  Construction validates invariants (`DomainError`:
  empty title/ids/names, duplicate participant ids, empty
  custom kind/role/financial terms, …).
- **Identity & trust:** `IdentitySummary` (id, subject, path,
  fingerprint), `TrustLevel` (SelfAsserted, FingerprintMatched,
  CaValidated), `TrustedContact` (64-hex fingerprint + name),
  `RegisteredIdentity` (public metadata recorded locally).
  `InvalidFingerprint` enforces the 64-hex-char shape.
- **Verification vocabulary:** per-signer
  `SignerVerification` carrying six dimension statuses —
  `IntegrityStatus`, `CmsStatus`, `ChainStatus`,
  `RevocationStatus`, `TimestampStatus`, `RevisionStatus`
  (plus signer subject/fingerprint/trust) — aggregated by
  `VerificationReport`. See §6 for semantics.

### 5.2 `payvand-application` — use-cases and ports

Synchronous use-cases; CPU-heavy work is the caller's concern
(off the front end's thread in the composition root).

**Ports** (`ports.rs`):

- `DocumentSigner` — certificate DER + digest signing
  abstraction presented to the PDF engine (never a key path or
  password).
- `PdfSignatureEngine` — `sign_pdf(SignPdfRequest)` /
  `verify_pdf(path)`.
- `Sha256Hasher` — hashing port (fail-closed default in
  `payvand-crypto` without the `sha256` feature).
- `DocumentStore`, `TrustStore`, `IdentityRegistryStore` —
  persistence ports implemented by `payvand-storage`.

**Use-cases** (`usecases.rs`), each with its own typed error:

`CreateDocument`, `ReviseDocument`, `ImportExternalPdf`,
`SignDocument`, `AppendSignature`, `ConfirmSigning`,
`RecordSigningProgress`, `VerifyDocument`,
`RegisterIdentity`, `RemoveIdentity`, `ListIdentities`,
`TrustContactByFingerprint`, `RevokeTrustedContact`,
`ListTrustedContacts`, `ExportEvidenceBundle`.

### 5.3 `payvand-crypto` — secrets and fingerprints

Contains **no cryptographic primitives of its own**.

- `SecretPassword` — password bytes with best-effort
  zeroization on drop; deliberately no `Debug`, `Display`, or
  serde, so a password cannot leak through formatting or logs.
  Zeroization is hygiene, not erasure guarantees (copies may
  exist in registers/stack/swap).
- Fingerprint formatting/comparison: SHA-256 fingerprints as
  64 lowercase hex characters, human-grouped formatting, and
  constant-shape validation (`fingerprint_matches`).
- `sha256` feature wires the real RustCrypto `sha2`
  implementation of the `Sha256Hasher` port; without it,
  `unavailable_sha256` fails closed.

### 5.4 `payvand-identity` — PKCS#12 identities

Policy layer over a real adapter:

- **Policy types:** `Pkcs12EncryptionClass` — `ModernPbes2`
  (PBES2/AES-256 + strong KDF; the required export profile),
  `LegacyWeak` (RC2/3DES/weak KDF: import only with explicit
  consent, never silently re-exported), `Unknown`.
- **Adapter** (`adapter.rs`, `p12.rs`, behind `rustcrypto`):
  PKCS#12 create/import and X.509 self-signed certificate
  generation (ECDSA P-256) via maintained RustCrypto-ecosystem
  crates (`pkcs12`, `cms`, `pkcs8`, `pkcs5`, `rcgen`, `p256`);
  archive assembly lives in this crate.
- **Sharing** (`share.rs`): `identity_share_payload` builds
  the public share payload from the fingerprint hex only —
  `identity_qr_rgba` renders it to a QR raster. A private key
  or password can never appear in a share payload: there is
  no field for one.

### 5.5 `payvand-pdf` — PAdES boundary and hostile-input limits

- Implements the `PdfSignatureEngine` port boundary.
  Without the `pdf-signer` feature, `UnavailablePdfEngine`
  fails closed with `EngineUnavailable`.
- With `pdf-signer`, the `adapter` module drives the
  maintained pure-Rust `pdf_signer` crate (GPL-3.0-or-later):
  detached CMS/PAdES signing with incremental updates and
  full verification reporting.
- **Imported PDFs are hostile input.** Every engine built on
  this crate enforces `PdfLimits` before parsing:

  | Limit | Default |
  |---|---|
  | `max_file_bytes` | 25 MiB |
  | `max_pages` | 500 |
  | `max_objects` | 100,000 |
  | `max_decompressed_bytes` | 100 MiB |
  | `max_nesting_depth` | 32 |
  | `max_image_dimension` | 10,000 px |
  | `max_processing_ms` | 30,000 ms |

- Never executes PDF JavaScript, never fetches external
  resources automatically, never destructively rewrites a
  signed PDF (see `SECURITY.md` §5).

### 5.6 `payvand-pdf-create` — deterministic Persian layout

Generation-side layout, deliberately separated from bytes:

- `LaidOutDocument` — paragraphs wrapped to logical lines
  before any PDF encoding happens.
- Rules (test-covered): ZWNJ-joined (نیم‌فاصله) words are
  never split; breaks occur only at spaces/punctuation
  spacing; a single over-long word is hard-broken **by char,
  never by byte**; mixed Persian/Latin runs keep original
  character order (visual bidi ordering is the PDF library's
  job, verified by tests — not faked here).
- `printpdf` feature (`adapter.rs`, `logical.rs`): real PDF
  generation via `printpdf` with `text_layout`, embedding the
  subsetted Vazirmatn font (OFL 1.1, `assets/fonts/`).
  Without the feature, layout still works; byte output fails
  closed.

### 5.7 `payvand-evidence` — evidence bundle manifest

`EvidenceManifest` describes a portable bundle: document id
and title, SHA-256 of the exact signed PDF bytes, signer
certificate fingerprints, whether a timestamp token is
present, creation time, overall verification status at export
time, and the managed-document revision when linked.

The type is *structurally* incapable of leaking secrets: it
has no fields for private keys, PKCS#12 data, or passwords.
A bundle (ZIP) contains the signed PDF, this manifest, public
certificates, and optional timestamp/OCSP/CRL artifacts —
never a `.pfx`, key, or password (`SPEC.md` §7).

### 5.8 `payvand-storage` — metadata persistence

Implements the `DocumentStore`, `TrustStore`, and
`IdentityRegistryStore` ports with three backends:

- **In-memory** — tests and demos (`InMemoryIdentityRegistry`, …).
- **JSON file** — portable on-disk shape. Writes are atomic
  (temp file in the same directory, then rename) with
  owner-only permissions on Unix. Single-writer by design:
  concurrent processes can lose updates (read-modify-write),
  so multi-process deployments should use SQLite.
- **SQLite** (`sqlite` feature, bundled `rusqlite` engine) —
  tables `documents` and `trusted_contacts`; the engine
  handles locking and transactions.

Golden rule: the store holds **metadata only** — never
document bodies in logs, passwords, keys, or duplicate PDF
bytes. PDFs and `.p12` files stay user-controlled files,
referenced by path and hash.

### 5.9 `payvand-platform` — OS ports

- `NativeFilePicker` trait (`open_pdf`, `open_identity_file`,
  `save_pdf`): `Option` distinguishes *user cancelled* from
  the error channel distinguishing *integration unavailable*
  (`PlatformError::Unavailable`) from *failed*
  (`PlatformError::Failed`) — a front end can never show fake
  success.
- `Clock` trait + `SystemClock` (timestamps, evidence
  `created_unix`).
- `native-picker` feature: real desktop dialogs via `rfd`
  (portal/GTK on Linux). Platforms without an `rfd` backend
  fall back to `UnavailableFilePicker` — honest failure, no
  fake dialog.

### 5.10 `payvand-localization` — Persian text engineering

- Persian labels for document kinds, participant roles,
  document/trust/verification statuses (`kind_label`,
  `role_label`, …).
- `ZWNJ` constant (`\u{200c}`) and digit conversion
  (`۰`–`۹`) helpers.
- LTR isolation for technical values (hashes, fingerprints,
  paths): Unicode bidi controls keep machine-readable values
  un-reordered inside RTL text (`SPEC.md` §9).

### 5.11 `apps/payvand-cli` — command-line front end

Offline-only diagnostic/operational CLI (`src/main.rs`,
~950 lines). Commands:

- `documents create|list|show|revise|import` — metadata
  lifecycle; every edit creates a new revision; signed
  revisions are superseded, never rewritten.
- `identity create|import|share|register|list|unregister` —
  PKCS#12 lifecycle; `share` prints the public
  fingerprint-only payload; `register` records public
  metadata only.
- `sign` — requires `--confirm`; optional `--visible`
  signature appearance, `--reason`, `--signer-name`,
  `--location`, `--timestamp-url` (RFC 3161 → PAdES B-T);
  with `--db/--document`, sequential signing tracks the plan
  in the store and refuses duplicate signers.
- `verify` — `--db` enables local trust promotion,
  `--roots <pem>` validates certificate chains,
  `--expect-sha256` refuses when the file hash differs from
  the recorded one.
- `trust add|list|revoke` — fingerprint contacts stored beside
  the DB (`<db>.trust.json`); recording means an out-of-band
  fingerprint comparison already happened.
- `evidence export`, `manifest`, `fingerprint`,
  `templates list`, `version`.

Password handling: read **only** from an environment variable
(`--password-env`, default `PAYVAND_P12_PASSWORD`) — never
argv, which is visible in process listings. Without the
`signing` feature, `sign`/`verify`/identity commands fail
closed.

## 6. Verification semantics

Verification never collapses uncertainty into success. Each
signer is reported across independent dimensions
(`SignerVerification`):

| Dimension | Type | Meaning |
|---|---|---|
| Byte-range integrity | `IntegrityStatus` | Signed bytes unchanged |
| CMS validity | `CmsStatus` | Cryptographic signature valid |
| Certificate chain | `ChainStatus` | Chain to trusted root / time validity (incl. `Expired`, `NotYetValid`, `Unavailable`) |
| Revocation | `RevocationStatus` | `Good`/`Revoked`/`Unknown`/`Unavailable`/`NotChecked` — never auto-good |
| Timestamp | `TimestampStatus` | `Valid`/`Invalid`/`NotPresent`/`Unavailable` |
| Revisions | `RevisionStatus` | Later revisions: none / permitted / disallowed |
| (plus) | signer subject, fingerprint, `TrustLevel` | Who signed, and how trust was established |

`VerificationReport::overall_status()` composition rules:

- **No signers → `Incomplete`.**
- **Any dimension `Invalid` (incl. `Revoked`, `Expired`,
  later-revisions-disallowed) → `Failed`.**
- **Any dimension `Unknown`/`Unavailable`/`NotChecked`/
  `NotPresent` → `Incomplete`.**
- Otherwise → **`Verified`**.

A mathematically valid signature does not by itself verify
civil identity or legal effect (`SPEC.md` §11).

## 7. Core flows

**Create & revise.** `CreateDocument` validates domain
invariants (non-empty title/participants, unique participant
ids, optional financial terms well-formed), mints the document
with creation date/revision 1. `ReviseDocument` copies and
edits into a *new revision*; signed content is superseded as
a whole, never rewritten in place.

**Import.** `ImportExternalPdf` registers an existing PDF by
path + SHA-256; the original file is parsed read-only and
preserved untouched.

**Sign.** Explicit confirmation of the exact PDF revision
(and its hash) and selected identity is required
(`ConfirmSigning`). The engine appends via incremental update
through the `DocumentSigner` abstraction (certificate DER +
digest signing — key bytes and passwords never enter the PDF
engine). Sequential signing with `--db` records the signing
plan and refuses a duplicate signer for the same document;
after each appended signature, all signatures are re-validated
and revision changes reported. Optional RFC 3161 timestamp
token (B-T) when a TSA URL is supplied. Failure at any point
leaves the original document unchanged and emits no partial
artifact as success.

**Verify.** Parse under `PdfLimits`, then report the §6
dimensions per signer. Optional local trust promotion (known
fingerprint in the trust store), chain validation against a
PEM root bundle, and exact-hash expectation
(`--expect-sha256`) are layered on top without changing the
eight-dimension report.

**Trust.** `TrustContactByFingerprint` records a 64-hex
fingerprint + display name; recording asserts the comparison
happened out-of-band. `RevokeTrustedContact` removes the
local trust — it is not certificate revocation.

**Evidence export.** `ExportEvidenceBundle` writes the ZIP
described in §5.7. Without a verification report the manifest
records `Incomplete`; it never upgrades itself.

## 8. Cryptography and identity engineering

- **Profile:** ECDSA P-256 + SHA-256, X.509 certificates,
  detached CMS/PAdES, password-protected PKCS#12 files.
- **Export encryption:** PBES2 with AES-256 and strong KDF
  (`ModernPbes2`). Legacy-weak files (RC2/3DES/weak KDF)
  import only with explicit consent (`--consent-legacy`) and
  are never silently re-exported in the same weak form; no
  silent legacy fallback anywhere.
- **Fingerprint:** full SHA-256 of the certificate DER,
  64 lowercase hex chars; grouped formatting for humans;
  equality via `fingerprint_matches`.
- **QR share payload:** fingerprint only (§5.4) — safe to
  publish; the private key is never in it.
- **Unlock discipline:** password exists in memory only for
  the operation, on explicit user action, zeroized after.
  No password persistence, no plaintext temp key files, no
  password in argv (CLI), logs, clipboard, or artifacts.

## 9. Error handling

Typed error enums per crate (`DomainError`,
`SigningError`, `VerifyError`, `PlatformError`,
`EvidenceError`, use-case `*Error` types), implementing
`std::error::Error` where applicable. Errors are
machine-precise internally and safe to display: they never
contain passwords, key material, document text, or raw
filesystem/crypto stack traces. Fail-closed is the default:
missing feature, unavailable platform service, or unparseable
input produces a typed refusal, never a fabricated success.

## 10. Feature flags

| Feature | Crate(s) | Effect |
|---|---|---|
| `sha256` | `payvand-crypto` | Real SHA-256 (`sha2`) for the hasher port; off → fail-closed stub |
| `rustcrypto` | `payvand-identity` | Real PKCS#12/X.509 adapter |
| `pdf-signer` | `payvand-pdf` | Real PAdES engine (`pdf_signer`); off → `UnavailablePdfEngine` |
| `printpdf` | `payvand-pdf-create` | Real PDF bytes (`printpdf` + subsetted Vazirmatn) |
| `sqlite` | `payvand-storage` | SQLite store (`rusqlite`, bundled) |
| `native-picker` | `payvand-platform` | Real OS file dialogs (`rfd`) |
| `signing` | `payvand-cli` | Enables identity + sign/verify commands (pulls `rustcrypto`, `pdf-signer`, `sha256`) |

Everything defaults to `[]` (no features): the base build is
dependency-light and fails closed wherever a real engine
would be required.

## 11. Build and test

```bash
cargo test --workspace                 # full unit + integration suite (default features)
cargo test --workspace --all-features  # every adapter wired
cargo build -p payvand-cli --features signing   # full-power CLI
cargo run -p payvand-cli --features signing -- verify --pdf doc.pdf
```

- Toolchain pinned by `rust-toolchain.toml` (stable);
  edition 2024 (`[workspace.package]`).
- Release profile: `opt-level = "s"`, `lto = false` (thin LTO
  breaks `ring` assembly symbol linking — see the comment in
  `Cargo.toml`), `codegen-units = 1`, `strip = "symbols"`,
  `panic = "abort"`.
- **Dependency patches:** `cms`/`pkcs12` exist only as
  RustCrypto pre-releases; `[patch.crates-io]` pins both to a
  `RustCrypto/formats` git revision whose APIs this workspace
  is written against. Downstream patches do not propagate, so
  the workspace repeats them. Remove once upstream publishes
  stable releases.

## 12. Testing map

- **Unit tests** live in-crate across all ten crates
  (domain invariants and overall-status composition, layout
  determinism incl. ZWNJ, fingerprint shape, JSON atomicity,
  manifest field validation, fail-closed paths).
- **Integration tests** under `crates/*/tests/` (e.g.
  `payvand-pdf/tests/pades_roundtrip.rs`: sign → verify
  round-trip, multi-signer incremental appends, earlier
  signatures remain valid).
- Run with `cargo test --workspace` (default features) or
  `--all-features` for adapter paths.

## 13. Security model

Summary: protect keys, integrity, and privacy; report
technical facts only; never claim unhackable. The full threat
model, mitigations, PDF rules, and required security tests
are in [`SECURITY.md`](SECURITY.md) and are part of this
architecture, not an appendix to it.


## 14. Native front-end architecture (ADR-0002)

The supported UI targets are defined in [\`GUI_ARCHITECTURE.md\`](GUI_ARCHITECTURE.md):
- Linux x86_64: GTK 4 / gtk4-rs, linked dynamically to system GTK/GLib/Pango.
- Windows x86_64: Win32 native windows/common controls/COM through windows-rs.
- Android arm64-v8a: Java Activity/Views, a narrow Rust JNI \`cdylib\`, and Android Storage Access Framework integration.

The UI front ends must call the shared application use-cases. The domain model and application layer remain unaware of GTK, Win32, Android, JNI, and Gradle. Current G0 screens deliberately contain only feasibility controls; they are not yet product workflows.

For Android, do not pass \`content://\` URIs to path-based core APIs. Before document import/export can ship, add a tested reader/writer or file-descriptor adapter with bounded app-private temporary copies and guaranteed cleanup. The JNI boundary must remain narrow, versioned, panic-contained and free of cross-boundary Rust references/pointers.

The full visual, RTL, platform API and release acceptance requirements are in \`GUI_IMPLEMENTATION_GUIDE.md\`, \`UI_UX.md\`, \`GUI_ARCHITECTURE.md\` and \`BUILD_AND_RELEASE.md\`.
