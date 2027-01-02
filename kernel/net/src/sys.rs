//! The Darwin system-call surface of the socket layer.
//!
//! [`Bsd::syscall`] takes the raw call (number from x16, arguments from x0..x5) with the
//! caller's memory and descriptor table, and returns a [`Ret`]: a value, an errno, an
//! errno plus a signal (EPIPE with SIGPIPE), a request to block and retry, or an
//! unsupported entry point (the caller emits `T0 UNSUPPORTED`).
//!
//! SIGPIPE: a send that fails with EPIPE raises SIGPIPE in the caller unless the socket has
//! `SO_NOSIGPIPE` or the call passed `MSG_NOSIGNAL` (Darwin `sosend`). `write(2)` on a
//! socket is a send with no flags.

use tirol_network::{Env, Nic};

use crate::abi::errno::*;
use crate::abi::*;
use crate::addr::Addr;
use crate::fdt::{Fdt, Files};
use crate::stack::{Net, Obj, Rights, SockId, E, MAX_RIGHTS, R, RXCAP};

/// Largest single transfer staged in the kernel.
pub const IOBUF: usize = RXCAP;
/// Darwin `UIO_MAXIOV`.
pub const UIO_MAXIOV: usize = 1024;
/// Largest `msg_control` accepted for sending.
pub const MAX_CONTROL: usize = 256;
/// Largest option value read by `setsockopt`.
pub const MAX_OPT: usize = 64;

const F_DUPFD: u64 = 0;
const F_DUPFD_CLOEXEC: u64 = 67;
/// `SIOCGIF*` requests (group 'i'): interface ioctls this slice does not serve.
const IOC_GROUP_I: u64 = b'i' as u64;

/// User memory of the calling process.
pub trait UserMem {
    /// Copy `out.len()` bytes from user address `addr`; false on a fault.
    fn copyin(&self, addr: u64, out: &mut [u8]) -> bool;
    /// Copy `data` to user address `addr`; false on a fault.
    fn copyout(&mut self, addr: u64, data: &[u8]) -> bool;
}

/// What the call did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ret {
    Ok(u64),
    Err(i32),
    /// Fail with `errno` and raise `signal` in the caller.
    Signal {
        errno: i32,
        signal: i32,
    },
    /// Nothing to do yet: run others and retry the same call. `timeout_us` (0: none) bounds
    /// the wait; once it passes, retry with `expired` set (the call then reports EAGAIN).
    Block {
        timeout_us: u64,
    },
    /// An entry point this slice does not implement: `T0 UNSUPPORTED <launch> <what>`.
    Unsupported(&'static str),
}

/// A process as the socket layer sees it.
pub struct Proc {
    pub pid: i32,
    pub fdt: Fdt,
}

enum Fail {
    E(E),
    Sigpipe,
    Block(u64),
}

impl From<E> for Fail {
    fn from(e: E) -> Fail {
        Fail::E(e)
    }
}
impl From<i32> for Fail {
    fn from(e: i32) -> Fail {
        Fail::E(E::Errno(e))
    }
}

type F<T> = Result<T, Fail>;

/// Turn "would wait" into EAGAIN (non-blocking or timed out) or a block.
fn wait(e: E, nb: bool, timeout_us: u64, expired: bool) -> Fail {
    match e {
        E::Again if nb || expired => Fail::E(E::Errno(EAGAIN)),
        E::Again => Fail::Block(timeout_us),
        e => Fail::E(e),
    }
}

/// EPIPE from a send raises SIGPIPE unless the socket or the call opted out.
fn pipe(e: E, nosigpipe: bool, flags: i32) -> Fail {
    let quiet = nosigpipe || flags & MSG_NOSIGNAL != 0;
    // Negative-control build only (`qemu/check-qemu.sh`): SIGPIPE and EPIPE swapped.
    #[cfg(feature = "neg-swap-sigpipe")]
    let quiet = !quiet;
    match e {
        E::Errno(EPIPE) if !quiet => Fail::Sigpipe,
        e => Fail::E(e),
    }
}

