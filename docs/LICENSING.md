# Payvand — licensing decision and third-party summary

## Project license (decided 2026-12-26, delegated by the owner)

**GPL-3.0-only** — see the `LICENSE` file at the repository root and
the `license` field in the workspace `Cargo.toml`.

Why `-only` rather than `-or-later`: the distributed binary links
`pdf_signer`, which is published under GPL-3.0-or-later. A combined
work must satisfy the strictest component license, so the binary as
a whole is distributed under GPL-3.0 terms; declaring the project
itself GPL-3.0-only keeps one uniform license for the combined work.
(`pdf_signer`'s or-later terms are compatible with inclusion in a
GPL-3.0-only distribution; every other direct dependency is under
permissive licenses — see `THIRD-PARTY-NOTICES.md`.)

Practical consequences:

- Corresponding source for any distributed binary must be offered
  under GPL-3.0 (this public repository is that source).
- No part of the combined binary may be relicensed under more
  permissive terms without replacing the components that require
  GPL-3.0 terms.
- Future contributors contribute under GPL-3.0-only unless the
  owner records a different decision here.

## Third-party components

See [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md) for the
direct-dependency table; exact versions are pinned in
`Cargo.lock`. Font: Vazirmatn is bundled under
SIL Open Font License 1.1 (`crates/payvand-pdf-create/assets/fonts/Vazirmatn-OFL.txt`).

## Process notes

- New dependencies must be license-checked before adoption and
  recorded in `THIRD-PARTY-NOTICES.md`; versions are pinned in
  `Cargo.lock`.
- The supplied ZED Pay archive was a visual reference only; no
  source code, logo artwork, or proprietary assets from it are
  included in this repository.
- This file replaces the earlier pre-selection checklist; the
  decision was delegated to the agent by the project owner on
  2026-12-26 and recorded here for auditability.
