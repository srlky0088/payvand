# Payvand — Security Specification and Threat Model

## 1. Objective and limits
Protect signing keys, document integrity, privacy, and independently verifiable signatures. No software can be guaranteed free of vulnerabilities. Never claim unhackable or zero vulnerabilities.

Out of scope: fully compromised OS, active keylogger, malicious firmware, coercion, or physical access to unlocked device. Communicate endpoint limitations.

## 2. Key and certificate
- Initial signing profile: ECDSA P-256 + SHA-256, X.509, standard CMS/PAdES.
- Password-protected PKCS#12 for file-based identity.
- Use modern PBES2/AES-256 and strong KDF parameters supported by implementation.
- No weak RC2/40, 3DES, or silent legacy fallback for export.
- Imported weak P12 must be warned about; require consent before using/re-exporting.
- Never persist password or plaintext key; no plaintext temporary key file.
- Unlock only on explicit user action; shortest practical key lifetime; use zeroize/secrecy where appropriate.
- Restrict Unix key file permissions to owner; explain same-user malware can still capture password/memory.
- No password in clipboard, logs, crash reports, screenshots, telemetry, QR, PDF, or evidence bundle.

## 3. Identity trust
States:
- Self-asserted: certificate identity fields are claims only.
- Fingerprint matched: full certificate SHA-256 fingerprint compared through an independent channel.
- CA validated: certificate chain and identity claims pass configured trust policy.
Self-signed does not equal real-world identity. Local trust revocation is not official certificate revocation.

## 4. Threats and mitigations
| Threat | Mitigation |
|---|---|
| PDF tampering | PAdES ByteRange/CMS verification and revision analysis |
| Fake signer name | Self-asserted label; fingerprint or CA trust |
| Wrong key | CMS verification against signer certificate |
| Private-key theft | P12 encryption, restrictive permissions, short unlock life |
| Secret leak | no plaintext temp files/logs; minimal memory exposure |
| Malicious PDF | parser limits, no active content, fuzzing, worker isolation where feasible |
| PDF shadow/incremental attack | revision-aware structural inspection and independent validator |
| Fake timestamp | validate RFC3161 response and TSA trust chain |
| Revoked certificate | OCSP/CRL; unknown/unavailable/not checked never means good |
| Supply-chain compromise | Cargo.lock pinning, license review of direct dependencies (THIRD-PARTY-NOTICES.md), minimal feature-gated dependency surface |

## 5. PDF-specific rules
- Detached CMS/PAdES only via standard maintained implementation.
- Verify ByteRange, message digest, CMS signature, certificate binding, timestamp, and revisions.
- Preserve signed bytes via incremental update.
- Reject unsupported or destructive rewrite paths.
- Do not execute PDF JavaScript, launch embedded files, or fetch external content automatically.
- Limit file size, page count, object count, stream expansion, nesting, image dimensions, memory, and processing time.
- Rendering failures must not be presented as complete/authoritative preview.

## 6. Optional online validation
TSA/OCSP/CRL/CA functions are opt-in and off by default. TSA receives only digest/required protocol data, not full document body. Strict TLS, hostname validation, timeouts, response caps, redirect policy. Network activity is disclosed. Preserve response and source/time. unavailable ≠ valid; not checked ≠ valid.

## 7. Verification reporting contract
Separate:
1. Document integrity
2. CMS cryptographic validity
3. Signer certificate
4. Identity trust status
5. Certificate time validity and chain
6. Revocation: good / revoked / unknown / unavailable / not checked
7. Timestamp: valid / invalid / absent / unavailable
8. Later PDF revisions and permitted changes

Do not show one green success state if a critical trust dimension is unknown.

## 8. Required security tests
- Known-answer crypto tests.
- Wrong password, malformed P12, damaged certificate.
- Wrong public key / altered signed bytes.
- Single and multiple signatures; all earlier signatures remain valid.
- Incremental revisions, overlapping fields, malformed xref, duplicate object IDs.
- PDF shadow-attack corpus.
- Decompression bombs, excessive pages/objects, nested streams, giant images.
- Fuzz CMS, ASN.1, X.509, P12, PDF parser paths.
- Expired/revoked/untrusted/unknown certificate cases.
- Fake timestamp and bad TSA chain.
- no-network-at-startup test.
- prove no private key/password/document content in logs/artifacts.
- independent PAdES verification using EU DSS or equivalent.
- cross-reader verification using an independent PDF viewer where possible.

Before public release: static analysis, dependency/license scan, fuzzing, SBOM, external security review, findings register, risk acceptance.
