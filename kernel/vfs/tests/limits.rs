//! Capacity errors, atomic failure, descriptor sharing, leak accounting and the stat bytes:
//! behavior the host scenario cannot reach or only reaches indirectly.

use tirol_vfs::consts::*;
use tirol_vfs::stat::off;
use tirol_vfs::{Errno, Error, Proc, Slot, Vfs, STAT_SIZE};

const CWD: i32 = AT_FDCWD;

fn fresh() -> (Box<Vfs>, Proc) {
    let mut v = Box::new(Vfs::new());
    let p = v.new_proc();
    (v, p)
}

fn e(x: Errno) -> Error {
    Error::Errno(x)
}

fn create(v: &mut Vfs, p: &mut Proc, path: &[u8], data: &[u8]) {
    let fd = v
        .open(p, CWD, path, O_WRONLY | O_CREAT | O_EXCL, 0o644)
        .unwrap();
    assert_eq!(v.write(p, fd, data), Ok(data.len()));
    v.close(p, fd).unwrap();
}

#[test]
fn dup_shares_offset_and_open_does_not() {
    let (mut v, mut p) = fresh();
    create(&mut v, &mut p, b"f", b"0123456789");
    let a = v.open(&mut p, CWD, b"f", O_RDONLY, 0).unwrap();
    assert_eq!(a, 3, "lowest free after the console streams");
    let b = v.dup(&mut p, a).unwrap();
    let c = v.open(&mut p, CWD, b"f", O_RDONLY, 0).unwrap();
    let mut buf = [0u8; 4];
    assert_eq!(v.read(&mut p, a, &mut buf), Ok(4));
    assert_eq!(v.read(&mut p, b, &mut buf), Ok(4));
    assert_eq!(&buf, b"4567", "dup continues at the shared offset");
    assert_eq!(v.read(&mut p, c, &mut buf), Ok(4));
    assert_eq!(&buf, b"0123", "a second open has its own offset");
    assert_eq!(v.lseek(&mut p, b, 0, SEEK_CUR), Ok(8));
    v.close(&mut p, a).unwrap();
    assert_eq!(
        v.lseek(&mut p, b, 0, SEEK_CUR),
        Ok(8),
        "description outlives one fd"
    );
    assert_eq!(v.live_open_files(), 2);
}

#[test]
fn dup2_replaces_target_and_keeps_same_fd() {
    let (mut v, mut p) = fresh();
    create(&mut v, &mut p, b"x", b"x");
    create(&mut v, &mut p, b"y", b"y");
    let x = v.open(&mut p, CWD, b"x", O_RDONLY, 0).unwrap();
    let y = v.open(&mut p, CWD, b"y", O_RDONLY, 0).unwrap();
    assert_eq!(v.dup2(&mut p, x, y), Ok(y));
    let mut b = [0u8; 1];
    v.read(&mut p, y, &mut b).unwrap();
    assert_eq!(&b, b"x");
    assert_eq!(
        v.live_open_files(),
        1,
        "the description y held was released"
    );
    assert_eq!(v.dup2(&mut p, x, x), Ok(x));
    assert_eq!(v.dup2(&mut p, 40, 41), Err(e(Errno::EBADF)));
    assert_eq!(v.dup2(&mut p, x, FDS as i32), Err(e(Errno::EBADF)));
}

#[test]
fn emfile_wins_over_enoent_and_consumes_nothing() {
    let (mut v, mut p) = fresh();
    create(&mut v, &mut p, b"f", b"");
    for _ in 3..FDS {
        v.open(&mut p, CWD, b"f", O_RDONLY, 0).unwrap();
    }
    assert_eq!(
        v.open(&mut p, CWD, b"f", O_RDONLY, 0),
        Err(e(Errno::EMFILE))
    );
    assert_eq!(
        v.open(&mut p, CWD, b"missing", O_RDONLY, 0),
        Err(e(Errno::EMFILE))
    );
    let nodes = v.live_nodes();
    assert_eq!(
        v.open(&mut p, CWD, b"new", O_RDWR | O_CREAT, 0o644),
        Err(e(Errno::EMFILE))
    );
    assert_eq!(v.live_nodes(), nodes, "no file created when no fd is free");
    assert_eq!(v.dup(&mut p, 3), Err(e(Errno::EMFILE)));
}

