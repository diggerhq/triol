//! Hand-computed layouts and behaviour the scenario files do not pin on their own.

use tirol_vfs::consts::{AT_FDCWD, O_CREAT, O_WRONLY};
use tirol_vfs_darwin::attr::*;
use tirol_vfs_darwin::run::Which;
use tirol_vfs_darwin::statfs::{off, FSTYPENAME, MNT_DOVOLFS, MNT_LOCAL, STATFS_SIZE};
use tirol_vfs_darwin::{DProc, DarwinFs};

fn vol(which: Which) -> (Box<DarwinFs>, DProc) {
    let mut fs = Box::new(which.fresh());
    let p = fs.new_proc();
    (fs, p)
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

fn touch(fs: &mut DarwinFs, p: &mut DProc, path: &[u8]) {
    let fd = fs
        .open(p, AT_FDCWD, path, O_WRONLY | O_CREAT, 0o644)
        .unwrap();
    fs.close(p, fd).unwrap();
}

/// RETURNED_ATTRS | NAME | OBJTYPE on a file named "f", written out by hand.
#[test]
fn getattrlist_record_layout() {
    let (mut fs, mut p) = vol(Which::CaseCs);
    touch(&mut fs, &mut p, b"/f");
    let al = AttrList::new(
        ATTR_CMN_RETURNED_ATTRS | ATTR_CMN_NAME | ATTR_CMN_OBJTYPE,
        0,
        0,
        0,
    );
    let mut buf = [0u8; 256];
    let n = fs.getattrlist(&p, b"/f", &al, &mut buf, 0).unwrap();
    #[rustfmt::skip]
    let want: [u8; 40] = [
        40, 0, 0, 0,                          // length
        0x09, 0, 0, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, // returned
        12, 0, 0, 0, 2, 0, 0, 0,              // name ref: 12 bytes on, "f\0"
        1, 0, 0, 0,                           // VREG
        b'f', 0, 0, 0,                        // name, padded to 4
    ];
    assert_eq!(&buf[..n], &want[..]);
    // Truncated: the length word is the full length, with or without FSOPT_REPORT_FULLSIZE
    // (observed on macOS 27.2.1, vectors/darwin.out line 49).
    let mut small = [0u8; 8];
    assert_eq!(fs.getattrlist(&p, b"/f", &al, &mut small, 0).unwrap(), 8);
    assert_eq!(u32_at(&small, 0), 40);
    let n = fs
        .getattrlist(&p, b"/f", &al, &mut small, FSOPT_REPORT_FULLSIZE)
        .unwrap();
    assert_eq!((n, u32_at(&small, 0)), (8, 40));
}

/// The directory descriptor is the cursor: a buffer with room for one record returns every
/// entry once across calls, then 0.
#[test]
fn bulk_cursor_resumes() {
    let (mut fs, mut p) = vol(Which::CaseCi);
    fs.mkdir(&mut p, AT_FDCWD, b"/d", 0o755).unwrap();
    for n in [&b"/d/one"[..], b"/d/two", b"/d/three"] {
        touch(&mut fs, &mut p, n);
    }
    let fd = fs.open_dir(&mut p, b"/d").unwrap();
    let al = AttrList::new(ATTR_CMN_RETURNED_ATTRS | ATTR_CMN_NAME, 0, 0, 0);
    let mut names = vec![];
    for _ in 0..10 {
        let mut buf = [0u8; 48];
        let n = fs.getattrlistbulk(&mut p, fd, &al, &mut buf, 0).unwrap();
        if n == 0 {
            break;
        }
        assert_eq!(n, 1, "one record fits");
        let len = u32_at(&buf, 0) as usize;
        let at = 24 + u32_at(&buf, 24) as usize;
        let nl = u32_at(&buf, 28) as usize;
        assert!(len <= buf.len() && len % 8 == 0);
        names.push(String::from_utf8(buf[at..at + nl - 1].to_vec()).unwrap());
    }
    names.sort();
    assert_eq!(names, ["one", "three", "two"]);
}

/// A followed link reports its target's name and path on both volume kinds.
#[test]
fn followed_link_is_the_target() {
    for which in [Which::CaseCi, Which::CaseCs] {
        let (mut fs, mut p) = vol(which);
        fs.mkdir(&mut p, AT_FDCWD, b"/d", 0o755).unwrap();
        touch(&mut fs, &mut p, b"/d/Target");
        fs.symlink(&mut p, b"d/Target", AT_FDCWD, b"/ln").unwrap();
        let al = AttrList::new(ATTR_CMN_RETURNED_ATTRS | ATTR_CMN_FULLPATH, 0, 0, 0);
        let mut buf = [0u8; 256];
        fs.getattrlist(&p, b"/ln", &al, &mut buf, 0).unwrap();
        let at = 24 + u32_at(&buf, 24) as usize;
        let nl = u32_at(&buf, 28) as usize;
        assert_eq!(&buf[at..at + nl], b"/d/Target\0", "{which:?}");
        // `..` after a link is taken from the target's parent.
        fs.symlink(&mut p, b"d", AT_FDCWD, b"/dl").unwrap();
        assert!(fs.find(&p, AT_FDCWD, b"/dl/../d/Target", true).is_ok());
    }
}

/// Field offsets of the 64-bit `struct statfs` (2168 bytes).
#[test]
fn statfs_offsets() {
    let (fs, p) = vol(Which::CaseCs);
    let r = fs.statfs(&p, b"/").unwrap();
    assert_eq!(r.len(), STATFS_SIZE);
    assert_eq!(u32_at(&r, off::BSIZE), 4096);
    assert_eq!(u32_at(&r, off::FSSUBTYPE), 1, "case-sensitive");
    let flags = u32_at(&r, off::FLAGS);
    assert_eq!(flags & (MNT_LOCAL | MNT_DOVOLFS), MNT_LOCAL | MNT_DOVOLFS);
    assert_eq!(
        &r[off::FSTYPENAME..off::FSTYPENAME + FSTYPENAME.len() + 1],
        b"tirolfs\0"
    );
    assert_eq!(&r[off::MNTONNAME..off::MNTONNAME + 2], b"/\0");
    assert_eq!(&r[off::MNTFROMNAME..off::MNTFROMNAME + 9], b"/dev/vdb\0");
    let (fs, p) = vol(Which::CaseCi);
    assert_eq!(u32_at(&fs.statfs(&p, b"/").unwrap(), off::FSSUBTYPE), 0);
}

/// Names that differ only beyond ASCII still fold together (Latin-1, Greek, Cyrillic).
#[test]
fn non_ascii_folds() {
    let (mut fs, mut p) = vol(Which::CaseCi);
    touch(&mut fs, &mut p, "/Ärger-Σ-Ж".as_bytes());
    let a = fs
        .find(&p, AT_FDCWD, "/Ärger-Σ-Ж".as_bytes(), true)
        .unwrap();
    let b = fs
        .find(&p, AT_FDCWD, "/äRGER-σ-ж".as_bytes(), true)
        .unwrap();
    assert_eq!(a.stat.ino, b.stat.ino);
}
