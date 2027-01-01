#![cfg_attr(feature = "tcp", allow(dead_code))]
//! EL0 programs. They reach the kernel only through `svc #0x80` with Darwin numbers and
//! never touch kernel state; output goes through `write(1, ...)`. A failed check prints a
//! `K06U FAIL` line and exits with the source line as status, which the kernel reports.
//!
//! Server and client of a case are separate processes (separate descriptor tables). The
//! server is started first and runs until it blocks, so its names and ports exist before
//! the client runs.

use core::arch::asm;
use core::fmt::{self, Write};

use tirol_net::abi::errno::*;
use tirol_net::abi::*;

use crate::{Case, End, Prog};

// ---- calls -----------------------------------------------------------------------------

#[inline(never)]
fn sys(n: u64, a: [u64; 6]) -> Result<u64, i32> {
    let (r0, c): (u64, u64);
    // SAFETY: a system call; the kernel changes x0, x1 and NZCV only, and reads or writes
    // only the buffers passed in (so the asm is not `nomem`).
    unsafe {
        asm!("svc #0x80", "cset {c}, cs",
             c = lateout(reg) c,
             inlateout("x0") a[0] => r0, inlateout("x1") a[1] => _,
             in("x2") a[2], in("x3") a[3], in("x4") a[4], in("x5") a[5],
             in("x16") n, options(nostack));
    }
    if c != 0 {
        Err(r0 as i32)
    } else {
        Ok(r0)
    }
}

fn s(n: u64, args: &[u64]) -> Result<u64, i32> {
    let mut a = [0u64; 6];
    a[..args.len()].copy_from_slice(args);
    sys(n, a)
}

fn exit(code: i32) -> ! {
    let _ = s(1, &[code as u64]);
    loop {
        core::hint::spin_loop();
    }
}

struct Out;
impl Write for Out {
    fn write_str(&mut self, t: &str) -> fmt::Result {
        let _ = s(nr::WRITE, &[1, t.as_ptr() as u64, t.len() as u64]);
        Ok(())
    }
}
macro_rules! say {
    ($($t:tt)*) => {{ let _ = writeln!(Out, $($t)*); }};
}

/// A failed check: say where and exit with the line number.
macro_rules! check {
    ($c:expr, $($t:tt)*) => {
        if !$c {
            let _ = write!(Out, "K06U FAIL line {}: ", line!());
            say!($($t)*);
            exit(line!() as i32);
        }
    };
}

/// Unwrap a call or fail with its errno.
macro_rules! ok {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(e) => {
                say!(
                    "K06U FAIL line {}: {} -> errno {}",
                    line!(),
                    stringify!($e),
                    e
                );
                exit(line!() as i32);
            }
        }
    };
}