#[test]
fn enfile_is_system_wide() {
    let (mut v, mut a) = fresh();
    let mut b = v.new_proc();
    create(&mut v, &mut a, b"f", b"keep");
    for _ in 0..(FDS - 3) {
        v.open(&mut a, CWD, b"f", O_RDONLY, 0).unwrap();
    }
    for _ in 0..(MAX_OPEN - (FDS - 3)) {
        v.open(&mut b, CWD, b"f", O_RDONLY, 0).unwrap();
    }
    assert_eq!(
        v.open(&mut b, CWD, b"f", O_RDONLY, 0),
        Err(e(Errno::ENFILE))
    );
    assert_eq!(
        v.open(&mut b, CWD, b"f", O_WRONLY | O_TRUNC, 0),
        Err(e(Errno::ENFILE))
    );
    assert_eq!(v.fstat(&b, 3).unwrap().size, 4);
    assert_eq!(
        v.open(&mut b, CWD, b"new", O_CREAT | O_WRONLY, 0o600),
        Err(e(Errno::ENFILE))
    );
    assert_eq!(v.stat(&b, CWD, b"new", true).unwrap_err(), e(Errno::ENOENT));
    // dup shares a description, so it still works.
    assert!(v.dup(&mut b, 3).is_ok());
    assert_eq!(v.exit_proc(&mut a), FDS);
    assert!(v.open(&mut b, CWD, b"f", O_RDONLY, 0).is_ok());
}

#[test]
fn write_is_all_or_nothing() {
    let (mut v, mut p) = fresh();
    let fd = v.open(&mut p, CWD, b"f", O_RDWR | O_CREAT, 0o644).unwrap();
    v.write(&mut p, fd, b"abc").unwrap();
    let big = vec![7u8; MAX_FILE as usize];
    assert_eq!(v.write(&mut p, fd, &big), Err(e(Errno::EFBIG)));
    assert_eq!(
        v.fstat(&p, fd).unwrap().size,
        3,
        "failed write changed nothing"
    );
    assert_eq!(v.lseek(&mut p, fd, 0, SEEK_CUR), Ok(3));
    assert_eq!(
        v.pwrite(&mut p, fd, b"zz", MAX_FILE as i64 - 1),
        Err(e(Errno::EFBIG))
    );
    assert_eq!(v.pwrite(&mut p, fd, b"z", MAX_FILE as i64 - 1), Ok(1));
    assert_eq!(v.fstat(&p, fd).unwrap().size, MAX_FILE as i64);
    assert_eq!(
        v.ftruncate(&mut p, fd, MAX_FILE as i64 + 1),
        Err(e(Errno::EFBIG))
    );
}

#[test]
fn enospc_when_block_pool_is_full_and_blocks_come_back() {
    let (mut v, mut p) = fresh();
    let per = vec![1u8; MAX_FILE as usize];
    let files = MAX_BLOCKS / FILE_BLOCKS;
    for i in 0..files {
        create(&mut v, &mut p, format!("f{i}").as_bytes(), &per);
    }
    assert_eq!(v.live_blocks(), MAX_BLOCKS);
    let fd = v
        .open(&mut p, CWD, b"last", O_RDWR | O_CREAT, 0o644)
        .unwrap();
    assert_eq!(v.write(&mut p, fd, b"x"), Err(e(Errno::ENOSPC)));
    assert_eq!(v.fstat(&p, fd).unwrap().size, 0);
    v.unlink(&mut p, CWD, b"f0").unwrap();
    assert_eq!(v.live_blocks(), MAX_BLOCKS - FILE_BLOCKS);
    assert_eq!(v.write(&mut p, fd, b"x"), Ok(1));
}

