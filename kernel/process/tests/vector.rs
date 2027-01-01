//! Replays vectors/cases.tsv through the model: every case must produce its `darwin`
//! column. The test drives each child's actions itself (the fake loader runs no code).
mod common;

use common::*;
use tirol_process::sig::*;
use tirol_process::*;

const P: Pid = INIT;

fn name(e: Errno) -> &'static str {
    match e {
        Errno::ENOENT => "ENOENT",
        Errno::ENOEXEC => "ENOEXEC",
        Errno::EBADF => "EBADF",
        Errno::ECHILD => "ECHILD",
        Errno::ESRCH => "ESRCH",
        Errno::EINVAL => "EINVAL",
        e => panic!("no name for {e:?}"),
    }
}

fn res<T: core::fmt::Debug>(r: Result<T>) -> String {
    match r {
        Ok(_) => "ok".into(),
        Err(Error::Errno(e)) => name(e).into(),
        r => panic!("{r:?}"),
    }
}

fn hex(st: i32) -> String {
    format!("{st:#x}")
}

fn wnohang(s: &mut Sys, sel: Pid) -> String {
    match s.wait(P, sel, WNOHANG).unwrap() {
        Waited::Nothing => "0".into(),
        w => panic!("{w:?}"),
    }
}

fn wait_any_err(s: &mut Sys) -> String {
    match s.wait(P, WAIT_ANY, WNOHANG) {
        Err(Error::Errno(e)) => name(e).into(),
        _ => "children".into(),
    }
}

fn kill_res(s: &mut Sys, pid: Pid, sig: i32) -> String {
    match s.kill(P, pid, sig) {
        Ok(()) => "0".into(),
        Err(Error::Errno(e)) => name(e).into(),
        r => panic!("{r:?}"),
    }
}

