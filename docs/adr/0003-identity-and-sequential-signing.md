# ADR-0003: Local identity, public identity files, and sequential multi-signer packages

- Status: Accepted (2026-12-28, owner approval). Implementation not started; it is gated by the test plan below.
- Date: 2026-12-28
- Scope: identity model, public identity file, signing request, Payvand signature, chain binding, package, and the separation from PAdES
- Related: ADR-0002 (native UI), docs/SECURITY.md, crates/payvand-identity, crates/payvand-pdf

## Context

The current core already provides:

- `payvand-identity`: a self-signed ECDSA P-256 identity (rcgen), exported as a PKCS#12 keystore. The keystore uses PBES2, PBKDF2-HMAC-SHA-256 and AES-256-CBC with 600k iterations. Legacy algorithms are refused when creating keystores. Signing uses SHA-256 with ECDSA P-256 (p256 crate).
- `payvand-pdf`: a PAdES engine built on `pdf_signer`. It signs PDFs as incremental updates. Level B-B by default; B-T when a timestamp URL is given.
- `payvand-application`: `AppendSignature` refuses a duplicate signer fingerprint, verifies before signing, and derives the document status from the signing plan. The plan counts only participants with role `signer` and matches each signature to a participant by common name (CN).

What is missing: a shareable public identity format, a signing request that binds the signing order, a per-signature chain link, a package format for transferring them, and an explicit separation between PAdES signatures and Payvand's own signatures.

## Decision 1: one local identity per installation (application policy)

- An installation holds at most one active local identity. Creating another one is refused unless the user first performs an explicit reset, which removes the local keystore and records a reset event.
- This is an application policy. It is **not** proof that a person owns only one identity worldwide. Offline software cannot prove that.
- A display name is never proof of identity. Users must compare the fingerprint through a channel they trust (in person, a phone call, or a message they recognise).

## Decision 2: public identity file `.pvid`

- Contents: format version, algorithm identifier (`ecdsa-p256-sha256`), display name, identity ID (random 128-bit value, hex), public key (SEC1 uncompressed point), fingerprint (SHA-256 of the canonical public key encoding, shown as grouped hex), and a self-signature.
- The self-signature proves possession of the private key. It is made over a domain-separated canonical encoding of the fields above.
- It contains no private key, no password, and no keystore data.
- Import needs no password. The app stores the identity as **unverified** until the fingerprint is compared by the user.

## Decision 3: private key handling

- Generation uses the system CSPRNG through the existing crates. No primitive is implemented in this project.
- Storage stays the existing encrypted PKCS#12 keystore (0600 permissions) with a user passphrase.
- Export of the private key is a separate, optional backup action. It produces an encrypted keystore with its own passphrase. It never writes to `.pvid` or to any request or signature file.
- Passwords are never written to logs, arguments, clipboard, or reports.

## Decision 4: signing request `.pvrq`

- Created by the author. Contents, in canonical form: format version, request ID (random 128-bit), document SHA-256 (over the exact PDF bytes), document title and version, author identity (ID and fingerprint), ordered list of allowed signers (identity ID, fingerprint, expected display name, position), and the creation time labelled as the device clock.
- The request is signed by the author's key. Changing any field, the signer list, or the order invalidates that signature.
- Canonical form: JSON with sorted keys and no insignificant whitespace (RFC 8785 style). The exact byte encoding is fixed in the format specification and covered by golden test vectors.

## Decision 5: Payvand signature `.pvsig` and chain binding

Each signer `i` produces a signature over this canonical structure (domain tag `payvand-sig-v1`):

- operation type (`sign`), request ID, request SHA-256,
- document SHA-256 (exact bytes of the document that signer receives),
- signer identity ID and fingerprint, and signer position `i`,
- SHA-256 of the previous signature entry (for signer 1, a fixed "genesis" value derived from the request hash),
- the time as stated by the device clock, marked as untrusted unless a trusted timestamp is present.

Consequences:
- Changing the order, removing a signature, substituting one, or reusing a signature from another request makes the chain fail, because each entry depends on the hash of the previous entry and on the request ID.
- A signer refuses to sign unless: the request signature is valid, the author signature is valid, the PDF hash equals the request hash, the signer's own fingerprint matches the expected entry, it is that signer's turn, and all previous entries are valid.

