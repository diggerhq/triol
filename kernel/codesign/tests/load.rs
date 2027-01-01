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
