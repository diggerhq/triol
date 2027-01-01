//! `proc_info(2)` subset: `proc_listpids` (callnum 1) and `proc_pidinfo` (callnum 2) for
//! `PROC_PIDTBSDINFO`, `PROC_PIDT_SHORTBSDINFO` and `PROC_PIDPATHINFO`.
//!
//! Records are written field by field in little-endian order at the offsets of xnu's
//! `struct proc_bsdinfo` (136 bytes) and `struct proc_bsdshortinfo` (64 bytes) from
//! `bsd/sys/proc_info.h` (xnu-12377.1.9, APSL-2.0: interface facts). The rules (zombie
//! lookup, buffer checks, same-user check, list order) restate `bsd/kern/proc_info.c`.

use crate::errno::{err, Errno, Error, Result};
use crate::{Lifecycle, PState, Pid, Spawner, MAXCOMLEN, MAX_PROCS};

pub const PROC_ALL_PIDS: u32 = 1;
pub const PROC_PGRP_ONLY: u32 = 2;
pub const PROC_TTY_ONLY: u32 = 3;
pub const PROC_UID_ONLY: u32 = 4;
pub const PROC_RUID_ONLY: u32 = 5;
pub const PROC_PPID_ONLY: u32 = 6;

pub const PROC_PIDTBSDINFO: i32 = 3;
pub const PROC_PIDPATHINFO: i32 = 11;
pub const PROC_PIDT_SHORTBSDINFO: i32 = 13;
pub const PROC_PIDTBSDINFO_SIZE: usize = 136;
pub const PROC_PIDT_SHORTBSDINFO_SIZE: usize = 64;
pub const MAXPATHLEN: usize = 1024;
pub const PROC_PIDPATHINFO_MAXSIZE: usize = 4 * MAXPATHLEN;

pub const SRUN: u32 = 2;
pub const SZOMB: u32 = 5;

pub const PROC_FLAG_INEXIT: u32 = 0x4;
pub const PROC_FLAG_LP64: u32 = 0x10;
pub const PROC_FLAG_SLEADER: u32 = 0x20;
pub const PROC_FLAG_EXEC: u32 = 0x4000;
/// `NODEV`: no controlling terminal.
pub const NODEV: u32 = 0xffff_ffff;

fn put32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn put64(b: &mut [u8], off: usize, v: u64) {
    b[off..off + 8].copy_from_slice(&v.to_le_bytes());
}

impl Spawner {
    /// `proc_listpids`. `buf` `None` is a NULL buffer: the size estimate
    /// `(nprocs + 20) * 4`. Otherwise fills pids (little-endian `int`) and returns the
    /// bytes written. Order: `allproc` (newest first), then `zombproc` (latest exit first).
    pub fn proc_listpids<L: Lifecycle>(
        &mut self,
        lc: &L,
        kind: u32,
        typeinfo: u32,
        buf: Option<&mut [u8]>,
    ) -> Result<usize> {
        self.sync(lc);
        let nprocs = self.ents.iter().filter(|e| e.pid != 0).count();
        let Some(buf) = buf else {
            return Ok((nprocs + 20) * 4);
        };
        if buf.len() < 4 {
            return err(Errno::ENOMEM);
        }
        let numprocs = (nprocs + 20).min(buf.len() / 4);
        let mut order = [0usize; MAX_PROCS];
        let mut k = 0;
        for (i, e) in self.ents.iter().enumerate() {
            if e.pid != 0 {
                order[k] = i;
                k += 1;
            }
        }
        // Live first (zseq 0), newest first; then zombies, latest exit first.
        order[..k].sort_unstable_by_key(|i| {
            let e = &self.ents[*i];
            (
                e.zseq != 0,
                core::cmp::Reverse(if e.zseq != 0 { e.zseq } else { e.seq }),
            )
        });
        let mut n = 0;
        for i in &order[..k] {
            let e = &self.ents[*i];
            let keep = match kind {
                PROC_ALL_PIDS => true,
                PROC_PGRP_ONLY => e.pgid as u32 == typeinfo,
                PROC_PPID_ONLY => lc.ppid(e.pid).map(|p| p as u32) == Some(typeinfo),
                PROC_UID_ONLY => e.cred.uid == typeinfo,
                PROC_RUID_ONLY => e.cred.ruid == typeinfo,
                // No process has a controlling terminal yet; other types match nothing.
                _ => false,
            };
            if keep {
                put32(buf, n * 4, e.pid as u32);
                n += 1;
            }
            if n >= numprocs {
                break;
            }
        }
        Ok(n * 4)
    }

