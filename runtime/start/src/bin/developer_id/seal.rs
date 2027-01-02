// SPDX-License-Identifier: Apache-2.0
//! Bounded ARM64 consistency checks for the bundle layout inventoried in
//! integration/ghostty/seal.py (#900). Never evaluates signer requirements.
use super::{denied, read, StartError};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use tirol_codesign::{
    sha::{sha256, HashType},
    CsProcess, Signature,
};
use tirol_packages::{
    macho,
    plist::{Kind, Plist},
};
use tirol_start::GuestStore;

const FRAMEWORK: &str = "Contents/Frameworks/Sparkle.framework";
type Check<T> = Result<T, StartError>;

struct Inventory {
    files: BTreeSet<PathBuf>,
    children: BTreeMap<(PathBuf, PathBuf), [u8; 20]>,
    resources: usize,
    pages: u64,
}

impl Inventory {
    // Only paths enumerated as regular files can later be read. Never open a
    // path from files2 directly or descend into an alias.
    fn walk(root: &Path) -> Check<Self> {
        let framework = root.join(FRAMEWORK);
        let mut aliases = BTreeMap::new();
        for name in [
            "Sparkle",
            "Updater.app",
            "Resources",
            "Autoupdate",
            "XPCServices",
        ] {
            aliases.insert(
                framework.join(name),
                Path::new("Versions/Current").join(name),
            );
        }
        aliases.insert(framework.join("Versions/Current"), PathBuf::from("B"));
        let mut todo = vec![root.to_owned()];
        let mut files = BTreeSet::new();
        let mut left = 2048usize;
        let mut bytes = 160u64 << 20;
        let invalid = |_| denied("invalid bundle inventory");
        while let Some(dir) = todo.pop() {
            let mut empty = true;
            for entry in fs::read_dir(dir).map_err(invalid)? {
                empty = false;
                left = left
                    .checked_sub(1)
                    .ok_or_else(|| denied("bundle entry limit"))?;
                let path = entry.map_err(invalid)?.path();
                let meta = fs::symlink_metadata(&path).map_err(invalid)?;
                if meta.is_symlink() {
                    if aliases.remove(&path).as_deref().map(Path::as_os_str)
                        != Some(fs::read_link(&path).map_err(invalid)?.as_os_str())
                    {
                        return Err(denied("unexpected bundle alias"));
                    }
                } else if meta.is_dir() {
                    todo.push(path);
                } else if meta.is_file() {
                    bytes = bytes
                        .checked_sub(meta.len())
                        .ok_or_else(|| denied("bundle size limit"))?;
                    files.insert(path);
                } else {
                    return Err(denied("invalid bundle file type"));
                }
            }
            if empty {
                return Err(denied("empty bundle directory"));
            }
        }
        if !aliases.is_empty() {
            return Err(denied("missing bundle alias"));
        }
        Ok(Self {
            files,
            children: BTreeMap::new(),
            resources: 0,
            pages: 0,
        })
    }

    fn consume(&mut self, path: &Path) -> Check<()> {
        if !self.files.remove(path) {
            return Err(denied("missing or repeated bundle file"));
        }
        Ok(())
    }

    fn take(&mut self, path: &Path) -> Check<Vec<u8>> {
        self.consume(path)?;
        read(path, 16 << 20, "invalid bundle file")
    }

    fn manifest(
        &mut self,
        base: &Path,
        info_path: &str,
        info: &[u8],
        manifest: &[u8],
    ) -> Check<()> {
        let bad = || denied("unsupported resource manifest");
        if manifest.len() > 512 * 1024 {
            return Err(denied("resource manifest size limit"));
        }
        let doc = Plist::parse_manifest(manifest).map_err(|_| bad())?;
        let files = doc
            .root()
            .get("files2")
            .filter(|v| v.kind() == Kind::Dict)
            .ok_or_else(bad)?;
        for (key, entry) in files.items() {
            let mut name = [0; 1024];
            let path = key.ok_or_else(bad)?.text(&mut name).map_err(|_| bad())?;
            if path
                .split('/')
                .any(|part| tirol_packages::hfs::check_name(part).is_err())
                || entry.kind() != Kind::Dict
            {
                return Err(bad());
            }
            let target = base.join(path);
            let count = entry.items().count();
            if let Some(hash) = entry.get("cdhash") {
                if count != 2
                    || !entry
                        .get("requirement")
                        .is_some_and(|v| v.kind() == Kind::String)
                {
                    return Err(bad());
                }
                let mut buf = [0; 20];
                if hash.data(&mut buf).map_err(|_| bad())?.len() != 20
                    || self
                        .children
                        .insert((base.to_owned(), target), buf)
                        .is_some()
                {
                    return Err(bad());
                }
            } else {
                let optional = entry.get("optional");
                if count != 1 + usize::from(optional.is_some())
                    || optional.is_some_and(|v| v.as_bool().is_none())
                {
                    return Err(bad());
                }
                let mut buf = [0; 32];
                let hash = entry
                    .get("hash2")
                    .ok_or_else(bad)?
                    .data(&mut buf)
                    .map_err(|_| bad())?;
                // Sparkle additionally lists its own sealed Info.plist.
                let digest = if path == info_path {
                    sha256(info)
                } else {
                    sha256(&self.take(&target)?)
                };
                if hash != digest {
                    return Err(denied("resource SHA-256 mismatch"));
                }
                self.resources += 1;
            }
        }
        Ok(())
    }
}

