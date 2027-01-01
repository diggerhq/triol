//! Process lifecycle against the fake loader: spawn, exec, pipes, exit, wait and kill.
//! `Sys` checks the table's invariants after every call.
mod common;

use common::*;
use tirol_process::sig::*;
use tirol_process::status::*;
use tirol_process::*;
use tirol_vfs::consts::{O_CREAT, O_RDONLY, O_RDWR};

const P: Pid = INIT;

// ----- parent, successful child, failing child

#[test]
fn successful_child_is_reaped_once() {
    let mut s = Sys::new();
    let c = s.spawn(P, b"/bin/true", &[]).unwrap();
    assert_eq!(c, 2, "first pid after 1");
    assert_eq!(s.t.state(c), State::Live);
    assert_eq!(s.t.ppid(c), Some(P));
    assert_eq!(s.t.open_fds_of(c), 3, "console inherited");
    s.exit(c, 0);
    assert_eq!(s.t.state(c), State::Zombie(0));
    assert_eq!(s.t.open_fds_of(c), 0);
    assert!(s.x.live.is_empty(), "image released at exit, not at reap");
    assert_eq!(s.reaped(P, c), (c, 0));
    // Repeated reaping: the child is gone.
    assert_eq!(errno(s.wait(P, c, 0)), Errno::ECHILD);
    assert_eq!(errno(s.wait(P, WAIT_ANY, 0)), Errno::ECHILD);
    assert_eq!(errno(s.wait(P, WAIT_ANY, WNOHANG)), Errno::ECHILD);
    s.clean();
}

#[test]
fn exit_status_words() {
    let mut s = Sys::new();
    for (code, want) in [
        (0, 0),
        (3, 0x300),
        (255, 0xff00),
        (256 + 7, 0x700),
        (-1, 0xff00),
    ] {
        let c = s.spawn(P, b"/bin/true", &[]).unwrap();
        s.exit(c, code);
        let (_, st) = s.reaped(P, c);
        assert_eq!(st, want, "exit({code})");
        assert!(wifexited(st) && !wifsignaled(st));
        assert_eq!(wexitstatus(st), code & 0xff);
    }
    s.clean();
}

