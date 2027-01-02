// SPDX-License-Identifier: Apache-2.0
//! Check an explicitly provided DER CRL. Never fetch or authorize anything.
use std::{env, fs, process::ExitCode, time::SystemTime};
use tirol_codesign::{find_signature, Signature};

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().collect();
    let [_, image, crl] = args.as_slice() else {
        eprintln!("usage: root_crl ARM64_IMAGE ROOT_CRL_DER");
        return ExitCode::FAILURE;
    };
    let (Ok(image), Ok(crl), Ok(now)) = (
        fs::read(image),
        fs::read(crl),
        SystemTime::now().duration_since(SystemTime::UNIX_EPOCH),
    ) else {
        eprintln!("unavailable image, CRL or clock");
        return ExitCode::FAILURE;
    };
    let Ok(sig) = find_signature(&image).and_then(|r| Signature::parse(&image, r)) else {
        eprintln!("invalid signature container");
        return ExitCode::FAILURE;
    };
    let result = ghostty_cms::revocation::check_g2(&sig, &crl, now.as_secs());
    eprintln!("Developer ID G2 root CRL {result:?}. Leaf OCSP missing. No trust granted.");
    // The root CRL alone cannot complete revocation checks for the chain.
    ExitCode::FAILURE
}
