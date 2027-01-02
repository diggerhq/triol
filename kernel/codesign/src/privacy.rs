// SPDX-License-Identifier: Apache-2.0
//! Classify the paired privacy declarations observed in Ghostty 1.4.0.
//! No allocation, permissions, process flags, identity or trust decisions.
//!
//! The two dictionaries must each equal the same seven-key set, in any
//! order, with every value Boolean true. XML accepts only literal tags,
//! XML whitespace and the optional standard declaration and plist DTD.
//! Both payloads are limited to 4 KiB. Any other shape is unsupported.
//! The inventory comes from the ARM64 main pinned by integration/ghostty.
//! No executable or application source is included.

use crate::entitlements::{Der, Value};
use crate::Signature;

const REQUESTS: [&str; 7] = [
    "com.apple.security.automation.apple-events",
    "com.apple.security.device.audio-input",
    "com.apple.security.device.camera",
    "com.apple.security.personal-information.addressbook",
    "com.apple.security.personal-information.calendars",
    "com.apple.security.personal-information.location",
    "com.apple.security.personal-information.photos-library",
];

/// Diagnostic metadata only. No key in this list authorizes its operation.
#[derive(Debug, PartialEq, Eq)]
pub struct PrivacyRequests {
    pub keys: &'static [&'static str],
}

#[derive(Debug, PartialEq, Eq)]
pub enum PrivacyError {
    MissingXml,
    MissingDer,
    UnsupportedXml,
    UnsupportedDer,
}

/// Inspect the immutable signature returned by `CsProcess::load_enforced`.
/// This only checks claims. The caller must independently enforce image role,
/// signing policy, integrity and denial of access to protected resources.
/// Never use a successful classification as an admission or consent token.
pub fn classify(signature: &Signature<'_>) -> Result<PrivacyRequests, PrivacyError> {
    let xml = signature.entitlements.ok_or(PrivacyError::MissingXml)?;
    let der = signature.der_entitlements.ok_or(PrivacyError::MissingDer)?;
    // Signature parsing already checked the blob framing and special slots.
    // Bound additional policy work even for a large, structurally valid plist.
    const MAX_PAYLOAD: usize = 4096;
    let bounded = |bytes: &[u8]| (8..=8 + MAX_PAYLOAD).contains(&bytes.len());
    if !bounded(xml.bytes) || !exact_xml(xml.payload()) {
        return Err(PrivacyError::UnsupportedXml);
    }
    if !bounded(der.bytes) || !exact_der(der.payload()) {
        return Err(PrivacyError::UnsupportedDer);
    }
    Ok(PrivacyRequests { keys: &REQUESTS })
}

fn exact_der(bytes: &[u8]) -> bool {
    let Ok(dict) = Der::parse(bytes) else {
        return false;
    };
    // get() returns the first occurrence. Counting every entry AND checking
    // seven distinct required keys excludes both duplicates and extras.
    dict.len() == REQUESTS.len()
        && REQUESTS
            .iter()
            .all(|key| dict.get(key) == Some(Value::Bool(true)))
}

fn space(s: &str) -> &str {
    s.trim_start_matches([' ', '\t', '\r', '\n'])
}

// The general XML reader skips declarations and attributes. For this profile
// recognize only a literal plist envelope, literal keys and true booleans.
// Never resolve external entities or normalize key text.
fn exact_xml(bytes: &[u8]) -> bool {
    const DECL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
    const DTD: &str = r#"<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">"#;
    let Ok(s) = core::str::from_utf8(bytes) else {
        return false;
    };
    let s = space(s.strip_prefix(DECL).unwrap_or(s));
    let s = space(s.strip_prefix(DTD).unwrap_or(s));
    let Some(s) = s
        .strip_prefix(r#"<plist version="1.0">"#)
        .or_else(|| s.strip_prefix("<plist>"))
    else {
        return false;
    };
    let Some(mut rest) = space(s).strip_prefix("<dict>") else {
        return false;
    };
    let mut seen = [false; REQUESTS.len()];
    for _ in 0..REQUESTS.len() {
        let Some((key, tail)) = space(rest)
            .strip_prefix("<key>")
            .and_then(|s| s.split_once("</key>"))
        else {
            return false;
        };
        let Some(index) = REQUESTS.iter().position(|&name| name == key) else {
            return false;
        };
        if seen[index] {
            return false;
        }
        seen[index] = true;
        let Some(next) = space(tail).strip_prefix("<true/>") else {
            return false;
        };
        rest = next;
    }
    space(rest)
        .strip_prefix("</dict>")
        .and_then(|s| space(s).strip_prefix("</plist>"))
        .is_some_and(|s| space(s).is_empty())
}
