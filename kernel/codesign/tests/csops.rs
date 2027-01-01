mod common;
use common::*;
use tirol_codesign::csops::*;
use tirol_codesign::flags::*;
use tirol_codesign::process::KILL_MARKED_INVALID;
use tirol_codesign::{csops, csops_audittoken, CsProcess, CsopsError, Mode};

fn status(procs: &mut [CsProcess], caller: i32, pid: i32) -> Result<u32, CsopsError> {
    let mut b = [0u8; 4];
    csops(procs, caller, pid, CS_OPS_STATUS, &mut b).map(|_| u32::from_ne_bytes(b))
}

fn files() -> (Vec<u8>, Vec<u8>) {
    let a = build(&Spec {
        xml: Some(XML_ENT.as_bytes().to_vec()),
        der: Some(der_ent()),
        ..Spec::default()
    });
    let b = build(&Spec {
        cd_flags: 0,
        team: Some("ABCDE12345"),
        cms: Some(vec![0x30, 0x80, 0, 0]),
        ..Spec::default()
    });
    (a, b)
}

#[test]
fn status_cdhash_and_blobs() {
    let (a, b) = files();
    let mut procs = [
        CsProcess::exec(100, 7, &a, Mode::Enforce).unwrap(),
        CsProcess::exec(101, 3, &b, Mode::Enforce).unwrap(),
    ];
    // macOS 27.2.1: signed binaries carry CS_KILL and 0x0200_0000, and no CS_ADHOC.
    let fa = CS_VALID | CS_SIGNED | CS_KILL | CS_NO_UNTRUSTED_HELPERS | CS_GET_TASK_ALLOW;
    assert!(procs[0].signature().unwrap().is_adhoc());
    assert_eq!(status(&mut procs, 100, 0), Ok(fa));
    assert_eq!(
        status(&mut procs, 101, 100),
        Ok(fa),
        "status of another process is readable"
    );
    assert_eq!(status(&mut procs, 100, 999), Err(CsopsError::Errno(ESRCH)));
    let mut tiny = [0u8; 2];
    assert_eq!(
        csops(&mut procs, 100, 0, CS_OPS_STATUS, &mut tiny),
        Err(CsopsError::Errno(EINVAL))
    );

    let mut h = [0u8; 20];
    assert_eq!(
        csops(&mut procs, 100, 0, CS_OPS_CDHASH, &mut h)
            .unwrap()
            .written,
        20
    );
    assert_eq!(h, procs[0].cdhash().unwrap());
    assert_eq!(
        csops(&mut procs, 100, 0, CS_OPS_CDHASH, &mut h[..19]),
        Err(CsopsError::Errno(EINVAL)),
        "macOS 27.2.1: 19-byte buffer gives EINVAL"
    );

    // Entitlements: short buffer gets the header with the real length, then the full blob.
    let (at, len) = find_blob(&a, tirol_codesign::blob::CSMAGIC_EMBEDDED_ENTITLEMENTS);
    let mut hdr = [0u8; 8];
    assert_eq!(
        csops(&mut procs, 100, 0, CS_OPS_ENTITLEMENTS_BLOB, &mut hdr),
        Err(CsopsError::Errno(ERANGE))
    );
    assert_eq!(
        u32::from_be_bytes(hdr[4..].try_into().unwrap()) as usize,
        len
    );
    let mut full = vec![0u8; len];
    assert_eq!(
        csops(&mut procs, 100, 0, CS_OPS_ENTITLEMENTS_BLOB, &mut full)
            .unwrap()
            .written,
        len
    );
    assert_eq!(full, &a[at..at + len]);
    let (dat, dlen) = find_blob(&a, tirol_codesign::blob::CSMAGIC_EMBEDDED_DER_ENTITLEMENTS);
    let mut der = vec![0u8; 512];
    assert_eq!(
        csops(&mut procs, 100, 0, CS_OPS_DER_ENTITLEMENTS_BLOB, &mut der)
            .unwrap()
            .written,
        dlen
    );
    assert_eq!(&der[..dlen], &a[dat..dat + dlen]);
    // No entitlements: nothing written.
    assert_eq!(
        csops(&mut procs, 101, 0, CS_OPS_ENTITLEMENTS_BLOB, &mut full)
            .unwrap()
            .written,
        0
    );

    let mut id = [0u8; 64];
    let n = csops(&mut procs, 100, 0, CS_OPS_IDENTITY, &mut id)
        .unwrap()
        .written;
    assert_eq!(&id[8..n], b"org.tirol.k08\0");
    let n = csops(&mut procs, 100, 101, CS_OPS_TEAMID, &mut id)
        .unwrap()
        .written;
    assert_eq!(&id[8..n], b"ABCDE12345\0");
    assert_eq!(
        csops(&mut procs, 100, 0, CS_OPS_TEAMID, &mut id),
        Err(CsopsError::Errno(ENOENT_TEAMID))
    );

    let mut whole = vec![0u8; 4096];
    let n = csops(&mut procs, 100, 0, CS_OPS_BLOB, &mut whole)
        .unwrap()
        .written;
    assert_eq!(&whole[..n], &a[TEXT..]);
}

