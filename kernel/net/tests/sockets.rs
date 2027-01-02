//! The ticket's evidence, as a program would see it through the system calls.
mod common;
use common::*;
use tirol_net::abi::errno::*;
use tirol_net::abi::nr::*;
use tirol_net::abi::*;
use tirol_net::sys::Ret;

#[test]
fn unix_stream_bind_listen_accept_exchange() {
    let mut w = World::loopback();
    let srv = w.socket(0, AF_UNIX, SOCK_STREAM);
    assert_eq!(w.bind(0, srv, &sun("/tmp/k06.sock")), Ret::Ok(0));
    w.listen(0, srv);
    let c = w.spawn(101);
    let cl = w.socket(c, AF_UNIX, SOCK_STREAM);
    assert_eq!(w.connect(c, cl, &sun("/tmp/k06.sock")), Ret::Ok(0));
    let (a, _) = w.accept(0, srv);
    assert_eq!(w.write(c, cl, b"ping"), Ret::Ok(4));
    assert_eq!(w.read(0, a, 64).unwrap(), b"ping");
    assert_eq!(w.write(0, a, b"pong"), Ret::Ok(4));
    assert_eq!(w.read(c, cl, 64).unwrap(), b"pong");
    assert_eq!(&w.name(c, GETPEERNAME, cl)[2..15], b"/tmp/k06.sock");
    // Stale name: a second bind fails until unlinked.
    w.close(0, srv);
    let s2 = w.socket(0, AF_UNIX, SOCK_STREAM);
    assert_eq!(w.bind(0, s2, &sun("/tmp/k06.sock")), Ret::Err(EADDRINUSE));
    w.close(c, cl);
    assert_eq!(w.read(0, a, 64).unwrap(), b"", "EOF after peer close");
}

#[test]
fn tcp_v4_and_v6_loopback() {
    for v6 in [false, true] {
        let mut w = World::loopback();
        let (d, sa) = if v6 {
            (AF_INET6, sin6(IN6_LOOPBACK_B, 0))
        } else {
            (AF_INET, sin([127, 0, 0, 1], 0))
        };
        let srv = w.socket(0, d, SOCK_STREAM);
        assert_eq!(w.bind(0, srv, &sa), Ret::Ok(0));
        w.listen(0, srv);
        let port = port_of(&w.name(0, GETSOCKNAME, srv));
        assert!(port >= 49152, "ephemeral port {port}");
        let mut to = sa.clone();
        to[2..4].copy_from_slice(&port.to_be_bytes());
        let cl = w.socket(0, d, SOCK_STREAM);
        assert_eq!(w.connect(0, cl, &to), Ret::Ok(0));
        let (a, peer) = w.accept(0, srv);
        assert_eq!(peer[1] as i32, d);
        let data: Vec<u8> = (0..10000u32).map(|i| i as u8).collect();
        assert_eq!(w.write(0, cl, &data), Ret::Ok(10000));
        assert_eq!(w.getopt(0, a, SOL_SOCKET, SO_NREAD), 10000);
        let mut got = Vec::new();
        while got.len() < data.len() {
            got.extend(w.read(0, a, 4096).unwrap());
        }
        assert_eq!(got, data);
        assert_eq!(w.getopt(0, a, SOL_SOCKET, SO_NREAD), 0);
    }
}

const IN6_LOOPBACK_B: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];

#[test]
fn udp_loopback_datagrams_keep_boundaries() {
    let mut w = World::loopback();
    let a = w.socket(0, AF_INET, SOCK_DGRAM);
    let b = w.socket(0, AF_INET, SOCK_DGRAM);
    assert_eq!(w.bind(0, a, &sin([127, 0, 0, 1], 0)), Ret::Ok(0));
    let pa = port_of(&w.name(0, GETSOCKNAME, a));
    assert_eq!(w.sendto(0, b, b"one", &sin([127, 0, 0, 1], pa)), Ret::Ok(3));
    assert_eq!(
        w.sendto(0, b, b"three", &sin([127, 0, 0, 1], pa)),
        Ret::Ok(5)
    );
    assert_eq!(
        w.getopt(0, a, SOL_SOCKET, SO_NREAD),
        3,
        "SO_NREAD: first datagram"
    );
    let (d, from) = w.recvfrom(0, a, 2, 0).unwrap();
    assert_eq!(d, b"on", "truncated");
    assert_eq!(&from[4..8], &[127, 0, 0, 1]);
    let pb = port_of(&w.name(0, GETSOCKNAME, b));
    assert_eq!(port_of(&from), pb);
    assert_eq!(w.recvfrom(0, a, 64, 0).unwrap().0, b"three");
}