fn rd_u32<M: UserMem>(m: &M, a: u64) -> F<u32> {
    let mut b = [0u8; 4];
    if !m.copyin(a, &mut b) {
        return Err(EFAULT.into());
    }
    Ok(u32::from_le_bytes(b))
}
fn rd_u64<M: UserMem>(m: &M, a: u64) -> F<u64> {
    let mut b = [0u8; 8];
    if !m.copyin(a, &mut b) {
        return Err(EFAULT.into());
    }
    Ok(u64::from_le_bytes(b))
}
fn wr<M: UserMem>(m: &mut M, a: u64, d: &[u8]) -> F<()> {
    if !m.copyout(a, d) {
        return Err(EFAULT.into());
    }
    Ok(())
}

fn read_addr<M: UserMem>(m: &M, ptr: u64, len: u64) -> F<Addr> {
    if len > 255 {
        return Err(63.into()); // ENAMETOOLONG
    }
    if len < 2 {
        return Err(EINVAL.into());
    }
    let mut b = [0u8; 255];
    let b = &mut b[..len as usize];
    if !m.copyin(ptr, b) {
        return Err(EFAULT.into());
    }
    Ok(Addr::decode(b)?)
}

/// Copy `a` out to `ptr` and update the socklen at `lenp` (both may be 0: not wanted).
/// Darwin copies `min(*lenp, sa_len)` bytes and stores that length.
fn write_addr<M: UserMem>(m: &mut M, a: &Addr, ptr: u64, lenp: u64) -> F<()> {
    if ptr == 0 || lenp == 0 {
        return Ok(());
    }
    let len = rd_u32(m, lenp)? as usize;
    let mut b = [0u8; 128];
    let n = match a {
        Addr::None => 0,
        a => a.encode(&mut b),
    };
    let k = len.min(n);
    wr(m, ptr, &b[..k])?;
    wr(m, lenp, &(k as u32).to_le_bytes())
}

struct Msg {
    name: u64,
    namelen: u32,
    iov: u64,
    iovlen: usize,
    control: u64,
    controllen: usize,
}

fn read_msg<M: UserMem>(m: &M, p: u64) -> F<Msg> {
    let mut b = [0u8; MSGHDR_LEN];
    if !m.copyin(p, &mut b) {
        return Err(EFAULT.into());
    }
    let u64at = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().expect("8"));
    let u32at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().expect("4"));
    let iovlen = u32at(24) as i32;
    if iovlen <= 0 || iovlen as usize > UIO_MAXIOV {
        return Err(EMSGSIZE.into());
    }
    Ok(Msg {
        name: u64at(0),
        namelen: u32at(8),
        iov: u64at(16),
        iovlen: iovlen as usize,
        control: u64at(32),
        controllen: u32at(40) as usize,
    })
}

/// The socket layer's system calls over the stack `net`.
pub struct Bsd<N: Nic, V: Env> {
    pub net: Net<N, V>,
    buf: [u8; IOBUF],
}

impl<N: Nic, V: Env> Bsd<N, V> {
    pub fn new(net: Net<N, V>) -> Self {
        Bsd {
            net,
            buf: [0; IOBUF],
        }
    }

    fn sock(p: &Proc, fd: i32) -> F<SockId> {
        match p.fdt.get(fd)?.obj {
            Obj::Sock(s) => Ok(s),
            Obj::File(_) => Err(ENOTSOCK.into()),
        }
    }

    fn release<Fs: Files>(&mut self, files: &mut Fs, o: Obj) {
        match o {
            Obj::Sock(s) => self.net.release(s),
            Obj::File(h) => files.close(h),
        }
    }

    fn retain<Fs: Files>(&mut self, files: &mut Fs, o: Obj) -> R<Obj> {
        match o {
            Obj::Sock(s) => self.net.retain(s).map(|_| o),
            Obj::File(h) => files.dup(h).map(Obj::File),
        }
    }

    /// Process exit: close every descriptor.
    pub fn exit<Fs: Files>(&mut self, files: &mut Fs, p: &mut Proc) {
        let mut objs = [Obj::File(0); crate::fdt::NFD];
        let mut n = 0;
        for o in p.fdt.drain() {
            objs[n] = o;
            n += 1;
        }
        for o in &objs[..n] {
            self.release(files, *o);
        }
        self.reap(files);
    }

