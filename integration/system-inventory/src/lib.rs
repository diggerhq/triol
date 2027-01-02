// SPDX-License-Identifier: Apache-2.0
//! Host-side release inventory. Does not grant platform or launch privileges.
#![forbid(unsafe_code)]

use openssl::{
    pkey::{Id, PKey},
    sha::sha256,
    sign::Verifier,
};
use tirol_codesign::{
    flags::{CS_ADHOC, CS_LINKER_SIGNED},
    sha::HashType,
    CsProcess,
};
use tirol_link_plan::{macho, Unsupported};
use tirol_start::{GuestStore, Kind};

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Role,
    InstallName(String),
    Integrity(String),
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
    let data = encode(store, build)?;
    for entry in store.entries() {
        let bad_id = || Error::InstallName(entry.path.clone());
        let bad_signature = || Error::Integrity(entry.path.clone());
        let image = macho::parse_dependency(&entry.bytes, true).map_err(|_| bad_id())?;
        // A12 reports unrecognized file types in the unsupported list and
        // uses Dylib as a placeholder. Never treat that as an image role.
        if image.kind != macho::Kind::Dylib
            || image.id != Some(entry.path.as_str())
            || image
                .unsupported
                .iter()
                .any(|u| matches!(u, Unsupported::FileType(_) | Unsupported::CpuSubtype(_)))
        {
            return Err(bad_id());
        }
        if entry.kind == Kind::Interpreter {
            tirol_linker::check_interpreter_integrity(&entry.bytes, &entry.path)
                .map_err(|_| bad_signature())?;
            continue;
        }
        let process = CsProcess::load_enforced(0, 0, &entry.bytes).map_err(|_| bad_signature())?;
        let sig = process.signature().ok_or_else(bad_signature)?;
        if ![CS_ADHOC, CS_ADHOC | CS_LINKER_SIGNED].contains(&sig.cd.flags)
            || sig.cd.hash_type != HashType::Sha256
            || sig.cd.n_code_slots == 0
            || process.pages_checked != u64::from(sig.cd.n_code_slots)
            || sig.cms.is_some_and(|v| !v.is_empty())
            || sig.entitlements.is_some()
            || sig.der_entitlements.is_some()
            || sig.cds.iter().flatten().count() != 1
            || u64::from(sig.range.offset) + u64::from(sig.range.size) != entry.bytes.len() as u64
        {
            return Err(bad_signature());
        }
    }
    Ok(data)
}

fn encode(store: &GuestStore, build: &[u8; 32]) -> Result<Vec<u8>, Error> {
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
    verify_detached(&data, signature, release)?;
    Ok(SignedInventory(store))
}

fn verify_detached(data: &[u8], signature: &[u8], release: &Release) -> Result<(), Error> {
    let key = PKey::public_key_from_raw_bytes(&release.public_key, Id::ED25519)
        .map_err(|_| Error::Signature)?;
    if signature.len() != 64
        || !Verifier::new_without_digest(&key)
            .and_then(|mut v| v.verify_oneshot(signature, data))
            .map_err(|_| Error::Signature)?
    {
        return Err(Error::Signature);
    }
    Ok(())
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
        let data = encode(&original, &release.build).unwrap();
        let signature = Signer::new_without_digest(&key)
            .unwrap()
            .sign_oneshot_to_vec(&data)
            .unwrap();
        let reordered = store(&[framework, interpreter, library]);
        let compare = |s: &GuestStore, sig: &[u8], policy: &Release| {
            verify_detached(&encode(s, &policy.build)?, sig, policy)
        };
        compare(&reordered, &signature, &release).unwrap();
        assert!(matches!(
            check(&original, &signature, &release),
            Err(Error::InstallName(_))
        ));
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
                compare(&changed, &signature, &release).err(),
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
                compare(&original, &signature, &wrong).err(),
                Some(Error::Signature)
            );
        }
        for invalid in [&signature[..63], &[0; 64], &[0; 65]] {
            assert_eq!(
                compare(&original, invalid, &release).err(),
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
            assert_eq!(encode(&store(&[dyld, bad]), &[0; 32]), Err(Error::Role));
        }
        assert_eq!(
            encode(&store(&[(DYLD, Kind::Dylib, b"lib")]), &[0; 32]),
            Err(Error::Role)
        );
        assert_eq!(
            encode(&store(&[dyld]), &[0; 32]),
            Err(Error::MissingLibraries)
        );
        assert_eq!(
            encode(&store(&[library]), &[0; 32]),
            Err(Error::MissingInterpreter)
        );
    }

    #[test]
    #[ignore = "run check.sh to build ARM64 inputs"]
    fn arm64_inventory() {
        let tmp = std::path::PathBuf::from(std::env::var_os("INVENTORY_FIXTURES").unwrap());
        let read = |name: &str| std::fs::read(tmp.join(name)).unwrap();
        let interpreter = read("dyld-lookup-signed");
        let library = read("signed-lib");
        let dyld = (DYLD, Kind::Interpreter, interpreter.as_slice());
        let lib = (LIB, Kind::Dylib, library.as_slice());
        let s = store(&[dyld, lib]);
        let key = PKey::generate_ed25519().unwrap();
        let policy = Release {
            public_key: key.raw_public_key().unwrap().try_into().unwrap(),
            build: [1; 32],
        };
        let sig = Signer::new_without_digest(&key)
            .unwrap()
            .sign_oneshot_to_vec(&inventory(&s, &policy.build).unwrap())
            .unwrap();
        assert!(std::ptr::eq(check(&s, &sig, &policy).unwrap().store(), &s));
        let candidate = |path, bytes: &[u8]| {
            inventory(&store(&[dyld, (path, Kind::Dylib, bytes)]), &policy.build)
        };
        assert_eq!(
            candidate(FRAMEWORK, &library),
            Err(Error::InstallName(FRAMEWORK.into()))
        );
        assert_eq!(
            candidate(LIB, &read("libSystem.B.dylib")),
            Err(Error::Integrity(LIB.into()))
        );
        assert_eq!(
            candidate(LIB, &read("c05prog")),
            Err(Error::InstallName(LIB.into()))
        );
        let mut changed = library.clone();
        changed[8192] ^= 1;
        assert_eq!(candidate(LIB, &changed), Err(Error::Integrity(LIB.into())));
        let mut other = interpreter.clone();
        other[8192] ^= 1;
        assert_eq!(
            inventory(
                &store(&[(DYLD, Kind::Interpreter, &other), lib]),
                &policy.build
            ),
            Err(Error::Integrity(DYLD.into()))
        );
    }
}
