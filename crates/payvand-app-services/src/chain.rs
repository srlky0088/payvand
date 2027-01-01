//! Public identities, signing requests, and sequential signature packages
//! for the front ends (ADR-0003).
//!
//! Business rules live in `payvand-identity` (`public_identity`,
//! `signing_chain`, `package`). This module only locates files, unlocks the
//! local keystore with the user's passphrase, and maps errors and results to
//! DTOs. Passphrases are never written anywhere by this module.

use super::{AppError, Session, read_bounded_pdf};
use payvand_application::ListIdentities;
use payvand_crypto::SecretPassword;
use payvand_identity::adapter::{Pkcs12Signer, import_pkcs12};
use payvand_identity::package::{Package, VerifiedPackage, decode_and_verify, encode};
use payvand_identity::public_identity::{PublicIdentity, export, parse_and_verify};
use payvand_identity::signing_chain::{create_request, sign_next};
use payvand_platform::{Clock as _, SystemClock};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// A verified public identity (`.pvid`) held by this installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PublicIdentityDto {
    pub display_name: String,
    pub identity_id: String,
    pub fingerprint_sha256_hex: String,
}

/// An identity that may be bound to a signer slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SignerChoiceDto {
    pub fingerprint_sha256_hex: String,
    pub label: String,
}

/// Signing state of one position in a package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackageSignerDto {
    pub position: usize,
    pub display_name: String,
    pub fingerprint_sha256_hex: String,
    pub signed: bool,
}

/// Verified report of a package. `complete` is true only when every
/// position has a verified signature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackageReportDto {
    pub request_id: String,
    pub complete: bool,
    pub signers: Vec<PackageSignerDto>,
}

