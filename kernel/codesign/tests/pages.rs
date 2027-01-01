//! Verify on map and the mode policy. The ticket's negative control: one flipped byte in a
//! signed page kills the process in enforce mode with the invalid-page reason.
mod common;
use common::*;
use tirol_codesign::flags::*;
use tirol_codesign::{CsProcess, Error, Event, ExecDenied, Mode, PageVerdict, KILL_INVALID_PAGE};

const VM_PAGE: usize = 0x4000;

/// Maps every 16 KiB VM page of __TEXT as the pager would; returns the first non-Valid.
fn map_text(p: &mut CsProcess, f: &[u8], pages: usize) -> PageVerdict {
    for i in 0..pages {
        let v = p.on_map(
            (i * VM_PAGE) as u64,
            &f[i * VM_PAGE..(i + 1) * VM_PAGE],
            true,
        );
        if v != PageVerdict::Valid {
            return v;
        }
    }
    PageVerdict::Valid
}

#[test]
fn positive_all_modes() {
    let f = build(&Spec {
        text_pages: 3,
        ..Spec::default()
    });
    for mode in [Mode::Record, Mode::Warn, Mode::Enforce] {
        let mut p = CsProcess::exec(10, 1, &f, mode).unwrap();
        assert_eq!(map_text(&mut p, &f, 3), PageVerdict::Valid);
        assert_eq!(p.pages_checked, 12);
        assert_eq!(
            p.flags(),
            0x2200_0201,
            "macOS 27.2.1 `codesign -s -` STATUS"
        );
        assert!(p.killed().is_none());
        assert_eq!(p.events().count(), 0);
    }
}

#[test]
fn flipped_byte_kills_in_enforce() {
    let clean = build(&Spec {
        text_pages: 2,
        ..Spec::default()
    });
    // Every signature page of both VM pages, including the first (header) page.
    for at in [0x20usize, 0x1000, 0x1fff, 0x2800, 0x3fff, 0x4000, 0x7ffe] {
        let mut f = clean.clone();
        f[at] ^= 0x01;
        let mut p = CsProcess::exec(11, 1, &f, Mode::Enforce).unwrap();
        assert_eq!(
            map_text(&mut p, &f, 2),
            PageVerdict::Kill(KILL_INVALID_PAGE),
            "flip at {at:#x}"
        );
        assert_eq!(p.killed(), Some(KILL_INVALID_PAGE));
        assert_eq!(p.flags() & (CS_VALID | CS_KILLED), CS_KILLED);
        assert!(p.events().any(|e| e
            == Event::BadPage {
                page: (at / 4096) as u32
            }));
        // Later faults stay refused.
        assert_eq!(
            p.on_map(0, &clean[..VM_PAGE], true),
            PageVerdict::Kill(KILL_INVALID_PAGE)
        );
    }
    assert_eq!(KILL_INVALID_PAGE.signal, 9);
}

#[test]
fn flipped_byte_in_warn_and_record() {
    let mut f = build(&Spec::default());
    f[0x1000] ^= 0x80;
    let mut w = CsProcess::exec(12, 1, &f, Mode::Warn).unwrap();
    assert_eq!(map_text(&mut w, &f, 1), PageVerdict::Tolerated);
    assert_eq!(w.flags() & CS_VALID, 0);
    assert!(w.killed().is_none());
    let mut r = CsProcess::exec(13, 1, &f, Mode::Record).unwrap();
    assert_eq!(map_text(&mut r, &f, 1), PageVerdict::Tolerated);
    assert_ne!(r.flags() & CS_VALID, 0);
    assert_eq!(
        r.events().collect::<Vec<_>>(),
        vec![Event::BadPage { page: 1 }]
    );
}

#[test]
fn executable_past_code_limit() {
    let f = build(&Spec::default());
    let tail = &f[TEXT..];
    for mode in [Mode::Warn, Mode::Enforce] {
        let mut p = CsProcess::exec(14, 1, &f, mode).unwrap();
        assert_eq!(
            p.on_map(TEXT as u64, tail, false),
            PageVerdict::Valid,
            "data past limit is not hashed"
        );
        let want = if mode == Mode::Enforce {
            PageVerdict::Kill(KILL_INVALID_PAGE)
        } else {
            PageVerdict::Tolerated
        };
        assert_eq!(p.on_map(TEXT as u64, tail, true), want);
    }
}

#[test]
fn partial_and_misaligned_maps() {
    let f = build(&Spec::default());
    let mut p = CsProcess::exec(15, 1, &f, Mode::Enforce).unwrap();
    // A short read of one signature page is not a valid page.
    assert_eq!(
        p.on_map(0, &f[..100], true),
        PageVerdict::Kill(KILL_INVALID_PAGE)
    );
    let mut p = CsProcess::exec(16, 1, &f, Mode::Enforce).unwrap();
    assert_eq!(
        p.on_map(0x10, &f[0x10..0x1010], true),
        PageVerdict::Kill(KILL_INVALID_PAGE)
    );
}

