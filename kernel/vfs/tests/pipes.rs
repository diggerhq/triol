use tirol_vfs::{consts::*, Errno::*, Error::Errno, Slot, Vfs};

#[test]
fn child_stdout_drains_before_eof() {
    let mut fs = Box::new(Vfs::new());
    let mut parent = fs.new_proc();
    let (r, w) = fs.pipe(&mut parent).unwrap();
    assert_eq!((r, w), (3, 4));
    let mut child = fs.fork_proc(&parent).unwrap();
    fs.close(&mut parent, w).unwrap();
    fs.close(&mut child, r).unwrap();
    fs.dup2(&mut child, w, 1).unwrap();
    fs.fcntl(&mut child, w, F_SETFD, 1).unwrap();
    assert_eq!(fs.close_on_exec(&mut child), 1);
    assert_eq!(parent.slot(1), Slot::Console(1));
    assert!(fs.is_pipe(&child, 1));
    let mut buf = [0; 8];
    assert_eq!(fs.read(&mut parent, r, &mut buf), Err(Errno(EAGAIN)));
    assert_eq!(fs.write(&mut child, 1, b"abc\0def"), Ok(7));
    fs.exit_proc(&mut child);
    assert_eq!(fs.pipe_peek(&parent, r, &mut buf), Ok(7));
    assert_eq!(fs.pipe_consume(&parent, r, 8), Err(Errno(EINVAL)));
    // A failed copyout must not drop any bytes.
    assert_eq!(fs.pipe_peek(&parent, r, &mut buf[..3]), Ok(3));
    assert_eq!(&buf[..3], b"abc");
    fs.pipe_consume(&parent, r, 3).unwrap();
    let alias = fs.dup(&mut parent, r).unwrap();
    fs.close(&mut parent, r).unwrap();
    assert_eq!(fs.read(&mut parent, alias, &mut buf), Ok(4));
    assert_eq!(&buf[..4], b"\0def");
    assert_eq!(fs.read(&mut parent, alias, &mut buf), Ok(0));
    fs.exit_proc(&mut parent);
    assert_eq!(
        (fs.live_nodes(), fs.live_blocks(), fs.live_open_files()),
        (1, 0, 0)
    );
}

#[test]
fn last_alias_controls_peer_state() {
    let mut fs = Box::new(Vfs::new());
    let mut p = fs.new_proc();
    let (r, w) = fs.pipe(&mut p).unwrap();
    let mut c = fs.fork_proc(&p).unwrap();
    fs.close(&mut p, r).unwrap();
    let other = fs.dup(&mut c, r).unwrap();
    fs.close(&mut c, r).unwrap();
    assert_eq!(fs.write(&mut p, w, b"a"), Ok(1));
    fs.dup2(&mut c, w, other).unwrap();
    assert_eq!(fs.write(&mut p, w, b"b"), Err(Errno(EPIPE)));
    fs.exit_proc(&mut c);
    fs.exit_proc(&mut p);
    assert_eq!(fs.live_blocks(), 0);
}

#[test]
fn ring_wraps_with_atomic_small_writes_and_no_stale_data() {
    let mut fs = Box::new(Vfs::new());
    let mut p = fs.new_proc();
    let (r, w) = fs.pipe(&mut p).unwrap();
    let mut buf = [0; PIPE_CAPACITY];
    assert_eq!(
        fs.write(&mut p, w, &[1; PIPE_CAPACITY + 1]),
        Ok(PIPE_CAPACITY)
    );
    assert_eq!(fs.write(&mut p, w, b"x"), Err(Errno(EAGAIN)));
    assert_eq!(fs.read(&mut p, r, &mut buf[..511]), Ok(511));
    assert_eq!(fs.write(&mut p, w, &[2; 512]), Err(Errno(EAGAIN)));
    assert_eq!(fs.write(&mut p, w, &[3; 511]), Ok(511));
    let st = fs.fstat(&p, r).unwrap();
    assert_eq!(st.mode & S_IFMT, S_IFIFO);
    assert_eq!(st.size, PIPE_CAPACITY as i64);
    assert_eq!(fs.read(&mut p, r, &mut buf), Ok(PIPE_CAPACITY));
    assert!(buf[..PIPE_CAPACITY - 511].iter().all(|&b| b == 1));
    assert!(buf[PIPE_CAPACITY - 511..].iter().all(|&b| b == 3));
    fs.close(&mut p, w).unwrap();
    fs.close(&mut p, r).unwrap();
    let (r, w) = fs.pipe(&mut p).unwrap();
    fs.close(&mut p, w).unwrap();
    assert_eq!(fs.read(&mut p, r, &mut buf), Ok(0));
}

#[test]
fn endpoints_reject_wrong_direction_and_positioned_io() {
    let mut fs = Box::new(Vfs::new());
    let mut p = fs.new_proc();
    let (r, w) = fs.pipe(&mut p).unwrap();
    assert_eq!(fs.read(&mut p, w, &mut [0]), Err(Errno(EBADF)));
    assert_eq!(fs.write(&mut p, r, b"x"), Err(Errno(EBADF)));
    assert_eq!(fs.read(&mut p, r, &mut []), Ok(0));
    assert_eq!(fs.lseek(&mut p, r, 0, SEEK_CUR), Err(Errno(ESPIPE)));
    assert_eq!(fs.pread(&mut p, r, &mut [0], 0), Err(Errno(ESPIPE)));
    assert_eq!(fs.pwrite(&mut p, w, b"x", 0), Err(Errno(ESPIPE)));
    assert_eq!(fs.ftruncate(&mut p, w, 0), Err(Errno(EINVAL)));
}

#[test]
fn allocation_is_all_or_nothing() {
    let mut fs = Box::new(Vfs::new());
    let mut p = fs.new_proc();
    for _ in 3..FDS - 1 {
        fs.dup(&mut p, 1).unwrap();
    }
    assert_eq!(fs.pipe(&mut p), Err(Errno(EMFILE)));
    assert_eq!(p.live_fds(), FDS - 1);
    assert_eq!(fs.live_blocks(), 0);
    fs.exit_proc(&mut p);
    let mut a = fs.new_proc();
    let mut b = fs.new_proc();
    for i in 0..MAX_OPEN - 1 {
        let proc = if i < FDS - 3 { &mut a } else { &mut b };
        fs.open(proc, AT_FDCWD, b"/", O_RDONLY, 0).unwrap();
    }
    assert_eq!(fs.pipe(&mut b), Err(Errno(ENFILE)));
    assert_eq!(
        (fs.live_open_files(), fs.live_nodes(), fs.live_blocks()),
        (MAX_OPEN - 1, 1, 0)
    );
}

#[test]
fn no_space_does_not_install_either_end() {
    let mut fs = Box::new(Vfs::new());
    let mut p = fs.new_proc();
    for i in 0..MAX_BLOCKS / FILE_BLOCKS {
        let fd = fs
            .open(
                &mut p,
                AT_FDCWD,
                &[b'a' + i as u8],
                O_CREAT | O_WRONLY,
                0o600,
            )
            .unwrap();
        fs.write(&mut p, fd, &[42; MAX_FILE as usize]).unwrap();
        fs.close(&mut p, fd).unwrap();
    }
    assert_eq!(fs.live_blocks(), MAX_BLOCKS);
    let nodes = fs.live_nodes();
    assert_eq!(fs.pipe(&mut p), Err(Errno(ENOSPC)));
    assert_eq!(
        (fs.live_nodes(), p.live_fds(), fs.live_open_files()),
        (nodes, 3, 0)
    );
}
