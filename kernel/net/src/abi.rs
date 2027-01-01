//! Darwin numbers and wire layouts this crate uses. Values are public interface facts from
//! the BSD socket man pages and the open-source xnu headers (`sys/socket.h`, `sys/errno.h`,
//! `net/route.h`, `net/if.h`, `syscalls.master`), restated here as original code. Nothing is
//! copied from an SDK. See PROVENANCE.json.

/// Darwin errno values (positive, as the carry-set return convention reports them).
pub mod errno {
    pub const EPERM: i32 = 1;
    pub const ENOENT: i32 = 2;
    pub const ESRCH: i32 = 3;
    pub const EBADF: i32 = 9;
    pub const ENOMEM: i32 = 12;
    pub const EFAULT: i32 = 14;
    pub const EEXIST: i32 = 17;
    pub const EINVAL: i32 = 22;
    pub const EMFILE: i32 = 24;
    pub const ENOTTY: i32 = 25;
    pub const EPIPE: i32 = 32;
    pub const EAGAIN: i32 = 35;
    pub const EINPROGRESS: i32 = 36;
    pub const EALREADY: i32 = 37;
    pub const ENOTSOCK: i32 = 38;
    pub const EDESTADDRREQ: i32 = 39;
    pub const EMSGSIZE: i32 = 40;
    pub const EPROTOTYPE: i32 = 41;
    pub const ENOPROTOOPT: i32 = 42;
    pub const EPROTONOSUPPORT: i32 = 43;
    pub const ESOCKTNOSUPPORT: i32 = 44;
    pub const ENOTSUP: i32 = 45;
    pub const EAFNOSUPPORT: i32 = 47;
    pub const EADDRINUSE: i32 = 48;
    pub const EADDRNOTAVAIL: i32 = 49;
    pub const ENETDOWN: i32 = 50;
    pub const ENETUNREACH: i32 = 51;
    pub const ECONNABORTED: i32 = 53;
    pub const ECONNRESET: i32 = 54;
    pub const ENOBUFS: i32 = 55;
    pub const EISCONN: i32 = 56;
    pub const ENOTCONN: i32 = 57;
    pub const ETOOMANYREFS: i32 = 59;
    pub const ETIMEDOUT: i32 = 60;
    pub const ECONNREFUSED: i32 = 61;
    pub const EHOSTUNREACH: i32 = 65;
    pub const ENOSYS: i32 = 78;
    pub const EOPNOTSUPP: i32 = 102;
}

/// Darwin BSD call numbers (x16 of `svc #0x80`) routed to this crate.
pub mod nr {
    pub const READ: u64 = 3;
    pub const WRITE: u64 = 4;
    pub const CLOSE: u64 = 6;
    pub const RECVMSG: u64 = 27;
    pub const SENDMSG: u64 = 28;
    pub const RECVFROM: u64 = 29;
    pub const ACCEPT: u64 = 30;
    pub const GETPEERNAME: u64 = 31;
    pub const GETSOCKNAME: u64 = 32;
    pub const IOCTL: u64 = 54;
    pub const FCNTL: u64 = 92;
    pub const SOCKET: u64 = 97;
    pub const CONNECT: u64 = 98;
    pub const BIND: u64 = 104;
    pub const SETSOCKOPT: u64 = 105;
    pub const LISTEN: u64 = 106;
    pub const GETSOCKOPT: u64 = 118;
    pub const SENDTO: u64 = 133;
    pub const SHUTDOWN: u64 = 134;
    pub const SOCKETPAIR: u64 = 135;
    pub const SYSCTL: u64 = 202;
    pub const READ_NOCANCEL: u64 = 396;
    pub const WRITE_NOCANCEL: u64 = 397;
    pub const CLOSE_NOCANCEL: u64 = 399;
    pub const RECVMSG_NOCANCEL: u64 = 401;
    pub const SENDMSG_NOCANCEL: u64 = 402;
    pub const RECVFROM_NOCANCEL: u64 = 403;
    pub const ACCEPT_NOCANCEL: u64 = 404;
    pub const FCNTL_NOCANCEL: u64 = 406;
    pub const CONNECT_NOCANCEL: u64 = 409;
    pub const SENDTO_NOCANCEL: u64 = 413;
    /// Socket calls this slice does not implement: reported as UNSUPPORTED, never success.
    pub const CONNECTX: u64 = 447;
    pub const DISCONNECTX: u64 = 448;
    pub const PEELOFF: u64 = 449;
    pub const SOCKET_DELEGATE: u64 = 450;
    pub const RECVMSG_X: u64 = 480;
    pub const SENDMSG_X: u64 = 481;
}

