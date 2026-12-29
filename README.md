# Payvand (پیوند) — Core Engine

Offline-first, private-by-default native application for creating,
signing, exchanging, and verifying general-purpose electronic
documents. Payvand is **not** a payment platform and has no
server, account, telemetry, or cloud component. The Rust core
contains the domain model, use-cases, cryptographic/PDF adapters,
metadata storage and Persian text engineering. The current working branch adds native UI feasibility shells for Linux, Windows and Android; `main` remains unchanged until the reviewed work is ready.

> **Repository scope (2026-12-29):** by maintainer decision this
> repository now contains only the Rust core engine and its CLI.
> The former Slint GUI was removed. The native G0 shells on branch `work/native-gui-validated` target Windows x86_64, Linux x86_64 (Arch first-class), and Android arm64-v8a; macOS/iOS are deferred. These shells are feasibility prototypes, not the finished product UI. See docs/GUI_STATUS.md for the exact state and outstanding release gates. Full architecture: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

## Highlights

- **Documents** — structured general documents (agreement,
  commitment, request, consent, declaration, notice, minutes,
  custom) with participants/roles and an optional, never
  mandatory financial section; immutable signed revisions.
- **Identity** — ECDSA P-256 keys in password-protected
  PKCS#12 files (PBES2/AES-256 export profile; legacy-weak
  import only with explicit consent), SHA-256 certificate
  fingerprints, fingerprint-only QR sharing.
- **Signing** — PAdES/CMS via incremental PDF updates through
  a signer abstraction; sequential multi-signer plans;
  optional RFC 3161 timestamp (B-T); every signature
  re-verified after each append.
- **Verification** — eight independently reported dimensions
  per signer (integrity, CMS validity, chain, revocation,
  timestamp, revisions, …); unknown never collapses into valid.
- **Evidence** — portable ZIP bundles (signed PDF + manifest +
  public certs) that structurally cannot contain keys or
  passwords.
- **Persian-first text** — deterministic ZWNJ-safe layout,
  subsetted embedded Vazirmatn (OFL 1.1), bidi-isolated
  technical values.
- **Fail closed** — without the relevant feature flags,
  signing/verification adapters refuse instead of fabricating
  results.

## Quick start

```bash
# Build and test the whole core (default features)
cargo test --workspace

# Full-power CLI: real PKCS#12 identity + PAdES sign/verify
cargo build -p payvand-cli --features signing

BIN=./target/debug/payvand-cli
export PAYVAND_P12_PASSWORD='correct horse battery staple'

$BIN identity create --id me --name "Alice" --out alice.p12
$BIN documents create --db docs.json --id agreement-1 \
    --title "قرارداد همکاری" --kind agreement \
    --participant "Alice:signer"
$BIN sign --pdf agreement.pdf --out agreement-signed.pdf \
    --p12 alice.p12 --confirm
$BIN verify --pdf agreement-signed.pdf
```

Passwords are read only from an environment variable — never
from argv. `sign` refuses to run without `--confirm`.

## Crate map

| Crate | Responsibility |
|---|---|
| `payvand-domain` | Pure domain model: documents, identity summaries, trust, verification vocabulary (zero dependencies) |
| `payvand-application` | Use-cases and ports (`DocumentSigner`, `PdfSignatureEngine`, `DocumentStore`, …) |
| `payvand-crypto` | Secret handling (`SecretPassword`), fingerprints, SHA-256 port |
| `payvand-identity` | PKCS#12 policy + RustCrypto adapter, fingerprint QR sharing |
| `payvand-pdf` | PAdES sign/verify boundary, hostile-PDF limits |
| `payvand-pdf-create` | Deterministic Persian layout + `printpdf` generation |
| `payvand-evidence` | Evidence bundle manifest (secret-free by construction) |
| `payvand-storage` | In-memory / JSON (atomic) / SQLite metadata stores |
| `payvand-platform` | OS ports: file picker, clock |
| `payvand-localization` | Persian labels, digits, ZWNJ, bidi isolation |
| `apps/payvand-cli` | Offline command-line front end |

Dependency direction is acyclic and inward: front ends call
use-cases; adapters implement ports; the domain depends on
nothing. See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for
the full layering, flows, feature matrix, and engineering rules.

## Documentation

| Document | Contents |
|---|---|
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | Rust core architecture: crates, layers, flows, storage, PDF/crypto engineering, features, build/test |
| [`docs/GUI_STATUS.md`](docs/GUI_STATUS.md) | Current G0 implementation state and remaining production gates |
| [`AGENTS.md`](AGENTS.md) | Mandatory instructions for coding agents |
| [`docs/GUI_ARCHITECTURE.md`](docs/GUI_ARCHITECTURE.md) | Native Windows/Linux/Android UI architecture |
| [`docs/GUI_IMPLEMENTATION_GUIDE.md`](docs/GUI_IMPLEMENTATION_GUIDE.md) | Phases, visual QA and implementation acceptance gates |
| [`docs/UI_UX.md`](docs/UI_UX.md) | Shared Persian-first UI design system |
| [`docs/BUILD_AND_RELEASE.md`](docs/BUILD_AND_RELEASE.md) | Linux/Arch, Windows and Android build/package/release guide |
| [`docs/adr/0002-native-platform-ui.md`](docs/adr/0002-native-platform-ui.md) | Accepted decision for native per-platform front ends |
| [`docs/SPEC.md`](docs/SPEC.md) | Product and functional specification (English) |
| [`docs/PAYVAND_SPEC_FA.md`](docs/PAYVAND_SPEC_FA.md) | Product specification (Persian) |
| [`docs/SECURITY.md`](docs/SECURITY.md) | Security specification and threat model |
| [`docs/DECISIONS.md`](docs/DECISIONS.md), [`docs/adr/`](docs/adr/) | Decision log and architecture decision records |
| [`docs/LICENSING.md`](docs/LICENSING.md), [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md) | Licensing and dependency notices |
| [`CHANGELOG.md`](CHANGELOG.md) | Release history |

## Security principles

- No hand-rolled cryptography: maintained libraries behind
  project-owned traits.
- Keys never leave PKCS#12 files; passwords never persist and
  never appear in argv, logs, or artifacts.
- Signed PDFs are never rewritten — incremental updates only,
  earlier signatures re-verified after each append.
- Verification reports unknowns honestly: `Incomplete` is not
  `Verified`, and a valid signature does not prove civil
  identity or legal effect.
- No network by default; optional TSA/chain/revocation checks
  only on explicit action.

## License

GPL-3.0-only — see [`LICENSE`](LICENSE). Third-party components
and their licenses are listed in
[`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md) and
[`docs/LICENSING.md`](docs/LICENSING.md).
