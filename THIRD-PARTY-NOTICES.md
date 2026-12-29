# Third-party notices

Payvand itself is licensed under GPL-3.0-only (see `LICENSE`).
The components below are distributed with the binary under their
own licenses. This file lists the **direct** dependencies; the
exact versions of all direct and transitive dependencies are
pinned in `Cargo.lock` (see also `docs/LICENSING.md`).

| Component | License | Notes |
|---|---|---|
| pdf_signer | GPL-3.0-or-later | PAdES signing engine (`payvand-pdf`) |
| printpdf | MIT AND BSD-3-Clause | PDF generation/shaping (`payvand-pdf-create`) |
| Vazirmatn font (bundled) | SIL Open Font License 1.1 | `crates/payvand-pdf-create/assets/fonts/Vazirmatn-OFL.txt` (PDF generation) |
| rusqlite + libsqlite3-sys (bundled SQLite) | MIT (SQLite amalgamation itself is public domain) | Metadata store (`payvand-storage/sqlite`) |
| rfd | MIT | Existing optional native file dialog adapter (`payvand-platform/native-picker`); not used by the GTK front end |
| gtk4 (gtk-rs bindings) | MIT | Rust bindings for GTK 4 (`apps/payvand-linux`); see transitive entries for GLib/GIO/Pango bindings |
| GTK 4 runtime | LGPL-2.1-or-later | Operating-system-provided dynamically linked runtime on Linux; not bundled into the application executable or archive |
| windows-sys | MIT OR Apache-2.0 | Win32 API bindings (`apps/payvand-windows`); no extra Windows runtime bundled |
| Android SDK platform Views | Android SDK license terms | Platform-provided Activity/View framework; no third-party Android UI framework or library is bundled |
| Vazirmatn Regular (Android UI copy) | SIL Open Font License 1.1 | Android assets copy of the font already bundled by `payvand-pdf-create` |
| rcgen | MIT OR Apache-2.0 | Self-signed certificate generation for local identities |
| p256, ecdsa stack | BSD-3-Clause | ECDSA P-256 signing |
| RustCrypto `formats` (pkcs12, cms, pkcs8, pkcs5, der, spki, x509-cert) | MIT OR Apache-2.0 | PKCS#12/PKCS#8/PBES2 handling (pinned to a RustCrypto/formats git revision via `[patch.crates-io]`) |
| RustCrypto `hmac`, `sha2` | MIT OR Apache-2.0 | HMAC-SHA256 / SHA-256 |
| getrandom | MIT OR Apache-2.0 | Randomness for keys/salts |

Notable transitive components that ship inside the binary:
`lopdf` and `p12-keystore` (via `pdf_signer`; MIT/Apache-2.0 and
MIT respectively), `ring` (ISC/MIT/OpenSSL, via `rcgen`),
`allsorts-azul`/`ttf-parser` (MPL-2.0, via `printpdf` shaping),
`ashpd`/`zbus` (MIT, via `rfd` on Linux), and the Rust standard
library ecosystem crates resolved in `Cargo.lock`.
