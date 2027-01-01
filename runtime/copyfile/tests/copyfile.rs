//! L13 host tests: copyfile, removefile and the ditto helpers over K05's Darwin VFS.
//!
//! The positive anchor is `pack_matches_vector`: PACK of the fixture must equal the bytes in
//! vectors/pack.json, built by tools/vector.py (an independent implementation of the layout).
//! The negative anchor is `excl_onto_existing_fails_eexist`. check.sh builds the `no-sort` and
//! `no-excl` controls and requires each of those two tests to fail.

use std::collections::BTreeMap;
use tirol_copyfile::copy::State;
use tirol_copyfile::ditto::{ditto, sequester, unsequester};
use tirol_copyfile::flags::*;
use tirol_copyfile::k05::K05;
use tirol_copyfile::remove::RemoveState;
use tirol_copyfile::sys::{
    errno, oflag, xattr_get, xattr_names, Error, Sys, S_IFDIR, S_IFLNK, S_IFREG,
};
use tirol_copyfile::{copyfile, fcopyfile, removefile};
use tirol_vfs_darwin::run::Which;

const VECTOR: &str = include_str!("../vectors/pack.json");
const UF_HIDDEN: u32 = 0x8000;

fn vol() -> K05 {
    K05::new(Box::new(Which::CaseCs.fresh()))
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

/// Every `"key": "value"` string in the vector, in file order (it is flat enough for this).
fn strings(key: &str) -> Vec<&'static str> {
    let pat = format!("\"{key}\": \"");
    let mut out = Vec::new();
    let mut rest = VECTOR;
    while let Some(i) = rest.find(&pat) {
        rest = &rest[i + pat.len()..];
        let end = rest.find('"').unwrap();
        out.push(&rest[..end]);
    }
    out
}

fn fixture_xattrs() -> Vec<(Vec<u8>, Vec<u8>)> {
    let names = strings("name");
    let values = strings("value");
    assert_eq!(names.len(), values.len());
    names
        .iter()
        .zip(values)
        .map(|(n, v)| (n.as_bytes().to_vec(), hex(v)))
        .collect()
}

fn write_file(s: &mut K05, path: &[u8], data: &[u8], xattrs: &[(Vec<u8>, Vec<u8>)]) {
    let fd = s
        .open(path, oflag::O_WRONLY | oflag::O_CREAT, 0o644)
        .unwrap();
    tirol_copyfile::sys::write_all(s, fd, data).unwrap();
    for (n, v) in xattrs {
        s.fsetxattr(fd, n, v).unwrap();
    }
    s.close(fd).unwrap();
}

/// The fixture at `path`: data and xattrs from vectors/pack.json.
fn fixture(s: &mut K05, path: &[u8]) {
    write_file(s, path, &hex(strings("data")[0]), &fixture_xattrs());
}

fn open_any(s: &mut K05, path: &[u8]) -> i32 {
    let o = if s.stat(path, false).unwrap().kind() == S_IFLNK {
        oflag::O_SYMLINK
    } else {
        0
    };
    s.open(path, oflag::O_RDONLY | o, 0).unwrap()
}

fn read(s: &mut K05, path: &[u8]) -> Vec<u8> {
    let fd = open_any(s, path);
    let v = tirol_copyfile::sys::read_all(s, fd).unwrap();
    s.close(fd).unwrap();
    v
}

fn xattrs(s: &mut K05, path: &[u8]) -> BTreeMap<Vec<u8>, Vec<u8>> {
    let fd = open_any(s, path);
    let mut m = BTreeMap::new();
    for n in xattr_names(s, fd).unwrap() {
        let v = xattr_get(s, fd, &n).unwrap();
        m.insert(n, v);
    }
    s.close(fd).unwrap();
    m
}

fn errno_of<T: std::fmt::Debug>(r: tirol_copyfile::Result<T>) -> i32 {
    r.unwrap_err().errno()
}

fn exists(s: &mut K05, path: &[u8]) -> bool {
    s.stat(path, false).is_ok()
}

// ----- positive anchor and negative anchor

#[test]
fn pack_matches_vector() {
    let mut s = vol();
    fixture(&mut s, b"/f");
    copyfile(&mut s, b"/f", b"/._f", None, COPYFILE_PACK | COPYFILE_XATTR).unwrap();
    let got = read(&mut s, b"/._f");
    let want = hex(strings("hex")[0]);
    assert_eq!(got.len(), want.len(), "packed size");
    if let Some(i) = got.iter().zip(&want).position(|(a, b)| a != b) {
        panic!("packed file differs from the vector first at byte {i}");
    }
}

