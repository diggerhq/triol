use tirol_vfs::{consts::*, Errno::*, Error::Errno, Slot, Vfs};

#[test]
fn queue_aliases_are_confined_to_the_process() {
    let mut fs = Box::new(Vfs::new());
    let mut p = fs.new_proc();
    let (fd, key) = fs.kqueue(&mut p, 1).unwrap();
    assert_eq!(fd, 3);
    assert_eq!(fs.fcntl(&mut p, fd, F_GETFD, 0), Ok(1));
    assert_eq!(fs.fcntl(&mut p, fd, F_GETFL, 0), Ok(2));
    let alias = fs.dup(&mut p, fd).unwrap();
    assert_eq!(fs.fcntl(&mut p, alias, F_GETFD, 0), Ok(0));
    assert_eq!(fs.fcntl(&mut p, alias, F_SETFL, O_NONBLOCK.into()), Ok(0));
    assert_eq!(
        fs.fcntl(&mut p, fd, F_GETFL, 0),
        Ok((O_RDWR | O_NONBLOCK).into())
    );
    assert_eq!(fs.kqueue(&mut p, 1), Err(Errno(EMFILE)));
    assert_eq!(fs.read(&mut p, fd, &mut [0]), Err(Errno(EINVAL)));
    assert_eq!(fs.write(&mut p, fd, b"x"), Err(Errno(EINVAL)));
    let mut child = fs.fork_proc(&p).unwrap();
    assert_eq!(child.slot(alias), Slot::Free);
    let (other, other_key) = fs.kqueue(&mut child, 1).unwrap();
    assert_eq!(other, fd);
    assert_ne!(key, other_key);
    fs.close(&mut p, fd).unwrap();
    assert!(fs.is_kqueue(key));
    assert_eq!(fs.close_on_exec(&mut p), 1);
    assert!(!fs.is_kqueue(key));
    assert!(fs.is_kqueue(other_key));
    let (r, w) = fs.pipe(&mut p).unwrap();
    assert_eq!((r, w), (3, 4));
    let (new, _) = fs.kqueue(&mut p, 1).unwrap();
    assert_eq!(new, 5);
    fs.dup2(&mut p, w, new).unwrap();
    assert!(fs.is_pipe(&p, new));
    fs.exit_proc(&mut child);
    fs.exit_proc(&mut p);
    assert_eq!(
        (fs.live_nodes(), fs.live_blocks(), fs.live_open_files()),
        (1, 0, 0)
    );
}
