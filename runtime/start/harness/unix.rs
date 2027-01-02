//! Single-task descriptor namespace. K06 owns every guest descriptor, F01
//! descriptors are private handles, including references in transit.
use super::Files;
use tirol_net::{
    abi::{errno::*, nr::*, AF_UNIX, SOCK_STREAM},
    fdt::{Console, Fdt, VfsFiles},
    stack::{Net, Obj},
    sys::{Bsd, Proc, Ret, UserMem},
};
use tirol_network::{mmio::Mmio, virtio_net::VirtioNet, Env, Policy};

type LocalBsd = Bsd<VirtioNet<Mmio>, Clock>;

struct Clock;
impl Env for Clock {
    fn now(&mut self) -> u64 {
        let (count, freq): (u64, u64);
        // SAFETY: EL1 only reads the architectural counter and frequency.
        unsafe {
            core::arch::asm!("mrs {}, cntpct_el0", "mrs {}, cntfrq_el0", out(reg) count, out(reg) freq,
                             options(nostack, nomem, preserves_flags));
        }
        count / (freq / 1000).max(1)
    }
    fn idle(&mut self) {
        core::hint::spin_loop();
    }
}

extern "C" {
    fn c05_copyin(src: u64, dst: *mut u8, len: usize) -> u32;
    fn c05_copyout(dst: u64, src: *const u8, len: usize) -> u32;
    fn c05_console(data: *const u8, len: usize);
}

struct Guest;
impl UserMem for Guest {
    fn copyin(&self, addr: u64, out: &mut [u8]) -> bool {
        // SAFETY: EL0 is stopped. C checks every source page before writing
        // the borrowed destination slice and retains neither pointer.
        out.is_empty() || unsafe { c05_copyin(addr, out.as_mut_ptr(), out.len()) == 0 }
    }
    fn copyout(&mut self, addr: u64, data: &[u8]) -> bool {
        // SAFETY: C checks write permission and consumes the slice synchronously.
        data.is_empty() || unsafe { c05_copyout(addr, data.as_ptr(), data.len()) == 0 }
    }
}
impl Console for Guest {
    fn write(&mut self, _: u8, data: &[u8]) {
        // SAFETY: the serial writer consumes exactly this slice before returning.
        unsafe { c05_console(data.as_ptr(), data.len()) }
    }
}

#[cfg(feature = "display")]
#[path = "peer.rs"]
mod peer;
pub struct Local {
    #[cfg(feature = "display")]
    peer: Option<peer::Peer>,
    bsd: Option<LocalBsd>,
    proc: Proc,
}

impl Local {
    pub const fn new() -> Self {
        Self {
            bsd: None,
            #[cfg(feature = "display")]
            peer: None,
            proc: Proc {
                pid: 0,
                fdt: Fdt::new(),
            },
        }
    }

    pub fn translate(&self, mut args: [u64; 6]) -> Result<[u64; 6], i64> {
        match args[0] {
            5 | 398 if self.proc.fdt.free() == 0 => return Err(-i64::from(EMFILE)),
            470 if args[1] as i32 == tirol_vfs::consts::AT_FDCWD => (),
            13 | 199 | 339 | 344 | 461 | 470 | IOCTL => {
                let e = self
                    .proc
                    .fdt
                    .get(args[1] as i32)
                    .map_err(|_| -i64::from(EBADF))?;
                let Obj::File(h) = e.obj else {
                    return Err(-i64::from(EOPNOTSUPP));
                };
                args[1] = u64::from(h);
            }
            _ => (),
        }
        Ok(args)
    }

    pub fn install_file(&mut self, h: u32, cloexec: bool) -> i64 {
        // translate checked capacity before open. No other task can allocate here.
        self.proc
            .fdt
            .install(Obj::File(h), cloexec, 0)
            .map(i64::from)
            .unwrap_or(-i64::from(EMFILE))
    }
}

#[no_mangle]
pub extern "C" fn c05_unix_init(files: &mut Files, pid: i32) -> u32 {
    let (fs, p) = files.task();
    if fs
        .mkdir(p, tirol_vfs::consts::AT_FDCWD, b"/tmp", 0o777)
        .is_err()
    {
        return 1;
    }
    let local = &mut files.unix;
    let Ok(net) = Net::new(Policy::disabled(), None, Clock) else {
        return 1;
    };
    local.bsd = Some(Bsd::new(net));
    local.proc.pid = pid;
    for fd in 0..3 {
        if local.install_file(fd, false) != i64::from(fd) {
            return 1;
        }
    }
    #[cfg(feature = "display")]
    {
        let mut backing = VfsFiles {
            vfs: &mut files.fs,
            kproc: files.proc.as_mut().unwrap(),
            console: Guest,
        };
        let Ok(peer) = peer::Peer::new(local.bsd.as_mut().unwrap(), &mut backing) else {
            return 1;
        };
        local.peer = Some(peer);
    }
    0
}

#[no_mangle]
pub extern "C" fn c05_unix(files: &mut Files, nr: u64, args: &[u64; 6], result: &mut i64) -> i32 {
    if !LocalBsd::handles(nr) || nr == SYSCTL {
        return 0;
    }
    let local = &mut files.unix;
    if nr == IOCTL
        && matches!(
            local.proc.fdt.get(args[0] as i32).map(|e| e.obj),
            Ok(Obj::File(_))
        )
    {
        return 0;
    }
    if matches!(nr, SOCKET | SOCKETPAIR) {
        if args[0] as i32 != AF_UNIX {
            *result = -i64::from(EAFNOSUPPORT);
            return 1;
        }
        if args[1] as i32 != SOCK_STREAM {
            *result = -i64::from(EPROTONOSUPPORT);
            return 1;
        }
    }
    let mut backing = VfsFiles {
        vfs: &mut files.fs,
        kproc: files.proc.as_mut().unwrap(),
        console: Guest,
    };
    let bsd = local.bsd.as_mut().unwrap();
    *result = match bsd.syscall(&mut backing, &mut local.proc, &mut Guest, nr, *args, false) {
        Ret::Ok(v) => v as i64,
        Ret::Err(e) | Ret::Signal { errno: e, .. } => -i64::from(e),
        Ret::Block { .. } => -i64::from(EAGAIN),
        Ret::Unsupported(_) => -i64::from(ENOSYS),
    };
    #[cfg(feature = "display")]
    if let Some(peer) = &mut local.peer {
        if peer.pump(bsd, &mut backing).is_err() {
            Guest.write(2, b"C05 DISPLAY transport error\n");
            local.peer = None;
        }
    }
    1
}

#[cfg(feature = "display")]
#[no_mangle]
pub extern "C" fn c05_readback(files: &Files) {
    let Some(peer) = &files.unix.peer else { return };
    let hash = peer
        .display
        .pixels()
        .iter()
        .fold(0xcbf29ce484222325u64, |h, &byte| {
            (h ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
    let line = alloc::format!(
        "C05 DISPLAY mapped={} hash={hash:016x}\n",
        u8::from(peer.display.mapped())
    );
    Guest.write(1, line.as_bytes());
}
