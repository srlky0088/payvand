# Payvand — Product and Functional Specification

> Repository note: this document is the product/functional specification the
> Rust core engine in this repository implements. The former GUI, packaging, and release pipeline were removed from the repository on 2026-12-28. A new platform-native GUI implementation plan is documented in docs/GUI_ARCHITECTURE.md, docs/GUI_IMPLEMENTATION_GUIDE.md, docs/UI_UX.md and docs/BUILD_AND_RELEASE.md; the actual front ends and workflows are not implemented yet.

## 1. Product
Payvand (پیوند) is an offline-first, private-by-default native application for creating, signing, exchanging, and verifying general-purpose electronic documents. It is not a payment platform and is not limited to financial contracts.

Supported document intents:
- Agreement / contract
- Commitment / undertaking
- Request / application
- Consent / permission
- Declaration
- Notice / notification
- Minutes / record
- Other / user-defined

Document intent, optional legal classification, and optional financial section are separate concepts. No amount, currency, invoice, payment, wallet, donor, or transaction field is mandatory.

## 2. Platforms and operation
Active required targets: Windows x86_64, Linux x86_64 (Arch Linux release-critical), and Android arm64-v8a. macOS and iOS are deferred and must not consume implementation/release effort until the owner reopens that scope.
- Native per-platform front ends over the shared Rust engine: GTK 4/gtk4-rs on Linux, Win32/windows-rs on Windows, and a thin Java Android Activity/View shell with a Rust JNI bridge on Android. No browser, WebView, Electron, Tauri, Node, or local HTTP server.
- Default offline. No registration/account or central Payvand server.
- Identity creation, local signing, and cryptographic verification work without network.
- Network is optional and limited to TSA, OCSP/CRL, or CA functions after explicit user action.

## 3. Identity
- Generate ECDSA P-256 private/public key and X.509 self-signed certificate using maintained standard libraries.
- Export/import password-protected PKCS#12 (.p12/.pfx) with strong modern encryption/KDF parameters. Reject silent legacy fallback.
- Show a random identity/device identifier and full SHA-256 certificate fingerprint.
- QR/export carries public certificate or fingerprint only; never private key/password.
- Multiple identities and device keys may exist locally.
- Trust states: Self-asserted, Fingerprint matched out-of-band, CA validated.
- A self-signed certificate name is self-asserted and is not civil identity verification.

## 4. Documents
- Create documents from a lightweight structured editor/template and import PDF.
- Metadata: title, subject, document kind, language, creation date, revision, participants, roles, optional notes.
- Participants can be author, signer, witness, recipient, or custom role.
- A financial extension may optionally add amount/currency/terms, but the general document schema remains finance-neutral.
- Generate PDF with correct Persian/Arabic joining, RTL paragraph layout, punctuation, ZWNJ, Latin segments, and line wrapping.
- Preview and show final version/hash before signing.
- After first signature, signed revision is immutable in app UX. Any edit creates a new revision/document; never rewrite signed bytes.

## 5. Signing
- Standard PAdES/CMS implementation behind a project-owned Rust trait.
- ECDSA P-256 + SHA-256 initial profile, subject to independent interoperability tests.
- Visible signature appearance is optional and separate from cryptographic signature.
- Support one or multiple signers, sequentially or in configured order.
- Use incremental PDF updates so later signatures preserve earlier signatures.
- After every appended signature, re-validate all signatures and report revision changes.
- Require explicit confirmation of exact PDF revision/hash and selected identity before signing.
- Private keys never go into the PDF.

## 6. Verification
For each signature, report separate results for:
1. document byte-range integrity;
2. CMS cryptographic validity;
3. signer certificate and subject;
4. identity trust level;
5. certificate chain and validity interval;
6. revocation (good/revoked/unknown/not checked/unavailable);
7. trusted timestamp (valid/invalid/not present);
8. later PDF revisions and allowed modifications.

Do not collapse unknown, unavailable, or not checked into valid. A valid mathematical signature does not automatically verify civil identity or legal effect.

## 7. Evidence
Optional ZIP bundle:
- original signed PDF;
- canonical manifest and PDF hash;
- public certificates;
- timestamp token;
- OCSP/CRL responses if available;
- detailed validation report.
Never include P12, private key, passwords, recovery secrets, or plaintext secret material.

## 8. Local storage and privacy
- SQLite for metadata/index/settings only; PDFs and P12 files remain ordinary user-controlled files.
- Atomic writes and migrations.
- Do not persist passwords; no password remember feature in MVP.
- No document body, private key bytes, P12 password, or sensitive paths in logs.
- No telemetry, analytics, crash upload, or automatic cloud sync in MVP.
- No automatic external requests.
- Imported files are parsed read-only before signing. Preserve original source.

## 9. Persian-first UX
- Full Persian RTL UI, Vazirmatn, mixed bidi-safe display, Persian-friendly dates/numbers.
- Hashes, UUIDs, certificate identifiers, file paths, URLs, and technical values are LTR-isolated.
- No English placeholders in production UI.
- Dark/light theme. Accessibility, keyboard navigation, touch support, and reduced motion.

## 10. MVP scope
1. Identity create/import/export/unlock.
2. Fingerprint and public identity QR.
3. Document create/import/list/detail.
4. Persian PDF generation with tested shaping.
5. PAdES signing; multiple signatures.
6. Local verification.
7. Evidence export.
8. Native GUI, offline storage, Windows/Linux/Arch/Android build and release pipeline.

Later, after MVP: CA-backed identities, TSA, OCSP/CRL, B-LT/B-LTA, hardware tokens/PKCS#11, encrypted sync, advanced template designer.

## 11. Legal boundaries
Payvand reports technical facts. Self-signed keys do not prove civil identity. Legal effect depends on jurisdiction, document type, capacity, intent, mandatory formalities, and evidence. Do not claim Payvand makes every document a legally official instrument.
