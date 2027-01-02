//! A test world: one socket layer, F01 for files, user memory, and (optionally) F10's
//! in-memory segment with the fixture host behind the stack's NIC.
#![allow(dead_code)]

use tirol_net::abi::nr::*;
use tirol_net::abi::*;
use tirol_net::fdt::{Console, Fdt, VfsFiles};
use tirol_net::stack::Net;
use tirol_net::sys::{Bsd, Proc, Ret, UserMem};
pub mod hub;
use hub::Port;
use tirol_network::fixture::{self, FixtureHost};
use tirol_network::{Env, Policy};

pub struct Mem {
    pub base: u64,
    pub b: Vec<u8>,
    pub top: usize,
    pub deny_write: Option<u64>,
}

impl Mem {
    pub fn new() -> Mem {
        Mem {
            base: 0x1000_0000,
            b: vec![0; 1 << 20],
            top: 0,
            deny_write: None,
        }
    }
    pub fn alloc(&mut self, n: usize) -> u64 {
        let a = self.base + self.top as u64;
        self.top += (n + 15) & !15;
        assert!(self.top <= self.b.len());
        a
    }
    pub fn put(&mut self, d: &[u8]) -> u64 {
        let a = self.alloc(d.len().max(1));
        let o = (a - self.base) as usize;
        self.b[o..o + d.len()].copy_from_slice(d);
        a
    }
    pub fn get(&self, a: u64, n: usize) -> Vec<u8> {
        let o = (a - self.base) as usize;
        self.b[o..o + n].to_vec()
    }
    pub fn u32(&self, a: u64) -> u32 {
        u32::from_le_bytes(self.get(a, 4).try_into().unwrap())
    }
    pub fn i32(&self, a: u64) -> i32 {
        self.u32(a) as i32
    }
    pub fn set(&mut self, a: u64, d: &[u8]) {
        let o = (a - self.base) as usize;
        self.b[o..o + d.len()].copy_from_slice(d);
    }
}

impl UserMem for Mem {
    fn copyin(&self, addr: u64, out: &mut [u8]) -> bool {
        let Some(o) = addr.checked_sub(self.base) else {
            return false;
        };
        let o = o as usize;
        match self.b.get(o..o + out.len()) {
            Some(s) => {
                out.copy_from_slice(s);
                true
            }
            None => false,
        }
    }
    fn copyout(&mut self, addr: u64, data: &[u8]) -> bool {
        if self.deny_write == Some(addr) {
            return false;
        }
        let Some(o) = addr.checked_sub(self.base) else {
            return false;
        };
        let o = o as usize;
        match self.b.get_mut(o..o + data.len()) {
            Some(s) => {
                s.copy_from_slice(data);
                true
            }
            None => false,
        }
    }
}

pub struct TEnv {
    pub t: u64,
    pub fx: Option<FixtureHost<Port>>,
}

impl Env for TEnv {
    fn now(&mut self) -> u64 {
        self.t
    }
    fn idle(&mut self) {
        self.t += 1;
        if let Some(f) = self.fx.as_mut() {
            f.service().unwrap();
        }
    }
}

#[derive(Default)]
pub struct Out(pub Vec<u8>);
impl Console for &mut Out {
    fn write(&mut self, _s: u8, d: &[u8]) {
        self.0.extend_from_slice(d);
    }
}

pub struct World {
    pub bsd: Box<Bsd<Port, TEnv>>,
    pub vfs: Box<tirol_vfs::Vfs>,
    pub kproc: tirol_vfs::Proc,
    pub mem: Mem,
    pub out: Out,
    pub procs: Vec<Proc>,
    pub hub: Option<std::rc::Rc<std::cell::RefCell<hub::Hub>>>,
    /// Calls that blocked, for assertions.
    pub blocks: u32,
}

