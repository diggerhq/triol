mod common;
use common::*;
use tirol_codesign::blob::*;
use tirol_codesign::sha::HashType;
use tirol_codesign::{find_signature, Error, Signature};

fn parse(f: &[u8]) -> Result<Signature<'_>, Error> {
    find_signature(f).and_then(|r| Signature::parse(f, r))
}

#[test]
fn adhoc_roundtrip() {
    let f = adhoc();
    let s = parse(&f).unwrap();
    assert_eq!(s.cd.ident, b"org.tirol.k08");
    assert_eq!(s.cd.hash_type, HashType::Sha256);
    assert_eq!(s.cd.n_code_slots, 4);
    assert_eq!(s.cd.code_limit, TEXT as u64);
    assert_eq!(s.cd.exec_seg_flags, 1);
    assert!(s.is_adhoc());
    assert!(s.requirements.is_some());
    assert_eq!(s.cms, Some(&[][..]));
    assert_eq!(s.verify_all_pages(&f), Ok(()));
    // cdhash = SHA-256 of the CodeDirectory blob, first 20 bytes.
    let (at, len) = find_blob(&f, CSMAGIC_CODEDIRECTORY);
    assert_eq!(
        s.cd.cdhash()[..],
        tirol_codesign::sha::sha256(&f[at..at + len])[..20]
    );
}

#[test]
fn every_version_and_hash() {
    for version in [0x20001, 0x20100, 0x20200, 0x20300, 0x20400] {
        for ht in [
            HashType::Sha1,
            HashType::Sha256,
            HashType::Sha256Truncated,
            HashType::Sha384,
        ] {
            for page_shift in [0u8, 12, 14] {
                let f = build(&Spec {
                    version,
                    hashes: vec![ht],
                    page_shift,
                    text_pages: 2,
                    ..Spec::default()
                });
                let s =
                    parse(&f).unwrap_or_else(|e| panic!("{version:x} {ht:?} {page_shift}: {e:?}"));
                assert_eq!(s.cd.version, version);
                assert_eq!(s.verify_all_pages(&f), Ok(()));
                let pages = if page_shift == 0 {
                    1
                } else {
                    (2 * TEXT) >> page_shift
                };
                assert_eq!(s.cd.n_code_slots as usize, pages);
            }
        }
    }
}

#[test]
fn strongest_code_directory_wins() {
    let f = build(&Spec {
        hashes: vec![HashType::Sha1, HashType::Sha256],
        ..Spec::default()
    });
    let s = parse(&f).unwrap();
    assert_eq!(s.cd.hash_type, HashType::Sha256);
    assert_eq!(s.cd.slot, CSSLOT_ALTERNATE_CODEDIRECTORIES);
    assert_eq!(s.cds.iter().flatten().count(), 2);
}

#[test]
fn team_and_entitlements() {
    let f = build(&Spec {
        team: Some("ABCDE12345"),
        xml: Some(XML_ENT.as_bytes().to_vec()),
        der: Some(der_ent()),
        cd_flags: 0x10000,
        cms: Some(vec![0x30, 0x80, 0, 0]),
        ..Spec::default()
    });
    let s = parse(&f).unwrap();
    assert_eq!(s.cd.team_id, Some(&b"ABCDE12345"[..]));
    assert!(s.entitlements.is_some() && s.der_entitlements.is_some());
    assert!(!s.is_adhoc());
}