#[test]
fn excl_onto_existing_fails_eexist() {
    let mut s = vol();
    fixture(&mut s, b"/f");
    write_file(&mut s, b"/g", b"keep me", &[]);
    let r = copyfile(&mut s, b"/f", b"/g", None, COPYFILE_ALL | COPYFILE_EXCL);
    assert_eq!(errno_of(r), errno::EEXIST);
    assert_eq!(read(&mut s, b"/g"), b"keep me");
    assert!(xattrs(&mut s, b"/g").is_empty());
}

// ----- copyfile

#[test]
fn copy_all_carries_data_xattrs_and_resource_fork() {
    let mut s = vol();
    fixture(&mut s, b"/f");
    let mut st = State::default();
    copyfile(&mut s, b"/f", b"/g", Some(&mut st), COPYFILE_ALL).unwrap();
    assert_eq!(read(&mut s, b"/g"), read(&mut s, b"/f"));
    let want: BTreeMap<_, _> = fixture_xattrs().into_iter().collect();
    assert_eq!(xattrs(&mut s, b"/g"), want);
    assert!(!st.was_cloned);
    // The copy packs to the same bytes as the original.
    copyfile(&mut s, b"/g", b"/._g", None, COPYFILE_PACK | COPYFILE_XATTR).unwrap();
    assert_eq!(read(&mut s, b"/._g"), hex(strings("hex")[0]));
}

#[test]
fn copy_without_excl_replaces_existing() {
    let mut s = vol();
    fixture(&mut s, b"/f");
    write_file(
        &mut s,
        b"/g",
        b"a much longer old content that must be truncated away",
        &[(b"old.attr".to_vec(), b"x".to_vec())],
    );
    copyfile(&mut s, b"/f", b"/g", None, COPYFILE_ALL).unwrap();
    assert_eq!(read(&mut s, b"/g"), read(&mut s, b"/f"));
    assert!(!xattrs(&mut s, b"/g").contains_key(&b"old.attr"[..]));
}

#[test]
fn data_only_leaves_xattrs_behind() {
    let mut s = vol();
    fixture(&mut s, b"/f");
    copyfile(&mut s, b"/f", b"/g", None, COPYFILE_DATA).unwrap();
    assert_eq!(read(&mut s, b"/g"), read(&mut s, b"/f"));
    assert!(xattrs(&mut s, b"/g").is_empty());
}

#[test]
fn quarantine_goes_with_any_copy() {
    let mut s = vol();
    let q = (
        XATTR_QUARANTINE_NAME.to_vec(),
        b"0081;00000000;Safari;".to_vec(),
    );
    write_file(&mut s, b"/f", b"x", std::slice::from_ref(&q));
    copyfile(&mut s, b"/f", b"/g", None, COPYFILE_DATA).unwrap();
    assert_eq!(xattrs(&mut s, b"/g").get(&q.0), Some(&q.1));
}

#[test]
fn stat_copies_mode_and_times() {
    let mut s = vol();
    write_file(&mut s, b"/f", b"x", &[]);
    let fd = s.open(b"/f", oflag::O_RDONLY, 0).unwrap();
    s.fchmod(fd, 0o640).unwrap();
    let t = tirol_copyfile::sys::Time {
        sec: 1_700_000_000,
        nsec: 5,
    };
    s.futimes(fd, t, t).unwrap();
    s.close(fd).unwrap();
    copyfile(&mut s, b"/f", b"/g", None, COPYFILE_ALL).unwrap();
    let (a, b) = (s.stat(b"/f", true).unwrap(), s.stat(b"/g", true).unwrap());
    assert_eq!(b.mode & 0o7777, 0o640);
    assert_eq!(b.mtime, a.mtime);
}

#[test]
fn same_file_is_eexist_with_excl_else_nothing() {
    let mut s = vol();
    write_file(&mut s, b"/f", b"x", &[]);
    assert_eq!(
        errno_of(copyfile(
            &mut s,
            b"/f",
            b"/f",
            None,
            COPYFILE_ALL | COPYFILE_EXCL
        )),
        errno::EEXIST
    );
    copyfile(&mut s, b"/f", b"/f", None, COPYFILE_ALL).unwrap();
    assert_eq!(read(&mut s, b"/f"), b"x");
}

