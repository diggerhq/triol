// Appended to the existing F06 test module in a temporary copy only.
#[test]
fn k11_closed_dup() {
    let mut s = Sys::new();
    let actions = [FileAction::Dup2 { from: 9, to: 8 }];
    assert_eq!(
        s.spawn(1, "/bin/true", &["true"], &actions, &Attr::NONE),
        Err(Error::Errno(Errno::EBADF))
    );
    assert_eq!(s.t.processes(), 1);
}

#[test]
fn k11_open_dup_close() {
    let mut s = Sys::new();
    let actions = [
        FileAction::Open {
            fd: 9,
            path: b"/bin/true",
            oflag: O_RDONLY,
            mode: 0,
        },
        FileAction::Dup2 { from: 9, to: 8 },
        FileAction::Close(9),
    ];
    let attr = Attr::flags(POSIX_SPAWN_SETPGROUP | 0x10);
    let child = s
        .spawn(1, "/bin/true", &["true"], &actions, &attr)
        .expect("open_dup_close must create a child");
    assert_eq!(s.s.getpgid(lc!(s), 1, child), Ok(child));
    assert!(matches!(s.t.fd(child, 8), f06::Fd::File(_)));
    assert_eq!(s.t.fd(child, 9), f06::Fd::Free);
    assert_eq!(s.t.fd(1, 8), f06::Fd::Free);
}