#[test]
fn mutators_self_only_and_kill() {
    let (a, _) = files();
    let mut procs = [
        CsProcess::exec(200, 1, &a, Mode::Enforce).unwrap(),
        CsProcess::exec(201, 1, &a, Mode::Warn).unwrap(),
    ];
    let mut b = [0u8; 4];
    for op in [
        CS_OPS_MARKINVALID,
        CS_OPS_MARKHARD,
        CS_OPS_MARKKILL,
        CS_OPS_MARKRESTRICT,
        CS_OPS_SET_STATUS,
        CS_OPS_CLEAR_LV,
    ] {
        assert_eq!(
            csops(&mut procs, 200, 201, op, &mut b),
            Err(CsopsError::Errno(EPERM)),
            "op {op}"
        );
    }
    assert_eq!(
        csops(&mut procs, 200, 0, CS_OPS_MARKHARD, &mut b)
            .unwrap()
            .kill,
        None
    );
    assert_eq!(
        csops(&mut procs, 200, 0, CS_OPS_MARKKILL, &mut b)
            .unwrap()
            .kill,
        None
    );
    b.copy_from_slice(&CS_RESTRICT.to_ne_bytes());
    assert!(csops(&mut procs, 200, 0, CS_OPS_SET_STATUS, &mut b).is_ok());
    b.copy_from_slice(&CS_PLATFORM_BINARY.to_ne_bytes());
    assert_eq!(
        csops(&mut procs, 200, 0, CS_OPS_SET_STATUS, &mut b),
        Err(CsopsError::Errno(EINVAL))
    );
    let f = status(&mut procs, 200, 0).unwrap();
    assert_eq!(
        f & (CS_HARD | CS_KILL | CS_RESTRICT),
        CS_HARD | CS_KILL | CS_RESTRICT
    );
    // Invalid with CS_KILL set: the caller dies.
    let r = csops(&mut procs, 200, 0, CS_OPS_MARKINVALID, &mut b).unwrap();
    assert_eq!(r.kill, Some(KILL_MARKED_INVALID));
    assert_eq!(
        status(&mut procs, 200, 0).unwrap() & (CS_VALID | CS_KILLED),
        CS_KILLED
    );
    // Invalid processes no longer hand out blobs.
    let mut e = [0u8; 1024];
    assert_eq!(
        csops(&mut procs, 201, 200, CS_OPS_ENTITLEMENTS_BLOB, &mut e),
        Err(CsopsError::Errno(EINVAL))
    );
    // Warn mode (CS_KILL still set, as on the Mac): flag cleared, no kill.
    assert_ne!(status(&mut procs, 201, 0).unwrap() & CS_KILL, 0);
    assert_eq!(
        csops(&mut procs, 201, 0, CS_OPS_MARKINVALID, &mut b)
            .unwrap()
            .kill,
        None
    );
    assert_eq!(status(&mut procs, 201, 0).unwrap() & CS_VALID, 0);
}

#[test]
fn audittoken_and_unsupported() {
    let (a, _) = files();
    let mut procs = [CsProcess::exec(300, 9, &a, Mode::Enforce).unwrap()];
    let mut b = [0u8; 4];
    let mut tok = [0u32; 8];
    tok[5] = 300;
    tok[7] = 9;
    assert!(csops_audittoken(&mut procs, 300, 300, CS_OPS_STATUS, &mut b, Some(&tok)).is_ok());
    tok[7] = 8;
    assert_eq!(
        csops_audittoken(&mut procs, 300, 300, CS_OPS_STATUS, &mut b, Some(&tok)),
        Err(CsopsError::Errno(ESRCH))
    );
    assert_eq!(
        csops_audittoken(&mut procs, 300, 300, CS_OPS_STATUS, &mut b, None),
        Err(CsopsError::Errno(EINVAL))
    );
    for op in [
        CS_OPS_PIDPATH,
        CS_OPS_PIDOFFSET,
        CS_OPS_CLEARINSTALLER,
        CS_OPS_CLEARPLATFORM,
        CS_OPS_VALIDATION_CATEGORY,
    ] {
        assert_eq!(
            csops(&mut procs, 300, 0, op, &mut b),
            Err(CsopsError::Unsupported(op))
        );
    }
    assert_eq!(
        csops(&mut procs, 300, 0, 99, &mut b),
        Err(CsopsError::Errno(EINVAL))
    );
}