fn socket(d: i32, t: i32) -> Result<i32, i32> {
    s(nr::SOCKET, &[d as u64, t as u64, 0]).map(|v| v as i32)
}
fn bind(fd: i32, sa: &[u8]) -> Result<u64, i32> {
    s(nr::BIND, &[fd as u64, sa.as_ptr() as u64, sa.len() as u64])
}
fn connect(fd: i32, sa: &[u8]) -> Result<u64, i32> {
    s(
        nr::CONNECT,
        &[fd as u64, sa.as_ptr() as u64, sa.len() as u64],
    )
}
/// A fresh socket of `d`/`t` connected to `sa`, retried while the server is not yet
/// listening (`ECONNREFUSED`, or `ENOENT` for a Unix name not yet bound): the two processes
/// of a case start together, as a shell starting both would.
fn dial(d: i32, t: i32, sa: &[u8]) -> Result<i32, i32> {
    let mut tries = 0;
    loop {
        let c = socket(d, t)?;
        match connect(c, sa) {
            Ok(_) => return Ok(c),
            Err(ECONNREFUSED | ENOENT) if tries < 1000 => {
                let _ = close(c);
                tries += 1;
            }
            Err(e) => return Err(e),
        }
    }
}
fn listen(fd: i32) -> Result<u64, i32> {
    s(nr::LISTEN, &[fd as u64, 4])
}
fn accept(fd: i32) -> Result<i32, i32> {
    s(nr::ACCEPT, &[fd as u64, 0, 0]).map(|v| v as i32)
}
fn write(fd: i32, d: &[u8]) -> Result<usize, i32> {
    s(nr::WRITE, &[fd as u64, d.as_ptr() as u64, d.len() as u64]).map(|v| v as usize)
}
fn read(fd: i32, b: &mut [u8]) -> Result<usize, i32> {
    s(
        nr::READ,
        &[fd as u64, b.as_mut_ptr() as u64, b.len() as u64],
    )
    .map(|v| v as usize)
}
fn close(fd: i32) -> Result<u64, i32> {
    s(nr::CLOSE, &[fd as u64])
}
fn open(path: &[u8]) -> Result<i32, i32> {
    s(5, &[path.as_ptr() as u64, 0, 0]).map(|v| v as i32)
}
fn sendto(fd: i32, d: &[u8], flags: i32, sa: &[u8]) -> Result<usize, i32> {
    let (p, l) = if sa.is_empty() {
        (0, 0)
    } else {
        (sa.as_ptr() as u64, sa.len() as u64)
    };
    s(
        nr::SENDTO,
        &[
            fd as u64,
            d.as_ptr() as u64,
            d.len() as u64,
            flags as u64,
            p,
            l,
        ],
    )
    .map(|v| v as usize)
}
/// recvfrom: (length, source address).
fn recvfrom(fd: i32, b: &mut [u8], from: &mut [u8; 128]) -> Result<(usize, usize), i32> {
    recvfrom_flags(fd, b, 0, from)
}
fn recvfrom_flags(
    fd: i32,
    b: &mut [u8],
    flags: i32,
    from: &mut [u8; 128],
) -> Result<(usize, usize), i32> {
    let mut len = 128u32;
    let n = s(
        nr::RECVFROM,
        &[
            fd as u64,
            b.as_mut_ptr() as u64,
            b.len() as u64,
            flags as u64,
            from.as_mut_ptr() as u64,
            &mut len as *mut u32 as u64,
        ],
    )?;
    Ok((n as usize, len as usize))
}
fn setopt(fd: i32, name: i32, v: i32) -> Result<u64, i32> {
    s(
        nr::SETSOCKOPT,
        &[
            fd as u64,
            SOL_SOCKET as u64,
            name as u64,
            &v as *const i32 as u64,
            4,
        ],
    )
}
fn getopt(fd: i32, name: i32) -> Result<i32, i32> {
    let mut v = 0i32;
    let mut len = 4u32;
    s(
        nr::GETSOCKOPT,
        &[
            fd as u64,
            SOL_SOCKET as u64,
            name as u64,
            &mut v as *mut i32 as u64,
            &mut len as *mut u32 as u64,
        ],
    )?;
    Ok(v)
}
fn socketpair(t: i32) -> Result<(i32, i32), i32> {
    let mut sv = [0i32; 2];
    s(
        nr::SOCKETPAIR,
        &[AF_UNIX as u64, t as u64, 0, sv.as_mut_ptr() as u64],
    )?;
    Ok((sv[0], sv[1]))
}
fn getsockname(fd: i32, sa: &mut [u8; 128]) -> Result<usize, i32> {
    let mut len = 128u32;
    s(
        nr::GETSOCKNAME,
        &[
            fd as u64,
            sa.as_mut_ptr() as u64,
            &mut len as *mut u32 as u64,
        ],
    )?;
    Ok(len as usize)
}

#[repr(C)]
struct IoVec {
    base: u64,
    len: u64,
}

#[repr(C)]
struct MsgHdr {
    name: u64,
    namelen: u32,
    _p0: u32,
    iov: u64,
    iovlen: i32,
    _p1: u32,
    control: u64,
    controllen: u32,
    flags: i32,
}

#[repr(C, align(4))]
struct Cmsg<const N: usize> {
    len: u32,
    level: i32,
    ty: i32,
    fds: [i32; N],
}

fn send_fds<const N: usize>(fd: i32, d: &[u8], fds: [i32; N]) -> Result<usize, i32> {
    let iov = IoVec {
        base: d.as_ptr() as u64,
        len: d.len() as u64,
    };
    let c = Cmsg::<N> {
        len: cmsg_len(4 * N) as u32,
        level: SOL_SOCKET,
        ty: SCM_RIGHTS,
        fds,
    };
    let m = MsgHdr {
        name: 0,
        namelen: 0,
        _p0: 0,
        iov: &iov as *const IoVec as u64,
        iovlen: 1,
        _p1: 0,
        control: &c as *const Cmsg<N> as u64,
        controllen: cmsg_space(4 * N) as u32,
        flags: 0,
    };
    s(nr::SENDMSG, &[fd as u64, &m as *const MsgHdr as u64, 0]).map(|v| v as usize)
}

