//! K04 objects keyed by live F01 open descriptions, never by a guest fd.
//! All guest tasks share the description pool but resolve their own names.
use super::Files;
use tirol_kevent_ext::{
    abi::{errno::*, Kev, EVFILT_MACHPORT, EVFILT_USER, KEVENT_FLAG_WORKQ, SYS_KEVENT_QOS},
    calls::{self, Sys},
    engine::{self, Engine, Ports, Probe, Rcv, Target},
};
use tirol_vfs::{consts::MAX_OPEN, Error, Slot};

const PER_PROCESS: usize = 8;
pub(super) type Queues = Engine<MAX_OPEN, 64, 2>;

pub(super) const fn new() -> Queues {
    Queues::with_filters(1, 1, &[EVFILT_USER, EVFILT_MACHPORT])
}

#[no_mangle]
pub extern "C" fn c05_kqueue(files: &mut Files) -> i64 {
    let (fs, proc) = files.task();
    let (fd, key) = match fs.kqueue(proc, PER_PROCESS) {
        Ok(pair) => pair,
        Err(Error::Errno(e)) => return -i64::from(e.code()),
        Err(_) => return -78,
    };
    if let Err(e) = files.queues.kqueue(i32::from(key)) {
        let (fs, proc) = files.task();
        let _ = fs.close(proc, fd);
        return -i64::from(e);
    }
    i64::from(fd)
}

// Called after close, dup2, exec and exit, before another guest allocation.
// Aliases retain the K04 object until the final reference goes away.
#[no_mangle]
pub extern "C" fn c05_reap_kqueues(files: &mut Files) {
    for key in 0..MAX_OPEN as u16 {
        let id = i32::from(key);
        if !files.fs.is_kqueue(key) && files.queues.exists(Target::Fd(id)) {
            files.queues.fd_closed(id, &mut |_| {});
        }
    }
}

struct Memory;
extern "C" {
    fn c05_copyin(src: u64, dst: *mut u8, len: usize) -> u32;
    fn c05_copyout(dst: u64, src: *const u8, len: usize) -> u32;
}
impl calls::UserMem for Memory {
    fn read(&self, addr: u64, dst: &mut [u8]) -> bool {
        // SAFETY: C checks the guest range and fills the slice synchronously.
        unsafe { c05_copyin(addr, dst.as_mut_ptr(), dst.len()) == 0 }
    }
    fn write(&mut self, addr: u64, src: &[u8]) -> bool {
        // SAFETY: C checks writability and retains no reference to the slice.
        unsafe { c05_copyout(addr, src.as_ptr(), src.len()) == 0 }
    }
}

struct NoFiles;
impl engine::Files for NoFiles {
    fn probe(&self, _: i32) -> Option<Probe> {
        None
    }
}
use calls::UserMem;
use tirol_mach::{abi::*, msg, Ipc, MsgErr, TaskId};

extern "C" {
    fn c05_event_writable(addr: u64, size: u64) -> u32;
}

fn writable(addr: u64, size: u64) -> bool {
    // SAFETY: synchronous guest page validation, no pointers retained.
    unsafe { c05_event_writable(addr, size) != 0 }
}

// XNU ipc_pset.c filt_machportprocess, arm64 format-0 AV trailer.
// The guest supports ordinary ports without a context, MAC labels or
// voucher rights. Strict reply has no voucher context to associate.
const LARGE_IDENTITY: u32 = 8;
const STRICT_REPLY: u32 = 0x200;
const AV: u32 = 7 << 24;
const LARGE: u32 = 4;
const AV_SIZE: usize = 68;
const AUDIT_SIZE: usize = 52;
const EXTRA: usize = AV_SIZE - AUDIT_SIZE;

struct Inbox<'a> {
    ipc: &'a mut Ipc,
    task: TaskId,
    addr: u64,
    remaining: u64,
}

impl Ports for Inbox<'_> {
    fn queued(&self, name: u32) -> Option<usize> {
        self.ipc.queued(self.task, name)
    }
    fn notification_data(&self, name: u32, _: usize) -> i64 {
        i64::from(name)
    }
    fn validate_change(&self, c: &Kev) -> Result<(), i32> {
        if c.xflags != 0 || c.ext != [0; 4] || !(c.fflags == 0 || self.accepts_aux(c)) {
            return Err(ENOTSUP);
        }
        let name = u32::try_from(c.ident).map_err(|_| EINVAL)?;
        self.ipc.port_type(self.task, name).map_err(|_| ENOENT)?;
        self.queued(name).ok_or(ENOTSUP)?;
        Ok(())
    }
    fn accepts_aux(&self, c: &Kev) -> bool {
        c.fflags & !STRICT_REPLY == AV | RCV_MSG | LARGE | LARGE_IDENTITY
    }
    fn receive(&mut self, _: u32, _: u64, _: u64, _: bool) -> Rcv {
        unreachable!("only auxiliary Mach receives are registered")
    }
    fn receive_event(&mut self, ev: &mut Kev, _: u64, _: u64, _: u32) {
        let name = ev.ident as u32;
        let capacity = self
            .remaining
            .saturating_sub(EXTRA as u64)
            .min(u32::MAX as u64);
        let mut required = 0;
        let mut used = 0;
        let dest = self.addr;
        let rc = self.ipc.receive_audited_large(
            self.task,
            name,
            capacity as u32,
            &mut required,
            &mut |bytes| {
                // Preserve the queued kernel audit token and sequence.
                // No context or label is installed, policy is ALLOW (0).
                let mut buf = [0u8; msg::MAX_SEND + AV_SIZE];
                let len = bytes.len() + EXTRA;
                let size = bytes.len() - AUDIT_SIZE + 4;
                buf[..bytes.len()].copy_from_slice(bytes);
                buf[size..size + 4].copy_from_slice(&(AV_SIZE as u32).to_le_bytes());
                if !Memory.write(dest, &buf[..len]) {
                    return false;
                }
                used = len as u64;
                true
            },
        );
        match rc {
            Ok(()) => {
                ev.ext[0] = dest;
                ev.ext[1] = used;
                self.addr += used;
                self.remaining -= used;
            }
            Err(MsgErr::Ret(RCV_TOO_LARGE)) => {
                ev.fflags = RCV_TOO_LARGE;
                ev.data = i64::from(name);
                // No trailer was copied on LARGE. libdispatch adds its own.
                ev.ext[1] = u64::from(required);
            }
            Err(MsgErr::Ret(kr)) => ev.fflags = kr,
            Err(_) => ev.fflags = RCV_INVALID_DATA,
        }
    }
}