#[test]
fn enospc_when_nodes_run_out_leaves_no_half_entry() {
    let (mut v, mut p) = fresh();
    let mut i = 0;
    loop {
        match v.mkdir(&mut p, CWD, format!("d{i}").as_bytes(), 0o755) {
            Ok(()) => i += 1,
            Err(x) => {
                assert_eq!(x, e(Errno::ENOSPC));
                break;
            }
        }
    }
    assert_eq!(v.live_nodes(), MAX_NODES);
    assert_eq!(
        v.stat(&p, CWD, format!("d{i}").as_bytes(), true),
        Err(e(Errno::ENOENT))
    );
    assert_eq!(
        v.symlink(&mut p, b"t", CWD, b"s"),
        Err(e(Errno::ENOSPC)),
        "symlink needs a node too"
    );
}

#[test]
fn symlink_hops_limit_is_32() {
    let (mut v, mut p) = fresh();
    create(&mut v, &mut p, b"t", b"ok");
    // s0 -> t, s1 -> s0, ... sN needs N+1 expansions.
    v.symlink(&mut p, b"t", CWD, b"s0").unwrap();
    for i in 1..=MAXSYMLINKS {
        let target = format!("s{}", i - 1);
        v.symlink(&mut p, target.as_bytes(), CWD, format!("s{i}").as_bytes())
            .unwrap();
    }
    let ok = format!("s{}", MAXSYMLINKS - 1);
    assert!(
        v.stat(&p, CWD, ok.as_bytes(), true).is_ok(),
        "32 expansions"
    );
    let over = format!("s{MAXSYMLINKS}");
    assert_eq!(v.stat(&p, CWD, over.as_bytes(), true), Err(e(Errno::ELOOP)));
    assert!(
        v.stat(&p, CWD, over.as_bytes(), false).is_ok(),
        "lstat does not expand"
    );
}

#[test]
fn name_and_path_limits() {
    let (mut v, mut p) = fresh();
    let name = vec![b'n'; NAME_MAX];
    create(&mut v, &mut p, &name, b"");
    let long = vec![b'n'; NAME_MAX + 1];
    assert_eq!(v.stat(&p, CWD, &long, true), Err(e(Errno::ENAMETOOLONG)));
    let mut path = b"./".repeat((PATH_MAX - 1 - NAME_MAX) / 2);
    path.extend_from_slice(&name);
    assert!(path.len() < PATH_MAX);
    assert!(v.stat(&p, CWD, &path, true).is_ok());
    let mut path2 = b"/".repeat(PATH_MAX - name.len());
    path2.extend_from_slice(&name);
    assert_eq!(v.stat(&p, CWD, &path2, true), Err(e(Errno::ENAMETOOLONG)));
    // Expansion that overflows the path buffer.
    v.symlink(&mut p, &b"/".repeat(PATH_MAX - 10), CWD, b"fat")
        .unwrap();
    let mut via = b"fat/".to_vec();
    via.extend_from_slice(&name[..20]);
    assert_eq!(v.stat(&p, CWD, &via, true), Err(e(Errno::ENAMETOOLONG)));
    assert_eq!(v.stat(&p, CWD, b"", true), Err(e(Errno::ENOENT)));
}

#[test]
fn holes_and_truncation_read_back_zeros() {
    let (mut v, mut p) = fresh();
    let fd = v.open(&mut p, CWD, b"f", O_RDWR | O_CREAT, 0o644).unwrap();
    v.write(&mut p, fd, &[0xffu8; 1000]).unwrap();
    v.ftruncate(&mut p, fd, 10).unwrap();
    v.ftruncate(&mut p, fd, 1000).unwrap();
    let mut b = [1u8; 1000];
    assert_eq!(v.pread(&mut p, fd, &mut b, 0), Ok(1000));
    assert!(b[..10].iter().all(|x| *x == 0xff));
    assert!(b[10..].iter().all(|x| *x == 0), "old bytes do not reappear");
    assert_eq!(v.pwrite(&mut p, fd, b"e", 9000), Ok(1));
    let mut h = [1u8; 8];
    assert_eq!(v.pread(&mut p, fd, &mut h, 5000), Ok(8));
    assert_eq!(h, [0; 8]);
    let st = v.fstat(&p, fd).unwrap();
    assert_eq!(
        (st.size, st.blocks),
        (9001, 16),
        "two 4 KiB units hold data"
    );
    assert_eq!(v.lseek(&mut p, fd, -1, SEEK_SET), Err(e(Errno::EINVAL)));
    assert_eq!(
        v.lseek(&mut p, fd, 0, SEEK_CUR),
        Ok(1000),
        "failed seek keeps the offset"
    );
    assert_eq!(
        v.lseek(&mut p, fd, 0, 3),
        Err(Error::Unsupported("seek_hole_data"))
    );
}