fn is_fingerprint(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn chain_error(err: impl std::fmt::Debug) -> AppError {
    AppError::Verify(format!("{err:?}"))
}

fn identity_error(err: impl std::fmt::Debug) -> AppError {
    AppError::Identity(format!("{err:?}"))
}

fn public_dto(public: &PublicIdentity) -> PublicIdentityDto {
    PublicIdentityDto {
        display_name: public.display_name.clone(),
        identity_id: public.identity_id.clone(),
        fingerprint_sha256_hex: payvand_crypto::hex_lower(&public.fingerprint),
    }
}

fn report_dto(verified: &VerifiedPackage) -> PackageReportDto {
    PackageReportDto {
        request_id: verified.report.request_id.clone(),
        complete: verified.report.complete,
        signers: verified
            .report
            .signers
            .iter()
            .map(|status| PackageSignerDto {
                position: status.position,
                display_name: status.display_name.clone(),
                fingerprint_sha256_hex: payvand_crypto::hex_lower(&status.fingerprint),
                signed: status.signed,
            })
            .collect(),
    }
}

impl Session {
    /// Directory of imported public identities: `<db>.people/<fingerprint>.pvid`.
    fn people_dir(&self) -> PathBuf {
        let mut path = self.db_path().to_path_buf();
        path.set_extension("people");
        path
    }

    /// Directory holding this installation's own public identity, so that
    /// verification and signing can name the local author without a passphrase:
    /// `<db>.self/<fingerprint>.pvid`. Removed on reset.
    fn self_dir(&self) -> PathBuf {
        let mut path = self.db_path().to_path_buf();
        path.set_extension("self");
        path
    }

    /// Identities that may be bound to a signer slot: this installation's own
    /// identity and imported public identities, one entry per fingerprint.
    ///
    /// # Errors
    /// [`AppError`] when the registry or the people directory cannot be read.
    pub fn signer_choices(&self) -> Result<Vec<SignerChoiceDto>, AppError> {
        let mut choices: Vec<SignerChoiceDto> = Vec::new();
        for identity in self.list_identities()? {
            choices.push(SignerChoiceDto {
                label: format!("{} (این دستگاه)", identity.subject_name),
                fingerprint_sha256_hex: identity.fingerprint_sha256_hex,
            });
        }
        for person in self.list_public_identities()? {
            if choices
                .iter()
                .any(|c| c.fingerprint_sha256_hex == person.fingerprint_sha256_hex)
            {
                continue;
            }
            choices.push(SignerChoiceDto {
                label: person.display_name,
                fingerprint_sha256_hex: person.fingerprint_sha256_hex,
            });
        }
        Ok(choices)
    }

    /// Record the public identity of a freshly created local identity.
    pub(crate) fn remember_self(&self, signer: &Pkcs12Signer, name: &str) -> Result<(), AppError> {
        let text = export(signer, name).map_err(identity_error)?;
        let dir = self.self_dir();
        std::fs::create_dir_all(&dir)
            .map_err(|err| AppError::Io(format!("{}: {err}", dir.display())))?;
        let fingerprint = payvand_crypto::hex_lower(signer.fingerprint());
        let target = dir.join(format!("{fingerprint}.pvid"));
        std::fs::write(&target, text.as_bytes())
            .map_err(|err| AppError::Io(format!("{}: {err}", target.display())))
    }

    /// Unlock the local identity with its passphrase. The keystore is read
    /// from the registry; the passphrase is used only for this call.
    fn unlock_local(
        &self,
        identity_id: &str,
        password: &str,
    ) -> Result<(Pkcs12Signer, String), AppError> {
        let registry = self.identity_registry();
        let entry = ListIdentities { store: &registry }
            .execute()
            .map_err(|err| AppError::Store(err.to_string()))?
            .into_iter()
            .find(|entry| entry.id == identity_id)
            .ok_or_else(|| AppError::Identity("هویت محلی پیدا نشد".to_owned()))?;
        let der = std::fs::read(&entry.p12_path)
            .map_err(|err| AppError::Io(format!("{}: {err}", entry.p12_path)))?;
        let imported = import_pkcs12(
            identity_id,
            &der,
            &SecretPassword::from_text(password),
            SystemClock.now_unix(),
        )
        .map_err(identity_error)?;
        Ok((imported.signer, entry.subject_name))
    }

    /// Load an imported public identity by fingerprint. Returns the verified
    /// identity and its canonical `.pvid` text.
    fn load_person(&self, fingerprint_hex: &str) -> Result<(PublicIdentity, String), AppError> {
        if !is_fingerprint(fingerprint_hex) {
            return Err(AppError::Identity("اثرانگشت نامعتبر است".to_owned()));
        }
        let mut path = self.people_dir().join(format!("{fingerprint_hex}.pvid"));
        if !path.exists() {
            path = self.self_dir().join(format!("{fingerprint_hex}.pvid"));
        }
        let bytes = read_bounded_pdf(&path)?;
        let public = parse_and_verify(&bytes).map_err(identity_error)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| AppError::Identity("فایل هویت عمومی معتبر نیست".to_owned()))?;
        Ok((public, text))
    }

    /// Write this installation's public identity (`.pvid`) to `out_path`.
    /// The file never contains the private key or the passphrase.
    ///
    /// # Errors
    /// [`AppError::Identity`] when the passphrase is wrong or the identity is
    /// missing; [`AppError::Io`] on a write failure.
    pub fn export_my_identity(
        &self,
        identity_id: &str,
        password: &str,
        out_path: &Path,
    ) -> Result<PublicIdentityDto, AppError> {
        let (signer, name) = self.unlock_local(identity_id, password)?;
        let text = export(&signer, &name).map_err(identity_error)?;
        let public = parse_and_verify(text.as_bytes()).map_err(identity_error)?;
        std::fs::write(out_path, text.as_bytes())
            .map_err(|err| AppError::Io(format!("{}: {err}", out_path.display())))?;
        Ok(public_dto(&public))
    }

    /// Verify a `.pvid` file and store it in this installation's people list.
    /// Nothing is trusted by name: the fingerprint must still be compared
    /// through a channel the user trusts.
    ///
    /// # Errors
    /// [`AppError::Identity`] when the file does not verify.
    pub fn import_public_identity(&self, path: &Path) -> Result<PublicIdentityDto, AppError> {
        let bytes = read_bounded_pdf(path)?;
        let public = parse_and_verify(&bytes).map_err(identity_error)?;
        let fingerprint = payvand_crypto::hex_lower(&public.fingerprint);
        let dir = self.people_dir();
        std::fs::create_dir_all(&dir)
            .map_err(|err| AppError::Io(format!("{}: {err}", dir.display())))?;
        let target = dir.join(format!("{fingerprint}.pvid"));
        if !target.exists() {
            std::fs::write(&target, &bytes)
                .map_err(|err| AppError::Io(format!("{}: {err}", target.display())))?;
        }
        Ok(public_dto(&public))
    }

    /// List imported public identities that still verify, ordered by name.
    ///
    /// # Errors
    /// [`AppError::Io`] when the people directory cannot be read.
    pub fn list_public_identities(&self) -> Result<Vec<PublicIdentityDto>, AppError> {
        let dir = self.people_dir();
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut people = Vec::new();
        for entry in std::fs::read_dir(&dir)
            .map_err(|err| AppError::Io(format!("{}: {err}", dir.display())))?
        {
            let path = entry.map_err(|err| AppError::Io(err.to_string()))?.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("pvid") {
                continue;
            }
            // A file that no longer verifies is skipped, never listed as trusted.
            if let Ok(public) = parse_and_verify(&read_bounded_pdf(&path)?) {
                people.push(public_dto(&public));
            }
        }
        people.sort_by(|a, b| a.display_name.cmp(&b.display_name));
        Ok(people)
    }

    /// Create a signing request for a PDF and write the (unsigned) package.
    /// `signer_fingerprints` are the imported identities that must sign, in order.
    ///
    /// # Errors
    /// [`AppError`] on a wrong passphrase, unknown signer, oversized PDF, or write failure.
    pub fn create_signing_package(
        &self,
        identity_id: &str,
        password: &str,
        title: &str,
        document_path: &Path,
        signer_fingerprints: &[String],
        out_path: &Path,
    ) -> Result<PackageReportDto, AppError> {
        let (signer, name) = self.unlock_local(identity_id, password)?;
        let author_text = export(&signer, &name).map_err(identity_error)?;
        let author = parse_and_verify(author_text.as_bytes()).map_err(identity_error)?;
        let document = read_bounded_pdf(document_path)?;

        let mut signers = Vec::with_capacity(signer_fingerprints.len());
        let mut identity_texts = vec![author_text];
        for fingerprint in signer_fingerprints {
            // The author is one of the signers: use this installation's own
            // identity, which is not stored in the people directory.
            if *fingerprint == payvand_crypto::hex_lower(&author.fingerprint) {
                signers.push(author.clone());
                continue;
            }
            let (person, text) = self.load_person(fingerprint)?;
            identity_texts.push(text);
            signers.push(person);
        }

        let request = create_request(&signer, &name, title, &document, &signers)
            .map_err(chain_error)?;
        let bytes = encode(&Package {
            document,
            request,
            entries: Vec::new(),
            identities: identity_texts,
        })
        .map_err(chain_error)?;
        std::fs::write(out_path, &bytes)
            .map_err(|err| AppError::Io(format!("{}: {err}", out_path.display())))?;
        let verified = decode_and_verify(&bytes, &author).map_err(chain_error)?;
        Ok(report_dto(&verified))
    }

    /// Verify the package so far and add this installation's signature.
    /// Refused when it is not this signer's turn, the document changed, or
    /// any earlier entry does not verify.
    ///
    /// # Errors
    /// [`AppError`] for a wrong passphrase, a package that does not verify,
    /// or a signer who may not sign now.
    pub fn sign_package(
        &self,
        package_path: &Path,
        identity_id: &str,
        password: &str,
        author_fingerprint: &str,
        out_path: &Path,
    ) -> Result<PackageReportDto, AppError> {
        let (signer, _name) = self.unlock_local(identity_id, password)?;
        let (author, _) = self.load_person(author_fingerprint)?;
        let bytes = read_bounded_pdf(package_path)?;
        let verified = decode_and_verify(&bytes, &author).map_err(chain_error)?;

        let prior: Vec<&[u8]> = verified
            .package
            .entries
            .iter()
            .map(String::as_bytes)
            .collect();
        let entry = sign_next(
            verified.package.request.as_bytes(),
            &author,
            &verified.package.document,
            &prior,
            &verified.identities,
            &signer,
        )
        .map_err(chain_error)?;

        let mut entries = verified.package.entries.clone();
        entries.push(entry);
        let out = encode(&Package {
            document: verified.package.document.clone(),
            request: verified.package.request.clone(),
            entries,
            identities: verified.package.identities.clone(),
        })
        .map_err(chain_error)?;
        std::fs::write(out_path, &out)
            .map_err(|err| AppError::Io(format!("{}: {err}", out_path.display())))?;
        let check = decode_and_verify(&out, &author).map_err(chain_error)?;
        Ok(report_dto(&check))
    }

    /// Verify a package from scratch and report every position separately.
    ///
    /// # Errors
    /// [`AppError::Verify`] when the package or any signature does not verify.
    pub fn verify_package(
        &self,
        package_path: &Path,
        author_fingerprint: &str,
    ) -> Result<PackageReportDto, AppError> {
        let (author, _) = self.load_person(author_fingerprint)?;
        let bytes = read_bounded_pdf(package_path)?;
        let verified = decode_and_verify(&bytes, &author).map_err(chain_error)?;
        Ok(report_dto(&verified))
    }

    /// Copy a package to `out_path` only when every signature is present and
    /// verified. A partial package is refused.
    ///
    /// # Errors
    /// [`AppError::Verify`] when the package is incomplete or invalid.
    pub fn export_final_package(
        &self,
        package_path: &Path,
        author_fingerprint: &str,
        out_path: &Path,
    ) -> Result<PackageReportDto, AppError> {
        let (author, _) = self.load_person(author_fingerprint)?;
        let bytes = read_bounded_pdf(package_path)?;
        let verified = decode_and_verify(&bytes, &author).map_err(chain_error)?;
        if !verified.is_complete() {
            return Err(AppError::Verify(
                "بسته کامل نیست؛ هنوز همه امضاها ثبت نشده‌اند".to_owned(),
            ));
        }
        std::fs::write(out_path, &bytes)
            .map_err(|err| AppError::Io(format!("{}: {err}", out_path.display())))?;
        Ok(report_dto(&verified))
    }

    /// Explicit reset: remove the local identity and its keystore file. This
    /// is the only way to create a new local identity on this installation.
    ///
    /// # Errors
    /// [`AppError::Store`] when the registry cannot be updated.
    pub fn reset_local_identity(&self) -> Result<usize, AppError> {
        let identities = self.list_identities()?;
        for identity in &identities {
            self.unregister_identity(&identity.id)?;
            // The keystore is the identity; removing it is the reset itself.
            let _ = std::fs::remove_file(&identity.p12_path);
        }
        // The recorded public identity goes with it.
        let _ = std::fs::remove_dir_all(self.self_dir());
        Ok(identities.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ParticipantSpec;

    fn scratch(name: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::env::temp_dir().join(format!("payvand-chain-{}-{n}-{name}", std::process::id()))
    }

    fn cleanup(db: &Path) {
        let _ = std::fs::remove_file(db);
        for suffix in ["identities", "people", "documents"] {
            let mut path = db.to_path_buf();
            path.set_extension(suffix);
            let _ = std::fs::remove_dir_all(path);
        }
    }

    #[test]
    fn full_flow_across_two_installations() {
        let db_a = scratch("a.json");
        let db_b = scratch("b.json");
        let work = scratch("files");
        std::fs::create_dir_all(&work).unwrap();
        let alice_db = Session::open(&db_a).unwrap();
        let bob_db = Session::open(&db_b).unwrap();

        alice_db
            .create_identity("alice-id", "Alice", "alice-pass-2026")
            .unwrap();
        bob_db
            .create_identity("bob-id", "Bob", "bob-pass-2026")
            .unwrap();

        // The two installations exchange only public identity files.
        let alice_file = work.join("alice.pvid");
        let bob_file = work.join("bob.pvid");
        let alice = alice_db
            .export_my_identity("alice-id", "alice-pass-2026", &alice_file)
            .unwrap();
        let bob = bob_db
            .export_my_identity("bob-id", "bob-pass-2026", &bob_file)
            .unwrap();
        bob_db.import_public_identity(&alice_file).unwrap();
        alice_db.import_public_identity(&bob_file).unwrap();
        let alice_fp = alice.fingerprint_sha256_hex.clone();
        let bob_fp = bob.fingerprint_sha256_hex.clone();

        let pdf = work.join("contract.pdf");
        std::fs::write(&pdf, b"%PDF-1.7\nfull flow contract\n%%EOF\n").unwrap();
        let pkg1 = work.join("pkg1.pvpack");
        let created = alice_db
            .create_signing_package(
                "alice-id",
                "alice-pass-2026",
                "قرارداد آزمون",
                &pdf,
                &[alice_fp.clone(), bob_fp.clone()],
                &pkg1,
            )
            .unwrap();
        assert!(!created.complete);
        assert_eq!(created.signers.len(), 2);

        // Alice signs first, then Bob, on his own installation.
        let pkg2 = work.join("pkg2.pvpack");
        let after_alice = alice_db
            .sign_package(&pkg1, "alice-id", "alice-pass-2026", &alice_fp, &pkg2)
            .unwrap();
        assert!(after_alice.signers[0].signed && !after_alice.signers[1].signed);

        let pkg3 = work.join("pkg3.pvpack");
        let after_bob = bob_db
            .sign_package(&pkg2, "bob-id", "bob-pass-2026", &alice_fp, &pkg3)
            .unwrap();
        assert!(after_bob.complete);

        // Alice verifies from scratch and exports the final package.
        let final_pkg = work.join("final.pvpack");
        let done = alice_db
            .export_final_package(&pkg3, &alice_fp, &final_pkg)
            .unwrap();
        assert!(done.complete && final_pkg.exists());

        // Bob cannot sign again: it is no longer his turn.
        assert!(bob_db
            .sign_package(&pkg3, "bob-id", "bob-pass-2026", &alice_fp, &work.join("x.pvpack"))
            .is_err());
        // A wrong passphrase unlocks nothing.
        assert!(alice_db
            .sign_package(&pkg1, "alice-id", "wrong-pass-0000", &alice_fp, &work.join("y.pvpack"))
            .is_err());
        // A partial package is never exported as final.
        assert!(alice_db
            .export_final_package(&pkg2, &alice_fp, &work.join("z.pvpack"))
            .is_err());
        // Changing one hex digit of the stored document is refused.
        let mut text = std::fs::read_to_string(&pkg3).unwrap();
        let at = text.find("\"document_hex\":\"").unwrap() + 16;
        let flipped = if text.as_bytes()[at] == b'0' { "1" } else { "0" };
        text.replace_range(at..at + 1, flipped);
        std::fs::write(work.join("tampered.pvpack"), text).unwrap();
        assert!(alice_db
            .verify_package(&work.join("tampered.pvpack"), &alice_fp)
            .is_err());

        cleanup(&db_a);
        cleanup(&db_b);
        let _ = std::fs::remove_dir_all(&work);
    }

    #[test]
    fn signer_binding_is_stored_and_choices_include_own_identity() {
        let db = scratch("bind.json");
        let session = Session::open(&db).unwrap();
        let me = session
            .create_identity("me-id", "Me", "me-pass-2026")
            .unwrap();

        let choices = session.signer_choices().unwrap();
        assert!(
            choices
                .iter()
                .any(|c| c.fingerprint_sha256_hex == me.fingerprint_sha256_hex),
            "own identity must be offered as a signer"
        );

        let specs = vec![
            ParticipantSpec {
                name: "امضاکننده".to_owned(),
                role_key: "signer".to_owned(),
                identity_fingerprint: Some(me.fingerprint_sha256_hex.clone()),
            },
            ParticipantSpec {
                name: "شاهد".to_owned(),
                role_key: "witness".to_owned(),
                identity_fingerprint: None,
            },
        ];
        let doc = session
            .create_document_with_participants("d-bind", "عنوان", "", "agreement", "متن", &specs, None)
            .unwrap();
        assert_eq!(
            doc.participants[0].identity_fingerprint.as_deref(),
            Some(me.fingerprint_sha256_hex.as_str())
        );
        assert_eq!(doc.participants[1].identity_fingerprint, None);

        // A malformed fingerprint is refused, not silently dropped.
        let bad = vec![ParticipantSpec {
            name: "x".to_owned(),
            role_key: "signer".to_owned(),
            identity_fingerprint: Some("XYZ".to_owned()),
        }];
        assert!(
            session
                .create_document_with_participants("d-bad", "عنوان", "", "agreement", "متن", &bad, None)
                .is_err()
        );
    }

    #[test]
    fn only_one_local_identity_per_installation() {
        let db = scratch("single.json");
        let session = Session::open(&db).unwrap();
        session
            .create_identity("first-id", "First", "first-pass-2026")
            .unwrap();
        assert!(session
            .create_identity("second-id", "Second", "second-pass-2026")
            .is_err());
        assert_eq!(session.reset_local_identity().unwrap(), 1);
        session
            .create_identity("second-id", "Second", "second-pass-2026")
            .unwrap();
        cleanup(&db);
    }
}