/// recvmsg with room for N descriptors: (length, descriptors received, msg_flags).
fn recv_fds<const N: usize>(fd: i32, b: &mut [u8]) -> Result<(usize, [i32; N], usize, i32), i32> {
    let iov = IoVec {
        base: b.as_mut_ptr() as u64,
        len: b.len() as u64,
    };
    let mut c = Cmsg::<N> {
        len: 0,
        level: 0,
        ty: 0,
        fds: [-1; N],
    };
    let mut m = MsgHdr {
        name: 0,
        namelen: 0,
        _p0: 0,
        iov: &iov as *const IoVec as u64,
        iovlen: 1,
        _p1: 0,
        control: &mut c as *mut Cmsg<N> as u64,
        controllen: cmsg_space(4 * N) as u32,
        flags: 0,
    };
    let n = s(nr::RECVMSG, &[fd as u64, &mut m as *mut MsgHdr as u64, 0])? as usize;
    // The kernel wrote `c` and `m` through the pointers handed to the (non-`nomem`) svc.
    let (len, level, ty) = (c.len as usize, c.level, c.ty);
    let got = if m.controllen == 0 || level != SOL_SOCKET || ty != SCM_RIGHTS {
        0
    } else {
        (len - CMSGHDR_LEN) / 4
    };
    Ok((n, c.fds, got, m.flags))
}

fn sin(ip: [u8; 4], port: u16) -> [u8; 16] {
    let mut a = [0u8; 16];
    a[0] = 16;
    a[1] = AF_INET as u8;
    a[2..4].copy_from_slice(&port.to_be_bytes());
    a[4..8].copy_from_slice(&ip);
    a
}
fn sin6_loopback(port: u16) -> [u8; 28] {
    let mut a = [0u8; 28];
    a[0] = 28;
    a[1] = AF_INET6 as u8;
    a[2..4].copy_from_slice(&port.to_be_bytes());
    a[23] = 1;
    a
}
fn sun(path: &[u8], out: &mut [u8; 106]) -> usize {
    out[0] = (2 + path.len() + 1) as u8;
    out[1] = AF_UNIX as u8;
    out[2..2 + path.len()].copy_from_slice(path);
    out[2 + path.len()] = 0;
    out[0] as usize
}

/// Read exactly `b.len()` bytes from a stream.
fn read_full(fd: i32, b: &mut [u8]) -> Result<(), i32> {
    let mut n = 0;
    while n < b.len() {
        let k = read(fd, &mut b[n..])?;
        if k == 0 {
            return Err(0);
        }
        n += k;
    }
    Ok(())
}

// ---- cases -----------------------------------------------------------------------------

const UNIX_A: &[u8] = b"/var/run/k06-stream";
const UNIX_B: &[u8] = b"/var/run/k06-fdpass";

extern "C" fn unix_server(_: u64) -> ! {
    let mut sa = [0u8; 106];
    let n = sun(UNIX_A, &mut sa);
    let l = ok!(socket(AF_UNIX, SOCK_STREAM));
    ok!(bind(l, &sa[..n]));
    ok!(listen(l));
    let c = ok!(accept(l));
    let mut b = [0u8; 16];
    ok!(read_full(c, &mut b[..4]));
    check!(&b[..4] == b"ping", "got {:?}", &b[..4]);
    ok!(write(c, b"pong"));
    check!(ok!(read(c, &mut b)) == 0, "EOF after the client closed");
    exit(0)
}

extern "C" fn unix_client(_: u64) -> ! {
    let mut sa = [0u8; 106];
    let n = sun(UNIX_A, &mut sa);
    let c = ok!(dial(AF_UNIX, SOCK_STREAM, &sa[..n]));
    ok!(write(c, b"ping"));
    let mut b = [0u8; 4];
    ok!(read_full(c, &mut b));
    check!(&b == b"pong", "got {:?}", b);
    say!("K06U unix stream ping/pong ok");
    exit(0)
}