impl World {
    fn with(policy: Policy, seg: bool) -> World {
        let mut vfs = Box::new(tirol_vfs::Vfs::new());
        let mut kproc = vfs.new_proc();
        tirol_net::dns::install(&mut vfs, &mut kproc, &policy).unwrap();
        let (nic, fx, hub) = if seg {
            let (h, mut p) = hub::new(&[fixture::CLIENT_MAC, fixture::FIXTURE_MAC]);
            let fxp = p.pop().unwrap();
            let me = p.pop().unwrap();
            (Some(me), Some(FixtureHost::new(fxp)), Some(h))
        } else {
            (None, None, None)
        };
        let net = Net::new(policy, nic, TEnv { t: 0, fx }).unwrap();
        let mut w = World {
            bsd: Box::new(Bsd::new(net)),
            vfs,
            kproc,
            mem: Mem::new(),
            out: Out::default(),
            procs: Vec::new(),
            hub,
            blocks: 0,
        };
        w.spawn(100);
        w
    }
    pub fn loopback() -> World {
        World::with(Policy::loopback(), false)
    }
    pub fn segment() -> World {
        World::with(fixture::client_policy(), true)
    }
    pub fn disabled() -> World {
        World::with(Policy::disabled(), false)
    }

    /// A process with the console on 0-2 (handles into the kernel F01 process).
    pub fn spawn(&mut self, pid: i32) -> usize {
        let mut fdt = Fdt::new();
        for i in 0..3 {
            let h = self.vfs.dup(&mut self.kproc, i).unwrap();
            fdt.install_at(i, tirol_net::stack::Obj::File(h as u32))
                .unwrap();
        }
        self.procs.push(Proc { pid, fdt });
        self.procs.len() - 1
    }

    /// One call, no retry.
    pub fn call1(&mut self, p: usize, nr: u64, a: &[u64], expired: bool) -> Ret {
        let mut args = [0u64; 6];
        args[..a.len()].copy_from_slice(a);
        let mut files = VfsFiles {
            vfs: &mut self.vfs,
            kproc: &mut self.kproc,
            console: &mut self.out,
        };
        self.bsd.syscall(
            &mut files,
            &mut self.procs[p],
            &mut self.mem,
            nr,
            args,
            expired,
        )
    }

    /// A call that may block: idle (running the fixture) and retry, as a scheduler would;
    /// after `patience` retries the timeout is taken to have passed.
    pub fn call(&mut self, p: usize, nr: u64, a: &[u64]) -> Ret {
        let mut expired = false;
        for i in 0..200 {
            match self.call1(p, nr, a, expired) {
                Ret::Block { timeout_us } => {
                    self.blocks += 1;
                    self.bsd.net.env.idle();
                    if timeout_us != 0 && i >= 50 {
                        expired = true;
                    }
                }
                r => return r,
            }
        }
        panic!("call {nr} blocked forever");
    }

    pub fn ok(&mut self, p: usize, nr: u64, a: &[u64]) -> u64 {
        match self.call(p, nr, a) {
            Ret::Ok(v) => v,
            r => panic!("call {nr} {a:x?}: {r:?}"),
        }
    }

    pub fn close_proc(&mut self, p: usize) {
        let mut files = VfsFiles {
            vfs: &mut self.vfs,
            kproc: &mut self.kproc,
            console: &mut self.out,
        };
        self.bsd.exit(&mut files, &mut self.procs[p]);
    }

    // --- libc-shaped helpers --------------------------------------------------------