pub const SIGPIPE: i32 = 13;

pub const AF_UNSPEC: i32 = 0;
pub const AF_UNIX: i32 = 1;
pub const AF_INET: i32 = 2;
pub const AF_ROUTE: i32 = 17;
pub const AF_LINK: i32 = 18;
pub const AF_INET6: i32 = 30;

pub const SOCK_STREAM: i32 = 1;
pub const SOCK_DGRAM: i32 = 2;
pub const SOCK_RAW: i32 = 3;
pub const SOCK_SEQPACKET: i32 = 5;

pub const IPPROTO_IP: i32 = 0;
pub const IPPROTO_TCP: i32 = 6;
pub const IPPROTO_UDP: i32 = 17;
pub const IPPROTO_IPV6: i32 = 41;

pub const SOL_SOCKET: i32 = 0xffff;
pub const SO_DEBUG: i32 = 0x1;
pub const SO_ACCEPTCONN: i32 = 0x2;
pub const SO_REUSEADDR: i32 = 0x4;
pub const SO_KEEPALIVE: i32 = 0x8;
pub const SO_DONTROUTE: i32 = 0x10;
pub const SO_BROADCAST: i32 = 0x20;
pub const SO_USELOOPBACK: i32 = 0x40;
pub const SO_LINGER: i32 = 0x80;
pub const SO_OOBINLINE: i32 = 0x100;
pub const SO_REUSEPORT: i32 = 0x200;
pub const SO_SNDBUF: i32 = 0x1001;
pub const SO_RCVBUF: i32 = 0x1002;
pub const SO_SNDLOWAT: i32 = 0x1003;
pub const SO_RCVLOWAT: i32 = 0x1004;
pub const SO_SNDTIMEO: i32 = 0x1005;
pub const SO_RCVTIMEO: i32 = 0x1006;
pub const SO_ERROR: i32 = 0x1007;
pub const SO_TYPE: i32 = 0x1008;
pub const SO_NREAD: i32 = 0x1020;
pub const SO_NOSIGPIPE: i32 = 0x1022;
pub const SO_NWRITE: i32 = 0x1024;
pub const SO_LINGER_SEC: i32 = 0x1080;

pub const TCP_NODELAY: i32 = 0x1;
pub const TCP_KEEPALIVE: i32 = 0x10;
pub const IPV6_V6ONLY: i32 = 27;

pub const MSG_OOB: i32 = 0x1;
pub const MSG_PEEK: i32 = 0x2;
pub const MSG_DONTROUTE: i32 = 0x4;
pub const MSG_EOR: i32 = 0x8;
pub const MSG_TRUNC: i32 = 0x10;
pub const MSG_CTRUNC: i32 = 0x20;
pub const MSG_WAITALL: i32 = 0x40;
pub const MSG_DONTWAIT: i32 = 0x80;
pub const MSG_NOSIGNAL: i32 = 0x80000;

pub const SHUT_RD: i32 = 0;
pub const SHUT_WR: i32 = 1;
pub const SHUT_RDWR: i32 = 2;

pub const SCM_RIGHTS: i32 = 1;

pub const F_GETFD: u64 = 1;
pub const F_SETFD: u64 = 2;
pub const F_GETFL: u64 = 3;
pub const F_SETFL: u64 = 4;
pub const FD_CLOEXEC: u64 = 1;
pub const O_RDWR: u64 = 2;
pub const O_NONBLOCK: u64 = 4;

pub const FIONREAD: u64 = 0x4004_667f;
pub const FIONBIO: u64 = 0x8004_667e;

/// Sizes of the Darwin records (bytes).
pub const SOCKADDR_IN_LEN: usize = 16;
pub const SOCKADDR_IN6_LEN: usize = 28;
pub const SOCKADDR_UN_LEN: usize = 106;
pub const SUN_PATH_MAX: usize = 104;
pub const SOCKADDR_DL_LEN: usize = 20;
/// `struct msghdr` on arm64: name ptr, namelen u32, iov ptr, iovlen i32, control ptr,
/// controllen u32, flags i32; pointers 8-aligned.
pub const MSGHDR_LEN: usize = 48;
pub const IOVEC_LEN: usize = 16;
/// `struct cmsghdr`: len u32, level i32, type i32. Darwin aligns control data to 4 bytes.
pub const CMSGHDR_LEN: usize = 12;
/// `struct timeval` on arm64: tv_sec i64, tv_usec i32, 4 bytes padding.
pub const TIMEVAL_LEN: usize = 16;
/// `struct linger`: l_onoff i32, l_linger i32.
pub const LINGER_LEN: usize = 8;