/// Passes an F01 file and one end of a socketpair to the client.
extern "C" fn fdpass_server(_: u64) -> ! {
    let mut sa = [0u8; 106];
    let n = sun(UNIX_B, &mut sa);
    let l = ok!(socket(AF_UNIX, SOCK_STREAM));
    ok!(bind(l, &sa[..n]));
    ok!(listen(l));
    let c = ok!(accept(l));
    let hosts = ok!(open(b"/etc/hosts\0"));
    let (x, y) = ok!(socketpair(SOCK_STREAM));
    check!(ok!(send_fds(c, b"fds", [hosts, y])) == 3, "sendmsg length");
    ok!(close(hosts));
    ok!(close(y));
    let mut b = [0u8; 17];
    ok!(read_full(x, &mut b));
    check!(&b == b"via passed socket", "got {:?}", b);
    exit(0)
}

extern "C" fn fdpass_client(_: u64) -> ! {
    let mut sa = [0u8; 106];
    let n = sun(UNIX_B, &mut sa);
    let c = ok!(dial(AF_UNIX, SOCK_STREAM, &sa[..n]));
    let mut b = [0u8; 8];
    let (k, fds, got, flags) = ok!(recv_fds::<2>(c, &mut b));
    check!(k == 3 && &b[..3] == b"fds", "data");
    check!(
        got == 2 && flags & MSG_CTRUNC == 0,
        "got {} fds, flags {:#x}",
        got,
        flags
    );
    let mut text = [0u8; 256];
    let t = ok!(read(fds[0], &mut text));
    check!(
        text[..t].windows(9).any(|w| w == b"localhost"),
        "passed /etc/hosts reads"
    );
    ok!(write(fds[1], b"via passed socket"));
    say!("K06U fd passing: file and socket ok");
    exit(0)
}

const BULK: usize = 40_000;

fn pattern(i: usize) -> u8 {
    (i * 7 + i / 251) as u8
}

/// TCP server on 127.0.0.1:7000 (arg 4) or [::1]:7001 (arg 6): read BULK bytes, check the
/// pattern, answer with their sum.
extern "C" fn tcp_server(v: u64) -> ! {
    let l = if v == 6 {
        let l = ok!(socket(AF_INET6, SOCK_STREAM));
        ok!(bind(l, &sin6_loopback(7001)));
        l
    } else {
        let l = ok!(socket(AF_INET, SOCK_STREAM));
        ok!(bind(l, &sin([127, 0, 0, 1], 7000)));
        l
    };
    ok!(listen(l));
    let c = ok!(accept(l));
    let mut b = [0u8; 4096];
    let (mut n, mut sum) = (0usize, 0u32);
    while n < BULK {
        let k = ok!(read(c, &mut b));
        check!(k > 0, "early EOF at {}", n);
        for (j, &x) in b[..k].iter().enumerate() {
            check!(x == pattern(n + j), "byte {} differs", n + j);
            sum = sum.wrapping_add(u32::from(x));
        }
        n += k;
    }
    ok!(write(c, &sum.to_le_bytes()));
    exit(0)
}

extern "C" fn tcp_client(v: u64) -> ! {
    let c = if v == 6 {
        ok!(dial(AF_INET6, SOCK_STREAM, &sin6_loopback(7001)))
    } else {
        ok!(dial(AF_INET, SOCK_STREAM, &sin([127, 0, 0, 1], 7000)))
    };
    let mut b = [0u8; 4096];
    let (mut n, mut sum) = (0usize, 0u32);
    while n < BULK {
        let k = b.len().min(BULK - n);
        for (j, x) in b[..k].iter_mut().enumerate() {
            *x = pattern(n + j);
            sum = sum.wrapping_add(u32::from(*x));
        }
        check!(ok!(write(c, &b[..k])) == k, "short write");
        n += k;
    }
    let mut r = [0u8; 4];
    ok!(read_full(c, &mut r));
    check!(u32::from_le_bytes(r) == sum, "sum");
    say!("K06U tcp v{} loopback {} bytes ok", v, BULK);
    exit(0)
}

extern "C" fn udp_server(_: u64) -> ! {
    let u = ok!(socket(AF_INET, SOCK_DGRAM));
    ok!(bind(u, &sin([127, 0, 0, 1], 7002)));
    let mut b = [0u8; 64];
    let mut from = [0u8; 128];
    let (k, fl) = ok!(recvfrom(u, &mut b, &mut from));
    check!(fl == 16 && from[1] as i32 == AF_INET, "source address");
    b[..k].make_ascii_uppercase();
    check!(ok!(sendto(u, &b[..k], 0, &from[..fl])) == k, "reply");
    exit(0)
}