    fn reap<Fs: Files>(&mut self, files: &mut Fs) {
        while let Some(h) = self.net.take_dead_file() {
            files.close(h);
        }
    }

    /// Run one system call. `nr` is x16; `a` are x0..x5. `expired`: this is the retry of
    /// a blocked call whose timeout passed.
    pub fn syscall<Fs: Files, M: UserMem>(
        &mut self,
        files: &mut Fs,
        p: &mut Proc,
        mem: &mut M,
        nr: u64,
        a: [u64; 6],
        expired: bool,
    ) -> Ret {
        self.net.caller_pid = p.pid;
        let r = self.dispatch(files, p, mem, nr, a, expired);
        self.reap(files);
        match r {
            Ok(v) => Ret::Ok(v),
            Err(Fail::E(E::Errno(e))) => Ret::Err(e),
            Err(Fail::E(E::Again)) => Ret::Err(EAGAIN),
            Err(Fail::E(E::Unsupported(w))) => Ret::Unsupported(w),
            Err(Fail::Sigpipe) => Ret::Signal {
                errno: EPIPE,
                signal: SIGPIPE,
            },
            Err(Fail::Block(t)) => Ret::Block { timeout_us: t },
        }
    }

    /// Whether this layer serves call `nr`.
    pub fn handles(nr: u64) -> bool {
        use crate::abi::nr::*;
        matches!(
            nr,
            SOCKET
                | SOCKETPAIR
                | BIND
                | CONNECT
                | CONNECT_NOCANCEL
                | LISTEN
                | ACCEPT
                | ACCEPT_NOCANCEL
                | SENDTO
                | SENDTO_NOCANCEL
                | RECVFROM
                | RECVFROM_NOCANCEL
                | SENDMSG
                | SENDMSG_NOCANCEL
                | RECVMSG
                | RECVMSG_NOCANCEL
                | GETSOCKOPT
                | SETSOCKOPT
                | GETSOCKNAME
                | GETPEERNAME
                | SHUTDOWN
                | READ
                | READ_NOCANCEL
                | WRITE
                | WRITE_NOCANCEL
                | CLOSE
                | CLOSE_NOCANCEL
                | IOCTL
                | FCNTL
                | FCNTL_NOCANCEL
                | SYSCTL
                | CONNECTX
                | DISCONNECTX
                | PEELOFF
                | SOCKET_DELEGATE
                | RECVMSG_X
                | SENDMSG_X
        )
    }

