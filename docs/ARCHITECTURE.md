# Payvand — Rust Native Technical Architecture

## 1. Chosen architecture
- Language: Rust stable, Edition 2024.
- GUI: Slint + Rust, compiled native application. No WebView/HTML/CSS/JS.
- UI definitions: .slint; all application logic remains Rust.
- Native OS integration: Winit/native window integration plus platform adapters for file/document pickers, lifecycle, menus, sharing, safe areas, and app packaging.
- Slint uses custom-rendered controls, not exact OS-native Win32/GTK/AppKit/UIKit widgets. This is intentional to preserve one custom design. Use native OS integrations where feasible and be truthful about this trade-off.
- Default offline; no service/daemon.
- SQLite metadata only.

## 2. Cargo workspace
payvand/
  Cargo.toml, Cargo.lock, rust-toolchain.toml
  apps/payvand-app/       Slint UI + Rust composition root
  apps/payvand-cli/       optional local diagnostic/verification CLI
  crates/payvand-domain/  Document, Identity, Participant, Signature, Trust
  crates/payvand-application/ use-cases, commands, ports
  crates/payvand-identity/ X.509, PKCS#12 workflow
  crates/payvand-crypto/ standard crypto wrapper, secret handling
  crates/payvand-pdf/ PdfSignatureEngine abstraction and adapter
  crates/payvand-pdf-create/ Persian PDF generation
  crates/payvand-pdf-preview/ optional preview renderer
  crates/payvand-evidence/ manifests and validation bundles
  crates/payvand-storage/ SQLite and atomic file operations
  crates/payvand-platform/ native OS services
  crates/payvand-localization/
  platform/{windows,linux,macos,android,ios}/
  packaging/arch/
  docs/
  tests/{crypto,pdf,rtl,interop,fixtures}/

Simplify crates if measured compile/binary overhead outweighs value. Keep dependency direction acyclic.

## 3. Dependency direction
Slint UI → Application use cases → Domain ports. Infrastructure implements ports: Crypto/Identity, PDF signing, PDF creation/preview, storage, OS services, optional network. Domain must not depend on GUI, SQLite, PDF library, OS, or networking.

## 4. Core interfaces
Define project-owned abstractions:
- IdentityStore
- PrivateKeySigner
- CertificateProvider
- PdfSignatureEngine
- PdfRenderer
- DocumentRepository
- TrustStore
- NativeFilePicker
- TimestampClient (optional feature)

PDF signer takes a PrivateKeySigner interface and certificate, not raw key file path or UI password. Never leak key bytes into PDF engine logs. Keep signing and verification behind an adapter so a crate can be replaced.

## 5. Rust crate candidates — candidates, not approvals
| Purpose | Candidate | Gate |
|---|---|---|
| GUI | Slint | Verify renderer/platform support, licensing, binary size |
| PDF signing | pdf_signer | Audit source/dependencies, test PAdES and incremental updates, independent DSS validation on every target |
| PDF creation | printpdf | Test Persian shaping/RTL and font subset |
| PDF preview | hayro optional | Rendering only; never signature validation; test unsupported content/fallback |
| SQLite | rusqlite | Minimal features; compare static/dynamic size |
| secrets | zeroize, secrecy | Wrappers only; no claim they erase all compiler/runtime copies |
| QR | minimal QR crate | Public data only |
| TSA/network | rustls + small HTTP client | Optional feature, off by default |

Do not choose crates just because README claims PAdES support. Confirm API, maintenance, advisories, license, mobile cross-compilation, renderer compatibility, and independent verification. Never write cryptographic, CMS, ASN.1, X.509, PKCS#12, PDF ByteRange, or PAdES primitives from scratch.

## 6. PDF strategy
- PdfSignatureEngine adapter uses standard PAdES/CMS library.
- Use incremental update for additional signatures.
- Verify every existing signature after appending another signature.
- Do not rasterize, flatten, rewrite, optimize, or regenerate a signed PDF.
- Unsupported encryption, malformed xref, invalid certification signatures, DocMDP constraints, or unsupported PDF structures must cause safe failure/warning.
- PDF preview and signature validation are separate engines.
- Apply maximum file size, pages, objects, nesting, decompressed bytes, dimensions, memory, and CPU-time limits.

## 7. Persian document output
- PDF writer must shape Persian/Arabic glyphs, bidi-order mixed Persian/Latin, and correctly place punctuation/numerals.
- Embed/subset licensed fonts. Avoid bundling multiple large font families.
- Test ZWNJ, Arabic/Persian Yeh/Kaf, diacritics, Latin names, URLs, numbers, and line wrapping.
- Never modify/normalize signed document text silently.

## 8. Performance model
- Event-driven GUI; no polling.
- UI thread must never perform PDF parsing, rendering, hashing, database migrations, or crypto.
- Use bounded worker pool and bounded PDF page cache.
- No permanent async runtime by default. No background daemon or auto-start service.
- Lazy-load screens/features. Avoid large charts, animations, font bundles, multiple renderers, and unnecessary dependencies.
- Benchmark release build on representative lower-end hardware.

## 9. Storage and errors
SQLite metadata/index/settings only. PDFs and P12 files remain user-controlled. Atomic save/export; file permission hardening. No password persistence; no plaintext key temp files; no duplicate full PDFs in SQLite.

Use typed errors internally; Persian actionable UI messages. Avoid raw stack traces and paths. Unsafe Rust is forbidden in domain/application/crypto/identity/PDF logic. Any FFI unsafe is isolated with SAFETY comments, review, and tests.