#[test]
fn append_goes_to_end_pwrite_does_not() {
    let (mut v, mut p) = fresh();
    create(&mut v, &mut p, b"f", b"abc");
    let fd = v.open(&mut p, CWD, b"f", O_WRONLY | O_APPEND, 0).unwrap();
    v.write(&mut p, fd, b"d").unwrap();
    v.pwrite(&mut p, fd, b"X", 0).unwrap();
    let r = v.open(&mut p, CWD, b"f", O_RDONLY, 0).unwrap();
    let mut b = [0u8; 8];
    assert_eq!(v.read(&mut p, r, &mut b), Ok(4));
    assert_eq!(&b[..4], b"Xbcd");
    assert_eq!(v.write(&mut p, r, b"no"), Err(e(Errno::EBADF)));
    assert_eq!(v.read(&mut p, fd, &mut b), Err(e(Errno::EBADF)));
}

#[test]
fn cloexec_and_exec() {
    let (mut v, mut p) = fresh();
    create(&mut v, &mut p, b"f", b"");
    let a = v.open(&mut p, CWD, b"f", O_RDONLY | O_CLOEXEC, 0).unwrap();
    let b = v.fcntl(&mut p, a, F_DUPFD_CLOEXEC, 10).unwrap() as i32;
    assert_eq!(b, 10);
    let c = v.dup(&mut p, a).unwrap();
    assert_eq!(
        v.fcntl(&mut p, c, F_GETFD, 0),
        Ok(0),
        "dup clears FD_CLOEXEC"
    );
    assert_eq!(v.fcntl(&mut p, a, F_GETFD, 0), Ok(FD_CLOEXEC as u64));
    assert_eq!(v.close_on_exec(&mut p), 2);
    assert_eq!(p.slot(a), Slot::Free);
    assert_eq!(p.slot(b), Slot::Free);
    assert!(matches!(p.slot(c), Slot::File { .. }));
    assert_eq!(p.slot(0), Slot::Console(0));
    assert_eq!(
        v.fcntl(&mut p, c, 999, 0),
        Err(Error::Unsupported("fcntl_cmd"))
    );
}

#[test]
fn exit_releases_everything_including_orphans() {
    let (mut v, mut p) = fresh();
    let (n0, b0) = (v.live_nodes(), v.live_blocks());
    v.mkdir(&mut p, CWD, b"d", 0o755).unwrap();
    let fd = v
        .open(&mut p, CWD, b"d/f", O_RDWR | O_CREAT, 0o644)
        .unwrap();
    v.write(&mut p, fd, &[1u8; 3000]).unwrap();
    v.dup(&mut p, fd).unwrap();
    v.chdir(&mut p, b"d").unwrap();
    v.unlink(&mut p, CWD, b"f").unwrap();
    v.chdir(&mut p, b"..").unwrap();
    v.rmdir(&mut p, CWD, b"d").unwrap();
    assert_eq!(v.live_nodes(), n0 + 1, "the open orphan file still exists");
    assert_eq!(v.fstat(&p, fd).unwrap().nlink, 0);
    assert_eq!(
        v.exit_proc(&mut p),
        5,
        "three console streams and two file fds"
    );
    assert_eq!(v.live_nodes(), n0);
    assert_eq!(v.live_blocks(), b0);
    assert_eq!(v.live_open_files(), 0);
}

#[test]
fn removed_cwd_keeps_working_but_finds_nothing() {
    let (mut v, mut p) = fresh();
    v.mkdir(&mut p, CWD, b"d", 0o755).unwrap();
    v.chdir(&mut p, b"d").unwrap();
    v.rmdir(&mut p, CWD, b"../d").unwrap();
    assert_eq!(v.stat(&p, CWD, b".", true).unwrap().nlink, 2);
    assert_eq!(
        v.open(&mut p, CWD, b"x", O_RDWR | O_CREAT, 0o644),
        Ok(3),
        "documented choice: creating in a removed cwd is not refused (see README)"
    );
}