    fn dispatch<Fs: Files, M: UserMem>(
        &mut self,
        files: &mut Fs,
        p: &mut Proc,
        m: &mut M,
        nr: u64,
        a: [u64; 6],
        expired: bool,
    ) -> F<u64> {
        use crate::abi::nr::*;
        let fd = a[0] as i32;
        match nr {
            SOCKET => {
                let s = self.net.socket(a[0] as i32, a[1] as i32, a[2] as i32)?;
                self.install(p, s)
            }
            SOCKETPAIR => self.socketpair(p, m, a),
            BIND => {
                let s = Self::sock(p, fd)?;
                let ad = read_addr(m, a[1], a[2])?;
                self.net.bind(s, &ad)?;
                Ok(0)
            }
            CONNECT | CONNECT_NOCANCEL => {
                let s = Self::sock(p, fd)?;
                let ad = if a[2] >= 2 {
                    let mut b = [0u8; 2];
                    if !m.copyin(a[1], &mut b) {
                        return Err(EFAULT.into());
                    }
                    if b[1] as i32 == AF_UNSPEC {
                        Addr::None
                    } else {
                        read_addr(m, a[1], a[2])?
                    }
                } else {
                    read_addr(m, a[1], a[2])?
                };
                self.net.connect(s, &ad)?;
                Ok(0)
            }
            LISTEN => {
                let s = Self::sock(p, fd)?;
                self.net.listen(s, a[1] as i32)?;
                Ok(0)
            }
            ACCEPT | ACCEPT_NOCANCEL => self.accept(p, m, a, expired),
            GETSOCKNAME | GETPEERNAME => {
                let s = Self::sock(p, fd)?;
                let ad = if nr == GETSOCKNAME {
                    self.net.local_addr(s)?
                } else {
                    self.net.peer_addr(s)?
                };
                if a[1] == 0 || a[2] == 0 {
                    return Err(EFAULT.into());
                }
                write_addr(m, &ad, a[1], a[2])?;
                Ok(0)
            }
            SENDTO | SENDTO_NOCANCEL => {
                let s = Self::sock(p, fd)?;
                let to = if a[4] != 0 {
                    Some(read_addr(m, a[4], a[5])?)
                } else {
                    None
                };
                self.send(s, m, &[(a[1], a[2])], a[3] as i32, to, &[], expired)
            }
            WRITE | WRITE_NOCANCEL => match p.fdt.get(fd)?.obj {
                Obj::Sock(s) => self.send(s, m, &[(a[1], a[2])], 0, None, &[], expired),
                Obj::File(h) => {
                    let n = (a[2] as usize).min(IOBUF);
                    if !m.copyin(a[1], &mut self.buf[..n]) {
                        return Err(EFAULT.into());
                    }
                    Ok(files.write(h, &self.buf[..n])? as u64)
                }
            },
            RECVFROM | RECVFROM_NOCANCEL => {
                let s = Self::sock(p, fd)?;
                let (n, from, _) =
                    self.recv(files, p, s, m, &[(a[1], a[2])], a[3] as i32, 0, expired)?;
                if a[4] != 0 {
                    write_addr(m, &from, a[4], a[5])?;
                }
                Ok(n as u64)
            }
            READ | READ_NOCANCEL => match p.fdt.get(fd)?.obj {
                Obj::Sock(s) => {
                    let (n, _, _) = self.recv(files, p, s, m, &[(a[1], a[2])], 0, 0, expired)?;
                    Ok(n as u64)
                }
                Obj::File(h) => {
                    let n = (a[2] as usize).min(IOBUF);
                    let k = files.read(h, &mut self.buf[..n])?;
                    wr(m, a[1], &self.buf[..k])?;
                    Ok(k as u64)
                }
            },
            SENDMSG | SENDMSG_NOCANCEL => self.sendmsg(files, p, m, a, expired),
            RECVMSG | RECVMSG_NOCANCEL => self.recvmsg(files, p, m, a, expired),
            SETSOCKOPT => {
                let s = Self::sock(p, fd)?;
                let len = (a[4] as usize).min(MAX_OPT);
                let mut v = [0u8; MAX_OPT];
                if len > 0 && !m.copyin(a[3], &mut v[..len]) {
                    return Err(EFAULT.into());
                }
                self.net
                    .setsockopt(s, a[1] as i32, a[2] as i32, &v[..len])?;
                Ok(0)
            }
            GETSOCKOPT => {
                let s = Self::sock(p, fd)?;
                let mut out = [0u8; 16];
                let n = self.net.getsockopt(s, a[1] as i32, a[2] as i32, &mut out)?;
                if a[3] != 0 && a[4] != 0 {
                    let len = rd_u32(m, a[4])? as usize;
                    let k = len.min(n);
                    wr(m, a[3], &out[..k])?;
                    wr(m, a[4], &(k as u32).to_le_bytes())?;
                }
                Ok(0)
            }
            SHUTDOWN => {
                let s = Self::sock(p, fd)?;
                self.net.shutdown(s, a[1] as i32)?;
                Ok(0)
            }
            CLOSE | CLOSE_NOCANCEL => {
                let e = p.fdt.take(fd)?;
                self.release(files, e.obj);
                Ok(0)
            }
            IOCTL => {
                let s = match p.fdt.get(fd)?.obj {
                    Obj::Sock(s) => s,
                    Obj::File(_) => return Err(E::Unsupported("ioctl_file").into()),
                };
                match a[1] & 0xffff_ffff {
                    FIONREAD => {
                        let n = self.net.fionread(s)? as i32;
                        wr(m, a[2], &n.to_le_bytes())?;
                        Ok(0)
                    }
                    FIONBIO => {
                        let on = rd_u32(m, a[2])? != 0;
                        self.net.set_nonblock(s, on)?;
                        Ok(0)
                    }
                    r if (r >> 8) & 0xff == IOC_GROUP_I => {
                        Err(E::Unsupported("ioctl_siocgif").into())
                    }
                    _ => Err(ENOTTY.into()),
                }
            }
            FCNTL | FCNTL_NOCANCEL => self.fcntl(files, p, a),
            SYSCTL => self.sysctl(m, a),
            CONNECTX => Err(E::Unsupported("connectx").into()),
            DISCONNECTX => Err(E::Unsupported("disconnectx").into()),
            PEELOFF => Err(E::Unsupported("peeloff").into()),
            SOCKET_DELEGATE => Err(E::Unsupported("socket_delegate").into()),
            RECVMSG_X => Err(E::Unsupported("recvmsg_x").into()),
            SENDMSG_X => Err(E::Unsupported("sendmsg_x").into()),
            _ => Err(E::Unsupported("syscall").into()),
        }
    }

