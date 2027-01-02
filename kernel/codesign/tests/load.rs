mod common;
use common::*;
use tirol_codesign::{process::LoadError, CsProcess, Error, ExecDenied, KILL_INVALID_PAGE};

#[test]
fn signed_images() {
    for (name, xml, der) in [
        ("xml", true, false),
        ("der", false, true),
        ("both", true, true),
    ] {
        let mut data = build(&Spec {
            xml: xml.then(|| XML_ENT.as_bytes().to_vec()),
            der: der.then(der_ent),
            ..Spec::default()
        });
        let p = CsProcess::load_enforced(1, 1, &data).unwrap();
        assert_eq!(p.flags(), 0x22000205);
        if let Ok(dir) = std::env::var("K08_REAL_DIR") {
            std::fs::write(std::path::Path::new(&dir).join(name), &data).unwrap();
        }
        for (present, magic, slot) in [(xml, 0xfade7171, 5), (der, 0xfade7172, 7)] {
            if present {
                let (off, _) = find_blob(&data, magic);
                data[off + 8] ^= 1;
                assert_eq!(
                    CsProcess::load_enforced(1, 1, &data).unwrap_err(),
                    LoadError::Signature(ExecDenied(Error::SpecialSlotMismatch(slot)))
                );
                data[off + 8] ^= 1;
            }
        }
        data[TEXT - 7] ^= 1;
        assert_eq!(
            CsProcess::load_enforced(1, 1, &data).unwrap_err(),
            LoadError::Page(KILL_INVALID_PAGE)
        );
    }
}

#[test]
fn reject_uncovered_tail_and_external_range() {
    use tirol_codesign::{Signature, SignatureRange};
    let mut image = adhoc();
    let (cd, _) = find_blob(&image, 0xfade0c02);
    image[cd + 32..cd + 36].copy_from_slice(&((TEXT - 1) as u32).to_be_bytes());
    assert_eq!(
        CsProcess::load_enforced(1, 1, &image).unwrap_err(),
        LoadError::Signature(ExecDenied(Error::BadRange))
    );
    let range = SignatureRange {
        offset: u32::MAX,
        size: 8,
    };
    assert_eq!(
        Signature::parse(&image, range).unwrap_err(),
        Error::BadRange
    );
}

#[test]
fn policy_only_applies_after_verification() {
    use tirol_codesign::{Mode, PageVerdict};
    for mode in [Mode::Record, Mode::Warn, Mode::Enforce] {
        let mut image = adhoc();
        let mut p = CsProcess::load_verified(1, 1, &image, mode).unwrap();
        let mut frame = image[..TEXT].to_vec();
        frame[512] ^= 1;
        assert_eq!(
            p.on_map(0, &frame, true),
            match mode {
                Mode::Enforce => PageVerdict::Kill(KILL_INVALID_PAGE),
                _ => PageVerdict::Tolerated,
            }
        );
        assert_eq!(p.flags() & 1 != 0, mode == Mode::Record);
        image[512] ^= 1;
        assert_eq!(
            CsProcess::load_verified(1, 1, &image, mode).unwrap_err(),
            LoadError::Page(KILL_INVALID_PAGE)
        );
        assert!(CsProcess::load_verified(1, 1, &[], mode).is_err());
    }
}

#[test]
fn signed_probe() {
    if let Ok(dir) = std::env::var("K08_PROBE_DIR") {
        for name in ["query", "unsupported"] {
            let code = std::fs::read(format!("{dir}/{name}.bin")).unwrap();
            let image = build_payload(
                &Spec {
                    xml: Some(XML_ENT.as_bytes().to_vec()),
                    der: Some(der_ent()),
                    ..Spec::default()
                },
                &code,
            );
            CsProcess::load_enforced(1, 1, &image).unwrap();
            std::fs::write(format!("{dir}/{name}"), image).unwrap();
        }
    }
}