/// `sh -c 'exec 9>&fd'`: the child succeeds when `fd` is open in it.
fn fd_open_in_child(s: &mut Sys, fd: i32, fa: &[FileAction<'_>]) -> &'static str {
    let c = s.spawn(P, b"/bin/sh", fa).unwrap();
    let open = s.t.fd(c, fd) != Fd::Free;
    s.exit(c, if open { 0 } else { 2 });
    let (_, st) = s.reaped(P, c);
    if st == 0 {
        "yes"
    } else {
        "no"
    }
}

fn run(case: &str) -> String {
    let mut s = Sys::new();
    let out = match case {
        "exit_status" | "exit_wrap" => {
            let c = s.spawn(P, b"/bin/sh", &[]).unwrap();
            s.exit(c, if case == "exit_status" { 3 } else { 263 });
            format!("status={}", hex(s.reaped(P, c).1))
        }
        "signaled" => {
            let c = s.spawn(P, b"/bin/sleep", &[]).unwrap();
            s.kill(P, c, SIGTERM).unwrap();
            format!("status={}", hex(s.reaped(P, c).1))
        }
        "spawn_enoent" | "spawn_enoexec" => {
            let path: &[u8] = if case == "spawn_enoent" {
                b"/nonexistent/f06"
            } else {
                BAD
            };
            let r = res(s.spawn(P, path, &[]));
            format!("spawn={r};wait={}", wait_any_err(&mut s))
        }
        "reap_twice" => {
            let c = s.spawn(P, b"/bin/sh", &[]).unwrap();
            s.exit(c, 0);
            let first = hex(s.reaped(P, c).1);
            let second = match s.wait(P, c, 0) {
                Err(Error::Errno(e)) => name(e).to_string(),
                _ => "reaped".into(),
            };
            format!("first={first};second={second}")
        }
        "wnohang_running" => {
            let c = s.spawn(P, b"/bin/sleep", &[]).unwrap();
            let w = wnohang(&mut s, c);
            s.kill(P, c, SIGKILL).unwrap();
            format!("wnohang={w};status={}", hex(s.reaped(P, c).1))
        }
        "kill_zombie" => {
            let c = s.spawn(P, b"/bin/sh", &[]).unwrap();
            s.exit(c, 0);
            s.kill(P, c, SIGTERM).unwrap();
            s.kill(P, c, 0).unwrap();
            format!("kill=0;status={}", hex(s.reaped(P, c).1))
        }
        "kill_reaped" => {
            let c = s.spawn(P, b"/bin/sh", &[]).unwrap();
            s.exit(c, 0);
            s.reaped(P, c);
            format!("kill={}", kill_res(&mut s, c, SIGTERM))
        }
        "kill_range" => {
            let c = s.spawn(P, b"/bin/sleep", &[]).unwrap();
            let r = kill_res(&mut s, c, 99);
            s.kill(P, c, SIGKILL).unwrap();
            format!("kill={r};status={}", hex(s.reaped(P, c).1))
        }
        "ignored_by_default" => {
            let c = s.spawn(P, b"/bin/sleep", &[]).unwrap();
            for sig in [SIGCHLD, SIGURG, 28, SIGCONT] {
                s.kill(P, c, sig).unwrap();
            }
            let w = wnohang(&mut s, c);
            s.kill(P, c, SIGKILL).unwrap();
            format!("wnohang={w};status={}", hex(s.reaped(P, c).1))
        }
        "pipe_eof" | "sigpipe" => {
            let (r, w) = s.pipe(P);
            let fa = [
                FileAction::Dup2 { from: w, to: 1 },
                FileAction::Close(r),
                FileAction::Close(w),
            ];
            let c = s.spawn(P, b"/bin/sh", &fa).unwrap();
            s.close(P, w).unwrap();
            let mut buf = [0u8; 100];
            if case == "pipe_eof" {
                assert_eq!(s.write(c, 1, b"hi").unwrap(), Io::Done(2));
                s.exit(c, 0);
                let mut data = Vec::new();
                loop {
                    match s.read(P, r, &mut buf).unwrap() {
                        Io::Done(0) => break,
                        Io::Done(n) => data.extend_from_slice(&buf[..n]),
                        io => panic!("{io:?}"),
                    }
                }
                let again = match s.read(P, r, &mut buf).unwrap() {
                    Io::Done(n) => n,
                    io => panic!("{io:?}"),
                };
                s.close(P, r).unwrap();
                format!(
                    "read={};eof={again};status={}",
                    String::from_utf8(data).unwrap(),
                    hex(s.reaped(P, c).1)
                )
            } else {
                // `while :; do echo y; done`
                assert_eq!(s.write(c, 1, b"y\n").unwrap(), Io::Done(2));
                assert!(matches!(s.read(P, r, &mut buf[..1]).unwrap(), Io::Done(1)));
                s.close(P, r).unwrap();
                while s.write(c, 1, b"y\n").unwrap() != Io::Killed {}
                format!("status={}", hex(s.reaped(P, c).1))
            }
        }
        "psfa_close_not_open" => {
            let r = s.spawn(P, b"/bin/sh", &[FileAction::Close(18)]);
            if let Ok(c) = r {
                s.exit(c, 0);
                s.reaped(P, c);
            }
            format!("spawn={}", res(r))
        }
        "cloexec_not_inherited" => {
            let (r, w) = s.pipe(P);
            s.t.set_cloexec(P, w, true).unwrap();
            let seen = fd_open_in_child(&mut s, w, &[]);
            s.t.set_cloexec(P, w, false).unwrap();
            let plain = fd_open_in_child(&mut s, w, &[]);
            s.close(P, r).unwrap();
            s.close(P, w).unwrap();
            format!("cloexec={seen};plain={plain}")
        }
        "dup2_same_fd" => {
            let (r, w) = s.pipe(P);
            s.t.set_cloexec(P, w, true).unwrap();
            let seen = fd_open_in_child(&mut s, w, &[FileAction::Dup2 { from: w, to: w }]);
            s.close(P, r).unwrap();
            s.close(P, w).unwrap();
            format!("child_sees_fd={seen}")
        }
        "argv_env" => {
            let argv: &[&[u8]] = &[b"/bin/sh", b"-c", b"test ...", b"sh", b"b"];
            let c = s
                .spawn_args(P, b"/bin/sh", (argv, &[b"F06=1"]), &[])
                .unwrap();
            let a = s.t.args(c).unwrap();
            let ok = a.arg(4) == Some(&b"b"[..])
                && a.getenv(b"F06") == Some(&b"1"[..])
                && a.getenv(b"OTHER").is_none();
            s.exit(c, if ok { 0 } else { 1 });
            format!("status={}", hex(s.reaped(P, c).1))
        }
        "wait_order" => {
            let a = s.spawn(P, b"/bin/sh", &[]).unwrap();
            let b = s.spawn(P, b"/bin/sh", &[]).unwrap();
            s.exit(a, 1);
            s.exit(b, 2);
            let first = s.reaped(P, WAIT_ANY).0;
            let second = s.reaped(P, WAIT_ANY).0;
            let n = |p| if p == a { "older" } else { "newer" };
            format!("order={},{}", n(first), n(second))
        }
        "parent_killed_while_waiting" => {
            let m = s.spawn(P, b"/bin/sh", &[]).unwrap();
            let a = s.spawn(m, b"/bin/sleep", &[]).unwrap();
            assert_eq!(s.wait(m, a, 0).unwrap(), Waited::Block);
            s.kill(P, m, SIGTERM).unwrap();
            let ms = hex(s.reaped(P, m).1);
            s.kill(P, a, 0).unwrap();
            s.kill(P, a, SIGKILL).unwrap();
            format!("m={ms};orphan_reaped_by_reaper={}", hex(s.reaped(P, a).1))
        }
        _ => panic!("unknown case {case}"),
    };
    s.clean();
    out
}

#[test]
fn cases_match_the_darwin_column() {
    let text = include_str!("../vectors/cases.tsv");
    let mut n = 0;
    let mut diverge = 0;
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 4, "{line}");
        let (case, darwin, linux) = (cols[0], cols[1], cols[2]);
        assert_eq!(run(case), darwin, "case {case}");
        n += 1;
        diverge += usize::from(darwin != linux);
    }
    assert_eq!(n, 19, "every case replayed");
    assert_eq!(
        diverge, 3,
        "pinned divergences: psfa_close_not_open, dup2_same_fd, wait_order"
    );
}