    fn install(&mut self, p: &mut Proc, s: SockId) -> F<u64> {
        match p.fdt.install(Obj::Sock(s), false, 0) {
            Ok(fd) => Ok(fd as u64),
            Err(e) => {
                self.net.release(s);
                Err(e.into())
            }
        }
    }

    fn socketpair<M: UserMem>(&mut self, p: &mut Proc, m: &mut M, a: [u64; 6]) -> F<u64> {
        if p.fdt.free() < 2 {
            return Err(EMFILE.into());
        }
        let (x, y) = self.net.socketpair(a[0] as i32, a[1] as i32, a[2] as i32)?;
        let fx = p.fdt.install(Obj::Sock(x), false, 0)?;
        let fy = p.fdt.install(Obj::Sock(y), false, 0)?;
        let mut b = [0u8; 8];
        b[..4].copy_from_slice(&fx.to_le_bytes());
        b[4..].copy_from_slice(&fy.to_le_bytes());
        if !m.copyout(a[3], &b) {
            for fd in [fx, fy] {
                if let Ok(e) = p.fdt.take(fd) {
                    if let Obj::Sock(s) = e.obj {
                        self.net.release(s);
                    }
                }
            }
            return Err(EFAULT.into());
        }
        Ok(0)
    }

    fn accept<M: UserMem>(
        &mut self,
        p: &mut Proc,
        m: &mut M,
        a: [u64; 6],
        expired: bool,
    ) -> F<u64> {
        let s = Self::sock(p, a[0] as i32)?;
        if !self.net.is_listening(s)? {
            return Err(EINVAL.into());
        }
        // Darwin allocates the descriptor before dequeuing: a full table leaves the
        // connection queued.
        if p.fdt.free() == 0 {
            return Err(EMFILE.into());
        }
        let nb = self.net.nonblock(s)?;
        let (rcvto, _) = self.net.timeouts_us(s)?;
        let (c, peer) = self
            .net
            .accept(s)
            .map_err(|e| wait(e, nb, rcvto, expired))?;
        // The new socket inherits the listener's file status flags (O_NONBLOCK).
        self.net.set_nonblock(c, nb)?;
        let fd = self.install(p, c)?;
        write_addr(m, &peer, a[1], a[2])?;
        Ok(fd)
    }

    /// Gather `iov` into the staging buffer: (bytes, whether the total was cut).
    fn gather<M: UserMem>(&mut self, m: &M, iov: &[(u64, u64)]) -> F<(usize, bool)> {
        let mut n = 0;
        let mut cut = false;
        for &(base, len) in iov {
            let len = len as usize;
            let k = len.min(IOBUF - n);
            if k < len {
                cut = true;
            }
            if k > 0 && !m.copyin(base, &mut self.buf[n..n + k]) {
                return Err(EFAULT.into());
            }
            n += k;
        }
        Ok((n, cut))
    }