#[test]
fn rename_rules() {
    let (mut v, mut p) = fresh();
    v.mkdir(&mut p, CWD, b"a", 0o755).unwrap();
    v.mkdir(&mut p, CWD, b"a/b", 0o755).unwrap();
    v.mkdir(&mut p, CWD, b"full", 0o755).unwrap();
    create(&mut v, &mut p, b"full/x", b"");
    create(&mut v, &mut p, b"file", b"1");
    assert_eq!(
        v.rename(&mut p, CWD, b"a", CWD, b"a/b/c"),
        Err(e(Errno::EINVAL))
    );
    assert_eq!(
        v.rename(&mut p, CWD, b"a", CWD, b"full"),
        Err(e(Errno::ENOTEMPTY))
    );
    assert_eq!(
        v.rename(&mut p, CWD, b"file", CWD, b"a"),
        Err(e(Errno::EISDIR))
    );
    assert_eq!(
        v.rename(&mut p, CWD, b"a", CWD, b"file"),
        Err(e(Errno::ENOTDIR))
    );
    assert_eq!(
        v.rename(&mut p, CWD, b"nope", CWD, b"x"),
        Err(e(Errno::ENOENT))
    );
    let fd = v.open(&mut p, CWD, b"a/b", O_RDONLY, 0).unwrap();
    v.rename(&mut p, CWD, b"a", CWD, b"full/a2").unwrap();
    let mut buf = [0u8; PATH_MAX];
    let n = v.getpath(&p, fd, &mut buf).unwrap();
    assert_eq!(&buf[..n], b"/full/a2/b");
    assert_eq!(buf[n], 0);
    assert_eq!(v.stat(&p, CWD, b"full", true).unwrap().nlink, 4);
    assert_eq!(v.stat(&p, CWD, b"full/a2/b/..", true).unwrap().nlink, 3);
}

#[test]
fn readdir_in_creation_order_and_rename_keeps_place() {
    let (mut v, mut p) = fresh();
    for n in [b"c".as_slice(), b"a", b"b"] {
        create(&mut v, &mut p, n, b"");
    }
    v.rename(&mut p, CWD, b"c", CWD, b"z").unwrap();
    let mut names = Vec::new();
    v.for_each_entry(&p, b"/", |n, _| names.push(n.to_vec()))
        .unwrap();
    assert_eq!(names, [b"z".to_vec(), b"a".to_vec(), b"b".to_vec()]);
    assert_eq!(
        v.for_each_entry(&p, b"a", |_, _| {}),
        Err(e(Errno::ENOTDIR))
    );
}

#[test]
fn console_and_unsupported_are_not_success() {
    let (mut v, mut p) = fresh();
    let mut b = [0u8; 1];
    assert_eq!(v.read(&mut p, 0, &mut b), Err(Error::Console(0)));
    assert_eq!(v.write(&mut p, 2, b"x"), Err(Error::Console(2)));
    let nodes = v.live_nodes();
    assert_eq!(
        v.open(&mut p, CWD, b"f", O_RDWR | O_CREAT | O_SHLOCK, 0o644),
        Err(Error::Unsupported("open_flags"))
    );
    assert_eq!(v.live_nodes(), nodes, "an unsupported open creates nothing");
    assert_eq!(p.live_fds(), 3);
    assert_eq!(
        v.open(&mut p, CWD, b"f", O_ACCMODE, 0),
        Err(e(Errno::EINVAL))
    );
    assert_eq!(v.close(&mut p, 63), Err(e(Errno::EBADF)));
    assert_eq!(v.close(&mut p, -1), Err(e(Errno::EBADF)));
}

