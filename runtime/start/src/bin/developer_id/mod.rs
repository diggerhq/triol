// SPDX-License-Identifier: Apache-2.0
//! Diagnostic only. There is deliberately no launch-success return type.
mod seal;
use std::fs;
use std::io::Read;
use std::path::Path;
use tirol_start::{GuestStore, Kind, StartError};

fn denied(why: &str) -> StartError {
    StartError::Layout { why: why.into() }
}

// Read once, without normalizing plist bytes or adding them to TST0.
// Requires a stable local directory during inventory and reads.
fn read(path: &Path, limit: u64, why: &'static str) -> Result<Vec<u8>, StartError> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= limit) {
        return Err(denied(why));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut bytes))
        .map_err(|_| denied(why))?;
    if bytes.is_empty() || bytes.len() as u64 > limit {
        return Err(denied(why));
    }
    Ok(bytes)
}

pub(super) fn preflight(store: &GuestStore, main: &str, root: &Path) -> StartError {
    let Some(entry) = store.entry(main).filter(|e| e.kind == Kind::Executable) else {
        return denied("bundle executable missing");
    };
    let contents = root.join("Contents");
    let signing = contents.join("_CodeSignature");
    let macos = contents.join("MacOS");
    for dir in [root, &contents, &signing, &macos] {
        if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
            return denied("missing or invalid bundle directory");
        }
    }
    let info = match read(
        &contents.join("Info.plist"),
        1 << 20,
        "missing or invalid Info.plist",
    ) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let resources = match read(
        &signing.join("CodeResources"),
        16 << 20,
        "missing or invalid CodeResources",
    ) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut name = [0; 256];
    let Ok(executable) = tirol_packages::bundle::check_info(&info, &mut name) else {
        return denied("unsupported bundle metadata");
    };
    let image = match read(
        &macos.join(executable),
        2 * tirol_link_plan::macho::HOST_DYLIB_BYTES as u64,
        "missing or invalid bundle executable",
    ) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let Ok(slice) = tirol_packages::macho::select(&image) else {
        return denied("invalid bundle ARM64 selection");
    };
    if image[slice.range] != entry.bytes[..] {
        return denied("conflicting bundle ARM64 executable");
    }
    let signature: tirol_linker::Signature<'_> =
        match tirol_linker::inspect_bundle_main(&entry.bytes, main, &info, &resources) {
            Ok(sig) => sig,
            Err(e) => return StartError::Load(e),
        };
    let inventory = match seal::check(
        root,
        store,
        &entry.bytes,
        &signature,
        &info,
        &resources,
        executable,
    ) {
        Ok(result) => result,
        Err(error) => return error,
    };
    // No CMS trust, requirement evaluation or entitlement policy yet.
    // A successful hash comparison is never a substitute for these decisions.
    let claims = match tirol_codesign::privacy::classify(&signature) {
        Ok(requests) => format!("{} paired privacy requests", requests.keys.len()),
        Err(error) => format!("unsupported privacy profile ({error:?})"),
    };
    denied(&format!("{inventory}. CMS trust, requirement evaluation and entitlement policy unavailable. Unauthenticated {claims}, no grants"))
}