    #[allow(clippy::too_many_arguments)]
    fn send<M: UserMem>(
        &mut self,
        s: SockId,
        m: &M,
        iov: &[(u64, u64)],
        flags: i32,
        to: Option<Addr>,
        rights: &[Obj],
        expired: bool,
    ) -> F<u64> {
        let (n, cut) = self.gather(m, iov)?;
        let _ = cut; // A stream send larger than the buffer is a short write (README).
        let nb = self.net.nonblock(s)? || flags & MSG_DONTWAIT != 0;
        let nosig = self.net.nosigpipe(s)?;
        let (_, sndto) = self.net.timeouts_us(s)?;
        if flags & MSG_OOB != 0 {
            return Err(E::Unsupported("msg_oob").into());
        }
        match self.net.send(s, &self.buf[..n], to.as_ref(), rights) {
            Ok(k) => Ok(k as u64),
            Err(E::Errno(EPIPE)) => Err(pipe(E::Errno(EPIPE), nosig, flags)),
            Err(e) => Err(wait(e, nb, sndto, expired)),
        }
    }

    /// Receive into `iov`. Returns (bytes, source, control): received rights are installed
    /// in the caller's table, up to `ctl_room` of them; the rest are closed and MSG_CTRUNC
    /// is set.
    #[allow(clippy::too_many_arguments)]
    fn recv<Fs: Files, M: UserMem>(
        &mut self,
        files: &mut Fs,
        p: &mut Proc,
        s: SockId,
        m: &mut M,
        iov: &[(u64, u64)],
        flags: i32,
        ctl_room: usize,
        expired: bool,
    ) -> F<(usize, Addr, CtlOut)> {
        let total: usize = iov
            .iter()
            .map(|&(_, l)| l as usize)
            .fold(0usize, |x, y| x.saturating_add(y))
            .min(IOBUF);
        let nb = self.net.nonblock(s)? || flags & MSG_DONTWAIT != 0;
        let (rcvto, _) = self.net.timeouts_us(s)?;
        let mut from = Addr::None;
        let mut rights = Rights::none();
        let (n, mut mflags) = self
            .net
            .recv(
                s,
                &mut self.buf[..total],
                flags,
                nb || expired,
                &mut from,
                &mut rights,
            )
            .map_err(|e| wait(e, nb, rcvto, expired))?;
        // Scatter.
        let mut off = 0;
        for &(base, len) in iov {
            if off >= n {
                break;
            }
            let k = (len as usize).min(n - off);
            if let Err(err) = wr(m, base, &self.buf[off..off + k]) {
                // The receive already consumed these references from the queue.
                for &obj in rights.as_slice() {
                    self.release(files, obj);
                }
                return Err(err);
            }
            off += k;
        }
        let mut ctl = CtlOut {
            n: 0,
            fds: [0; MAX_RIGHTS],
            flags: 0,
        };
        for (j, o) in rights.as_slice().iter().enumerate() {
            let placed = if j < ctl_room {
                p.fdt.install(*o, false, 0).ok()
            } else {
                None
            };
            match placed {
                Some(fd) => {
                    ctl.fds[ctl.n] = fd;
                    ctl.n += 1;
                }
                None => {
                    self.release(files, *o);
                    mflags |= MSG_CTRUNC;
                }
            }
        }
        ctl.flags = mflags;
        Ok((n, from, ctl))
    }

    fn read_iov<M: UserMem>(m: &M, msg: &Msg, out: &mut [(u64, u64); 16]) -> F<usize> {
        // Only the first 16 vectors are staged; the rest of a long vector is not used
        // (at most IOBUF bytes move per call anyway).
        let k = msg.iovlen.min(16);
        for (i, o) in out.iter_mut().enumerate().take(k) {
            let at = msg.iov + (i * IOVEC_LEN) as u64;
            *o = (rd_u64(m, at)?, rd_u64(m, at + 8)?);
            if o.1 > isize::MAX as u64 {
                return Err(EINVAL.into());
            }
        }
        Ok(k)
    }