#[test]
fn unsigned_and_malformed() {
    let mut f = build(&Spec::default());
    f[32 + 144] = 0x1e; // LC_CODE_SIGNATURE -> other command
    assert_eq!(
        CsProcess::exec(17, 1, &f, Mode::Enforce).err(),
        Some(ExecDenied(Error::Unsigned))
    );
    let mut p = CsProcess::exec(17, 1, &f, Mode::Warn).unwrap();
    assert_eq!(p.flags(), 0);
    assert_eq!(p.on_map(0, &f[..VM_PAGE], false), PageVerdict::Valid);
    assert_eq!(p.on_map(0, &f[..VM_PAGE], true), PageVerdict::Tolerated);
    assert_eq!(p.events().next(), Some(Event::NoSignature(Error::Unsigned)));

    let mut g = build(&Spec::default());
    g[TEXT + 3] ^= 1; // superblob magic
    assert_eq!(
        CsProcess::exec(18, 1, &g, Mode::Enforce).err(),
        Some(ExecDenied(Error::BadSuperblob))
    );
    assert!(CsProcess::exec(18, 1, &g, Mode::Record).is_ok());
}

#[test]
fn exec_flags_from_code_directory_and_entitlements() {
    let linker = build(&Spec {
        cd_flags: CS_ADHOC | CS_LINKER_SIGNED,
        requirements: false,
        cms: None,
        ..Spec::default()
    });
    let p = CsProcess::exec(20, 1, &linker, Mode::Enforce).unwrap();
    assert_eq!(p.flags(), 0x2202_0201, "macOS 27.2.1 linker-signed STATUS");

    let rt = build(&Spec {
        cd_flags: CS_ADHOC | CS_RUNTIME | 0x8000_0000,
        xml: Some(XML_ENT.as_bytes().to_vec()),
        der: Some(der_ent()),
        ..Spec::default()
    });
    let p = CsProcess::exec(21, 1, &rt, Mode::Enforce).unwrap();
    assert_eq!(
        p.flags(),
        0x2201_1311 | CS_GET_TASK_ALLOW,
        "macOS 27.2.1 `-o runtime` STATUS, plus get-task-allow; unknown CD bits masked"
    );

    // get-task-allow present but false: no flag.
    let no = XML_ENT.replacen("<true/>", "<false/>", 1);
    let f = build(&Spec {
        xml: Some(no.into_bytes()),
        ..Spec::default()
    });
    assert_eq!(
        CsProcess::exec(24, 1, &f, Mode::Enforce).unwrap().flags() & CS_GET_TASK_ALLOW,
        0
    );

    // A CMS blob with content and no ADHOC flag: signed, not ad-hoc (no chain check).
    let cms = build(&Spec {
        cd_flags: 0,
        team: Some("ABCDE12345"),
        cms: Some(vec![0x30, 0x80, 0, 0]),
        ..Spec::default()
    });
    let p = CsProcess::exec(22, 1, &cms, Mode::Enforce).unwrap();
    assert_eq!(
        p.flags(),
        CS_EXEC_DEFAULT,
        "Developer-ID STATUS not yet observed on a Mac"
    );
    assert!(!p.signature().unwrap().is_adhoc());
    // ldid style: no ADHOC flag, no CMS blob.
    let ldid = build(&Spec {
        cd_flags: 0,
        cms: None,
        ..Spec::default()
    });
    let p = CsProcess::exec(23, 1, &ldid, Mode::Enforce).unwrap();
    assert!(p.signature().unwrap().is_adhoc());
    assert_eq!(p.flags() & CS_ADHOC, 0, "macOS reports no CS_ADHOC");
}

#[test]
fn short_last_page_on_map() {
    let clean = build(&Spec {
        pad: 176,
        ..Spec::default()
    });
    let limit = TEXT + 176;
    let mut p = CsProcess::exec(30, 1, &clean, Mode::Enforce).unwrap();
    assert_eq!(p.on_map(0, &clean[..TEXT], true), PageVerdict::Valid);
    // The __LINKEDIT page: hashed up to the code limit, read-only.
    assert_eq!(
        p.on_map(TEXT as u64, &clean[TEXT..limit], false),
        PageVerdict::Valid
    );
    let mut f = clean.clone();
    f[TEXT + 100] ^= 1;
    let mut p = CsProcess::exec(31, 1, &f, Mode::Enforce).unwrap();
    assert_eq!(
        p.on_map(TEXT as u64, &f[TEXT..limit], false),
        PageVerdict::Kill(KILL_INVALID_PAGE)
    );
}
