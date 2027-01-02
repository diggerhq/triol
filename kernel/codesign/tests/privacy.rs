// SPDX-License-Identifier: Apache-2.0
//! Run the pinned case explicitly with K08_GHOSTTY pointing at the thin
//! ARM64 main from integration/ghostty/probe.py. No application code runs.
//! From kernel/codesign:
//! K08_GHOSTTY="$THIN" cargo test --locked --release --test privacy -- --include-ignored
mod common;
use common::{build, find_blob, Spec};
use tirol_codesign::flags::*;
use tirol_codesign::privacy::{classify, PrivacyError, PrivacyRequests};
use tirol_codesign::{process::LoadError, CsProcess, Error, ExecDenied, KILL_INVALID_PAGE};

const KEYS: [&str; 7] = [
    "com.apple.security.automation.apple-events",
    "com.apple.security.device.audio-input",
    "com.apple.security.device.camera",
    "com.apple.security.personal-information.addressbook",
    "com.apple.security.personal-information.calendars",
    "com.apple.security.personal-information.location",
    "com.apple.security.personal-information.photos-library",
];

fn xml(keys: &[&str]) -> String {
    let mut text = String::from("<plist><dict>");
    for key in keys {
        text.push_str(&format!("<key>{key}</key><true/>"));
    }
    text + "</dict></plist>"
}

// Short entries and a two-byte length for the enclosing dictionary.
fn der(keys: &[&str]) -> Vec<u8> {
    let mut entries = Vec::new();
    for key in keys {
        let n = u8::try_from(key.len()).unwrap();
        assert!(n < 123);
        entries.extend([0x30, n + 5, 0x0c, n]);
        entries.extend(key.bytes());
        entries.extend([1, 1, 0xff]);
    }
    let size = u16::try_from(entries.len()).unwrap();
    assert!(size >= 256);
    let mut bytes = vec![0x70, 0x82];
    bytes.extend((size + 7).to_be_bytes());
    bytes.extend([2, 1, 1, 0xb0, 0x82]);
    bytes.extend(size.to_be_bytes());
    bytes.extend(entries);
    bytes
}

fn image(xml: Option<String>, der: Option<Vec<u8>>) -> Vec<u8> {
    build(&Spec {
        xml: xml.map(String::into_bytes),
        der,
        ..Spec::default()
    })
}

fn check(xml: Option<String>, der: Option<Vec<u8>>) -> Result<PrivacyRequests, PrivacyError> {
    let bytes = image(xml, der);
    let process = CsProcess::load_enforced(1, 1, &bytes).unwrap();
    classify(process.signature().unwrap())
}

#[test]
fn requests_only_and_order_independent() {
    let mut reverse = KEYS;
    reverse.reverse();
    let bytes = image(Some(xml(&reverse)), Some(der(&KEYS)));
    let process = CsProcess::load_enforced(1, 1, &bytes).unwrap();
    let before = process.flags();
    let sig = process.signature().unwrap();
    assert!(sig.is_adhoc());
    assert_eq!(classify(sig).unwrap().keys, KEYS);
    assert_eq!(before, process.flags());
    assert_eq!(
        before & (CS_GET_TASK_ALLOW | CS_ENTITLEMENTS_VALIDATED | CS_PLATFORM_BINARY),
        0
    );
    assert_eq!(
        check(Some(xml(&KEYS)), Some(der(&reverse))).unwrap().keys,
        KEYS
    );
    assert_eq!(check(None, Some(der(&KEYS))), Err(PrivacyError::MissingXml));
    assert_eq!(check(Some(xml(&KEYS)), None), Err(PrivacyError::MissingDer));
    assert_eq!(check(None, None), Err(PrivacyError::MissingXml));
}

#[test]
fn missing_duplicate_unknown_or_privilege_changing() {
    let mut variants = vec![KEYS[..6].to_vec()];
    for key in [
        KEYS[0],
        "com.apple.security.unknown",
        "get-task-allow",
        "com.apple.security.get-task-allow",
        "com.apple.security.cs.allow-jit",
        "com.apple.security.cs.disable-library-validation",
        "com.apple.security.app-sandbox",
    ] {
        let mut keys = KEYS.to_vec();
        keys[6] = key;
        variants.push(keys);
        let mut extra = KEYS.to_vec();
        extra.push(key);
        variants.push(extra);
    }
    for keys in variants {
        // Rebuild the test image for each case so slot hashes are valid.
        assert_eq!(
            check(Some(xml(&keys)), Some(der(&KEYS))),
            Err(PrivacyError::UnsupportedXml)
        );
        assert_eq!(
            check(Some(xml(&KEYS)), Some(der(&keys))),
            Err(PrivacyError::UnsupportedDer)
        );
        assert!(check(Some(xml(&keys)), Some(der(&keys))).is_err());
    }
}