    fn sendmsg<Fs: Files, M: UserMem>(
        &mut self,
        files: &mut Fs,
        p: &mut Proc,
        m: &mut M,
        a: [u64; 6],
        expired: bool,
    ) -> F<u64> {
        let s = Self::sock(p, a[0] as i32)?;
        let flags = a[2] as i32;
        let msg = read_msg(m, a[1])?;
        let mut iov = [(0u64, 0u64); 16];
        let k = Self::read_iov(m, &msg, &mut iov)?;
        let to = if msg.name != 0 && msg.namelen != 0 {
            Some(read_addr(m, msg.name, msg.namelen as u64)?)
        } else {
            None
        };
        // Control: SCM_RIGHTS only.
        let mut fds = [0i32; MAX_RIGHTS];
        let mut nfd = 0;
        if msg.controllen > 0 {
            if msg.controllen > MAX_CONTROL || msg.controllen < CMSGHDR_LEN {
                return Err(EINVAL.into());
            }
            let mut c = [0u8; MAX_CONTROL];
            let c = &mut c[..msg.controllen];
            if !m.copyin(msg.control, c) {
                return Err(EFAULT.into());
            }
            let mut off = 0;
            while off + CMSGHDR_LEN <= c.len() {
                let len = u32::from_le_bytes(c[off..off + 4].try_into().expect("4")) as usize;
                let level = i32::from_le_bytes(c[off + 4..off + 8].try_into().expect("4"));
                let ty = i32::from_le_bytes(c[off + 8..off + 12].try_into().expect("4"));
                if len < CMSGHDR_LEN || off + len > c.len() {
                    return Err(EINVAL.into());
                }
                match (level, ty) {
                    (SOL_SOCKET, SCM_RIGHTS) => {
                        let data = &c[off + CMSGHDR_LEN..off + len];
                        for ch in data.chunks_exact(4) {
                            if nfd == MAX_RIGHTS {
                                return Err(ETOOMANYREFS.into());
                            }
                            fds[nfd] = i32::from_le_bytes(ch.try_into().expect("4"));
                            nfd += 1;
                        }
                    }
                    (SOL_SOCKET, _) => return Err(E::Unsupported("scm_type").into()),
                    _ => return Err(E::Unsupported("cmsg_level").into()),
                }
                off += cmsg_align(len);
            }
        }
        // Take a reference to each object passed.
        let mut objs = [Obj::File(0); MAX_RIGHTS];
        for i in 0..nfd {
            let taken = match p.fdt.get(fds[i]) {
                Ok(e) => self.retain(files, e.obj),
                Err(e) => Err(e),
            };
            match taken {
                Ok(o) => objs[i] = o,
                Err(e) => {
                    for o in &objs[..i] {
                        self.release(files, *o);
                    }
                    return Err(e.into());
                }
            }
        }
        let r = self.send(s, m, &iov[..k], flags, to, &objs[..nfd], expired);
        if r.is_err() {
            for o in &objs[..nfd] {
                self.release(files, *o);
            }
        }
        r
    }

    fn recvmsg<Fs: Files, M: UserMem>(
        &mut self,
        files: &mut Fs,
        p: &mut Proc,
        m: &mut M,
        a: [u64; 6],
        expired: bool,
    ) -> F<u64> {
        let s = Self::sock(p, a[0] as i32)?;
        let flags = a[2] as i32;
        let msg = read_msg(m, a[1])?;
        let mut iov = [(0u64, 0u64); 16];
        let k = Self::read_iov(m, &msg, &mut iov)?;
        let room = if msg.control != 0 && msg.controllen >= CMSGHDR_LEN {
            (msg.controllen - CMSGHDR_LEN) / 4
        } else {
            0
        };
        let (n, from, ctl) = self.recv(files, p, s, m, &iov[..k], flags, room, expired)?;
        if let Err(err) = Self::copy_recv_metadata(m, a[1], &msg, from, &ctl) {
            // No descriptor is committed until every output field is written.
            for &fd in &ctl.fds[..ctl.n] {
                let entry = p.fdt.take(fd).expect("just installed by recv");
                self.release(files, entry.obj);
            }
            return Err(err);
        }
        Ok(n as u64)
    }