fn set_be(f: &mut [u8], at: usize, v: u32) {
    f[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

type Mutation = Box<dyn Fn(&mut Vec<u8>)>;

/// Each hostile mutation must be refused with the named error.
#[test]
fn hostile_signatures() {
    let base = build(&Spec {
        xml: Some(XML_ENT.as_bytes().to_vec()),
        der: Some(der_ent()),
        ..Spec::default()
    });
    let sig_off = TEXT;
    let (cd, _) = find_blob(&base, CSMAGIC_CODEDIRECTORY);
    let (xml, xml_len) = find_blob(&base, CSMAGIC_EMBEDDED_ENTITLEMENTS);
    let (der, _) = find_blob(&base, CSMAGIC_EMBEDDED_DER_ENTITLEMENTS);
    let cases: Vec<(&str, Mutation, Error)> = vec![
        ("not macho", Box::new(|f| f[0] ^= 1), Error::BadMachO),
        ("x86_64", Box::new(|f| f[4] = 7), Error::BadMachO),
        (
            "no LC_CODE_SIGNATURE",
            Box::new(|f| f[32 + 144] = 0x1e),
            Error::Unsigned,
        ),
        (
            "sig past EOF",
            Box::new(|f| {
                let n = f.len();
                f.truncate(n - 1)
            }),
            Error::BadRange,
        ),
        (
            "superblob magic",
            Box::new(move |f| f[sig_off + 3] ^= 1),
            Error::BadSuperblob,
        ),
        (
            "superblob count",
            Box::new(move |f| set_be(f, sig_off + 8, 1000)),
            Error::BadSuperblob,
        ),
        (
            "index offset past end",
            Box::new(move |f| set_be(f, sig_off + 16, 0x7fff_0000)),
            Error::BadSuperblob,
        ),
        (
            "duplicate slot",
            Box::new(move |f| set_be(f, sig_off + 20, 0)),
            Error::DuplicateSlot(0),
        ),
        (
            "no code directory",
            Box::new(move |f| set_be(f, sig_off + 12, 0x77)),
            Error::NoCodeDirectory,
        ),
        (
            "old version",
            Box::new(move |f| set_be(f, cd + 8, 0x20000)),
            Error::UnsupportedVersion(0x20000),
        ),
        (
            "future major",
            Box::new(move |f| set_be(f, cd + 8, 0x30000)),
            Error::UnsupportedVersion(0x30000),
        ),
        (
            "hash type",
            Box::new(move |f| f[cd + 37] = 9),
            Error::UnsupportedHashType(9),
        ),
        (
            "hash size",
            Box::new(move |f| f[cd + 36] = 20),
            Error::BadCodeDirectory("hash size"),
        ),
        (
            "page size",
            Box::new(move |f| f[cd + 39] = 40),
            Error::BadCodeDirectory("page size"),
        ),
        (
            "slot count",
            Box::new(move |f| set_be(f, cd + 28, 3)),
            Error::BadCodeDirectory("code slot count"),
        ),
        (
            "hash table past blob",
            Box::new(move |f| set_be(f, cd + 16, 0x10000)),
            Error::BadCodeDirectory("hash table bounds"),
        ),
        (
            "ident unterminated",
            Box::new(move |f| set_be(f, cd + 20, 0xffff)),
            Error::BadCodeDirectory("string offset"),
        ),
        (
            "scatter",
            Box::new(move |f| set_be(f, cd + 44, 4)),
            Error::UnsupportedScatter,
        ),
        (
            "code limit past signature",
            Box::new(move |f| set_be(f, cd + 32, TEXT as u32 + 4096)),
            Error::BadCodeDirectory("code slot count"),
        ),
        (
            "xml changed",
            Box::new(move |f| f[xml + 60] ^= 0x20),
            Error::SpecialSlotMismatch(5),
        ),
        (
            "der changed",
            Box::new(move |f| f[der + 30] ^= 1),
            Error::SpecialSlotMismatch(7),
        ),
        (
            "special slots cut",
            Box::new(move |f| set_be(f, cd + 24, 2)),
            Error::SpecialSlotMissing(5),
        ),
        (
            "xml malformed + rehash",
            Box::new(move |f| f[xml + xml_len - 3] = b'X'),
            Error::SpecialSlotMismatch(5),
        ),
    ];
    for (name, m, want) in cases {
        let mut f = base.clone();
        m(&mut f);
        let got = parse(&f).err();
        assert_eq!(got, Some(want), "{name}");
    }
    assert!(parse(&base).is_ok());
}

/// Slot 7 holds zeros but no DER blob is present: accepted. A non-zero hash without its
/// blob is refused.
#[test]
fn covered_slot_without_blob() {
    let f = build(&Spec {
        der: Some(der_ent()),
        ..Spec::default()
    });
    let sig = find_signature(&f).unwrap();
    // Drop the DER index entry by renaming its slot to an ignored one (6).
    let mut g = f.clone();
    let base = sig.offset as usize;
    let count = u32::from_be_bytes(g[base + 8..base + 12].try_into().unwrap()) as usize;
    for i in 0..count {
        let at = base + 12 + 8 * i;
        if g[at..at + 4] == 7u32.to_be_bytes() {
            g[at..at + 4].copy_from_slice(&6u32.to_be_bytes());
        }
    }
    let r = find_signature(&g)
        .and_then(|r| Signature::parse(&g, r))
        .err();
    assert_eq!(r, Some(Error::SpecialSlotMismatch(7)));
}

/// ld64-style: __LINKEDIT bytes before the signature are hashed, so the last code page is
/// short; a code limit reaching into the signature is refused.
#[test]
fn short_last_page_and_code_over_signature() {
    let f = build(&Spec {
        pad: 176,
        ..Spec::default()
    });
    let s = parse(&f).unwrap();
    assert_eq!(s.cd.code_limit, TEXT as u64 + 176);
    assert_eq!(s.cd.n_code_slots, 5);
    assert_eq!(s.cd.page_range(4), Some((TEXT as u64, TEXT as u64 + 176)));
    assert_eq!(s.verify_all_pages(&f), Ok(()));

    let mut g = build(&Spec {
        page_shift: 0,
        ..Spec::default()
    });
    let (cd, _) = find_blob(&g, CSMAGIC_CODEDIRECTORY);
    set_be(&mut g, cd + 32, TEXT as u32 + 8);
    assert_eq!(parse(&g).err(), Some(Error::BadRange));
}