    /// `proc_pidinfo` called by `caller`. Returns the syscall's value (bytes of the record;
    /// 0 for `PROC_PIDPATHINFO`, whose length libproc takes with `strlen`).
    pub fn proc_pidinfo<L: Lifecycle>(
        &mut self,
        lc: &L,
        caller: Pid,
        pid: Pid,
        flavor: i32,
        arg: u64,
        buf: &mut [u8],
    ) -> Result<usize> {
        self.sync(lc);
        let size = match flavor {
            PROC_PIDTBSDINFO => PROC_PIDTBSDINFO_SIZE,
            PROC_PIDT_SHORTBSDINFO => PROC_PIDT_SHORTBSDINFO_SIZE,
            PROC_PIDPATHINFO => MAXPATHLEN,
            _ => return Err(Error::Unsupported("pidinfo_flavor")),
        };
        if pid == 0 {
            return Err(Error::Unsupported("pidinfo_kernel_task"));
        }
        if flavor == PROC_PIDPATHINFO && buf.len() > PROC_PIDPATHINFO_MAXSIZE {
            return err(Errno::EOVERFLOW);
        }
        if buf.len() < size {
            return err(Errno::ENOMEM);
        }
        let st = lc.state(pid);
        let findzomb = arg != 0 && flavor != PROC_PIDPATHINFO;
        let i = match (st, self.slot(pid)) {
            (PState::Live, Some(i)) => i,
            (PState::Zombie(_), Some(i)) if findzomb => i,
            _ => return err(Errno::ESRCH),
        };
        // proc_security_policy CHECK_SAME_USER: only the full record is checked.
        if flavor == PROC_PIDTBSDINFO {
            let c = self.cred(caller).ok_or(Error::Errno(Errno::ESRCH))?;
            if c.uid != 0 && c.uid != self.ents[i].cred.uid {
                return err(Errno::EPERM);
            }
        }
        let e = &self.ents[i];
        let zombie = !matches!(st, PState::Live);
        let (status, xstatus) = match st {
            PState::Zombie(w) => (SZOMB, w as u32),
            _ => (SRUN, 0),
        };
        let mut flags = PROC_FLAG_LP64;
        if e.exec {
            flags |= PROC_FLAG_EXEC;
        }
        if zombie {
            flags |= PROC_FLAG_INEXIT;
        }
        let ppid = lc.ppid(pid).unwrap_or(0) as u32;
        let c = e.cred;
        // p_comm keeps MAXCOMLEN bytes and the copy ends with a NUL at MAXCOMLEN - 1;
        // p_name keeps 2 * MAXCOMLEN and ends with a NUL at 2 * MAXCOMLEN - 1.
        let name = &e.name[..e.name_len as usize];
        let comm_n = name.len().min(MAXCOMLEN - 1);
        let name_n = name.len().min(2 * MAXCOMLEN - 1);
        match flavor {
            PROC_PIDTBSDINFO => {
                if e.sid == e.pid {
                    flags |= PROC_FLAG_SLEADER;
                }
                let b = &mut buf[..size];
                b.fill(0);
                put32(b, 0, flags);
                put32(b, 4, status);
                put32(b, 8, xstatus);
                put32(b, 12, pid as u32);
                put32(b, 16, ppid);
                for (k, v) in [c.uid, c.gid, c.ruid, c.rgid, c.svuid, c.svgid]
                    .into_iter()
                    .enumerate()
                {
                    put32(b, 20 + 4 * k, v);
                }
                // rfu_1 at 44
                b[48..48 + comm_n].copy_from_slice(&name[..comm_n]);
                b[64..64 + name_n].copy_from_slice(&name[..name_n]);
                put32(b, 96, if zombie { 0 } else { lc.fd_limit() as u32 });
                put32(b, 100, e.pgid as u32);
                put32(b, 104, self.jobc(lc, e.pgid, e.sid));
                put32(b, 108, NODEV);
                put32(b, 112, 0);
                put32(b, 116, 0); // nice
                put64(b, 120, e.start.0);
                put64(b, 128, e.start.1);
                Ok(size)
            }
            PROC_PIDT_SHORTBSDINFO => {
                let b = &mut buf[..size];
                b.fill(0);
                put32(b, 0, pid as u32);
                put32(b, 4, ppid);
                put32(b, 8, e.pgid as u32);
                put32(b, 12, status);
                b[16..16 + comm_n].copy_from_slice(&name[..comm_n]);
                put32(b, 32, flags);
                for (k, v) in [c.uid, c.gid, c.ruid, c.rgid, c.svuid, c.svgid]
                    .into_iter()
                    .enumerate()
                {
                    put32(b, 36 + 4 * k, v);
                }
                Ok(size)
            }
            _ => {
                // copyout of the whole buffer: the path, then zeros.
                let p = &e.path[..e.path_len as usize];
                if p.len() >= buf.len() {
                    return err(Errno::ENOSPC);
                }
                buf.fill(0);
                buf[..p.len()].copy_from_slice(p);
                Ok(0)
            }
        }
    }

    /// `pg_jobc`: live members of the group whose parent is in another group of the same
    /// session (xnu `fixjobc`).
    fn jobc<L: Lifecycle>(&self, lc: &L, pgid: Pid, sid: Pid) -> u32 {
        let mut n = 0;
        for m in self.ents.iter().filter(|m| m.pid != 0 && m.pgid == pgid) {
            if lc.state(m.pid) != PState::Live {
                continue;
            }
            let parent = lc.ppid(m.pid).and_then(|p| self.slot(p));
            if let Some(pi) = parent {
                let p = &self.ents[pi];
                if p.pgid != pgid && p.sid == sid {
                    n += 1;
                }
            }
        }
        n
    }
}