    fn copy_recv_metadata<M: UserMem>(
        m: &mut M,
        header: u64,
        msg: &Msg,
        from: Addr,
        ctl: &CtlOut,
    ) -> F<()> {
        // msg_name / msg_namelen.
        let namelen = if msg.name != 0 && msg.namelen > 0 {
            let mut b = [0u8; 128];
            let sl = match from {
                Addr::None => 0,
                f => f.encode(&mut b),
            };
            let kk = (msg.namelen as usize).min(sl);
            wr(m, msg.name, &b[..kk])?;
            kk as u32
        } else {
            0
        };
        wr(m, header + 8, &namelen.to_le_bytes())?;
        // Control.
        let clen = if ctl.n > 0 {
            let len = cmsg_len(4 * ctl.n);
            let mut c = [0u8; CMSGHDR_LEN + 4 * MAX_RIGHTS];
            c[0..4].copy_from_slice(&(len as u32).to_le_bytes());
            c[4..8].copy_from_slice(&SOL_SOCKET.to_le_bytes());
            c[8..12].copy_from_slice(&SCM_RIGHTS.to_le_bytes());
            for (i, fd) in ctl.fds[..ctl.n].iter().enumerate() {
                c[12 + 4 * i..16 + 4 * i].copy_from_slice(&fd.to_le_bytes());
            }
            wr(m, msg.control, &c[..len])?;
            cmsg_space(4 * ctl.n)
        } else {
            0
        };
        wr(m, header + 40, &(clen as u32).to_le_bytes())?;
        wr(m, header + 44, &ctl.flags.to_le_bytes())?;
        Ok(())
    }

    fn fcntl<Fs: Files>(&mut self, files: &mut Fs, p: &mut Proc, a: [u64; 6]) -> F<u64> {
        let fd = a[0] as i32;
        let e = p.fdt.get(fd)?;
        match a[1] {
            F_GETFD => Ok(if e.cloexec { FD_CLOEXEC } else { 0 }),
            F_SETFD => {
                p.fdt.set_cloexec(fd, a[2] & FD_CLOEXEC != 0)?;
                Ok(0)
            }
            F_DUPFD | F_DUPFD_CLOEXEC => {
                if p.fdt.free() == 0 {
                    return Err(EMFILE.into());
                }
                let o = self.retain(files, e.obj)?;
                match p.fdt.install(o, a[1] == F_DUPFD_CLOEXEC, a[2] as i32) {
                    Ok(n) => Ok(n as u64),
                    Err(err) => {
                        self.release(files, o);
                        Err(err.into())
                    }
                }
            }
            F_GETFL | F_SETFL => {
                let Obj::Sock(s) = e.obj else {
                    return Err(E::Unsupported("fcntl_file").into());
                };
                if a[1] == F_GETFL {
                    let nb = self.net.nonblock(s)?;
                    Ok(O_RDWR | if nb { O_NONBLOCK } else { 0 })
                } else {
                    self.net.set_nonblock(s, a[2] & O_NONBLOCK != 0)?;
                    Ok(0)
                }
            }
            _ => Err(E::Unsupported("fcntl_cmd").into()),
        }
    }

    fn sysctl<M: UserMem>(&mut self, m: &mut M, a: [u64; 6]) -> F<u64> {
        let (namep, namelen, oldp, oldlenp, newp, newlen) = (a[0], a[1], a[2], a[3], a[4], a[5]);
        if !(2..=12).contains(&namelen) {
            return Err(EINVAL.into());
        }
        let mut name = [0i32; 12];
        for (i, v) in name.iter_mut().enumerate().take(namelen as usize) {
            *v = rd_u32(m, namep + 4 * i as u64)? as i32;
        }
        let name = &name[..namelen as usize];
        if name[0] != CTL_NET || name[1] != PF_ROUTE {
            return Err(E::Unsupported("sysctl").into());
        }
        if newp != 0 || newlen != 0 {
            return Err(EPERM.into());
        }
        let ifs = &self.net.ifs;
        if oldp == 0 {
            let n = ifs.sysctl(&name[2..], None)?;
            if oldlenp != 0 {
                wr(m, oldlenp, &(n as u64).to_le_bytes())?;
            }
            return Ok(0);
        }
        if oldlenp == 0 {
            return Err(EFAULT.into());
        }
        let cap = (rd_u64(m, oldlenp)? as usize).min(IOBUF);
        let n = ifs.sysctl(&name[2..], Some(&mut self.buf[..cap]))?;
        wr(m, oldp, &self.buf[..n])?;
        wr(m, oldlenp, &(n as u64).to_le_bytes())?;
        Ok(0)
    }
}

/// Descriptors installed from received rights, and the message flags.
struct CtlOut {
    n: usize,
    fds: [i32; MAX_RIGHTS],
    flags: i32,
}