    pub fn socket(&mut self, p: usize, d: i32, t: i32) -> i32 {
        self.ok(p, SOCKET, &[d as u64, t as u64, 0]) as i32
    }
    pub fn socketpair(&mut self, p: usize, t: i32) -> (i32, i32) {
        let sv = self.mem.alloc(8);
        self.ok(p, SOCKETPAIR, &[AF_UNIX as u64, t as u64, 0, sv]);
        (self.mem.i32(sv), self.mem.i32(sv + 4))
    }
    pub fn bind(&mut self, p: usize, fd: i32, sa: &[u8]) -> Ret {
        let a = self.mem.put(sa);
        self.call(p, BIND, &[fd as u64, a, sa.len() as u64])
    }
    pub fn connect(&mut self, p: usize, fd: i32, sa: &[u8]) -> Ret {
        let a = self.mem.put(sa);
        self.call(p, CONNECT, &[fd as u64, a, sa.len() as u64])
    }
    pub fn listen(&mut self, p: usize, fd: i32) {
        self.ok(p, LISTEN, &[fd as u64, 5]);
    }
    pub fn accept(&mut self, p: usize, fd: i32) -> (i32, Vec<u8>) {
        let sa = self.mem.alloc(128);
        let len = self.mem.put(&128u32.to_le_bytes());
        let c = self.ok(p, ACCEPT, &[fd as u64, sa, len]) as i32;
        let n = self.mem.u32(len) as usize;
        (c, self.mem.get(sa, n))
    }
    pub fn name(&mut self, p: usize, nr: u64, fd: i32) -> Vec<u8> {
        let sa = self.mem.alloc(128);
        let len = self.mem.put(&128u32.to_le_bytes());
        self.ok(p, nr, &[fd as u64, sa, len]);
        let n = self.mem.u32(len) as usize;
        self.mem.get(sa, n)
    }
    pub fn write(&mut self, p: usize, fd: i32, d: &[u8]) -> Ret {
        let a = self.mem.put(d);
        self.call(p, WRITE, &[fd as u64, a, d.len() as u64])
    }
    pub fn send(&mut self, p: usize, fd: i32, d: &[u8], flags: i32) -> Ret {
        let a = self.mem.put(d);
        self.call(
            p,
            SENDTO,
            &[fd as u64, a, d.len() as u64, flags as u64, 0, 0],
        )
    }
    pub fn sendto(&mut self, p: usize, fd: i32, d: &[u8], sa: &[u8]) -> Ret {
        let a = self.mem.put(d);
        let s = self.mem.put(sa);
        self.call(
            p,
            SENDTO,
            &[fd as u64, a, d.len() as u64, 0, s, sa.len() as u64],
        )
    }
    pub fn read(&mut self, p: usize, fd: i32, n: usize) -> Result<Vec<u8>, Ret> {
        let a = self.mem.alloc(n);
        match self.call(p, READ, &[fd as u64, a, n as u64]) {
            Ret::Ok(k) => Ok(self.mem.get(a, k as usize)),
            r => Err(r),
        }
    }
    pub fn recvfrom(
        &mut self,
        p: usize,
        fd: i32,
        n: usize,
        flags: i32,
    ) -> Result<(Vec<u8>, Vec<u8>), Ret> {
        let a = self.mem.alloc(n);
        let sa = self.mem.alloc(128);
        let len = self.mem.put(&128u32.to_le_bytes());
        match self.call(
            p,
            RECVFROM,
            &[fd as u64, a, n as u64, flags as u64, sa, len],
        ) {
            Ret::Ok(k) => {
                let sl = self.mem.u32(len) as usize;
                Ok((self.mem.get(a, k as usize), self.mem.get(sa, sl)))
            }
            r => Err(r),
        }
    }
    pub fn setopt(&mut self, p: usize, fd: i32, level: i32, name: i32, v: i32) {
        let a = self.mem.put(&v.to_le_bytes());
        self.ok(p, SETSOCKOPT, &[fd as u64, level as u64, name as u64, a, 4]);
    }
    pub fn getopt(&mut self, p: usize, fd: i32, level: i32, name: i32) -> i32 {
        let a = self.mem.alloc(16);
        let len = self.mem.put(&4u32.to_le_bytes());
        self.ok(
            p,
            GETSOCKOPT,
            &[fd as u64, level as u64, name as u64, a, len],
        );
        self.mem.i32(a)
    }
    pub fn close(&mut self, p: usize, fd: i32) {
        self.ok(p, CLOSE, &[fd as u64]);
    }

    /// sendmsg with data and SCM_RIGHTS `fds`.
    pub fn sendmsg(&mut self, p: usize, fd: i32, d: &[u8], fds: &[i32]) -> Ret {
        let data = self.mem.put(d);
        let iov = self
            .mem
            .put(&[data.to_le_bytes(), (d.len() as u64).to_le_bytes()].concat());
        let mut ctl = Vec::new();
        if !fds.is_empty() {
            ctl.extend_from_slice(&(cmsg_len(4 * fds.len()) as u32).to_le_bytes());
            ctl.extend_from_slice(&SOL_SOCKET.to_le_bytes());
            ctl.extend_from_slice(&SCM_RIGHTS.to_le_bytes());
            for f in fds {
                ctl.extend_from_slice(&f.to_le_bytes());
            }
        }
        let c = if ctl.is_empty() {
            0
        } else {
            self.mem.put(&ctl)
        };
        let msg = msghdr(0, 0, iov, 1, c, ctl.len());
        let m = self.mem.put(&msg);
        self.call(p, SENDMSG, &[fd as u64, m, 0])
    }