#[test]
fn missing_source_is_enoent() {
    let mut s = vol();
    assert_eq!(
        errno_of(copyfile(&mut s, b"/nope", b"/g", None, COPYFILE_ALL)),
        errno::ENOENT
    );
    assert!(!exists(&mut s, b"/g"));
}

#[test]
fn check_reports_xattrs() {
    let mut s = vol();
    fixture(&mut s, b"/f");
    write_file(&mut s, b"/plain", b"x", &[]);
    let all = COPYFILE_ALL | COPYFILE_CHECK;
    assert_eq!(
        copyfile(&mut s, b"/f", b"/g", None, all),
        Ok(COPYFILE_XATTR)
    );
    assert_eq!(copyfile(&mut s, b"/plain", b"/g", None, all), Ok(0));
    assert!(!exists(&mut s, b"/g"));
}

#[test]
fn move_removes_source() {
    let mut s = vol();
    fixture(&mut s, b"/f");
    let data = read(&mut s, b"/f");
    copyfile(&mut s, b"/f", b"/g", None, COPYFILE_ALL | COPYFILE_MOVE).unwrap();
    assert!(!exists(&mut s, b"/f"));
    assert_eq!(read(&mut s, b"/g"), data);
}

#[test]
fn clone_force_clones_files_only() {
    let mut s = vol();
    fixture(&mut s, b"/f");
    let mut st = State::default();
    copyfile(&mut s, b"/f", b"/c", Some(&mut st), COPYFILE_CLONE_FORCE).unwrap();
    assert!(st.was_cloned);
    assert_eq!(read(&mut s, b"/c"), read(&mut s, b"/f"));
    s.mkdir(b"/d", 0o755).unwrap();
    assert_eq!(
        errno_of(copyfile(&mut s, b"/d", b"/d2", None, COPYFILE_CLONE_FORCE)),
        errno::ENOTSUP
    );
}

#[test]
fn clone_falls_back_to_copy_for_directories() {
    let mut s = vol();
    s.mkdir(b"/d", 0o755).unwrap();
    let mut st = State::default();
    copyfile(&mut s, b"/d", b"/d2", Some(&mut st), COPYFILE_CLONE).unwrap();
    assert!(!st.was_cloned);
    assert_eq!(s.stat(b"/d2", false).unwrap().kind(), S_IFDIR);
}

#[test]
fn symlink_is_copied_as_a_link_with_nofollow() {
    let mut s = vol();
    s.symlink(b"target", b"/l").unwrap();
    copyfile(
        &mut s,
        b"/l",
        b"/l2",
        None,
        COPYFILE_ALL | COPYFILE_NOFOLLOW,
    )
    .unwrap();
    let mut buf = [0u8; 64];
    let n = s.readlink(b"/l2", &mut buf).unwrap();
    assert_eq!(&buf[..n], b"target");
}

#[test]
fn xattr_callback_skip_and_quit() {
    let mut s = vol();
    fixture(&mut s, b"/f");
    let mut seen = Vec::new();
    {
        let mut st = State {
            status: Some(Box::new(|what, stage, info| {
                if what == COPYFILE_COPY_XATTR && stage == COPYFILE_START {
                    let n = info.xattr_name.unwrap().to_vec();
                    seen.push(n.clone());
                    if n == b"com.example.alpha" {
                        return COPYFILE_SKIP;
                    }
                }
                COPYFILE_CONTINUE
            })),
            ..State::default()
        };
        copyfile(&mut s, b"/f", b"/g", Some(&mut st), COPYFILE_ALL).unwrap();
    }
    assert_eq!(seen.len(), fixture_xattrs().len());
    let got = xattrs(&mut s, b"/g");
    assert!(!got.contains_key(&b"com.example.alpha"[..]));
    assert!(got.contains_key(&b"com.example.zeta"[..]));

    let mut st = State {
        status: Some(Box::new(|what, _, _| {
            if what == COPYFILE_COPY_XATTR {
                COPYFILE_QUIT
            } else {
                COPYFILE_CONTINUE
            }
        })),
        ..State::default()
    };
    let r = copyfile(&mut s, b"/f", b"/h", Some(&mut st), COPYFILE_ALL);
    assert_eq!(errno_of(r), errno::ECANCELED);
}