#[test]
fn failing_spawns_leave_nothing() {
    let mut s = Sys::new();
    let (r, w) = s.pipe(P);
    s.t.set_cloexec(P, w, true).unwrap();
    let before = (s.t.open_fds(), s.vfs.live_open_files(), s.t.processes());
    let cases: [(&[u8], &[FileAction<'_>], Errno); 7] = [
        (b"/bin/missing", &[], Errno::ENOENT),
        (BAD, &[], Errno::ENOEXEC),
        // xnu PSFA_CLOSE of a descriptor that is not open: EBADF.
        (b"/bin/true", &[FileAction::Close(9)], Errno::EBADF),
        (
            b"/bin/true",
            &[FileAction::Dup2 { from: 9, to: 0 }],
            Errno::EBADF,
        ),
        (b"/bin/true", &[FileAction::Inherit(9)], Errno::EBADF),
        (
            b"/bin/true",
            &[FileAction::Open {
                fd: 5,
                path: b"nope",
                oflag: O_RDONLY,
                mode: 0,
            }],
            Errno::ENOENT,
        ),
        // Later action fails after earlier ones took references: all undone.
        (
            b"/bin/true",
            &[
                FileAction::Dup2 { from: r, to: 0 },
                FileAction::Open {
                    fd: 7,
                    path: b"made",
                    oflag: O_RDWR | O_CREAT,
                    mode: 0o644,
                },
                FileAction::Close(20),
            ],
            Errno::EBADF,
        ),
    ];
    for (path, actions, want) in cases {
        assert_eq!(errno(s.spawn(P, path, actions)), want, "{actions:?}");
        assert_eq!(
            (s.t.open_fds(), s.vfs.live_open_files(), s.t.processes()),
            before,
            "{actions:?}"
        );
        assert_eq!(s.t.zombies(), 0);
        assert_eq!(
            errno(s.wait(P, WAIT_ANY, WNOHANG)),
            Errno::ECHILD,
            "no child"
        );
    }
    // A failed spawn does not consume a pid slot's worth of state; pids do advance.
    let c = s.spawn(P, b"/bin/true", &[]).unwrap();
    assert!(c > 2);
    s.exit(c, 0);
    s.reaped(P, c);
    s.close(P, r).unwrap();
    s.close(P, w).unwrap();
    s.clean();
}

#[test]
fn argv_and_environment_reach_the_image() {
    let mut s = Sys::new();
    let argv: &[&[u8]] = &[b"sh", b"-c", b"echo $X"];
    let envp: &[&[u8]] = &[b"X=1", b"PATH=/bin", b"EMPTY="];
    let c = s.spawn_args(P, b"/bin/sh", (argv, envp), &[]).unwrap();
    let a = s.t.args(c).unwrap();
    assert_eq!((a.argc(), a.envc()), (3, 3));
    assert_eq!(a.arg(2), Some(&b"echo $X"[..]));
    assert_eq!(a.arg(3), None);
    assert_eq!(a.getenv(b"PATH"), Some(&b"/bin"[..]));
    assert_eq!(a.getenv(b"EMPTY"), Some(&b""[..]));
    assert_eq!(a.getenv(b"PAT"), None);
    assert_eq!(a.size(), 3 + 3 + 8 + 4 + 10 + 7);
    // exec replaces them.
    s.exec(c, b"/bin/cat", &[b"cat"], &[]).unwrap();
    let a = s.t.args(c).unwrap();
    assert_eq!((a.argc(), a.envc(), a.arg(0)), (1, 0, Some(&b"cat"[..])));
    assert_eq!(s.t.image(c).unwrap().path, b"/bin/cat");

    // Limits: a NUL inside a string, past ARG_MAX, past this table's capacity.
    let nul: &[&[u8]] = &[b"a\0b"];
    assert_eq!(
        errno(s.spawn_args(P, b"/bin/true", (nul, &[]), &[])),
        Errno::EINVAL
    );
    let huge = vec![b'x'; ARG_MAX];
    let big: &[&[u8]] = &[&huge];
    assert_eq!(
        errno(s.spawn_args(P, b"/bin/true", (big, &[]), &[])),
        Errno::E2BIG
    );
    let mid = vec![b'x'; ARGS_CAP];
    let mid: &[&[u8]] = &[&mid];
    assert_eq!(
        unsupported(s.spawn_args(P, b"/bin/true", (mid, &[]), &[])),
        "args_capacity"
    );
    s.kill(P, c, SIGKILL).unwrap();
    s.reaped(P, c);
    s.clean();
}

#[test]
fn failed_exec_keeps_the_caller() {
    let mut s = Sys::new();
    let c = s
        .spawn_args(P, b"/bin/sh", (&[b"sh"], &[b"K=v"]), &[])
        .unwrap();
    let (r, w) = s.pipe(c);
    s.t.set_cloexec(c, w, true).unwrap();
    let id = s.t.image(c).unwrap().id;
    assert_eq!(
        errno(s.exec(c, b"/bin/missing", &[b"x"], &[])),
        Errno::ENOENT
    );
    assert_eq!(errno(s.exec(c, BAD, &[b"x"], &[])), Errno::ENOEXEC);
    assert_eq!(s.t.image(c).unwrap().id, id, "old image kept");
    assert_eq!(s.t.args(c).unwrap().getenv(b"K"), Some(&b"v"[..]));
    assert_eq!(
        s.t.fd(c, w),
        Fd::Write(0),
        "cloexec descriptor kept on failure"
    );
    // Success: cloexec closes, the other end stays, pid and parent stay.
    s.exec(c, b"/bin/cat", &[b"cat"], &[]).unwrap();
    assert_eq!(s.t.fd(c, w), Fd::Free);
    assert_eq!(s.t.fd(c, r), Fd::Read(0));
    assert_eq!(s.t.ppid(c), Some(P));
    assert_eq!(s.x.releases, 1, "old image released once");
    assert_eq!(
        unsupported(s.exec(P, b"/bin/true", &[b"x"], &[])),
        "exec_init"
    );
    s.exit(c, 0);
    s.reaped(P, c);
    s.clean();
}

// ----- descriptors across spawn

#[test]
fn spawn_inherits_and_applies_file_actions() {
    let mut s = Sys::new();
    let (r, w) = s.pipe(P); // 3, 4
    assert_eq!((r, w), (3, 4));
    let (r2, w2) = s.pipe(P); // 5, 6
    s.t.set_cloexec(P, r2, true).unwrap();
    s.t.set_cloexec(P, w2, true).unwrap();
    let c = s
        .spawn(
            P,
            b"/bin/cat",
            &[
                FileAction::Dup2 { from: w, to: 1 },
                FileAction::Close(r),
                FileAction::Close(w),
                FileAction::Inherit(w2),
                FileAction::Open {
                    fd: 9,
                    path: b"log",
                    oflag: O_RDWR | O_CREAT,
                    mode: 0o600,
                },
            ],
        )
        .unwrap();
    assert_eq!(s.t.fd(c, 0), Fd::Console(0));
    assert_eq!(s.t.fd(c, 1), Fd::Write(0));
    assert_eq!(s.t.fd(c, 2), Fd::Console(2));
    assert_eq!((s.t.fd(c, r), s.t.fd(c, w)), (Fd::Free, Fd::Free));
    assert_eq!(s.t.fd(c, r2), Fd::Free, "cloexec closed in the child");
    assert_eq!(s.t.fd(c, w2), Fd::Write(1), "inherit cleared cloexec");
    assert!(matches!(s.t.fd(c, 9), Fd::File(_)));
    assert_eq!(s.t.open_fds_of(c), 5);
    // Parent untouched.
    assert_eq!(s.t.fd(P, r2), Fd::Read(1));
    assert!(s.t.cloexec(P, w2));

    // The child's stdout is the pipe.
    assert_eq!(s.write(c, 1, b"hi").unwrap(), Io::Done(2));
    let mut buf = [0u8; 8];
    assert_eq!(s.read(P, r, &mut buf).unwrap(), Io::Done(2));
    assert_eq!(&buf[..2], b"hi");
    s.exit(c, 0);
    s.reaped(P, c);
    for fd in [r, w, r2, w2] {
        s.close(P, fd).unwrap();
    }
    s.clean();
}

#[test]
fn inherited_file_shares_its_offset() {
    let mut s = Sys::new();
    let c = s
        .spawn(
            P,
            b"/bin/sh",
            &[FileAction::Open {
                fd: 1,
                path: b"out",
                oflag: O_RDWR | O_CREAT,
                mode: 0o644,
            }],
        )
        .unwrap();
    let g = s.spawn_args(c, b"/bin/sh", (&[b"sh"], &[]), &[]).unwrap();
    assert_eq!(s.write(g, 1, b"ab").unwrap(), Io::Done(2));
    assert_eq!(s.write(c, 1, b"cd").unwrap(), Io::Done(2));
    s.exit(g, 0);
    s.reaped(c, g);
    s.exit(c, 0);
    s.reaped(P, c);
    assert_eq!(s.vfs.live_open_files(), 0);
    let f = s
        .spawn(
            P,
            b"/bin/cat",
            &[FileAction::Open {
                fd: 0,
                path: b"out",
                oflag: O_RDONLY,
                mode: 0,
            }],
        )
        .unwrap();
    let mut buf = [0u8; 8];
    assert_eq!(s.read(f, 0, &mut buf).unwrap(), Io::Done(4));
    assert_eq!(&buf[..4], b"abcd", "one offset shared by parent and child");
    s.exit(f, 0);
    s.reaped(P, f);
    s.clean();
}

#[test]
fn dup2_onto_itself_keeps_cloexec() {
    // xnu PSFA_DUP2 with equal descriptors is a plain dup2: nothing changes, so a
    // cloexec descriptor still closes (glibc clears the flag; see divergences).
    let mut s = Sys::new();
    let (r, w) = s.pipe(P);
    s.t.set_cloexec(P, w, true).unwrap();
    let c = s
        .spawn(P, b"/bin/true", &[FileAction::Dup2 { from: w, to: w }])
        .unwrap();
    assert_eq!(s.t.fd(c, w), Fd::Free);
    s.exit(c, 0);
    s.reaped(P, c);
    s.close(P, r).unwrap();
    s.close(P, w).unwrap();
    s.clean();
}

// ----- pipes and closed ends

#[test]
fn reader_sees_eof_when_the_last_writer_goes() {
    let mut s = Sys::new();
    let (r, w) = s.pipe(P);
    let c = s
        .spawn(
            P,
            b"/bin/yes",
            &[FileAction::Dup2 { from: w, to: 1 }, FileAction::Close(r)],
        )
        .unwrap();
    // The parent still holds a writer: an empty pipe blocks.
    let mut buf = [0u8; 4];
    assert_eq!(s.read(P, r, &mut buf).unwrap(), Io::Block);
    assert_eq!(s.t.block(P), Block::Read(0));
    s.close(P, w).unwrap();
    assert_eq!(s.t.block(P), Block::Read(0), "child still writes");
    let wakes = s.t.wakes();
    assert_eq!(s.write(c, 1, b"y\n").unwrap(), Io::Done(2));
    assert_eq!(s.t.block(P), Block::None, "data wakes the reader");
    assert_eq!(s.t.wakes(), wakes + 1);
    assert_eq!(s.read(P, r, &mut buf).unwrap(), Io::Done(2));
    assert_eq!(s.read(P, r, &mut buf).unwrap(), Io::Block);
    // The child's exit closes the last writer: the sleeping reader wakes to EOF.
    s.exit(c, 0);
    assert_eq!(s.t.block(P), Block::None);
    assert_eq!(s.read(P, r, &mut buf).unwrap(), Io::Done(0));
    assert_eq!(s.read(P, r, &mut buf).unwrap(), Io::Done(0), "EOF stays");
    s.reaped(P, c);
    s.close(P, r).unwrap();
    s.clean();
}

#[test]
fn writer_with_no_reader_dies_of_sigpipe() {
    let mut s = Sys::new();
    let (r, w) = s.pipe(P);
    let c = s
        .spawn(
            P,
            b"/bin/yes",
            &[
                FileAction::Dup2 { from: w, to: 1 },
                FileAction::Close(r),
                FileAction::Close(w),
            ],
        )
        .unwrap();
    s.close(P, w).unwrap();
    assert_eq!(s.write(c, 1, b"y\n").unwrap(), Io::Done(2));
    s.close(P, r).unwrap();
    assert_eq!(s.t.live_pipes(), 1, "child's write end keeps the pipe");
    assert_eq!(s.write(c, 1, b"y\n").unwrap(), Io::Killed);
    assert_eq!(s.t.live_pipes(), 0, "the dead writer's end closed");
    let (_, st) = s.reaped(P, c);
    assert_eq!(st, SIGPIPE);
    assert!(wifsignaled(st) && wtermsig(st) == SIGPIPE && !wifexited(st));
    // pid 1 ignores SIGPIPE here and sees EPIPE.
    let (r, w) = s.pipe(P);
    s.close(P, r).unwrap();
    assert_eq!(errno(s.write(P, w, b"x")), Errno::EPIPE);
    s.close(P, w).unwrap();
    s.clean();
}

#[test]
fn full_pipe_blocks_the_writer_until_read() {
    let mut s = Sys::new();
    let (r, w) = s.pipe(P);
    let c = s
        .spawn(
            P,
            b"/bin/yes",
            &[
                FileAction::Dup2 { from: w, to: 1 },
                FileAction::Close(r),
                FileAction::Close(w),
            ],
        )
        .unwrap();
    s.close(P, w).unwrap();
    let chunk = [b'y'; PIPE_BUF];
    let mut sent = 0;
    loop {
        match s.write(c, 1, &chunk).unwrap() {
            Io::Done(n) => {
                assert_eq!(n, PIPE_BUF, "small writes are atomic");
                sent += n;
            }
            Io::Block => break,
            Io::Killed => panic!(),
        }
    }
    assert_eq!(sent, PIPE_SIZE);
    assert_eq!(s.t.buffered(P, r), Some(PIPE_SIZE));
    assert_eq!(s.t.block(c), Block::Write(0));
    let mut buf = [0u8; 100];
    assert_eq!(s.read(P, r, &mut buf).unwrap(), Io::Done(100));
    assert_eq!(s.t.block(c), Block::None, "room wakes the writer");
    // Less room than PIPE_BUF: an atomic write still blocks; a big one is partial.
    assert_eq!(s.write(c, 1, &chunk).unwrap(), Io::Block);
    let big = [b'z'; 1000];
    assert_eq!(s.write(c, 1, &big).unwrap(), Io::Done(100));
    // Writer killed while blocked.
    assert_eq!(s.write(c, 1, &big).unwrap(), Io::Block);
    s.kill(P, c, SIGTERM).unwrap();
    assert_eq!(s.reaped(P, c).1, SIGTERM);
    s.close(P, r).unwrap();
    s.clean();
}

#[test]
fn closed_ends_and_bad_descriptors() {
    let mut s = Sys::new();
    let (r, w) = s.pipe(P);
    let mut buf = [0u8; 4];
    assert_eq!(
        errno(s.read(P, w, &mut buf)),
        Errno::EBADF,
        "read on write end"
    );
    assert_eq!(
        errno(s.write(P, r, b"x")),
        Errno::EBADF,
        "write on read end"
    );
    assert_eq!(errno(s.read(P, 20, &mut buf)), Errno::EBADF);
    assert_eq!(errno(s.read(P, -1, &mut buf)), Errno::EBADF);
    assert_eq!(errno(s.read(P, 1000, &mut buf)), Errno::EBADF);
    assert_eq!(s.read(P, 0, &mut buf), Err(Error::Console(0)));
    s.close(P, r).unwrap();
    assert_eq!(errno(s.close(P, r)), Errno::EBADF, "double close");
    let d = s.t.dup(&mut s.vfs, P, w).unwrap();
    assert_eq!(d, r, "lowest free");
    s.ok();
    s.close(P, w).unwrap();
    s.close(P, d).unwrap();
    s.clean();
}

// ----- wait

#[test]
fn wnohang_and_selectors() {
    let mut s = Sys::new();
    let a = s.spawn(P, b"/bin/sleep", &[]).unwrap();
    let b = s.spawn(P, b"/bin/sleep", &[]).unwrap();
    assert_eq!(s.wait(P, WAIT_ANY, WNOHANG).unwrap(), Waited::Nothing);
    assert_eq!(s.t.block(P), Block::None, "WNOHANG never sleeps");
    assert_eq!(errno(s.wait(P, 999, 0)), Errno::ECHILD, "not a child");
    assert_eq!(
        errno(s.wait(a, WAIT_ANY, 0)),
        Errno::ECHILD,
        "a has no children"
    );
    assert_eq!(errno(s.wait(P, i32::MIN, 0)), Errno::EINVAL);
    assert_eq!(unsupported(s.wait(P, 0, 0)), "wait_pgrp");
    assert_eq!(unsupported(s.wait(P, -5, 0)), "wait_pgrp");
    assert_eq!(unsupported(s.wait(P, WAIT_ANY, 2)), "wait_options");
    // Waiting for a specifically is not woken by b.
    assert_eq!(s.wait(P, a, 0).unwrap(), Waited::Block);
    assert_eq!(s.t.block(P), Block::Wait(a));
    s.exit(b, 4);
    assert_eq!(s.t.block(P), Block::Wait(a), "b does not match");
    assert_eq!(s.wait(P, a, WNOHANG).unwrap(), Waited::Nothing);
    s.exit(a, 5);
    assert_eq!(s.t.block(P), Block::None);
    assert_eq!(s.reaped(P, a), (a, 0x500));
    assert_eq!(s.reaped(P, WAIT_ANY), (b, 0x400));
    s.clean();
}

#[test]
fn newest_exited_child_is_reaped_first() {
    // xnu keeps children at the head of the list and wait4 walks from the head.
    let mut s = Sys::new();
    let a = s.spawn(P, b"/bin/true", &[]).unwrap();
    let b = s.spawn(P, b"/bin/true", &[]).unwrap();
    let c = s.spawn(P, b"/bin/true", &[]).unwrap();
    // Exit order does not matter; spawn (list) order does.
    s.exit(c, 3);
    s.exit(a, 1);
    s.exit(b, 2);
    assert_eq!(s.reaped(P, WAIT_ANY).0, c);
    assert_eq!(s.reaped(P, WAIT_ANY).0, b);
    assert_eq!(s.reaped(P, WAIT_ANY).0, a);
    s.clean();
}

#[test]
fn waiter_wakes_when_a_child_exits() {
    let mut s = Sys::new();
    let c = s.spawn(P, b"/bin/sleep", &[]).unwrap();
    assert_eq!(s.wait(P, WAIT_ANY, 0).unwrap(), Waited::Block);
    let wakes = s.t.wakes();
    s.kill(P, c, SIGUSR1).unwrap();
    assert_eq!(s.t.block(P), Block::None);
    assert_eq!(s.t.wakes(), wakes + 1);
    let (_, st) = s.reaped(P, WAIT_ANY);
    assert_eq!((st, wtermsig(st)), (SIGUSR1, SIGUSR1));
    s.clean();
}

// ----- termination while waiting

#[test]
fn parent_killed_while_waiting() {
    let mut s = Sys::new();
    let m = s.spawn(P, b"/bin/sh", &[]).unwrap();
    let a = s.spawn(m, b"/bin/sleep", &[]).unwrap();
    let z = s.spawn(m, b"/bin/true", &[]).unwrap();
    assert_eq!(s.wait(m, a, 0).unwrap(), Waited::Block);
    s.exit(z, 9); // zombie of m, not the one m waits for
    assert_eq!(s.t.block(m), Block::Wait(a));
    assert_eq!(s.wait(P, WAIT_ANY, 0).unwrap(), Waited::Block);
    // m dies in its wait: its sleep ends, its zombie and its live child go to pid 1,
    // pid 1 wakes for m.
    s.kill(P, m, SIGTERM).unwrap();
    assert_eq!(s.t.state(m), State::Zombie(SIGTERM));
    assert_eq!((s.t.ppid(a), s.t.ppid(z)), (Some(INIT), Some(INIT)));
    assert_eq!(s.t.block(P), Block::None);
    // Adoption puts z at the head of pid 1's list, ahead of m (linked at spawn).
    assert_eq!(s.reaped(P, WAIT_ANY), (z, 0x900));
    assert_eq!(s.reaped(P, WAIT_ANY), (m, SIGTERM));
    assert_eq!(s.wait(P, WAIT_ANY, WNOHANG).unwrap(), Waited::Nothing);
    s.kill(P, a, SIGKILL).unwrap();
    assert_eq!(s.reaped(P, WAIT_ANY), (a, SIGKILL));
    s.clean();
}

#[test]
fn adopting_a_zombie_wakes_pid_1() {
    let mut s = Sys::new();
    let m = s.spawn(P, b"/bin/sh", &[]).unwrap();
    let a = s.spawn(P, b"/bin/sleep", &[]).unwrap();
    let z = s.spawn(m, b"/bin/true", &[]).unwrap();
    s.exit(z, 0);
    assert_eq!(s.wait(P, a, 0).unwrap(), Waited::Block, "waits for a only");
    s.exit(m, 0);
    assert_eq!(s.t.block(P), Block::Wait(a), "neither m nor z is a");
    assert_eq!(
        s.wait(P, WAIT_ANY, 0).unwrap(),
        Waited::Reaped { pid: z, status: 0 }
    );
    s.kill(P, a, SIGKILL).unwrap();
    assert_eq!(s.t.block(P), Block::None);
    s.reaped(P, a);
    s.reaped(P, m);
    s.clean();

    // Sleeping in wait(-1) while a child's zombie is adopted: woken.
    let m = s.spawn(P, b"/bin/sh", &[]).unwrap();
    let keep = s.spawn(P, b"/bin/sleep", &[]).unwrap();
    let z = s.spawn(m, b"/bin/true", &[]).unwrap();
    s.exit(z, 0);
    let (r, w) = s.pipe(m);
    let _ = (r, w);
    assert_eq!(s.wait(P, keep, 0).unwrap(), Waited::Block);
    assert_eq!(s.wait(P, WAIT_ANY, 0).unwrap(), Waited::Block);
    s.kill(P, m, SIGHUP).unwrap();
    assert_eq!(s.t.block(P), Block::None);
    assert_eq!(
        s.reaped(P, WAIT_ANY),
        (z, 0),
        "adopted last, so at the head"
    );
    assert_eq!(s.reaped(P, WAIT_ANY), (m, SIGHUP));
    s.kill(P, keep, SIGKILL).unwrap();
    s.reaped(P, keep);
    s.clean();
}

#[test]
fn grandchildren_outlive_and_are_reaped_by_pid_1() {
    let mut s = Sys::new();
    let (r, w) = s.pipe(P);
    let m = s.spawn(P, b"/bin/sh", &[FileAction::Close(r)]).unwrap();
    let g = s
        .spawn(
            m,
            b"/bin/yes",
            &[FileAction::Dup2 { from: w, to: 1 }, FileAction::Close(w)],
        )
        .unwrap();
    s.exit(m, 0);
    s.reaped(P, m);
    assert_eq!(s.t.ppid(g), Some(INIT));
    s.close(P, w).unwrap();
    assert_eq!(s.write(g, 1, b"x").unwrap(), Io::Done(1));
    s.close(P, r).unwrap();
    assert_eq!(s.write(g, 1, b"x").unwrap(), Io::Killed);
    assert_eq!(s.reaped(P, WAIT_ANY), (g, SIGPIPE));
    s.clean();
}

// ----- kill

#[test]
fn kill_results() {
    let mut s = Sys::new();
    let c = s.spawn(P, b"/bin/sleep", &[]).unwrap();
    assert_eq!(errno(s.kill(P, c, NSIG)), Errno::EINVAL);
    assert_eq!(errno(s.kill(P, c, -1)), Errno::EINVAL);
    assert_eq!(errno(s.kill(P, 999, SIGTERM)), Errno::ESRCH);
    assert_eq!(errno(s.kill(P, 999, 0)), Errno::ESRCH);
    assert_eq!(unsupported(s.kill(P, 0, SIGTERM)), "kill_group");
    assert_eq!(unsupported(s.kill(P, -1, SIGTERM)), "kill_group");
    assert_eq!(unsupported(s.kill(c, P, SIGTERM)), "signal_init");
    assert_eq!(unsupported(s.kill(P, c, SIGSTOP)), "signal_stop");
    s.kill(P, c, 0).unwrap();
    for ign in [SIGURG, SIGCHLD, SIGCONT, 23, 28, 29] {
        s.kill(P, c, ign).unwrap();
        assert_eq!(s.t.state(c), State::Live, "signal {ign} ignored by default");
    }
    s.kill(P, c, SIGTERM).unwrap();
    // A zombie: success without effect (POSIX; xnu kill finds it with pzfind).
    s.kill(P, c, SIGKILL).unwrap();
    s.kill(P, c, 0).unwrap();
    assert_eq!(
        s.t.state(c),
        State::Zombie(SIGTERM),
        "first signal's status kept"
    );
    assert_eq!(s.reaped(P, c), (c, SIGTERM));
    assert_eq!(errno(s.kill(P, c, 0)), Errno::ESRCH, "reaped");
    // A child can kill itself.
    let c = s.spawn(P, b"/bin/sleep", &[]).unwrap();
    s.kill(c, c, SIGABRT).unwrap();
    assert_eq!(s.reaped(P, c).1, SIGABRT);
    s.clean();
}

// ----- pids and capacity

#[test]
fn pids_wrap_and_skip_zombies() {
    let mut s = Sys::with_lastpid(PID_MAX - 2);
    let a = s.spawn(P, b"/bin/true", &[]).unwrap();
    assert_eq!(a, PID_MAX - 1);
    let z = s.spawn(P, b"/bin/true", &[]).unwrap();
    assert_eq!(z, PID_WRAP, "PID_MAX itself is never used");
    let l = s.spawn(P, b"/bin/sleep", &[]).unwrap();
    assert_eq!(l, PID_WRAP + 1);
    s.exit(z, 0);
    // Wrap again: 100 is a zombie and 101 is live, so both are skipped.
    s.t.set_lastpid(PID_MAX - 1);
    let n = s.spawn(P, b"/bin/true", &[]).unwrap();
    assert_eq!(n, PID_WRAP + 2);
    s.exit(a, 0);
    s.exit(n, 0);
    s.kill(P, l, SIGKILL).unwrap();
    for _ in 0..4 {
        s.reaped(P, WAIT_ANY);
    }
    s.clean();
}

#[test]
fn table_full_is_eagain_and_recovers() {
    let mut s = Sys::new();
    let mut kids = Vec::new();
    while let Ok(c) = s.spawn(P, b"/bin/sleep", &[]) {
        kids.push(c);
    }
    assert_eq!(kids.len(), MAX_PROCS - 1);
    assert_eq!(errno(s.spawn(P, b"/bin/sleep", &[])), Errno::EAGAIN);
    // Zombies still hold slots until reaped.
    s.exit(kids[0], 0);
    assert_eq!(errno(s.spawn(P, b"/bin/sleep", &[])), Errno::EAGAIN);
    s.reaped(P, kids[0]);
    let c = s.spawn(P, b"/bin/sleep", &[]).unwrap();
    kids[0] = c;
    for k in kids {
        s.kill(P, k, SIGKILL).unwrap();
    }
    while s.wait(P, WAIT_ANY, WNOHANG) != Err(Error::Errno(Errno::ECHILD)) {}
    s.clean();
    assert_eq!(
        unsupported(s.t.spawn(&mut s.vfs, &mut s.x, P, b"/bin/true", &[], &[], &[], 0x4000)),
        "spawn_attr"
    );
    assert_eq!(
        unsupported(s.t.exit(&mut s.vfs, &mut s.x, P, 0)),
        "init_exit"
    );
    s.clean();
}

#[test]
fn many_rounds_leave_nothing() {
    let mut s = Sys::new();
    for round in 0..200 {
        let (r, w) = s.pipe(P);
        let c = s
            .spawn(
                P,
                b"/bin/cat",
                &[
                    FileAction::Dup2 { from: w, to: 1 },
                    FileAction::Close(r),
                    FileAction::Close(w),
                ],
            )
            .unwrap();
        s.close(P, w).unwrap();
        if round % 3 == 0 {
            s.kill(P, c, SIGTERM).unwrap();
        } else {
            s.write(c, 1, b"ok").unwrap();
            s.exit(c, round % 256);
        }
        let mut buf = [0u8; 4];
        while s.read(P, r, &mut buf).unwrap() != Io::Done(0) {}
        s.close(P, r).unwrap();
        s.reaped(P, c);
        s.clean();
    }
}