#[test]
fn non_boolean_and_false_are_not_requests() {
    for replacement in ["<false/>", "<integer>1</integer>", "<string>true</string>"] {
        let altered = xml(&KEYS).replacen("<true/>", replacement, 1);
        assert_eq!(
            check(Some(altered), Some(der(&KEYS))),
            Err(PrivacyError::UnsupportedXml)
        );
    }
    for value in [[1, 1, 0], [2, 1, 1], [0x0c, 1, b'1']] {
        let mut altered = der(&KEYS);
        let offset = altered.len() - 3;
        altered[offset..].copy_from_slice(&value);
        assert_eq!(
            check(Some(xml(&KEYS)), Some(altered)),
            Err(PrivacyError::UnsupportedDer)
        );
    }
}

#[test]
fn reject_xml_outside_the_literal_profile() {
    let good = xml(&KEYS);
    for altered in [
        good.replacen("<true/>", "<true ignored='yes'/>", 1),
        good.replacen("<key>", "<key unexpected>", 1),
        good.replacen("<dict>", "<dict extra>", 1),
        good.replacen("</key>", "</key junk>", 1),
        good.replacen("camera", "cam&#101;ra", 1),
        format!("<!DOCTYPE plist SYSTEM 'other'>{good}"),
        format!("<!-- ignored -->{good}"),
        format!("{good}\0"),
        format!("{}{}", " ".repeat(4096), good),
    ] {
        assert_eq!(
            check(Some(altered), Some(der(&KEYS))),
            Err(PrivacyError::UnsupportedXml)
        );
    }
}

#[test]
fn malformed_input_fails_at_signature_parse() {
    let good = der(&KEYS);
    let mut ber = good.clone();
    *ber.last_mut().unwrap() = 1;
    let mut trailing = good.clone();
    trailing.push(0);
    for bytes in [
        image(Some(xml(&KEYS)), Some(ber)),
        image(Some(xml(&KEYS)), Some(trailing)),
        image(Some(xml(&KEYS)), Some(good[..good.len() - 1].to_vec())),
        image(Some("<plist><dict>".into()), Some(good)),
    ] {
        assert_eq!(
            CsProcess::load_enforced(1, 1, &bytes).unwrap_err(),
            LoadError::Signature(ExecDenied(Error::BadEntitlements))
        );
    }
}

#[test]
fn integrity_checks_still_precede_classification() {
    let mut bytes = image(Some(xml(&KEYS)), Some(der(&KEYS)));
    for (magic, slot) in [(0xfade7171, 5), (0xfade7172, 7)] {
        let (off, _) = find_blob(&bytes, magic);
        bytes[off + 8] ^= 1;
        assert_eq!(
            CsProcess::load_enforced(1, 1, &bytes).unwrap_err(),
            LoadError::Signature(ExecDenied(Error::SpecialSlotMismatch(slot)))
        );
        bytes[off + 8] ^= 1;
    }
    bytes[common::TEXT - 1] ^= 1;
    assert_eq!(
        CsProcess::load_enforced(1, 1, &bytes).unwrap_err(),
        LoadError::Page(KILL_INVALID_PAGE)
    );
}

#[test]
#[ignore = "requires K08_GHOSTTY, the pinned 1.4.0 ARM64 slice"]
fn pinned_ghostty() {
    let bytes = std::fs::read(std::env::var_os("K08_GHOSTTY").expect("set K08_GHOSTTY")).unwrap();
    let hash = tirol_codesign::sha::sha256(&bytes);
    let hex = hash.iter().map(|b| format!("{b:02x}")).collect::<String>();
    assert_eq!(
        hex,
        "45580c2ba25c9c3d8ea5b900521af8364776b5c3f54c066137a6d10b440f3a80"
    );
    let process = CsProcess::load_enforced(1, 1, &bytes).unwrap();
    let sig = process.signature().unwrap();
    assert_eq!(process.pages_checked, 1341);
    assert_eq!(sig.cd.flags, CS_RUNTIME);
    assert_eq!(sig.cms.unwrap().len(), 9057);
    assert_eq!(sig.entitlements.unwrap().bytes.len(), 663);
    assert_eq!(sig.der_entitlements.unwrap().bytes.len(), 381);
    assert_eq!(classify(sig).unwrap().keys, KEYS);
    assert_eq!(
        process.flags(),
        CS_EXEC_DEFAULT | CS_RUNTIME | CS_RUNTIME_IMPLIES
    );
}