#[test]
fn stat_bytes_at_darwin_arm64_offsets() {
    let (mut v, mut p) = fresh();
    create(&mut v, &mut p, b"f", &[9u8; 5000]);
    let s = v.stat(&p, CWD, b"f", true).unwrap();
    let b = s.encode();
    assert_eq!(b.len(), STAT_SIZE);
    assert_eq!(STAT_SIZE, 144);
    let u16at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let i32at = |o: usize| i32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let i64at = |o: usize| i64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    assert_eq!(i32at(off::DEV), DEV);
    assert_eq!(u16at(off::MODE), S_IFREG | 0o644);
    assert_eq!(u16at(off::NLINK), 1);
    assert_eq!(i64at(off::INO) as u64, s.ino);
    assert_eq!(i64at(off::SIZE), 5000);
    assert_eq!(i64at(off::BLOCKS), 16);
    assert_eq!(i32at(off::BLKSIZE), 4096);
    assert_eq!(i64at(off::MTIME), s.mtime.sec);
    assert_eq!(i64at(off::BIRTHTIME), s.birthtime.sec);
    assert_eq!(&b[28..32], &[0; 4], "padding after rdev is zero");
    assert_eq!(&b[124..144], &[0; 20], "spare fields are zero");
}

#[test]
fn getpath_reports_the_name_used_to_open() {
    let (mut v, mut p) = fresh();
    create(&mut v, &mut p, b"a", b"");
    v.link(&mut p, b"a", b"b").unwrap();
    let mut buf = [0u8; PATH_MAX];
    let fa = v.open(&mut p, CWD, b"a", O_RDONLY, 0).unwrap();
    let n = v.getpath(&p, fa, &mut buf).unwrap();
    assert_eq!(&buf[..n], b"/a");
    let fb = v.open(&mut p, CWD, b"b", O_RDONLY, 0).unwrap();
    let n = v.getpath(&p, fa, &mut buf).unwrap();
    assert_eq!(
        &buf[..n],
        b"/b",
        "per file, not per descriptor (observed, link.hardpath)"
    );
    v.unlink(&mut p, CWD, b"b").unwrap();
    assert_eq!(v.getpath(&p, fb, &mut buf), Err(e(Errno::ENOENT)));
}

#[test]
fn absolute_paths_start_at_root_from_any_cwd() {
    let (mut v, mut p) = fresh();
    v.mkdir(&mut p, CWD, b"d", 0o755).unwrap();
    create(&mut v, &mut p, b"top", b"t");
    create(&mut v, &mut p, b"d/inner", b"i");
    v.symlink(&mut p, b"/top", CWD, b"d/abs").unwrap();
    v.chdir(&mut p, b"d").unwrap();
    assert!(v.stat(&p, CWD, b"/top", true).is_ok());
    assert_eq!(v.stat(&p, CWD, b"/inner", true), Err(e(Errno::ENOENT)));
    assert_eq!(v.stat(&p, CWD, b"abs", true).unwrap().size, 1);
    assert!(v.stat(&p, CWD, b"inner", true).is_ok());
    assert_eq!(v.stat(&p, CWD, b"../../../top", true).unwrap().size, 1);
}

#[test]
fn exit_drops_a_removed_cwd() {
    let (mut v, mut p) = fresh();
    let n0 = v.live_nodes();
    v.mkdir(&mut p, CWD, b"d", 0o755).unwrap();
    v.chdir(&mut p, b"d").unwrap();
    v.rmdir(&mut p, CWD, b"../d").unwrap();
    assert_eq!(
        v.live_nodes(),
        n0 + 1,
        "the cwd keeps the removed directory"
    );
    v.exit_proc(&mut p);
    assert_eq!(v.live_nodes(), n0);
}