#[test]
fn fcopyfile_copies_between_descriptors() {
    let mut s = vol();
    fixture(&mut s, b"/f");
    let a = s.open(b"/f", oflag::O_RDONLY, 0).unwrap();
    let b = s
        .open(b"/g", oflag::O_WRONLY | oflag::O_CREAT, 0o600)
        .unwrap();
    fcopyfile(&mut s, a, b, None, COPYFILE_DATA | COPYFILE_XATTR).unwrap();
    s.close(a).unwrap();
    s.close(b).unwrap();
    assert_eq!(read(&mut s, b"/g"), read(&mut s, b"/f"));
    assert_eq!(xattrs(&mut s, b"/g"), xattrs(&mut s, b"/f"));
}

// ----- PACK / UNPACK

#[test]
fn unpack_restores_what_pack_saved() {
    let mut s = vol();
    fixture(&mut s, b"/f");
    copyfile(&mut s, b"/f", b"/._f", None, COPYFILE_PACK | COPYFILE_XATTR).unwrap();
    write_file(
        &mut s,
        b"/t",
        b"other data",
        &[(b"gone".to_vec(), b"1".to_vec())],
    );
    copyfile(
        &mut s,
        b"/._f",
        b"/t",
        None,
        COPYFILE_UNPACK | COPYFILE_XATTR,
    )
    .unwrap();
    let want: BTreeMap<_, _> = fixture_xattrs()
        .into_iter()
        // A zero-length attribute is stored with length 0 and comes back empty.
        .collect();
    assert_eq!(xattrs(&mut s, b"/t"), want);
    assert_eq!(read(&mut s, b"/t"), b"other data");
}

#[test]
fn unpack_invisible_finder_bit_sets_uf_hidden() {
    let mut s = vol();
    let mut fi = vec![0u8; 32];
    fi[8] = 0x40; // kIsInvisible
    write_file(&mut s, b"/f", b"", &[(XATTR_FINDERINFO_NAME.to_vec(), fi)]);
    copyfile(&mut s, b"/f", b"/._f", None, COPYFILE_PACK | COPYFILE_XATTR).unwrap();
    write_file(&mut s, b"/t", b"", &[]);
    copyfile(
        &mut s,
        b"/._f",
        b"/t",
        None,
        COPYFILE_UNPACK | COPYFILE_XATTR | COPYFILE_STAT,
    )
    .unwrap();
    assert_ne!(s.stat(b"/t", true).unwrap().flags & UF_HIDDEN, 0);
}

#[test]
fn pack_without_xattr_flag_is_empty_header() {
    let mut s = vol();
    fixture(&mut s, b"/f");
    copyfile(&mut s, b"/f", b"/._f", None, COPYFILE_PACK).unwrap();
    let b = read(&mut s, b"/._f");
    assert_eq!(b.len(), 120);
    assert!(b[50..82].iter().all(|c| *c == 0));
}

#[test]
fn unpack_rejects_malformed_files() {
    let mut s = vol();
    write_file(&mut s, b"/t", b"", &[]);
    let good = hex(strings("hex")[0]);
    let mut cases: Vec<Vec<u8>> = vec![good[..81].to_vec()];
    let mut bad_magic = good.clone();
    bad_magic[0] = 0xff;
    cases.push(bad_magic);
    let mut bad_name = good.clone();
    bad_name[120 + 10] = 200; // first entry's name length past 128
    cases.push(bad_name);
    let mut no_nul = good.clone();
    let l = no_nul[130] as usize;
    no_nul[131 + l - 1] = b'x';
    cases.push(no_nul);
    for (i, c) in cases.iter().enumerate() {
        let p = format!("/bad{i}");
        write_file(&mut s, p.as_bytes(), c, &[]);
        let r = copyfile(
            &mut s,
            p.as_bytes(),
            b"/t",
            None,
            COPYFILE_UNPACK | COPYFILE_XATTR,
        );
        assert_eq!(errno_of(r), errno::EINVAL, "case {i}");
    }
}

#[test]
fn unpack_acl_is_reported_unsupported() {
    let mut s = vol();
    write_file(
        &mut s,
        b"/f",
        b"",
        &[(XATTR_SECURITY_NAME.to_vec(), b"!#acl 1\n".to_vec())],
    );
    copyfile(&mut s, b"/f", b"/._f", None, COPYFILE_PACK | COPYFILE_XATTR).unwrap();
    write_file(&mut s, b"/t", b"", &[]);
    let r = copyfile(
        &mut s,
        b"/._f",
        b"/t",
        None,
        COPYFILE_UNPACK | COPYFILE_XATTR,
    );
    assert_eq!(r, Err(Error::Unsupported("copyfile_unpack_acl")));
    assert_eq!(s.unsupported, ["copyfile_unpack_acl"]);
}