#[test]
fn fd_passing_sockets_and_files() {
    let mut w = World::loopback();
    let (s0, s1) = w.socketpair(0, SOCK_DGRAM);
    let c = w.spawn(101);
    // Hand s1 to the child the way fork would: through another socketpair.
    let (t0, t1) = w.socketpair(0, SOCK_STREAM);
    let f = w.open(
        0,
        "/etc/shared",
        tirol_vfs::consts::O_RDWR | tirol_vfs::consts::O_CREAT,
    );
    assert_eq!(w.write(0, f, b"abc"), Ret::Ok(3));
    let (inner0, inner1) = w.socketpair(0, SOCK_STREAM);
    assert_eq!(w.sendmsg(0, s0, b"fds", &[f, inner1]), Ret::Ok(3));
    let _ = (t0, t1, c);
    let (d, fds, flags) = w.recvmsg(0, s1, 64, 2).unwrap();
    assert_eq!(d, b"fds");
    assert_eq!(flags, 0);
    assert_eq!(fds.len(), 2);
    assert!(
        fds.iter().all(|x| ![f, inner1].contains(x)),
        "new descriptors"
    );
    // The file shares its offset with the original.
    assert_eq!(w.write(0, fds[0], b"def"), Ret::Ok(3));
    w.close(0, f);
    // The passed socket is the same socket.
    assert_eq!(w.write(0, inner0, b"hi"), Ret::Ok(2));
    assert_eq!(w.read(0, fds[1], 8).unwrap(), b"hi");
    w.close(0, inner1);
    w.close(0, fds[1]);
    assert_eq!(w.read(0, inner0, 8).unwrap(), b"", "last reference closed");
    let g = w.open(0, "/etc/shared", tirol_vfs::consts::O_RDONLY);
    assert_eq!(w.read(0, g, 16).unwrap(), b"abcdef");
}

#[test]
fn rights_truncated_when_no_room() {
    let mut w = World::loopback();
    let (s0, s1) = w.socketpair(0, SOCK_STREAM);
    let (x, y) = w.socketpair(0, SOCK_STREAM);
    let before = w.bsd.net.live();
    assert_eq!(w.sendmsg(0, s0, b"z", &[x, y]), Ret::Ok(1));
    let (_, fds, flags) = w.recvmsg(0, s1, 8, 0).unwrap();
    assert!(fds.is_empty());
    assert_eq!(flags & MSG_CTRUNC, MSG_CTRUNC);
    w.close(0, x);
    w.close(0, y);
    assert_eq!(w.bsd.net.live(), before - 2, "truncated rights are closed");
}

/// The negative control: SIGPIPE without SO_NOSIGPIPE, EPIPE with it.
#[test]
fn sigpipe_vs_so_nosigpipe() {
    for (nosig, flag) in [(false, 0), (true, 0), (false, MSG_NOSIGNAL)] {
        let mut w = World::loopback();
        let (a, b) = w.socketpair(0, SOCK_STREAM);
        if nosig {
            w.setopt(0, a, SOL_SOCKET, SO_NOSIGPIPE, 1);
            assert_eq!(w.getopt(0, a, SOL_SOCKET, SO_NOSIGPIPE), 1);
        }
        w.close(0, b);
        let r = w.send(0, a, b"x", flag);
        if nosig || flag != 0 {
            assert_eq!(r, Ret::Err(EPIPE), "nosig={nosig} flag={flag}");
        } else {
            assert_eq!(
                r,
                Ret::Signal {
                    errno: EPIPE,
                    signal: SIGPIPE
                }
            );
        }
    }
}