extern "C" fn udp_client(_: u64) -> ! {
    let u = ok!(socket(AF_INET, SOCK_DGRAM));
    let mut b = [0u8; 64];
    let mut from = [0u8; 128];
    // Resend until the server, started alongside, has bound and answered.
    let mut tries = 0;
    let k = loop {
        if tries % 20 == 0 {
            match sendto(u, b"datagram", 0, &sin([127, 0, 0, 1], 7002)) {
                Ok(_) | Err(ECONNREFUSED) => {}
                Err(e) => check!(false, "sendto -> errno {}", e),
            }
        }
        match recvfrom_flags(u, &mut b, MSG_DONTWAIT, &mut from) {
            Ok((k, _)) => break k,
            Err(EAGAIN | ECONNREFUSED) if tries < 2000 => tries += 1,
            Err(e) => check!(false, "recvfrom -> errno {}", e),
        }
    };
    check!(
        ok!(getopt(u, SO_NREAD)) == 0,
        "SO_NREAD after the only reply"
    );
    check!(&b[..k] == b"DATAGRAM", "reply");
    check!(from[2..4] == 7002u16.to_be_bytes(), "reply port");
    say!("K06U udp loopback ok");
    exit(0)
}

/// The guest-local DNS path: nameserver from /etc/resolv.conf, a query over UDP on en0,
/// the fixture's answer. Then the segment's errors.
extern "C" fn dns_client(_: u64) -> ! {
    let f = ok!(open(b"/etc/resolv.conf\0"));
    let mut conf = [0u8; 128];
    let n = ok!(read(f, &mut conf));
    let ns = tirol_net::dns::parse_nameserver(&conf[..n]);
    check!(ns == Some([10, 0, 88, 1]), "nameserver {:?}", ns);
    let ns = ns.unwrap_or_default();
    let u = ok!(socket(AF_INET, SOCK_DGRAM));
    for (name, want) in [
        ("fixture.tirol.test", Some([10, 0, 88, 1])),
        ("nothere.tirol.test", None),
    ] {
        let q = tirol_network::dns::Name::parse(name).unwrap();
        let mut m = [0u8; 512];
        let len = tirol_network::dns::encode_query(0x0601, &q, &mut m).unwrap();
        ok!(sendto(u, &m[..len], 0, &sin(ns, 53)));
        let mut r = [0u8; 512];
        let mut from = [0u8; 128];
        let (k, _) = ok!(recvfrom(u, &mut r, &mut from));
        check!(
            from[4..8] == ns && from[2..4] == 53u16.to_be_bytes(),
            "answer source"
        );
        let got = tirol_network::dns::parse_response(&r[..k], 0x0601, &q)
            .ok()
            .map(|ip| ip.0);
        check!(got == want, "{} -> {:?}", name, got);
    }
    let mut me = [0u8; 128];
    ok!(getsockname(u, &mut me));
    say!(
        "K06U dns fixture.tirol.test = 10.0.88.1 via {}.{}.{}.{}:53",
        ns[0],
        ns[1],
        ns[2],
        ns[3]
    );
    check!(
        sendto(u, b"x", 0, &sin([8, 8, 8, 8], 53)) == Err(ENETUNREACH),
        "off-segment"
    );
    check!(
        sendto(u, b"x", 0, &sin([10, 0, 88, 9], 53)) == Err(EHOSTUNREACH),
        "absent host"
    );
    exit(0)
}