## Decision 6: package `.pvpack`

- A container for: the PDF, the request, the public identity files of all parties, and the Payvand signature entries.
- Reading a package is treated as hostile input: size limits on every entry and on the total size, no path traversal, no symlinks, no duplicate names, strict schema validation, and no trust in file names.
- Final verification by the author recomputes every check from scratch. It does not trust stored status values.

## Decision 7: separation from PAdES

- A Payvand signature (`.pvsig` entry in a `.pvpack`) is a Payvand format. Its validation is performed only by Payvand. It must **not** be described as a PAdES or PDF standard signature.
- A PAdES signature is embedded in the PDF itself through incremental updates. The engine must produce it and verify it with standard tools. Each PAdES signer receives the latest PDF revision, adds a signature, and sends the new revision on.
- Payvand signature entries are not embedded in the PDF in this phase. Doing so would make the PDF appear to carry PAdES validity it does not have.
- Whether both kinds of signature are produced for the same document is an open decision (see below).

## Decision 8: trust states shown in the UI

Each signer is reported separately, with one of these states: valid; waiting to sign; invalid signature; unknown identity; fingerprint not yet confirmed by the user; document changed; invalid signing order; unauthorised signer. A combined "all green" indicator is not allowed while any signer is in a non-valid state.

## Decision 9: time

Times come from the device clock and are labelled as such. They are not presented as trusted times unless a timestamp authority token is verified.

## Decisions taken by the owner (replaces the open-decision list)

1. Canonical encoding: JSON with RFC 8785-style canonicalisation (human-readable, golden test vectors).
2. Both kinds of signature are produced where required: a PAdES signature is embedded in the PDF through incremental updates (for standard PDF readers), and a Payvand entry is recorded in the `.pvpack` that binds the chain. Each output states which kind of validity it carries.
3. A trusted timestamp is required for final completion only where a timestamp authority is configured for the package; without one, completion is labelled as using device-clock time.
4. Self-signature of `.pvid` and all signatures: ECDSA P-256 with SHA-256, the algorithm already used by the core. Ed25519 is not introduced in this phase.

Interpretation note: the owner's answer "a combination where required" was applied to the four questions above as listed.

## Consequences

- No new cryptographic primitive is implemented in this project.
- New dependencies require an update to THIRD-PARTY-NOTICES.md and licensing analysis before they are added.
- Implementation waits for approval of this ADR. Tests must cover: one-byte document change, signer reordering, signature removal and substitution, cross-request reuse, duplicate signers, unauthorised signers, malformed and oversized packages, and separate keystores acting as independent installations.

## Implementation notes (2026-12-28, as built)

- `identity_id` is derived: the first 128 bits of the certificate fingerprint, lower hex. This avoids a second stored value that could drift. It replaces the random ID in decision 2.
- `.pvid` (`crates/payvand-identity/src/public_identity.rs`): canonical JSON with sorted keys; `self_signature_hex` is the last member; the signature covers `payvand-pvid-v1\0` followed by the body. The public key comes from the certificate DER, which is included in the file, and the fingerprint is SHA-256 of that DER (same as the existing signer fingerprint).
- `.pvrq` and `.pvsig` (`crates/payvand-identity/src/signing_chain.rs`): canonical JSON with sorted keys and `author_signature_hex` / `signature_hex` as the last member. Domains: `payvand-pvrq-v1\0` and `payvand-pvsig-v1\0`.
- Chain link: the first entry references SHA-256 of the request text; each later entry references SHA-256 of the previous entry text.
- Verification rebuilds the canonical text from parsed fields and refuses any byte-level difference.
- `.pvpack` (`crates/payvand-identity/src/package.rs`): canonical JSON carrying the document hex, the request, the entries, and the `.pvid` texts. Decoding re-runs the full chain check, refuses unrelated identities, and refuses any non-canonical byte. Partial packages are accepted and report `complete: false`.
- Not yet implemented: PDF import and preview in the GUI, PAdES incremental multi-signature, GUI for identity and signing, cross-machine tests, and the Windows and Android front ends.