// ----- recursive

fn tree(s: &mut K05) {
    s.mkdir(b"/src", 0o755).unwrap();
    s.mkdir(b"/src/sub", 0o700).unwrap();
    fixture(s, b"/src/a");
    write_file(s, b"/src/sub/b", b"bee", &[(b"k".to_vec(), b"v".to_vec())]);
    s.symlink(b"sub/b", b"/src/link").unwrap();
}

#[test]
fn recursive_copy_into_new_directory() {
    let mut s = vol();
    tree(&mut s);
    let f = COPYFILE_RECURSIVE | COPYFILE_ALL;
    copyfile(&mut s, b"/src", b"/dst", None, f | COPYFILE_NOFOLLOW).unwrap();
    assert_eq!(read(&mut s, b"/dst/a"), read(&mut s, b"/src/a"));
    assert_eq!(xattrs(&mut s, b"/dst/a"), xattrs(&mut s, b"/src/a"));
    assert_eq!(read(&mut s, b"/dst/sub/b"), b"bee");
    assert_eq!(s.stat(b"/dst/sub", false).unwrap().mode & 0o777, 0o700);
    assert_eq!(s.stat(b"/dst/link", false).unwrap().kind(), S_IFLNK);
    // Without NOFOLLOW each entry is copied with stat(), so a link becomes its target's copy.
    copyfile(&mut s, b"/src", b"/dst2", None, f).unwrap();
    assert_eq!(s.stat(b"/dst2/link", false).unwrap().kind(), S_IFREG);
    assert_eq!(read(&mut s, b"/dst2/link"), b"bee");
}

#[test]
fn recursive_copy_into_existing_directory_nests() {
    let mut s = vol();
    tree(&mut s);
    s.mkdir(b"/dst", 0o755).unwrap();
    copyfile(
        &mut s,
        b"/src",
        b"/dst",
        None,
        COPYFILE_RECURSIVE | COPYFILE_ALL,
    )
    .unwrap();
    assert_eq!(read(&mut s, b"/dst/src/sub/b"), b"bee");
}

#[test]
fn recursive_rejects_pack_and_move() {
    let mut s = vol();
    tree(&mut s);
    for f in [
        COPYFILE_PACK,
        COPYFILE_MOVE,
        COPYFILE_UNLINK,
        COPYFILE_CHECK,
    ] {
        let r = copyfile(&mut s, b"/src", b"/dst", None, COPYFILE_RECURSIVE | f);
        assert_eq!(errno_of(r), errno::EINVAL);
    }
}

#[test]
fn recursive_skip_directory() {
    let mut s = vol();
    tree(&mut s);
    let mut st = State {
        status: Some(Box::new(|what, stage, info| {
            if what == COPYFILE_RECURSE_DIR
                && stage == COPYFILE_START
                && info.src.ends_with(b"/sub")
            {
                COPYFILE_SKIP
            } else {
                COPYFILE_CONTINUE
            }
        })),
        ..State::default()
    };
    copyfile(
        &mut s,
        b"/src",
        b"/dst",
        Some(&mut st),
        COPYFILE_RECURSIVE | COPYFILE_ALL,
    )
    .unwrap_or(0);
    assert!(exists(&mut s, b"/dst/a"));
    assert!(!exists(&mut s, b"/dst/sub/b"));
}

// ----- removefile

#[test]
fn removefile_file_and_tree() {
    let mut s = vol();
    tree(&mut s);
    removefile(&mut s, b"/src/a", None, 0).unwrap();
    assert!(!exists(&mut s, b"/src/a"));
    // Without RECURSIVE a directory is left alone, and that is not an error.
    removefile(&mut s, b"/src", None, 0).unwrap();
    assert!(exists(&mut s, b"/src/sub/b"));
    removefile(&mut s, b"/src", None, REMOVEFILE_RECURSIVE).unwrap();
    assert!(!exists(&mut s, b"/src"));
}