/// PF_ROUTE RTM_GET and the interface list getifaddrs(3) reads.
extern "C" fn route_client(_: u64) -> ! {
    let r = ok!(socket(AF_ROUTE, SOCK_RAW));
    let mut m = [0u8; RT_MSGHDR_LEN + 16];
    m[0..2].copy_from_slice(&((RT_MSGHDR_LEN + 16) as u16).to_le_bytes());
    m[2] = RTM_VERSION;
    m[3] = RTM_GET;
    m[12..16].copy_from_slice(&RTA_DST.to_le_bytes());
    m[20..24].copy_from_slice(&42i32.to_le_bytes());
    m[RT_MSGHDR_LEN..].copy_from_slice(&sin([10, 0, 88, 1], 0));
    ok!(write(r, &m));
    let mut b = [0u8; 512];
    let k = ok!(read(r, &mut b));
    let pid = ok!(s(20, &[])) as i32;
    check!(k >= RT_MSGHDR_LEN && b[3] == RTM_GET, "reply");
    check!(
        i32::from_le_bytes([b[16], b[17], b[18], b[19]]) == pid,
        "rtm_pid"
    );
    check!(
        i32::from_le_bytes([b[20], b[21], b[22], b[23]]) == 42,
        "rtm_seq"
    );
    check!(u16::from_le_bytes([b[4], b[5]]) == 2, "en0 index");
    ok!(close(r));

    let mib = [CTL_NET, PF_ROUTE, 0, 0, NET_RT_IFLIST, 0];
    let mut need = 0u64;
    ok!(s(
        nr::SYSCTL,
        &[
            mib.as_ptr() as u64,
            6,
            0,
            &mut need as *mut u64 as u64,
            0,
            0
        ]
    ));
    let mut buf = [0u8; 2048];
    check!(need as usize <= buf.len(), "iflist size {}", need);
    let mut len = buf.len() as u64;
    ok!(s(
        nr::SYSCTL,
        &[
            mib.as_ptr() as u64,
            6,
            buf.as_mut_ptr() as u64,
            &mut len as *mut u64 as u64,
            0,
            0
        ]
    ));
    let (mut o, mut names) = (0usize, 0u32);
    let mut en0 = false;
    while o + 4 <= len as usize {
        let ml = u16::from_le_bytes([buf[o], buf[o + 1]]) as usize;
        check!(ml >= 4, "message length");
        if buf[o + 3] == RTM_IFINFO {
            let dl = &buf[o + IF_MSGHDR_LEN..o + ml];
            let nm = &dl[8..8 + dl[5] as usize];
            names = names * 10
                + if nm == b"lo0" {
                    1
                } else if nm == b"en0" {
                    2
                } else {
                    9
                };
        }
        if buf[o + 3] == RTM_NEWADDR && buf[o..o + ml].windows(4).any(|w| w == [10, 0, 88, 2]) {
            en0 = true;
        }
        o += ml;
    }
    check!(names == 12, "interfaces lo0, en0 (got code {})", names);
    check!(en0, "en0 has 10.0.88.2");
    say!("K06U route: RTM_GET 10.0.88.1 -> en0; iflist lo0 en0");
    exit(0)
}

/// Without SO_NOSIGPIPE a write to a closed peer raises SIGPIPE, which terminates us.
extern "C" fn sigpipe(_: u64) -> ! {
    let (a, b) = ok!(socketpair(SOCK_STREAM));
    ok!(close(b));
    let r = write(a, b"x");
    say!("K06U FAIL survived the write: {:?}", r);
    exit(1)
}

/// With SO_NOSIGPIPE (or MSG_NOSIGNAL) the same write fails with EPIPE.
extern "C" fn nosigpipe(_: u64) -> ! {
    let (a, b) = ok!(socketpair(SOCK_STREAM));
    ok!(setopt(a, SO_NOSIGPIPE, 1));
    check!(ok!(getopt(a, SO_NOSIGPIPE)) == 1, "option reads back");
    ok!(close(b));
    check!(write(a, b"x") == Err(EPIPE), "SO_NOSIGPIPE write");
    let (c, d) = ok!(socketpair(SOCK_STREAM));
    ok!(close(d));
    check!(
        sendto(c, b"x", MSG_NOSIGNAL, &[]) == Err(EPIPE),
        "MSG_NOSIGNAL send"
    );
    say!("K06U EPIPE without a signal");
    exit(0)
}

extern "C" fn connectx(_: u64) -> ! {
    let _ = s(nr::CONNECTX, &[]);
    exit(1)
}

extern "C" fn tcp_segment(_: u64) -> ! {
    let c = ok!(socket(AF_INET, SOCK_STREAM));
    let _ = connect(c, &sin([10, 0, 88, 1], 80));
    exit(1)
}

const fn one(pid: i32, main: extern "C" fn(u64) -> !, expect: End) -> [Prog; 1] {
    [Prog {
        pid,
        main,
        arg: 0,
        expect,
    }]
}

const OK: End = End::Exit(0);

