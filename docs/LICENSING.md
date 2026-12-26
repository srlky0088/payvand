# Payvand — licensing decision and third-party summary

## Project license (decided 2026-12-26, delegated by the owner)

**GPL-3.0-only** — see the `LICENSE` file at the repository root and
the `license` field in the workspace `Cargo.toml`.

Why `-only` rather than `-or-later`: the distributed binary links
Slint, which we take under its **GPL-3.0-only** option (its other
options are a paid royalty-free license and a commercial software
license), and `pdf_signer` under GPL-3.0-or-later. A combined work
must satisfy the strictest component license, so the binary as a
whole is distributed under GPL-3.0 terms. Declaring the project
itself GPL-3.0-only keeps one uniform license for the combined work
and matches the verified allow-list in `deny.toml`
(GPL-3.0-or-later remains allowed there for dependencies published
under it, e.g. `pdf_signer`).

Practical consequences:

- Corresponding source for any distributed binary must be offered
  under GPL-3.0 (this public repository is that source).
- No part of the combined binary may be relicensed under more
  permissive terms without replacing the GPL-3.0-only components.
- Future contributors contribute under GPL-3.0-only unless the
  owner records a different decision here.

## Third-party components

See [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md) for the
direct-dependency table. The authoritative, machine-checked list
is `cargo deny` against `deny.toml` in CI (licenses/bans/sources),
plus the `Cargo.lock` resolution. Font: Vazirmatn is bundled under
SIL Open Font License 1.1 (`crates/payvand-pdf-create/assets/fonts/Vazirmatn-OFL.txt`).

## Process notes

- New dependencies must pass `cargo deny` (allow-list in
  `deny.toml`) and `cargo audit` (`security.yml`, with justified
  `--ignore`s recorded there).
- The supplied ZED Pay archive was a visual reference only; no
  source code, logo artwork, or proprietary assets from it are
  included in this repository.
- This file replaces the earlier pre-selection checklist; the
  decision was delegated to the agent by the project owner on
  2026-12-26 and recorded here for auditability.