#[test]
fn sigpipe_on_tcp_after_peer_close() {
    for nosig in [false, true] {
        let mut w = World::loopback();
        let srv = w.socket(0, AF_INET, SOCK_STREAM);
        w.bind(0, srv, &sin([127, 0, 0, 1], 0));
        w.listen(0, srv);
        let port = port_of(&w.name(0, GETSOCKNAME, srv));
        let cl = w.socket(0, AF_INET, SOCK_STREAM);
        if nosig {
            w.setopt(0, cl, SOL_SOCKET, SO_NOSIGPIPE, 1);
        }
        assert_eq!(w.connect(0, cl, &sin([127, 0, 0, 1], port)), Ret::Ok(0));
        let (a, _) = w.accept(0, srv);
        w.close(0, a);
        // First write after a clean close succeeds (the peer answers RST); the next fails.
        assert_eq!(w.write(0, cl, b"x"), Ret::Ok(1));
        let r = w.write(0, cl, b"y");
        if nosig {
            assert!(matches!(r, Ret::Err(EPIPE) | Ret::Err(ECONNRESET)), "{r:?}");
        } else {
            assert!(
                matches!(
                    r,
                    Ret::Signal {
                        signal: SIGPIPE,
                        ..
                    }
                ),
                "{r:?}"
            );
        }
    }
}

#[test]
fn fionread_and_nonblocking() {
    let mut w = World::loopback();
    let (a, b) = w.socketpair(0, SOCK_STREAM);
    let n = w.mem.alloc(4);
    let on = w.mem.put(&1i32.to_le_bytes());
    w.ok(0, IOCTL, &[b as u64, FIONBIO, on]);
    assert_eq!(w.read(0, b, 8), Err(Ret::Err(EAGAIN)));
    w.write(0, a, b"12345");
    w.ok(0, IOCTL, &[b as u64, FIONREAD, n]);
    assert_eq!(w.mem.i32(n), 5);
    // Blocking read with no data blocks; with a receive timeout it ends in EAGAIN.
    assert_eq!(
        w.call1(0, READ, &[a as u64, n, 4], false),
        Ret::Block { timeout_us: 0 }
    );
    let tv = w
        .mem
        .put(&[1u64.to_le_bytes(), 0u64.to_le_bytes()].concat());
    w.ok(
        0,
        SETSOCKOPT,
        &[a as u64, SOL_SOCKET as u64, SO_RCVTIMEO as u64, tv, 16],
    );
    assert_eq!(w.read(0, a, 4), Err(Ret::Err(EAGAIN)));
    assert!(w.blocks > 0);
    let fl = w.ok(0, FCNTL, &[b as u64, F_GETFL]);
    assert_eq!(fl & O_NONBLOCK, O_NONBLOCK);
}

#[test]
fn accept_blocks_until_connect() {
    let mut w = World::loopback();
    let srv = w.socket(0, AF_UNIX, SOCK_STREAM);
    w.bind(0, srv, &sun("/tmp/acc"));
    w.listen(0, srv);
    assert_eq!(
        w.call1(0, ACCEPT, &[srv as u64, 0, 0], false),
        Ret::Block { timeout_us: 0 }
    );
    let cl = w.socket(0, AF_UNIX, SOCK_STREAM);
    w.connect(0, cl, &sun("/tmp/acc"));
    assert!(matches!(
        w.call1(0, ACCEPT, &[srv as u64, 0, 0], false),
        Ret::Ok(_)
    ));
    let nobody = w.socket(0, AF_UNIX, SOCK_STREAM);
    assert_eq!(w.connect(0, nobody, &sun("/tmp/none")), Ret::Err(ENOENT));
}