#[cfg(not(feature = "tcp"))]
pub const CASES: &[Case] = &[
    Case {
        name: "unix_stream",
        progs: &[
            Prog {
                pid: 200,
                main: unix_server,
                arg: 0,
                expect: OK,
            },
            Prog {
                pid: 201,
                main: unix_client,
                arg: 0,
                expect: OK,
            },
        ],
    },
    Case {
        name: "unix_fdpass",
        progs: &[
            Prog {
                pid: 210,
                main: fdpass_server,
                arg: 0,
                expect: OK,
            },
            Prog {
                pid: 211,
                main: fdpass_client,
                arg: 0,
                expect: OK,
            },
        ],
    },
    Case {
        name: "tcp4_loopback",
        progs: &[
            Prog {
                pid: 220,
                main: tcp_server,
                arg: 4,
                expect: OK,
            },
            Prog {
                pid: 221,
                main: tcp_client,
                arg: 4,
                expect: OK,
            },
        ],
    },
    Case {
        name: "tcp6_loopback",
        progs: &[
            Prog {
                pid: 230,
                main: tcp_server,
                arg: 6,
                expect: OK,
            },
            Prog {
                pid: 231,
                main: tcp_client,
                arg: 6,
                expect: OK,
            },
        ],
    },
    Case {
        name: "udp_loopback",
        progs: &[
            Prog {
                pid: 240,
                main: udp_server,
                arg: 0,
                expect: OK,
            },
            Prog {
                pid: 241,
                main: udp_client,
                arg: 0,
                expect: OK,
            },
        ],
    },
    Case {
        name: "dns_segment",
        progs: &one(250, dns_client, OK),
    },
    Case {
        name: "route",
        progs: &one(260, route_client, OK),
    },
    Case {
        name: "sigpipe",
        progs: &one(270, sigpipe, End::Signal(SIGPIPE)),
    },
    Case {
        name: "nosigpipe",
        progs: &one(280, nosigpipe, OK),
    },
    Case {
        name: "unsupported_connectx",
        progs: &one(290, connectx, End::Trap("connectx")),
    },
    Case {
        name: "unsupported_tcp_segment",
        progs: &one(300, tcp_segment, End::Trap("tcp_segment")),
    },
];

#[cfg(feature = "tcp")]
pub const CASES: &[Case] = &[
    Case {
        name: "echo_65536",
        progs: &one(301, echo, OK),
    },
    Case {
        name: "refused_61",
        progs: &one(302, refused, OK),
    },
    Case {
        name: "reset_54",
        progs: &one(303, reset, OK),
    },
];

#[cfg(feature = "tcp")]
fn host(port: &str) -> [u8; 16] {
    sin([10, 0, 2, 2], port.parse().unwrap())
}

#[cfg(feature = "tcp")]
extern "C" fn echo(_: u64) -> ! {
    let fd = ok!(socket(AF_INET, SOCK_STREAM));
    ok!(connect(fd, &host(env!("ECHO_PORT"))));
    let mut b = [0; 1024];
    for i in (0..65536).step_by(b.len()) {
        for (j, x) in b.iter_mut().enumerate() {
            *x = pattern(i + j)
        }
        let mut sent = 0;
        while sent < b.len() {
            let n = ok!(write(fd, &b[sent..]));
            check!(n > 0, "short write");
            sent += n
        }
        b.fill(0);
        ok!(read_full(fd, &mut b));
        check!(
            b.iter().enumerate().all(|(j, &x)| x == pattern(i + j)),
            "bad echo at {}",
            i
        );
    }
    ok!(s(nr::SHUTDOWN, &[fd as u64, SHUT_WR as u64]));
    check!(ok!(read(fd, &mut b)) == 0, "no EOF");
    ok!(close(fd));
    exit(0)
}
#[cfg(feature = "tcp")]
extern "C" fn refused(_: u64) -> ! {
    let fd = ok!(socket(AF_INET, SOCK_STREAM));
    let r = connect(fd, &host(env!("CLOSED_PORT")));
    check!(r == Err(61), "refused {:?}", r);
    ok!(close(fd));
    exit(0)
}
#[cfg(feature = "tcp")]
extern "C" fn reset(_: u64) -> ! {
    let fd = ok!(socket(AF_INET, SOCK_STREAM));
    ok!(connect(fd, &host(env!("RESET_PORT"))));
    ok!(write(fd, b"reset"));
    let r = read(fd, &mut [0; 1]);
    check!(r == Err(54), "reset {:?}", r);
    ok!(close(fd));
    exit(0)
}
