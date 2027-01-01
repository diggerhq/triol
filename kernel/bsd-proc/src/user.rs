//! Copies between a process's user memory and kernel buffers. The router never touches
//! user memory itself: the kernel supplies a [`UserMem`] (A06 address spaces in the
//! kernel; a bounded flat window in the MMU-off QEMU guest; a byte vector in host tests).

use tirol_process::Pid;

/// One process's user memory. Both calls copy all or nothing and return false when any
/// byte of the range is not mapped with the needed access (the call then fails EFAULT).
pub trait UserMem {
    fn read(&mut self, pid: Pid, addr: u64, buf: &mut [u8]) -> bool;
    fn write(&mut self, pid: Pid, addr: u64, src: &[u8]) -> bool;
    /// Whether `len` bytes at `addr` could be written, without writing them.
    fn writable(&mut self, pid: Pid, addr: u64, len: usize) -> bool;
}

/// Why a copy-in stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copy {
    Fault,
    /// The strings or pointers do not fit the router's fixed buffers.
    Capacity,
}

/// Reads the NUL-terminated string at `addr` into `out[at..]`, returning its length
/// without the NUL. The NUL is stored too, so strings can be packed back to back.
pub fn cstr<M: UserMem>(
    m: &mut M,
    pid: Pid,
    addr: u64,
    out: &mut [u8],
    at: usize,
) -> Result<usize, Copy> {
    let mut n = 0;
    loop {
        let i = at + n;
        if i >= out.len() {
            return Err(Copy::Capacity);
        }
        let a = addr.checked_add(n as u64).ok_or(Copy::Fault)?;
        let mut b = [0u8];
        if !m.read(pid, a, &mut b) {
            return Err(Copy::Fault);
        }
        out[i] = b[0];
        if b[0] == 0 {
            return Ok(n);
        }
        n += 1;
    }
}

/// Reads a NULL-terminated array of user pointers at `addr` (NULL `addr` is empty).
/// Returns how many pointers came before the NULL.
pub fn ptrs<M: UserMem>(m: &mut M, pid: Pid, addr: u64, out: &mut [u64]) -> Result<usize, Copy> {
    if addr == 0 {
        return Ok(0);
    }
    for i in 0.. {
        let a = addr.checked_add(8 * i as u64).ok_or(Copy::Fault)?;
        let mut b = [0u8; 8];
        if !m.read(pid, a, &mut b) {
            return Err(Copy::Fault);
        }
        let p = u64::from_le_bytes(b);
        if p == 0 {
            return Ok(i);
        }
        if i == out.len() {
            return Err(Copy::Capacity);
        }
        out[i] = p;
    }
    unreachable!()
}

/// Strings pointed to by `argv` and `envp`, packed into one buffer.
pub struct Strings {
    buf: [u8; STR_CAP],
    /// (start, len) of each argv string then each envp string.
    at: [(u16, u16); MAX_STRS],
    argc: usize,
    envc: usize,
}

/// Bytes of argv + envp strings one call can carry (F06 keeps 1024 per process).
pub const STR_CAP: usize = 2048;
/// argv + envp entries one call can carry (K11 takes 64 argv entries).
pub const MAX_STRS: usize = 64;

impl Strings {
    pub fn copy<M: UserMem>(m: &mut M, pid: Pid, argv: u64, envp: u64) -> Result<Strings, Copy> {
        let mut s = Strings {
            buf: [0; STR_CAP],
            at: [(0, 0); MAX_STRS],
            argc: 0,
            envc: 0,
        };
        let mut p = [0u64; MAX_STRS];
        let argc = ptrs(m, pid, argv, &mut p)?;
        let envc = ptrs(m, pid, envp, &mut p[argc..])?;
        let mut used = 0;
        for (i, a) in p[..argc + envc].iter().enumerate() {
            let n = cstr(m, pid, *a, &mut s.buf, used)?;
            s.at[i] = (used as u16, n as u16);
            used += n + 1;
        }
        s.argc = argc;
        s.envc = envc;
        Ok(s)
    }

    fn get(&self, i: usize) -> &[u8] {
        let (a, n) = self.at[i];
        &self.buf[a as usize..a as usize + n as usize]
    }

    /// Fills `argv` and `envp` slices (each at least `MAX_STRS` long) and returns them.
    pub fn split<'a>(
        &'a self,
        out: &'a mut [&'a [u8]; MAX_STRS],
    ) -> (&'a [&'a [u8]], &'a [&'a [u8]]) {
        for (i, o) in out.iter_mut().enumerate().take(self.argc + self.envc) {
            *o = self.get(i);
        }
        let out: &'a [&'a [u8]; MAX_STRS] = out;
        let (a, e) = out.split_at(self.argc);
        (a, &e[..self.envc])
    }
}
