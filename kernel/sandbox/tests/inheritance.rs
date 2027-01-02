#[path = "../../codesign/tests/common/mod.rs"]
mod common;

use tirol_sandbox::{Policy::DenyFileIo, Task};
use tirol_vfs::{consts::*, Errno, Error, Vfs};
use tirol_vfs_darwin::{Case, DarwinFs, VolInfo};

const DENIED: Error = Error::Errno(Errno::EPERM);

#[test]
fn inherited_descriptors_and_sibling() {
    let mut volume = DarwinFs::new(
        Case::Insensitive,
        VolInfo {
            name: b"Test",
            mount_on: b"/",
            mount_from: b"mem",
            fsid: [1, 0],
            root: true,
        },
    );
    let mut owner = volume.new_proc();
    let file = volume
        .open(&mut owner, AT_FDCWD, b"/Data", O_CREAT | O_RDWR, 0o600)
        .unwrap();
    volume.write(&mut owner, file, b"abc").unwrap();
    volume.close(&mut owner, file).unwrap();
    let fs = &mut volume.vfs;
    let mut parent = Task::new_root(fs);
    let fd = parent.open(fs, AT_FDCWD, b"/Data", O_RDWR, 0).unwrap();
    let mut sibling = parent.fork(fs).unwrap();
    parent.install(DenyFileIo).unwrap();
    assert_eq!(parent.install(DenyFileIo), Err(DENIED));
    let mut child = parent.fork(fs).unwrap();
    for task in [&mut parent, &mut child] {
        let mut dst = [0xff; 3];
        assert_eq!(task.open(fs, AT_FDCWD, b"/Data", O_TRUNC, 0), Err(DENIED));
        assert_eq!(task.open(fs, AT_FDCWD, b"/New", O_CREAT, 0), Err(DENIED));
        assert_eq!(task.read(fs, fd, &mut dst), Err(DENIED));
        assert_eq!(task.pread(fs, fd, &mut dst, 0), Err(DENIED));
        assert_eq!(task.write(fs, fd, b"x"), Err(DENIED));
        assert_eq!(dst, [0xff; 3]);
        task.close(fs, fd).unwrap();
    }
    child.exit(fs);
    parent.exit(fs);
    let mut dst = [0; 3];
    assert_eq!(sibling.read(fs, fd, &mut dst), Ok(3));
    assert_eq!(&dst, b"abc");
    sibling.exit(fs);
    assert_eq!(
        volume.open(&mut owner, AT_FDCWD, b"/new", O_RDONLY, 0),
        Err(tirol_vfs_darwin::Error::Errno(
            tirol_vfs_darwin::Errno::ENOENT
        ))
    );
    let check = volume
        .open(&mut owner, AT_FDCWD, b"/data", O_RDONLY, 0)
        .unwrap();
    volume.close(&mut owner, check).unwrap();
    volume.exit_proc(&mut owner);
    assert_eq!(volume.vfs.live_open_files(), 0);
}

#[test]
fn signed_exec_preserves_denial_and_failed_exec_is_atomic() {
    let mut fs = Vfs::new();
    let mut root = Task::new_root(&mut fs);
    let keep = root
        .open(&mut fs, AT_FDCWD, b"/keep", O_CREAT, 0o600)
        .unwrap();
    let drop_fd = root
        .open(&mut fs, AT_FDCWD, b"/drop", O_CREAT | O_CLOEXEC, 0o600)
        .unwrap();
    root.install(DenyFileIo).unwrap();
    let mut child = root.fork(&mut fs).unwrap();
    root.exit(&mut fs);
    let mut image = common::adhoc();
    image[common::TEXT - 7] ^= 1;
    assert!(child.exec(&mut fs, 22, 1, &image).is_err());
    assert_eq!(child.read(&mut fs, keep, &mut [0]), Err(DENIED));
    let mut witness = child.fork(&mut fs).unwrap();
    witness.close(&mut fs, drop_fd).unwrap();
    witness.exit(&mut fs);
    image[common::TEXT - 7] ^= 1;
    child.exec(&mut fs, 22, 2, &image).unwrap();
    assert_eq!(
        child.close(&mut fs, drop_fd),
        Err(Error::Errno(Errno::EBADF))
    );
    assert_eq!(child.read(&mut fs, keep, &mut [0]), Err(DENIED));
    assert_eq!(child.install(DenyFileIo), Err(DENIED));
    let mut grandchild = child.fork(&mut fs).unwrap();
    child.exit(&mut fs);
    assert_eq!(
        grandchild.open(&mut fs, AT_FDCWD, b"/keep", O_RDONLY, 0),
        Err(DENIED)
    );
    grandchild.close(&mut fs, keep).unwrap();
    grandchild.exit(&mut fs);
    assert_eq!(fs.live_open_files(), 0);
}
