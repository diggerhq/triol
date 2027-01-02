//! Integration with B05's task launcher (`tirol-tasks`, merged in 66b378f): a task owns
//! B05's handle table and one F01 `Proc`; descriptor numbers must agree and task exit must
//! leave nothing behind.

use tirol_tasks::{Handle, Handles, HANDLES};
use tirol_vfs::consts::*;
use tirol_vfs::{Proc, Slot, Vfs};

/// What a B05 task would carry: its handle table plus the F01 file state.
struct Task {
    handles: Handles,
    files: Proc,
}

fn launch(v: &mut Vfs) -> Task {
    Task {
        handles: Handles::v0(),
        files: v.new_proc(),
    }
}

/// open(2) through both tables; the numbers must be the same descriptor.
fn open(v: &mut Vfs, t: &mut Task, path: &[u8], flags: u32) -> (i32, Option<i32>) {
    let fd = v.open(&mut t.files, AT_FDCWD, path, flags, 0o644).unwrap();
    let h = t.handles.open(Handle::Test(fd as u32));
    (fd, h)
}

/// Exit as B05 does it: close its table in ascending order, then release the F01 state.
fn exit(v: &mut Vfs, mut t: Task) -> ([i32; HANDLES], usize, usize) {
    let (order, n) = t.handles.close_all();
    let released = v.exit_proc(&mut t.files);
    (order, n, released)
}

#[test]
fn console_streams_agree() {
    let mut v = Box::new(Vfs::new());
    let t = launch(&mut v);
    for fd in 0..3 {
        assert_ne!(t.handles.get(fd), Handle::Closed);
        assert_eq!(t.files.slot(fd), Slot::Console(fd as u8));
    }
    assert_eq!(t.handles.get(3), Handle::Closed);
    assert_eq!(t.files.slot(3), Slot::Free);
    assert_eq!(t.handles.live(), t.files.live_fds());
}

#[test]
fn lowest_free_descriptor_agrees() {
    let mut v = Box::new(Vfs::new());
    let mut t = launch(&mut v);
    let (a, ha) = open(&mut v, &mut t, b"a", O_RDWR | O_CREAT);
    let (b, hb) = open(&mut v, &mut t, b"b", O_RDWR | O_CREAT);
    assert_eq!((a, b), (3, 4));
    assert_eq!((ha, hb), (Some(3), Some(4)));
    // Close the lower one in both; the next open reuses it in both.
    v.close(&mut t.files, a).unwrap();
    assert!(t.handles.close(a));
    let (c, hc) = open(&mut v, &mut t, b"c", O_RDWR | O_CREAT);
    assert_eq!((c, hc), (3, Some(3)));
}

#[test]
fn exit_releases_files_and_orphans() {
    let mut v = Box::new(Vfs::new());
    let nodes = v.live_nodes();
    let mut t = launch(&mut v);
    let (fd, _) = open(&mut v, &mut t, b"tmp", O_RDWR | O_CREAT);
    assert_eq!(v.write(&mut t.files, fd, b"data"), Ok(4));
    v.unlink(&mut t.files, AT_FDCWD, b"tmp").unwrap();
    assert_eq!(
        v.live_open_files(),
        1,
        "unlinked file kept alive by the descriptor"
    );
    let (order, n, released) = exit(&mut v, t);
    assert_eq!(&order[..n], &[0, 1, 2, 3], "B05 closes in ascending order");
    assert_eq!(released, n, "F01 closes the same descriptors");
    assert_eq!(v.live_open_files(), 0);
    assert_eq!(v.live_nodes(), nodes, "orphan freed at exit");
    assert_eq!(v.live_blocks(), 0);
}