#[test]
fn unsupported_entry_points_trap() {
    let mut w = World::loopback();
    assert!(matches!(w.call(0, CONNECTX, &[]), Ret::Unsupported(_)));
    assert!(matches!(w.call(0, PEELOFF, &[]), Ret::Unsupported(_)));
    assert!(matches!(w.call(0, 9999, &[]), Ret::Unsupported(_)));
    let s = w.socket(0, AF_INET, SOCK_STREAM);
    assert!(matches!(
        w.send(0, s, b"x", MSG_OOB),
        Ret::Err(_) | Ret::Unsupported(_)
    ));
    // Unknown option level/name is an errno, not a trap.
    let v = w.mem.put(&1i32.to_le_bytes());
    assert_eq!(
        w.call(0, SETSOCKOPT, &[s as u64, SOL_SOCKET as u64, 0x7777, v, 4]),
        Ret::Err(ENOPROTOOPT)
    );
    assert_eq!(
        w.call(0, SOCKET, &[99, SOCK_STREAM as u64, 0]),
        Ret::Err(EAFNOSUPPORT)
    );
    // Bad descriptors.
    assert_eq!(w.call(0, CLOSE, &[31]), Ret::Err(EBADF));
    assert_eq!(w.call(0, LISTEN, &[1, 1]), Ret::Err(ENOTSOCK));
}

#[test]
fn exit_releases_everything() {
    let mut w = World::loopback();
    let p = w.spawn(7);
    let (a, _b) = w.socketpair(p, SOCK_STREAM);
    let (c, _d) = w.socketpair(p, SOCK_DGRAM);
    assert_eq!(w.sendmsg(p, a, b"x", &[c]), Ret::Ok(1));
    assert!(w.bsd.net.live() >= 4);
    w.close_proc(p);
    assert_eq!(w.bsd.net.live(), 0);
}

#[test]
fn stdout_is_the_console() {
    let mut w = World::loopback();
    assert_eq!(w.write(0, 1, b"hello\n"), Ret::Ok(6));
    assert_eq!(w.out.0, b"hello\n");
    assert_eq!(
        w.call(
            0,
            GETSOCKOPT,
            &[1, SOL_SOCKET as u64, SO_NREAD as u64, 0, 0]
        ),
        Ret::Err(ENOTSOCK)
    );
}

fn failed_receive(stage: &str) {
    let mut w = World::loopback();
    let (a, b) = w.socketpair(0, SOCK_STREAM);
    let counts = |w: &World| {
        (
            w.procs[0].fdt.free(),
            w.kproc.live_fds(),
            w.vfs.live_open_files(),
            w.bsd.net.live(),
        )
    };
    let before = counts(&w);
    let f = w.open(
        0,
        "/etc/rights",
        tirol_vfs::consts::O_CREAT | tirol_vfs::consts::O_RDWR,
    );
    let (x, y) = w.socketpair(0, SOCK_STREAM);
    assert_eq!(w.sendmsg(0, a, b"xy", &[f, x, y]), Ret::Ok(2));
    for fd in [f, x, y] {
        w.close(0, fd);
    }
    let data = w.mem.alloc(2);
    let iov = w
        .mem
        .put(&[data, 1, data + 1, 1].map(u64::to_le_bytes).concat());
    let len = cmsg_space(12);
    let ctl = w.mem.alloc(len);
    let msg = w.mem.put(&msghdr(0, 0, iov, 2, ctl, len));
    w.mem.deny_write = Some(match stage {
        "scatter" => data + 1,
        "namelen" => msg + 8,
        "control" => ctl,
        "controllen" => msg + 40,
        "flags" => msg + 44,
        _ => unreachable!(),
    });
    assert_eq!(w.call(0, RECVMSG, &[b as u64, msg, 0]), Ret::Err(EFAULT));
    assert_eq!(counts(&w), before, "leaked received rights at {stage}");
}

#[test]
fn failed_receive_scatter() {
    failed_receive("scatter");
}

#[test]
fn failed_receive_metadata() {
    for stage in ["namelen", "control", "controllen", "flags"] {
        failed_receive(stage);
    }
}