#[test]
fn removefile_keep_parent() {
    let mut s = vol();
    tree(&mut s);
    removefile(
        &mut s,
        b"/src",
        None,
        REMOVEFILE_RECURSIVE | REMOVEFILE_KEEP_PARENT,
    )
    .unwrap();
    assert!(exists(&mut s, b"/src"));
    assert!(s.readdir(b"/src").unwrap().is_empty());
}

#[test]
fn removefile_missing_root_is_enoent() {
    let mut s = vol();
    let mut st = RemoveState::default();
    let r = removefile(&mut s, b"/nope", Some(&mut st), REMOVEFILE_RECURSIVE);
    assert_eq!(errno_of(r), errno::ENOENT);
    assert_eq!(st.errnum, errno::ENOENT);
}

#[test]
fn removefile_confirm_skip_keeps_subtree() {
    let mut s = vol();
    tree(&mut s);
    let mut done = Vec::new();
    {
        let mut st = RemoveState {
            confirm: Some(Box::new(|p, _| {
                if p.ends_with(b"/sub") {
                    REMOVEFILE_SKIP
                } else {
                    REMOVEFILE_PROCEED
                }
            })),
            status: Some(Box::new(|p, _| {
                done.push(p.to_vec());
                REMOVEFILE_PROCEED
            })),
            ..RemoveState::default()
        };
        // /src cannot go: /src/sub is still in it.
        let r = removefile(&mut s, b"/src", Some(&mut st), REMOVEFILE_RECURSIVE);
        assert_eq!(errno_of(r), errno::ENOTEMPTY);
    }
    assert!(exists(&mut s, b"/src/sub/b"));
    assert!(!exists(&mut s, b"/src/a"));
    assert!(done.contains(&b"/src/a".to_vec()));
}

#[test]
fn removefile_secure_is_unsupported() {
    let mut s = vol();
    write_file(&mut s, b"/f", b"x", &[]);
    let r = removefile(&mut s, b"/f", None, REMOVEFILE_SECURE_1_PASS);
    assert_eq!(r, Err(Error::Unsupported("removefile_secure")));
    assert_eq!(s.unsupported, ["removefile_secure"]);
    assert!(exists(&mut s, b"/f"));
}

#[test]
fn removefile_slim_with_callbacks_is_einval() {
    let mut s = vol();
    write_file(&mut s, b"/f", b"x", &[]);
    let mut st = RemoveState {
        confirm: Some(Box::new(|_, _| REMOVEFILE_PROCEED)),
        ..RemoveState::default()
    };
    let r = removefile(&mut s, b"/f", Some(&mut st), REMOVEFILE_RECURSIVE_SLIM);
    assert_eq!(errno_of(r), errno::EINVAL);
}

// ----- ditto helpers

#[test]
fn sequester_and_unsequester_round_trip() {
    let mut s = vol();
    tree(&mut s);
    sequester(&mut s, b"/src", b"/stage").unwrap();
    assert!(xattrs(&mut s, b"/stage/a").is_empty());
    assert!(exists(&mut s, b"/stage/__MACOSX/._a"));
    assert!(exists(&mut s, b"/stage/__MACOSX/sub/._b"));
    // The packed sidecar for the fixture is the vector itself.
    assert_eq!(read(&mut s, b"/stage/__MACOSX/._a"), hex(strings("hex")[0]));
    unsequester(&mut s, b"/stage").unwrap();
    assert!(!exists(&mut s, b"/stage/__MACOSX"));
    assert_eq!(xattrs(&mut s, b"/stage/a"), xattrs(&mut s, b"/src/a"));
    assert_eq!(
        xattrs(&mut s, b"/stage/sub/b"),
        xattrs(&mut s, b"/src/sub/b")
    );
}

#[test]
fn ditto_merges_into_existing_directory() {
    let mut s = vol();
    tree(&mut s);
    s.mkdir(b"/dst", 0o755).unwrap();
    write_file(&mut s, b"/dst/keep", b"k", &[]);
    ditto(&mut s, b"/src", b"/dst", None).unwrap();
    assert_eq!(read(&mut s, b"/dst/keep"), b"k");
    assert_eq!(read(&mut s, b"/dst/sub/b"), b"bee");
    assert_eq!(xattrs(&mut s, b"/dst/a"), xattrs(&mut s, b"/src/a"));
    // A file into a directory lands under its own name.
    ditto(&mut s, b"/src/a", b"/dst/sub", None).unwrap();
    assert_eq!(read(&mut s, b"/dst/sub/a"), read(&mut s, b"/src/a"));
}