#[test]
fn two_tasks_do_not_share_descriptors() {
    let mut v = Box::new(Vfs::new());
    let mut t1 = launch(&mut v);
    let mut t2 = launch(&mut v);
    let (a, _) = open(&mut v, &mut t1, b"f", O_RDWR | O_CREAT);
    assert_eq!(v.write(&mut t1.files, a, b"xyz"), Ok(3));
    assert_eq!(t2.files.slot(a), Slot::Free);
    assert_eq!(t2.handles.get(a), Handle::Closed);
    let (b, _) = open(&mut v, &mut t2, b"f", O_RDONLY);
    let mut buf = [0u8; 3];
    assert_eq!(
        v.read(&mut t2.files, b, &mut buf),
        Ok(3),
        "own offset, shared file"
    );
    assert_eq!(&buf, b"xyz");
    exit(&mut v, t1);
    assert_eq!(v.live_open_files(), 1);
    exit(&mut v, t2);
    assert_eq!(v.live_open_files(), 0);
}

/// Integration gap, pinned so it cannot go unnoticed: B05's table holds 8 descriptors,
/// F01's holds FDS (64). Descriptor 8 exists in F01 but has no B05 slot. Reconciling the
/// tables (one owner) is B06 or coordinator work; when it lands this test must change.
#[test]
fn table_size_gap_is_visible() {
    let mut v = Box::new(Vfs::new());
    let mut t = launch(&mut v);
    for i in 3..HANDLES as i32 {
        let (fd, h) = open(&mut v, &mut t, &[b'f', b'0' + i as u8], O_RDWR | O_CREAT);
        assert_eq!(Some(fd), h);
    }
    let (fd, h) = open(&mut v, &mut t, b"f8", O_RDWR | O_CREAT);
    assert_eq!(fd, HANDLES as i32);
    assert_eq!(h, None, "B05 table full while F01 still has room");
    let (_, n, released) = exit(&mut v, t);
    assert_eq!((n, released), (HANDLES, HANDLES + 1));
    assert_eq!(
        v.live_open_files(),
        0,
        "F01 exit still closes the unmirrored descriptor"
    );
}

/// exec: F01 closes close-on-exec descriptors; B05's table has no cloexec bit, so the task
/// owner must mirror the closes. Shows which descriptors it has to drop.
#[test]
fn close_on_exec_needs_mirroring() {
    let mut v = Box::new(Vfs::new());
    let mut t = launch(&mut v);
    let (keep, _) = open(&mut v, &mut t, b"k", O_RDWR | O_CREAT);
    let (gone, _) = open(&mut v, &mut t, b"g", O_RDWR | O_CREAT | O_CLOEXEC);
    assert_eq!(v.close_on_exec(&mut t.files), 1);
    assert_eq!(t.files.slot(gone), Slot::Free);
    assert_ne!(t.files.slot(keep), Slot::Free);
    for fd in 0..HANDLES as i32 {
        if t.handles.get(fd) != Handle::Closed && t.files.slot(fd) == Slot::Free {
            assert!(t.handles.close(fd));
        }
    }
    assert_eq!(t.handles.live(), t.files.live_fds());
    exit(&mut v, t);
}

#[test]
fn fork_retains_open_descriptions_until_both_tables_close() {
    let mut fs = Box::new(Vfs::new());
    let mut p = fs.new_proc();
    let fd = fs
        .open(&mut p, AT_FDCWD, b"file", O_CREAT | O_RDWR, 0o600)
        .unwrap();
    fs.write(&mut p, fd, b"abc").unwrap();
    fs.close(&mut p, fd).unwrap();
    let fd = fs.open(&mut p, AT_FDCWD, b"file", O_RDONLY, 0).unwrap();
    let other = fs.dup(&mut p, fd).unwrap();
    p.set_umask(0o077);
    let mut c = fs.fork_proc(&p).unwrap();
    assert_eq!(c.umask(), 0o077);
    fs.close(&mut c, fd).unwrap();
    let mut byte = [0];
    assert_eq!(fs.read(&mut c, other, &mut byte), Ok(1));
    assert_eq!(byte, [b'a']);
    fs.exit_proc(&mut c);
    assert_eq!(fs.read(&mut p, fd, &mut byte), Ok(1));
    assert_eq!(byte, [b'b']);
    fs.exit_proc(&mut p);
    assert_eq!(fs.live_open_files(), 0);
    assert!(fs.fork_proc(&p).is_err());
}
