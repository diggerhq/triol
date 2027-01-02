//! Per-task descriptor namespace. K06 owns every guest descriptor, F01
//! descriptors are private handles, including references in transit.
use super::Files;
use tirol_net::{
    abi::{errno::*, nr::*, AF_UNIX, SOCK_STREAM},
    fdt::{Console, Fdt, VfsFiles},
    stack::{Net, Obj},
    sys::{Bsd, Proc, Ret, UserMem},
};
use tirol_network::{mmio::Mmio, virtio_net::VirtioNet, Env, Policy};
use tirol_pthread::dispatch::{setup_dispatch, SetupError};
use tirol_pthread::env::Fault;
use tirol_pthread::process::Process;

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
// Registration uses packed fields, including an unaligned stack hint.
// EL0 is stopped for the entire copy on the single vCPU. These byte copies
// are not a concurrent ulock adapter.
impl tirol_pthread::env::UserMem for Guest {
    fn read_u32(&self, addr: u64) -> Result<u32, Fault> {
        let mut bytes = [0; 4];
        self.copyin(addr, &mut bytes)
            .then(|| u32::from_le_bytes(bytes))
            .ok_or(Fault)
    }
    fn read_u64(&self, addr: u64) -> Result<u64, Fault> {
        let mut bytes = [0; 8];
        self.copyin(addr, &mut bytes)
            .then(|| u64::from_le_bytes(bytes))
            .ok_or(Fault)
    }
    fn write_u32(&mut self, addr: u64, value: u32) -> Result<(), Fault> {
        self.copyout(addr, &value.to_le_bytes())
            .then_some(())
            .ok_or(Fault)
    }
    fn write_u64(&mut self, addr: u64, value: u64) -> Result<(), Fault> {
        self.copyout(addr, &value.to_le_bytes())
            .then_some(())
            .ok_or(Fault)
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
#[path = "queue.rs"]
mod queue;
#[cfg(feature = "worker")]
#[path = "worker.rs"]
mod worker;

pub struct Local {
    #[cfg(feature = "worker")]
    pair: Option<worker::Pair>,
    pthread: Process,
    queues: queue::Queues,
    #[cfg(feature = "display")]
    peer: Option<peer::Peer>,
    bsd: Option<LocalBsd>,
    #[cfg(feature = "display-child")]
    parent: Option<Proc>,
    proc: Proc,
}

impl Local {
    pub const fn new() -> Self {
        Self {
            #[cfg(feature = "worker")]
            pair: None,
            pthread: Process::new(1),
            queues: queue::user_queues(),
            bsd: None,
            #[cfg(feature = "display")]
            peer: None,
            #[cfg(feature = "display-child")]
            parent: None,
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
            13 | 153 | 414 | 199 | 339 | 344 | 346 | 461 | 470 | IOCTL => {
                let e = self
                    .proc
                    .fdt
                    .get(args[1] as i32)
                    .map_err(|_| -i64::from(EBADF))?;
                let Obj::File(h) = e.obj else {
                    return Err(-i64::from(EOPNOTSUPP));
                };
                if h == queue::TAG {
                    return Err(-i64::from(EOPNOTSUPP));
                }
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
    #[cfg(feature = "worker")]
    {
        let Ok(scale) = tirol_commpage::time::timebase(worker::frequency()) else {
            return 1;
        };
        local.queues = queue::Queues::with_filters(scale.numer, scale.denom,
            &[tirol_kevent_ext::abi::EVFILT_USER, tirol_kevent_ext::abi::EVFILT_TIMER]);
    }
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

// K06 file handles (including peer and in-flight rights) index one private
// F01 table. Duplicate the guest-visible entries only, retaining each open
// description. No guest can address the underlying handles directly.
#[cfg(feature = "display-child")]
#[no_mangle]
pub extern "C" fn c05_display_fork(files: &mut Files, pid: i32) -> u32 {
    use tirol_net::fdt::{Files as _, NFD};
    let local = &mut files.unix;
    if local.parent.is_some() {
        return EAGAIN as u32;
    }
    let mut backing = VfsFiles {
        vfs: &mut files.fs,
        kproc: files.proc.as_mut().unwrap(),
        console: Guest,
    };
    let bsd = local.bsd.as_mut().unwrap();
    let mut child = Proc { pid, fdt: Fdt::new() };
    for fd in 0..NFD as i32 {
        let Ok(entry) = local.proc.fdt.get(fd) else { continue };
        let retained = match entry.obj {
            Obj::Sock(s) => bsd.net.retain(s).map(|_| entry.obj),
            Obj::File(h) => queue::Backing(&mut backing).dup(h).map(Obj::File),
        };
        let Ok(obj) = retained else {
            bsd.exit(&mut backing, &mut child);
            return match entry.obj {
                Obj::File(queue::TAG) => EOPNOTSUPP as u32,
                _ => EMFILE as u32,
            };
        };
        // Fresh table, each in-range slot visited exactly once.
        child.fdt.install_at(fd, obj).unwrap();
        child.fdt.set_cloexec(fd, entry.cloexec).unwrap();
    }
    local.parent = Some(core::mem::replace(&mut local.proc, child));
    0
}

#[cfg(feature = "display-child")]
#[no_mangle]
pub extern "C" fn c05_display_resume(files: &mut Files) {
    let local = &mut files.unix;
    let mut backing = VfsFiles {
        vfs: &mut files.fs,
        kproc: files.proc.as_mut().unwrap(),
        console: Guest,
    };
    local.bsd.as_mut().unwrap().exit(&mut backing, &mut local.proc);
    local.proc = local.parent.take().unwrap();
}

// WQOPS_SETUP_DISPATCH registers queue inspection offsets, not workers.
// Keep the values per task. Never retain or dereference a guest pointer.
fn register_dispatch(local: &mut Local, addr: u64, size: u64) -> i64 {
    const EBUSY: i32 = 16;
    match setup_dispatch(local.pthread.wq.dispatch_offsets, addr, size, |at| {
        let mut bytes = [0; 8];
        Guest
            .copyin(at, &mut bytes)
            .then(|| u64::from_le_bytes(bytes))
    }) {
        Ok(offsets) => {
            local.pthread.wq.dispatch_offsets = Some(offsets);
            0
        }
        Err(SetupError::Invalid) => -i64::from(EINVAL),
        Err(SetupError::Fault) => -i64::from(EFAULT),
        Err(SetupError::Busy) => -i64::from(EBUSY),
    }
}

#[no_mangle]
pub extern "C" fn c05_unix(files: &mut Files, nr: u64, regs: &[u64; 8], result: &mut i64) -> i32 {
    if nr == 194 {
        // Darwin getrlimit takes an int. libc may set _RLIMIT_POSIX_FLAG.
        // K06 has one fixed descriptor table, so both rlim_t values agree.
        *result = match regs[0] as u32 {
            8 | 0x1008 => {
                let limit = (tirol_net::fdt::NFD as u64).to_le_bytes();
                let mut pair = [0; 16];
                pair[..8].copy_from_slice(&limit);
                pair[8..].copy_from_slice(&limit);
                if Guest.copyout(regs[1], &pair) {
                    0
                } else {
                    -i64::from(EFAULT)
                }
            }
            _ => -i64::from(EINVAL),
        };
        return 1;
    }
    if nr == tirol_events::abi::SYS_WORKQ_KERNRETURN && regs[0] == 0x400 {
        *result = register_dispatch(&mut files.unix, regs[1], regs[2]);
        return 1;
    }
    if let Some(r) = files.unix.queue_call(nr, regs) {
        *result = r.map(|v| v as i64).unwrap_or_else(|e| -i64::from(e));
        return 1;
    }
    let args: &[u64; 6] = regs[..6].try_into().unwrap();
    if nr == tirol_pthread::abi::sys::BSDTHREAD_REGISTER {
        // C05 has no priority controls. Advertise no optional
        // features. The worker profile routes creation separately.
        *result = files
            .unix
            .pthread
            .register(&mut Guest, *args)
            .map_or_else(|e| -(e as i64), |()| 0);
        return 1;
    }
    if nr == tirol_events::abi::SYS_POLL {
        *result = poll(&files.unix, args).unwrap_or_else(|e| -i64::from(e));
        return 1;
    }
    if !LocalBsd::handles(nr) || nr == SYSCTL {
        return 0;
    }
    let local = &mut files.unix;
    // Follow the live descriptor through K06 and F01. A closed or reused
    // descriptor zero must not consume input from the serial device.
    #[cfg(feature = "display-input")]
    if matches!(nr, READ | READ_NOCANCEL) {
        if let Ok(Obj::File(h)) = local.proc.fdt.get(args[0] as i32).map(|e| e.obj) {
            if matches!(
                files.proc.as_ref().unwrap().slot(h as i32),
                tirol_vfs::Slot::Console(0)
            ) {
                extern "C" {
                    fn c05_serial_read(dst: u64) -> i64;
                }
                *result = match args[2] {
                    0 => 0,
                    n if n > i32::MAX as u64 => -i64::from(EINVAL),
                    // SAFETY: EL0 is stopped. The C bridge validates the
                    // destination before consuming a byte and keeps no pointer.
                    _ => unsafe { c05_serial_read(args[1]) },
                };
                return 1;
            }
        }
    }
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
    *result = match bsd.syscall(
        &mut queue::Backing(&mut backing),
        &mut local.proc,
        &mut Guest,
        nr,
        *args,
        false,
    ) {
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
    match crate::scanout::publish(peer.display.pixels()) {
        Ok(true) => { Guest.write(1, b"C05 RAMFB ready\n"); }
        Ok(false) => {}
        Err(()) => { Guest.write(2, b"C05 RAMFB failed\n"); }
    }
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

// The hub lives for a single scan. EL0 cannot close or reuse an fd during it.
impl tirol_events::events::Files for Local {
    fn probe(&self, fd: i32) -> Option<tirol_events::events::Probe> {
        use tirol_events::events::{Level, Probe};
        let Obj::Sock(s) = self.proc.fdt.get(fd).ok()?.obj else {
            return None;
        };
        let r = self.bsd.as_ref()?.net.unix_ready(s).ok()?;
        Some(Probe {
            file: fd as u64,
            read: Some(Level {
                data: r.readable as i64,
                eof: r.read_eof,
            }),
            write: Some(Level {
                data: r.writable as i64,
                eof: r.write_eof,
            }),
        })
    }
}

fn poll(local: &Local, args: &[u64; 6]) -> Result<i64, i32> {
    use tirol_events::{
        abi::{PollFd, POLLFD_SIZE},
        events::{Hub, Outcome},
    };
    use tirol_net::fdt::NFD;
    let count = args[1] as u32 as usize;
    if count > NFD {
        return Err(EINVAL);
    }
    let mut buf = [0u8; NFD * POLLFD_SIZE];
    let bytes = &mut buf[..count * POLLFD_SIZE];
    if !Guest.copyin(args[0], bytes) {
        return Err(EFAULT);
    }
    let mut entries = [PollFd::default(); NFD];
    let fds = &mut entries[..count];
    for (entry, raw) in fds.iter_mut().zip(bytes.chunks_exact(POLLFD_SIZE)) {
        *entry = PollFd::decode(raw.try_into().unwrap());
        // A live F01 handle is not an invalid socket. Reject unsupported
        // mixed arrays rather than reporting POLLNVAL for an open file.
        if matches!(
            local.proc.fdt.get(entry.fd).map(|e| e.obj),
            Ok(Obj::File(_))
        ) {
            return Err(EOPNOTSUPP);
        }
    }
    let mut hub = Hub::<1, 1, 1, NFD>::new();
    let timeout = args[2] as i32;
    let deadline = (timeout >= 0).then(|| timeout as u64 * 1_000_000);
    let Outcome::Done(n) = hub.poll(local, fds, deadline, 0)? else {
        // No scheduler in this profile. Never invent readiness or a timeout.
        return Err(EAGAIN);
    };
    for (entry, raw) in fds.iter().zip(bytes.chunks_exact_mut(POLLFD_SIZE)) {
        raw.copy_from_slice(&entry.encode());
    }
    if !Guest.copyout(args[0], bytes) {
        return Err(EFAULT);
    }
    Ok(n as i64)
}