#[test]
fn child_redirects_and_parent_observes_shared_file() {
    let (mut v, mut p) = fresh();
    p.set_umask(0o027);
    let mut child = v.fork_proc(&p).unwrap();
    let fd = v
        .open(
            &mut child,
            CWD,
            b"log",
            O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC,
            0o666,
        )
        .unwrap();
    v.dup2(&mut child, fd, 1).unwrap();
    assert_eq!(v.close_on_exec(&mut child), 1);
    assert_eq!(v.write(&mut child, 1, b"first\n"), Ok(6));
    v.exit_proc(&mut child);
    assert_eq!(p.slot(1), Slot::Console(1));
    let fd = v.open(&mut p, CWD, b"log", O_RDWR | O_APPEND, 0).unwrap();
    assert_eq!(v.fstat(&p, fd).unwrap().mode & 0o777, 0o640);
    let mut child = v.fork_proc(&p).unwrap();
    assert_eq!(v.write(&mut child, fd, b"second\n"), Ok(7));
    assert_eq!(v.lseek(&mut p, fd, 0, SEEK_CUR), Ok(13));
    let mut buf = [0; 16];
    assert_eq!(v.pread(&mut p, fd, &mut buf, 0), Ok(13));
    assert_eq!(&buf[..13], b"first\nsecond\n");
    let out = v
        .open(&mut child, CWD, b"log", O_WRONLY | O_TRUNC, 0)
        .unwrap();
    v.write(&mut child, out, b"x").unwrap();
    v.exit_proc(&mut child);
    v.write(&mut p, fd, b"y").unwrap();
    assert_eq!(v.pread(&mut p, fd, &mut buf, 0), Ok(2));
    assert_eq!(&buf[..2], b"xy");
    v.exit_proc(&mut p);
    assert_eq!(v.live_open_files(), 0);
}

#[test]
fn saved_console_is_local_to_the_shell() {
    let (mut v, mut p) = fresh();
    let saved = v.fcntl(&mut p, 1, F_DUPFD_CLOEXEC, 10).unwrap() as i32;
    assert_eq!(v.fcntl(&mut p, saved, F_GETFD, 0), Ok(1));
    let mut child = v.fork_proc(&p).unwrap();
    assert_eq!(v.close_on_exec(&mut child), 1);
    assert_eq!(child.slot(saved), Slot::Free);
    assert_eq!(child.slot(1), Slot::Console(1));
    v.exit_proc(&mut child);
    assert_eq!(v.fcntl(&mut p, saved, F_GETFD, 0), Ok(1));
    v.fcntl(&mut p, saved, F_SETFD, 0).unwrap();
    assert_eq!(v.fcntl(&mut p, saved, F_GETFD, 0), Ok(0));
    v.fcntl(&mut p, saved, F_SETFD, 1).unwrap();
    v.fcntl(&mut p, 1, F_SETFD, 1).unwrap();
    v.dup2(&mut p, saved, 1).unwrap();
    assert_eq!(v.fcntl(&mut p, 1, F_GETFD, 0), Ok(0));
    v.close(&mut p, saved).unwrap();
    assert_eq!(v.fcntl(&mut p, 1, F_DUPFD, 10), Ok(saved as u64));
    assert_eq!(v.close_on_exec(&mut p), 0);
    v.fcntl(&mut p, saved, F_SETFD, 1).unwrap();
    assert_eq!(v.close_on_exec(&mut p), 1);
}

#[test]
fn descriptor_times_are_atomic_and_follow_the_inode() {
    use tirol_vfs::stat::Timespec;
    let (mut v, mut p) = fresh();
    let fd = v
        .open(&mut p, CWD, b"stamp", O_CREAT | O_RDWR, 0o600)
        .unwrap();
    let before = v.fstat(&p, fd).unwrap();
    let time = Timespec {
        sec: -1,
        nsec: 999_999_999,
    };
    let invalid = Timespec {
        sec: 0,
        nsec: 1_000_000_000,
    };
    assert_eq!(
        v.set_file_times(&p, fd, Some(time), Some(invalid)),
        Err(e(Errno::EINVAL))
    );
    v.set_file_times(&p, fd, None, None).unwrap();
    assert_eq!(v.fstat(&p, fd).unwrap(), before);
    v.set_file_times(&p, fd, None, Some(time)).unwrap();
    let updated = v.stat(&p, CWD, b"stamp", true).unwrap();
    assert_eq!(updated.atime, before.atime);
    assert_eq!(updated.mtime, time);
    assert_ne!(updated.ctime, before.ctime);
    v.unlink(&mut p, CWD, b"stamp").unwrap();
    v.set_file_times(&p, fd, Some(time), None).unwrap();
    assert_eq!(v.fstat(&p, fd).unwrap().atime, time);
    v.close(&mut p, fd).unwrap();
    assert_eq!(
        v.set_file_times(&p, fd, None, Some(time)),
        Err(e(Errno::EBADF))
    );
}