pub const fn cmsg_align(n: usize) -> usize {
    (n + 3) & !3
}
pub const fn cmsg_space(n: usize) -> usize {
    CMSGHDR_LEN + cmsg_align(n)
}
pub const fn cmsg_len(n: usize) -> usize {
    CMSGHDR_LEN + n
}

/// sysctl names for the routing table and interface list (`net.route`).
pub const CTL_NET: i32 = 4;
pub const PF_ROUTE: i32 = 17;
pub const NET_RT_DUMP: i32 = 1;
pub const NET_RT_FLAGS: i32 = 2;
pub const NET_RT_IFLIST: i32 = 3;
pub const NET_RT_IFLIST2: i32 = 6;
pub const NET_RT_DUMP2: i32 = 7;

/// Routing messages (`net/route.h`).
pub const RTM_VERSION: u8 = 5;
pub const RTM_ADD: u8 = 0x1;
pub const RTM_DELETE: u8 = 0x2;
pub const RTM_CHANGE: u8 = 0x3;
pub const RTM_GET: u8 = 0x4;
pub const RTM_NEWADDR: u8 = 0xc;
pub const RTM_IFINFO: u8 = 0xe;
pub const RTM_IFINFO2: u8 = 0x12;

pub const RTA_DST: i32 = 0x1;
pub const RTA_GATEWAY: i32 = 0x2;
pub const RTA_NETMASK: i32 = 0x4;
pub const RTA_GENMASK: i32 = 0x8;
pub const RTA_IFP: i32 = 0x10;
pub const RTA_IFA: i32 = 0x20;
pub const RTA_AUTHOR: i32 = 0x40;
pub const RTA_BRD: i32 = 0x80;

pub const RTF_UP: i32 = 0x1;
pub const RTF_GATEWAY: i32 = 0x2;
pub const RTF_HOST: i32 = 0x4;
pub const RTF_DONE: i32 = 0x40;
pub const RTF_CLONING: i32 = 0x100;
pub const RTF_STATIC: i32 = 0x800;

/// `struct rt_msghdr`: 36-byte header then 14 x u32 `rt_metrics`.
pub const RT_MSGHDR_LEN: usize = 92;
/// `struct if_msghdr`: 16-byte header then `struct if_data` (96 bytes).
pub const IF_MSGHDR_LEN: usize = 112;
/// `struct if_msghdr2`: 32-byte header then `struct if_data64` (128 bytes).
pub const IF_MSGHDR2_LEN: usize = 160;
/// `struct ifa_msghdr`.
pub const IFA_MSGHDR_LEN: usize = 20;

pub const IFF_UP: i32 = 0x1;
pub const IFF_BROADCAST: i32 = 0x2;
pub const IFF_LOOPBACK: i32 = 0x8;
pub const IFF_RUNNING: i32 = 0x40;
pub const IFF_SIMPLEX: i32 = 0x800;
pub const IFF_MULTICAST: i32 = 0x8000;
pub const IFF_SMART: i32 = 0x20;

pub const IFT_ETHER: u8 = 0x6;
pub const IFT_LOOP: u8 = 0x18;

/// Darwin's default ephemeral range (`net.inet.ip.portrange.first`/`last`).
pub const PORT_FIRST: u16 = 49152;
pub const PORT_LAST: u16 = 65535;

/// Defaults `SO_SNDBUF`/`SO_RCVBUF` report, from Darwin's public sysctls
/// (`net.inet.tcp.sendspace`/`recvspace`, `net.inet.udp.maxdgram`/`recvspace`,
/// `net.local.stream.*`, `net.local.dgram.*`). The real capacities here are smaller and
/// fixed (see `stack::STREAM_CAP`).
pub const TCP_SNDBUF: i32 = 131072;
pub const TCP_RCVBUF: i32 = 131072;
pub const UDP_SNDBUF: i32 = 9216;
pub const UDP_RCVBUF: i32 = 786896;
pub const UNIX_STREAM_BUF: i32 = 8192;
pub const UNIX_DGRAM_SNDBUF: i32 = 2048;
pub const UNIX_DGRAM_RCVBUF: i32 = 4096;
