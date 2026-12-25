# Payvand — Technical Architecture (Rust Native)

## 1. Architectural decisions

| Concern | Decision |
|---|---|
| Main language | Rust (stable, Edition 2024) |
| UI | Slint Rust API + compiled `.slint` definitions |
| UI transport | Native window/event loop; no WebView |
| Application architecture | Modular monolith, Clean Architecture boundaries |
| Data | Local files + SQLite metadata |
| Key format | Password-protected PKCS#12 (`.p12`/`.pfx`) |
| Default signing key | ECDSA P-256 |
| PDF signature | PAdES-compatible detached CMS |
| PDF signing candidate | `pdf_signer` (must pass Phase 0 and independent verification) |
| PDF generation candidate | `printpdf` with `text_layout` and subsetted font |
| PDF preview candidate | `hayro`, optional and isolated |
| Network | Optional, feature-gated TSA/OCSP/CRL only |
| CI | GitHub Actions |
| Linux package | Arch `pkg.tar.zst` is release-critical |

## 2. GUI choice and meaning of native

Slint is selected because it offers one Rust-facing UI framework for Windows, macOS, Linux, Android, and iOS. Its UI definitions are written in the `.slint` declarative language and compiled as part of the native application. This is not a browser or web UI.

The reference UI is intentionally branded/custom-rendered. Slint's widgets are not identical to native Win32/GTK/AppKit/UIKit controls. Use the OS-native window integration and native file/document pickers, while drawing the Payvand design system consistently through Slint.

Do not use the Qt backend: it introduces an unnecessary large runtime dependency and does not meet the minimal-dependency goal.

For iOS, current Slint guidance uses Winit and Skia; for other platforms renderer availability differs. Therefore Phase 0 must test renderer features and resulting package size per target. Do not assume one renderer configuration works on all five targets.

## 3. Cargo workspace

Suggested structure:

```text
payvand/
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── rustfmt.toml
├── clippy.toml
├── deny.toml
├── AGENTS.md
├── README.md
├── LICENSE
├── THIRD-PARTY-NOTICES.md
├── apps/
│   ├── payvand-app/
│   │   ├── Cargo.toml
│   │   ├── build.rs
│   │   ├── src/
│   │   └── ui/
│   │       ├── app.slint
│   │       ├── theme.slint
│   │       ├── components/
│   │       └── screens/
│   └── payvand-cli/
│       ├── Cargo.toml
│       └── src/
├── crates/
│   ├── payvand-domain/
│   ├── payvand-application/
│   ├── payvand-identity/
│   ├── payvand-crypto/
│   ├── payvand-pdf/
│   ├── payvand-pdf-create/
│   ├── payvand-pdf-preview/
│   ├── payvand-evidence/
│   ├── payvand-storage/
│   ├── payvand-platform/
│   └── payvand-localization/
├── platform/
│   ├── android/
│   ├── ios/
│   ├── windows/
│   ├── macos/
│   └── linux/
├── packaging/
│   ├── arch/
│   │   ├── PKGBUILD
│   │   └── payvand.desktop
│   ├── windows/
│   ├── macos/
│   ├── android/
│   └── ios/
├── docs/
│   ├── PAYVAND_SPEC_FA.md
│   ├── TECHNICAL_ARCHITECTURE.md
│   ├── SECURITY.md
│   ├── UI_UX_REFERENCE.md
│   ├── BUILD_AND_RELEASE.md
│   ├── decisions/
│   └── ui-reference/
└── tests/
    ├── fixtures/
    ├── pdf/
    ├── crypto/
    ├── rtl/
    └── interoperability/
```

The workspace may be simplified if the proof of concept proves that some crate boundaries add more binary size or maintenance cost than value. Never merge cryptographic and UI code simply to reduce file count.

## 4. Dependency direction

Allowed dependency direction:

```text
Slint UI
   │
   ▼
Application use-cases
   │
   ▼
Domain models and ports
   ▲
   │
Infrastructure adapters
   ├── Crypto / PKCS#12
   ├── PDF / PAdES
   ├── Storage / SQLite
   ├── OS platform services
   └── optional TSA / OCSP / CRL
```

- `payvand-domain` must not depend on Slint, PDF engine, SQLite, network clients, or platform crates.
- `payvand-application` owns use-cases and interfaces/ports.
- `payvand-identity` owns identity certificate and key-file workflows.
- `payvand-crypto` wraps standard crypto primitives and secret handling.
- `payvand-pdf` wraps all PDF signing and validation behind a stable trait.
- `payvand-pdf-create` generates new PDFs with tested Persian text shaping.
- `payvand-pdf-preview` is optional and must not be used to validate signatures.
- `payvand-storage` stores metadata and local records.
- `payvand-platform` provides file dialogs, safe-area, lifecycle, share sheet, clipboard, and OS integration.
- UI only calls application use-cases; UI does not create cryptographic objects directly.

## 5. Core Rust interfaces

Illustrative interfaces, not a reason to prematurely over-generalize:

```rust
pub trait IdentityStore {
    fn list_identities(&self) -> Result<Vec<IdentitySummary>, IdentityError>;
    fn import_pkcs12(&self, source: &Path, password: &SecretString)
        -> Result<IdentitySummary, IdentityError>;
    fn create_identity(&self, request: CreateIdentityRequest, password: &SecretString)
        -> Result<IdentitySummary, IdentityError>;
}

pub trait PdfSignatureEngine {
    fn sign_pdf(
        &self,
        request: SignPdfRequest,
        signer: &dyn DocumentSigner,
    ) -> Result<SignedPdf, PdfSignatureError>;

    fn verify_pdf(&self, input: &Path)
        -> Result<VerificationReport, PdfSignatureError>;
}

pub trait DocumentSigner {
    fn certificate_der(&self) -> Result<Vec<u8>, SignerError>;
    fn sign_digest(&self, digest: &[u8]) -> Result<Vec<u8>, SignerError>;
}

pub trait NativeFilePicker {
    fn open_pdf(&self) -> Result<Option<SelectedFile>, PlatformError>;
    fn open_identity_file(&self) -> Result<Option<SelectedFile>, PlatformError>;
    fn save_pdf(&self, suggested_name: &str) -> Result<Option<SelectedFile>, PlatformError>;
}
```

The exact method signatures may evolve after crate/API evaluation. The boundary must remain: the PDF engine receives a signer abstraction and never owns the application's key-file/password UX.

## 6. Async and performance model

- Use the Slint event loop; do not run a permanent polling loop.
- UI stays on the UI thread.
- File IO, PDF parsing/rendering, hashing, and signing run on bounded worker threads.
- Use a small bounded job queue; reject or queue excess work rather than creating unlimited threads.
- Do not add Tokio or another async runtime to the default build. Add an executor only if an actual feature requires it.
- Optional network operations use a small blocking client on a worker thread with strict timeouts.
- Render only visible PDF pages; cache a small bounded number of rendered pages.
- Do not continuously animate dashboard elements.
- The application must be responsive while a large PDF is parsed or signed.

## 7. Candidate Rust crates — proof of concept required

| Purpose | Initial candidate | Required caution |
|---|---|---|
| Native GUI | `slint` | Verify platform renderer and licensing |
| Window backend | Slint Winit backend | Confirm X11 + Wayland on Arch and macOS/Windows |
| PAdES signing/verification | `pdf_signer` | New crate; audit code and dependencies; independently validate |
| PDF output/document creation | `printpdf` | Enable only required features; test Persian shaping and layout |
| PDF preview | `hayro` | Optional; CPU renderer; known unsupported PDF constructs |
| SQLite | `rusqlite` or `sqlx` only if justified | Prefer bundled/minimal feature configuration based on actual binary and system package size |
| QR | small Rust QR crate | QR contains public data only |
| Password/key handling | standard PKCS#12 implementation + `zeroize`/`secrecy` wrappers | Do not implement crypto primitives |
| TLS (optional network) | `rustls` | Only in optional network feature |

`pdf_signer` documentation currently describes PAdES Baseline B-B through B-LTA, ECDSA/RSA/Ed25519, incremental updates, and verification. It is still a dependency candidate—not a security certification. A release must pass independent validation and security review.

`hayro` is a CPU-only Rust PDF renderer with a broad regression corpus but documented remaining rendering limitations. It is preview-only and must fail safely.

`printpdf` provides a `text_layout` feature with shaping for Arabic joined forms and right-to-left text. Test Persian-specific fonts and mixed bidi content before production use.

## 8. PDF and signature boundary

- Use a standard PAdES/CMS implementation; never construct CMS, ByteRange, xref updates, or ASN.1 by hand in application code.
- Use incremental PDF updates for additional signatures.
- All signature fields required for sequential workflow should be planned before the first signature where practical.
- Verify each earlier signature after every later signature.
- Separate a signature's visual appearance from its CMS cryptographic value.
- Any unsupported encryption, DocMDP, malformed xref, or unsupported PDF feature must produce a clear refusal/warning, not a silent destructive rewrite.
- Do not flatten, rasterize, re-save, or otherwise rewrite a PDF after a signature has been applied.
- DSS/VRI, timestamps, OCSP, and CRL evidence may be appended using standards-compliant operations only.

## 9. Data and storage

- SQLite database contains metadata only.
- Use transactions and migrations.
- Do not use an ORM unless the actual complexity warrants it; direct `rusqlite` is likely sufficient for the small local data model.
- Do not store decrypted PKCS#12 content or passwords in SQLite.
- Restrict file permissions on Unix; use safe application data directories on each OS.
- Use atomic writes for export and database updates.
- Avoid storing duplicate full PDF copies; use paths and hashes, but do not assume paths are stable after import/export.

## 10. Error handling

- Use typed error enums internally.
- User-facing errors must be Persian and actionable.
- Do not display raw crypto parser stack traces or file-system paths by default.
- Errors must not disclose secrets or document text.
- A failure during signing must leave the original document unchanged and must not emit a partially signed artifact as success.