// Keep the initial capacity and queue identity even if another local
// thread modifies the size word or replaces the numeric descriptor.
#[derive(Clone, Copy)]
pub(crate) struct Blocked {
    pub pending: calls::Pending,
    key: i32,
    size: u64,
}

#[cfg(feature = "child-worker")]
#[no_mangle]
pub extern "C" fn c05_cancel_event(files: &mut Files) {
    if let Some(p) = files
        .workers
        .pair
        .as_mut()
        .and_then(|pair| pair.take_event())
    {
        files.queues.cancel(p.pending.id);
    }
}

// Return negative errno, an event count, or a sentinel outside both ranges.
#[no_mangle]
pub extern "C" fn c05_kevent_qos(
    files: &mut Files,
    ports: &mut super::Ports,
    regs: &[u64; 8],
) -> i64 {
    let mut args = *regs;
    if args[7] as u32 & KEVENT_FLAG_WORKQ != 0 {
        return -i64::from(ENOTSUP);
    }
    let Some((_, _, task)) = ports.thread else {
        return -i64::from(EBADF);
    };
    #[cfg(feature = "child-worker")]
    let pending = files.workers.pair.as_mut().and_then(|p| p.take_event());
    #[cfg(not(feature = "child-worker"))]
    let pending: Option<Blocked> = None;
    let mut setup = || -> Result<(i32, u64), i32> {
        let ne = args[4] as i32 as usize;
        if ne > engine::MAX_LIST {
            return Err(EINVAL);
        }
        if ne > 0
            && !writable(
                args[3],
                (ne * tirol_kevent_ext::abi::KEVENT_QOS_SIZE) as u64,
            )
        {
            return Err(EFAULT);
        }
        if let Some(p) = pending {
            if p.size != 0 && !writable(args[6], 8) {
                return Err(EFAULT);
            }
            return Ok((p.key, p.size));
        }
        let mut size = [0; 8];
        if args[5] != 0
            && args[6] != 0
            && (!Memory.read(args[6], &mut size) || !writable(args[6], 8))
        {
            return Err(EFAULT);
        }
        let (fs, proc) = files.task();
        match proc.slot(args[0] as i32) {
            Slot::File { ofd, .. } if fs.is_kqueue(ofd) => {
                Ok((i32::from(ofd), u64::from_le_bytes(size)))
            }
            _ => Err(EBADF),
        }
    };
    let (key, size) = match setup() {
        Ok(v) => v,
        Err(e) => {
            if let Some(p) = pending {
                files.queues.cancel(p.pending.id);
            }
            return -i64::from(e);
        }
    };
    args[0] = key as u64;
    let mut inbox = Inbox {
        ipc: &mut ports.ipc,
        task,
        addr: args[5],
        remaining: size,
    };
    files
        .queues
        .refresh_queue(Target::Fd(key), &inbox, &mut |_| {});
    let outcome = if let Some(p) = pending {
        calls::resume(
            &mut files.queues,
            &NoFiles,
            &mut inbox,
            &mut Memory,
            p.pending,
            0,
        )
    } else {
        calls::syscall(
            &mut files.queues,
            &NoFiles,
            &mut inbox,
            &mut Memory,
            SYS_KEVENT_QOS,
            args,
            0,
            &mut |_| {},
        )
        .unwrap()
    };
    if inbox.remaining != size && !Memory.write(args[6], &inbox.remaining.to_le_bytes()) {
        return -i64::from(EFAULT);
    }
    match outcome {
        Sys::Ret(Ok(n)) => n as i64,
        Sys::Ret(Err(e)) => -i64::from(e),
        Sys::Block(p) => {
            #[cfg(feature = "child-worker")]
            if files.workers.pair.as_mut().is_some_and(|pair| {
                pair.defer_event(Blocked {
                    pending: p,
                    key,
                    size,
                })
            }) {
                return i64::MAX;
            }
            files.queues.cancel(p.id);
            -i64::from(tirol_vfs::Errno::EAGAIN.code())
        }
    }
}