// ----- the probe's lines, on Tirol

fn kind(s: &mut K05, path: &[u8]) -> &'static str {
    match s.stat(path, false) {
        Ok(st) => match st.kind() {
            S_IFLNK => "lnk",
            S_IFDIR => "dir",
            S_IFREG => "reg",
            _ => "other",
        },
        Err(e) => ename(e.errno()),
    }
}

fn ename(e: i32) -> &'static str {
    match e {
        0 => "0",
        errno::ENOENT => "ENOENT",
        errno::EEXIST => "EEXIST",
        errno::EINVAL => "EINVAL",
        errno::ENOTEMPTY => "ENOTEMPTY",
        errno::ENOTSUP => "ENOTSUP",
        errno::ECANCELED => "ECANCELED",
        _ => "EOTHER",
    }
}

fn rc<T>(r: tirol_copyfile::Result<T>) -> &'static str {
    ename(r.err().map_or(0, |e| e.errno()))
}

fn hexs(b: &[u8]) -> String {
    b.iter().map(|c| format!("{c:02x}")).collect()
}

/// What tools/probe.c prints on the Mac, produced here over K05. It must equal
/// vectors/tirol.out (regenerate with `L13_WRITE=vectors/tirol.out cargo test probe_lines`
/// and review the diff); the reference capture goes next to it as vectors/darwin.out.
#[test]
fn probe_lines() {
    let mut s = vol();
    let mut out = String::new();
    let mut line = |k: &str, v: &str| out.push_str(&format!("{k} {v}\n"));
    fixture(&mut s, b"/f");
    let xp = COPYFILE_PACK | COPYFILE_XATTR;
    line("pack_rc", rc(copyfile(&mut s, b"/f", b"/._f", None, xp)));
    line("pack", &hexs(&read(&mut s, b"/._f")));
    write_file(&mut s, b"/g", b"keep me", &[]);
    let r = copyfile(&mut s, b"/f", b"/g", None, COPYFILE_ALL | COPYFILE_EXCL);
    line("excl", rc(r));
    line("excl_dst", &hexs(&read(&mut s, b"/g")));
    line(
        "copy_all",
        rc(copyfile(&mut s, b"/f", b"/h", None, COPYFILE_ALL)),
    );
    line(
        "pack_copy_rc",
        rc(copyfile(&mut s, b"/h", b"/._h", None, xp)),
    );
    line("pack_copy", &hexs(&read(&mut s, b"/._h")));
    let r = copyfile(&mut s, b"/f", b"/._n", None, COPYFILE_PACK);
    line("pack_noxattr_rc", rc(r));
    line("pack_noxattr", &hexs(&read(&mut s, b"/._n")));
    s.mkdir(b"/src", 0o755).unwrap();
    s.mkdir(b"/src/sub", 0o700).unwrap();
    write_file(&mut s, b"/src/sub/b", b"bee", &[]);
    s.symlink(b"sub/b", b"/src/link").unwrap();
    let f = COPYFILE_RECURSIVE | COPYFILE_ALL;
    let r = copyfile(&mut s, b"/src", b"/dst", None, f | COPYFILE_NOFOLLOW);
    line("tree_nofollow", rc(r));
    line("tree_nofollow_link", kind(&mut s, b"/dst/link"));
    line(
        "tree_follow",
        rc(copyfile(&mut s, b"/src", b"/dst2", None, f)),
    );
    line("tree_follow_link", kind(&mut s, b"/dst2/link"));
    line("rm_dir_plain", rc(removefile(&mut s, b"/src", None, 0)));
    line("rm_dir_plain_left", kind(&mut s, b"/src/sub/b"));
    let r = removefile(&mut s, b"/src", None, REMOVEFILE_RECURSIVE);
    line("rm_dir_recursive", rc(r));
    line("rm_dir_recursive_left", kind(&mut s, b"/src"));
    let r = removefile(&mut s, b"/nope", None, REMOVEFILE_RECURSIVE);
    line("rm_missing", rc(r));

    if let Ok(p) = std::env::var("L13_WRITE") {
        std::fs::write(p, &out).unwrap();
    }
    let want = include_str!("../vectors/tirol.out");
    for (i, (g, w)) in out.lines().zip(want.lines()).enumerate() {
        assert_eq!(g, w, "vectors/tirol.out line {}", i + 1);
    }
    assert_eq!(out.lines().count(), want.lines().count());
}
