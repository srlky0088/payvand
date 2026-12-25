# Payvand — Open-source and third-party licensing

The user wants an open-source core and a private repository during development. A private GitHub repository and the license of distributed binaries are separate issues.

Before selecting Slint/PDF libraries:
1. Confirm the current exact license of Slint and chosen feature set.
2. Confirm pdf_signer, printpdf, hayro, SQLite, QR, font, and every transitive dependency license.
3. Generate an automated report from Cargo.lock.
4. Add exact license texts and THIRD-PARTY-NOTICES.
5. Confirm the project's own LICENSE with the owner before first binary distribution.

Do not assume "open source" means unrestricted commercial use. Some toolkit/crate choices may be GPL/AGPL or have multiple licensing options. If GPL dependencies are linked, review corresponding-source obligations before distributing binaries; keeping the GitHub repo private does not eliminate applicable distribution obligations.

The supplied ZED Pay archive is a visual reference. Do not copy source code, logo artwork, fonts, or proprietary assets into Payvand without confirming rights and licenses. Build a Payvand logo. Use Vazirmatn only after verifying its font license and include attribution where required.
