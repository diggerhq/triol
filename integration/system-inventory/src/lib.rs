// SPDX-License-Identifier: Apache-2.0
//! Host-side release inventory. Does not grant platform or launch privileges.
#![forbid(unsafe_code)]

use openssl::{
    pkey::{Id, PKey},
    sha::sha256,
    sign::Verifier,
};
use tirol_start::{GuestStore, Kind};

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Role,
    MissingInterpreter,
    MissingLibraries,
    NoReleasePolicy,
    Signature,
}

struct Release {
    public_key: [u8; 32],
    build: [u8; 32],
}

// Provisioned by the release process, never derived from guest inputs.
const RELEASE: Option<Release> = None;

/// Encode the complete system-only store. The build ID is the SHA-256 of the
/// release's build record and must be independently pinned by the verifier.
pub fn inventory(store: &GuestStore, build: &[u8; 32]) -> Result<Vec<u8>, Error> {
    let mut entries: Vec<_> = store.entries().iter().collect();
    entries.sort_unstable_by_key(|e| &e.path);
    let mut payload = b"Tirol\0C05\0arm64\0system-inventory\0v1\0".to_vec();
    payload.extend(build);
    payload.extend((entries.len() as u32).to_be_bytes());
    let mut interpreter = false;
    for entry in entries {
        let path = entry.path.as_str();
        if entry.bytes.is_empty() || path.chars().any(char::is_control) {
            return Err(Error::Role);
        }
        let role = match entry.kind {
            Kind::Interpreter if path == "/usr/lib/dyld" => {
                interpreter = true;
                1
            }
            Kind::Dylib
                if path != "/usr/lib/dyld"
                    && (path.starts_with("/usr/lib/") || path.starts_with("/System/Library/")) =>
            {
                2
            }
            _ => return Err(Error::Role),
        };
        payload.push(role);
        payload.extend((path.len() as u32).to_be_bytes());
        payload.extend(path.as_bytes());
        payload.extend((entry.bytes.len() as u64).to_be_bytes());
        payload.extend(sha256(&entry.bytes));
    }
    if !interpreter {
        return Err(Error::MissingInterpreter);
    }
    if store.entries().len() < 2 {
        return Err(Error::MissingLibraries);
    }
    Ok(payload)
}

/// A successful comparison refers only to these immutable bytes.
/// The caller must still validate each image and account for the entire closure.
pub struct SignedInventory<'a>(&'a GuestStore);

impl<'a> SignedInventory<'a> {
    pub fn store(&self) -> &'a GuestStore {
        self.0
    }
}

pub fn verify<'a>(store: &'a GuestStore, signature: &[u8]) -> Result<SignedInventory<'a>, Error> {
    check(store, signature, &RELEASE.ok_or(Error::NoReleasePolicy)?)
}

fn check<'a>(
    store: &'a GuestStore,
    signature: &[u8],
    release: &Release,
) -> Result<SignedInventory<'a>, Error> {
    let data = inventory(store, &release.build)?;
    let key = PKey::public_key_from_raw_bytes(&release.public_key, Id::ED25519)
        .map_err(|_| Error::Signature)?;
    if signature.len() != 64
        || !Verifier::new_without_digest(&key)
            .and_then(|mut v| v.verify_oneshot(signature, &data))
            .map_err(|_| Error::Signature)?
    {
        return Err(Error::Signature);
    }
    Ok(SignedInventory(store))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openssl::sign::Signer;

    const DYLD: &str = "/usr/lib/dyld";
    const LIB: &str = "/usr/lib/libSystem.B.dylib";
    const FRAMEWORK: &str = "/System/Library/Frameworks/Test.framework/Test";

    fn store(rows: &[(&str, Kind, &[u8])]) -> GuestStore {
        let mut s = GuestStore::cpu_with_signed_interpreter();
        for &(path, kind, bytes) in rows {
            s.add(path, kind, bytes.to_vec()).unwrap();
        }
        s
    }

    #[test]
    fn complete_set_and_build_are_signed() {
        let interpreter = (DYLD, Kind::Interpreter, &b"dyld"[..]);
        let library = (LIB, Kind::Dylib, &b"lib"[..]);
        let framework = (FRAMEWORK, Kind::Dylib, &b"framework"[..]);
        let key = PKey::generate_ed25519().unwrap();
        let release = Release {
            public_key: key.raw_public_key().unwrap().try_into().unwrap(),
            build: [3; 32],
        };
        let original = store(&[interpreter, library, framework]);
        let data = inventory(&original, &release.build).unwrap();
        let signature = Signer::new_without_digest(&key)
            .unwrap()
            .sign_oneshot_to_vec(&data)
            .unwrap();
        let reordered = store(&[framework, interpreter, library]);
        let checked = check(&reordered, &signature, &release).unwrap();
        assert!(std::ptr::eq(checked.store(), &reordered));
        assert_eq!(
            verify(&original, &signature).err(),
            Some(Error::NoReleasePolicy)
        );
        for changed in [
            store(&[interpreter, library]),
            store(&[
                interpreter,
                library,
                framework,
                ("/usr/lib/extra", Kind::Dylib, b"lib"),
            ]),
            store(&[
                interpreter,
                ("/usr/lib/alias", Kind::Dylib, b"lib"),
                framework,
            ]),
            store(&[interpreter, (LIB, Kind::Dylib, b"Lib"), framework]),
            store(&[(DYLD, Kind::Interpreter, b"dyLd"), library, framework]),
        ] {
            assert_eq!(
                check(&changed, &signature, &release).err(),
                Some(Error::Signature)
            );
        }
        let wrong_key = PKey::generate_ed25519().unwrap();
        for wrong in [
            Release {
                build: [4; 32],
                ..release
            },
            Release {
                public_key: wrong_key.raw_public_key().unwrap().try_into().unwrap(),
                ..release
            },
        ] {
            assert_eq!(
                check(&original, &signature, &wrong).err(),
                Some(Error::Signature)
            );
        }
        for invalid in [&signature[..63], &[0; 64], &[0; 65]] {
            assert_eq!(
                check(&original, invalid, &release).err(),
                Some(Error::Signature)
            );
        }
    }

    #[test]
    fn system_roles_only() {
        let dyld = (DYLD, Kind::Interpreter, &b"dyld"[..]);
        let library = (LIB, Kind::Dylib, &b"lib"[..]);
        for bad in [
            (LIB, Kind::Executable, &b"exec"[..]),
            (LIB, Kind::Interpreter, b"other"),
            (LIB, Kind::Dylib, b""),
            ("/Applications/App.app/lib", Kind::Dylib, b"app"),
            ("/usr/libx/lib", Kind::Dylib, b"other"),
            ("/usr/lib/a\nb", Kind::Dylib, b"other"),
        ] {
            assert_eq!(inventory(&store(&[dyld, bad]), &[0; 32]), Err(Error::Role));
        }
        assert_eq!(
            inventory(&store(&[(DYLD, Kind::Dylib, b"lib")]), &[0; 32]),
            Err(Error::Role)
        );
        assert_eq!(
            inventory(&store(&[dyld]), &[0; 32]),
            Err(Error::MissingLibraries)
        );
        assert_eq!(
            inventory(&store(&[library]), &[0; 32]),
            Err(Error::MissingInterpreter)
        );
    }
}