fn directory(sig: &Signature<'_>, len: usize) -> Check<()> {
    if sig.is_adhoc()
        || sig.cds.iter().flatten().count() != 1
        || sig.cd.hash_type != HashType::Sha256
        || sig.cd.n_code_slots == 0
        || sig.range.offset as usize + sig.range.size as usize != len
        || sig.requirements.is_none()
    {
        return Err(denied("unsupported bundle CodeDirectory"));
    }
    Ok(())
}

pub(super) fn check(
    root: &Path,
    store: &GuestStore,
    main: &[u8],
    signature: &Signature<'_>,
    info: &[u8],
    resources: &[u8],
    executable: &str,
) -> Check<String> {
    directory(signature, main.len())?;
    let mut inv = Inventory::walk(root)?;
    let contents = root.join("Contents");
    let framework = root.join(FRAMEWORK).join("Versions/B");
    for path in [
        contents.join("MacOS").join(executable),
        contents.join("Info.plist"),
        contents.join("_CodeSignature/CodeResources"),
    ] {
        inv.consume(&path)?;
    }
    inv.pages = u64::from(signature.cd.n_code_slots);
    inv.manifest(&contents, "Info.plist", info, resources)?;
    for path in [
        contents.join("PkgInfo"),
        framework.join("Updater.app/Contents/PkgInfo"),
    ] {
        if inv.take(&path)? != b"APPL????" {
            return Err(denied("unexpected PkgInfo"));
        }
    }

    // The nested roots are fixed independently of the untrusted manifests.
    // Each reference belongs to its own parent and must be consumed once.
    let children = [
        (
            &contents,
            contents.join("PlugIns/DockTilePlugin.plugin"),
            "Contents",
            "MacOS/DockTilePlugin",
            macho::CodeKind::Bundle,
        ),
        (
            &contents,
            root.join(FRAMEWORK),
            "Versions/B",
            "Sparkle",
            macho::CodeKind::Dylib,
        ),
        (
            &framework,
            framework.join("Autoupdate"),
            "",
            "",
            macho::CodeKind::Executable,
        ),
        (
            &framework,
            framework.join("Updater.app"),
            "Contents",
            "MacOS/Updater",
            macho::CodeKind::Executable,
        ),
        (
            &framework,
            framework.join("XPCServices/Installer.xpc"),
            "Contents",
            "MacOS/Installer",
            macho::CodeKind::Executable,
        ),
        (
            &framework,
            framework.join("XPCServices/Downloader.xpc"),
            "Contents",
            "MacOS/Downloader",
            macho::CodeKind::Executable,
        ),
    ];
    let nested = children.len();
    for (parent, key, subdir, binary, kind) in children {
        let digest = inv
            .children
            .remove(&(parent.clone(), key.clone()))
            .ok_or_else(|| denied("missing nested code reference"))?;
        let base = key.join(subdir);
        let path = if binary.is_empty() {
            key
        } else {
            base.join(binary)
        };
        let data = inv.take(&path)?;
        let slice = macho::select_code(&data, kind)
            .map_err(|_| denied("invalid nested ARM64 selection"))?;
        let arm = &data[slice.range];
        let process = CsProcess::load_enforced(0, 0, arm)
            .map_err(|_| denied("nested signature preflight denied"))?;
        let sig = process
            .signature()
            .ok_or_else(|| denied("missing nested signature"))?;
        directory(sig, arm.len())?;
        if sig.cd.cdhash() != digest {
            return Err(denied("nested cdhash mismatch"));
        }
        inv.pages += u64::from(sig.cd.n_code_slots);

        if binary.is_empty() {
            // Standalone Autoupdate has no Info.plist or resource manifest.
            if sig.cd.n_special_slots != 2 || sig.cd.special_slot(1) != Some(&[0; 32][..]) {
                return Err(denied("unexpected standalone special slot"));
            }
            continue;
        }
        let info_path = if base == framework {
            "Resources/Info.plist"
        } else {
            "Info.plist"
        };
        let child_info = inv.take(&base.join(info_path))?;
        let manifest = inv.take(&base.join("_CodeSignature/CodeResources"))?;
        if sig.cd.n_special_slots != 3
            || sig.cd.special_slot(1) != Some(&sha256(&child_info)[..])
            || sig.cd.special_slot(3) != Some(&sha256(&manifest)[..])
        {
            return Err(denied("nested external slot mismatch"));
        }
        if base == framework {
            for entry in store.entries().iter().filter(|entry| {
                Path::new(&entry.path).ends_with("Sparkle.framework/Versions/B/Sparkle")
            }) {
                if entry.kind != tirol_start::Kind::Dylib || entry.bytes != arm {
                    return Err(denied("conflicting stored Sparkle"));
                }
            }
        }
        inv.manifest(&base, info_path, &child_info, &manifest)?;
    }
    if !inv.files.is_empty() || !inv.children.is_empty() {
        return Err(denied("unlisted file or unvisited nested code"));
    }
    Ok(format!(
        "{} resource hashes, {nested} nested cdhashes, {} ARM64 pages",
        inv.resources, inv.pages
    ))
}
