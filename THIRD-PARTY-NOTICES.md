# Third-party notices

Payvand itself is licensed under GPL-3.0-only (see `LICENSE`).
The components below are distributed with the binary under their
own licenses. This file lists the **direct** dependencies; the
complete machine-checked license list (including transitive
dependencies) is enforced in CI by `cargo deny` against
`deny.toml`, and the exact versions are pinned in `Cargo.lock`.

| Component | License | Notes |
|---|---|---|
| Slint (`slint`, `slint-build`) | GPL-3.0-only (option taken) | GUI toolkit; also offered royalty-free/commercial by its authors — Payvand uses the GPL option |
| pdf_signer | GPL-3.0-or-later | PAdES signing engine (`payvand-pdf`) |
| printpdf | MIT AND BSD-3-Clause | PDF generation/shaping (`payvand-pdf-create`) |
| Vazirmatn font (bundled) | SIL Open Font License 1.1 | `crates/payvand-pdf-create/assets/fonts/Vazirmatn-OFL.txt` (PDF generation + GUI text) |
| rusqlite + libsqlite3-sys (bundled SQLite) | MIT (SQLite amalgamation itself is public domain) | Metadata store (`payvand-storage/sqlite`) |
| rfd | MIT | Native file dialogs (`payvand-platform/native-picker`) |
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
library ecosystem crates resolved in `Cargo.lock`. `cargo deny`
rejects anything outside the allow-list in `deny.toml`.