    /// recvmsg with room for `nfd` descriptors: (data, fds, msg_flags).
    pub fn recvmsg(
        &mut self,
        p: usize,
        fd: i32,
        n: usize,
        nfd: usize,
    ) -> Result<(Vec<u8>, Vec<i32>, i32), Ret> {
        let data = self.mem.alloc(n);
        let iov = self
            .mem
            .put(&[data.to_le_bytes(), (n as u64).to_le_bytes()].concat());
        let clen = if nfd == 0 { 0 } else { cmsg_space(4 * nfd) };
        let c = self.mem.alloc(clen.max(1));
        let msg = msghdr(0, 0, iov, 1, if clen == 0 { 0 } else { c }, clen);
        let m = self.mem.put(&msg);
        match self.call(p, RECVMSG, &[fd as u64, m, 0]) {
            Ret::Ok(k) => {
                let got = self.mem.u32(m + 40) as usize;
                let flags = self.mem.i32(m + 44);
                let mut fds = Vec::new();
                if got > 0 {
                    let cl = self.mem.u32(c) as usize;
                    assert_eq!(self.mem.i32(c + 4), SOL_SOCKET);
                    assert_eq!(self.mem.i32(c + 8), SCM_RIGHTS);
                    for i in 0..(cl - CMSGHDR_LEN) / 4 {
                        fds.push(self.mem.i32(c + 12 + 4 * i as u64));
                    }
                }
                Ok((self.mem.get(data, k as usize), fds, flags))
            }
            r => Err(r),
        }
    }
}

pub fn msghdr(name: u64, namelen: u32, iov: u64, iovlen: i32, ctl: u64, ctllen: usize) -> Vec<u8> {
    let mut m = vec![0u8; MSGHDR_LEN];
    m[0..8].copy_from_slice(&name.to_le_bytes());
    m[8..12].copy_from_slice(&namelen.to_le_bytes());
    m[16..24].copy_from_slice(&iov.to_le_bytes());
    m[24..28].copy_from_slice(&iovlen.to_le_bytes());
    m[32..40].copy_from_slice(&ctl.to_le_bytes());
    m[40..44].copy_from_slice(&(ctllen as u32).to_le_bytes());
    m
}

pub fn sin(ip: [u8; 4], port: u16) -> Vec<u8> {
    let mut s = vec![0u8; 16];
    s[0] = 16;
    s[1] = AF_INET as u8;
    s[2..4].copy_from_slice(&port.to_be_bytes());
    s[4..8].copy_from_slice(&ip);
    s
}

pub fn sin6(ip: [u8; 16], port: u16) -> Vec<u8> {
    let mut s = vec![0u8; 28];
    s[0] = 28;
    s[1] = AF_INET6 as u8;
    s[2..4].copy_from_slice(&port.to_be_bytes());
    s[8..24].copy_from_slice(&ip);
    s
}

pub fn sun(path: &str) -> Vec<u8> {
    let mut s = vec![0u8; 2 + path.len() + 1];
    s[0] = s.len() as u8;
    s[1] = AF_UNIX as u8;
    s[2..2 + path.len()].copy_from_slice(path.as_bytes());
    s
}

pub fn port_of(sa: &[u8]) -> u16 {
    u16::from_be_bytes([sa[2], sa[3]])
}

impl World {
    /// open(2) of an F01 file into process `p`'s table.
    pub fn open(&mut self, p: usize, path: &str, flags: u32) -> i32 {
        let mut files = VfsFiles {
            vfs: &mut self.vfs,
            kproc: &mut self.kproc,
            console: &mut self.out,
        };
        let h = files.open(path.as_bytes(), flags, 0o644).unwrap();
        self.procs[p]
            .fdt
            .install(tirol_net::stack::Obj::File(h), false, 0)
            .unwrap()
    }
}
