//! K04 objects keyed by live F01 open descriptions, never by a guest fd.
//! All guest tasks share the description pool but resolve their own names.
use super::Files;
use tirol_kevent_ext::{
    abi::{errno::*, EVFILT_USER, KEVENT_FLAG_WORKQ, SYS_KEVENT_QOS},
    calls::{self, Sys},
    engine::{self, Engine, Ports, Probe, Rcv, Target},
};
use tirol_vfs::{consts::MAX_OPEN, Error, Slot};

const PER_PROCESS: usize = 8;
pub(super) type Queues = Engine<MAX_OPEN, 64, 2>;

pub(super) const fn new() -> Queues {
    Queues::with_filters(1, 1, &[EVFILT_USER])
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

struct UserOnly;
impl engine::Files for UserOnly {
    fn probe(&self, _: i32) -> Option<Probe> {
        None
    }
}
impl Ports for UserOnly {
    fn queued(&self, _: u32) -> Option<usize> {
        None
    }
    fn receive(&mut self, _: u32, _: u64, _: u64, _: bool) -> Rcv {
        unreachable!("USER events have no Mach receive")
    }
}

#[no_mangle]
pub extern "C" fn c05_kevent_qos(files: &mut Files, regs: &[u64; 8]) -> i64 {
    let mut args = *regs;
    if args[7] as u32 & KEVENT_FLAG_WORKQ != 0 {
        return -i64::from(ENOTSUP);
    }
    // USER never consumes auxiliary data. Darwin still reads the input
    // capacity when both pointers are supplied (kern_event.c:7430).
    if args[5] != 0 && args[6] != 0 && !calls::UserMem::read(&Memory, args[6], &mut [0; 8]) {
        return -i64::from(EFAULT);
    }
    let (fs, proc) = files.task();
    args[0] = match proc.slot(args[0] as i32) {
        Slot::File { ofd, .. } if fs.is_kqueue(ofd) => u64::from(ofd),
        _ => return -i64::from(EBADF),
    };
    match calls::syscall(
        &mut files.queues,
        &UserOnly,
        &mut UserOnly,
        &mut Memory,
        SYS_KEVENT_QOS,
        args,
        0,
        &mut |_| {},
    )
    .unwrap()
    {
        Sys::Ret(Ok(n)) => n as i64,
        Sys::Ret(Err(e)) => -i64::from(e),
        Sys::Block(pending) => {
            files.queues.cancel(pending.id);
            -i64::from(tirol_vfs::Errno::EAGAIN.code())
        }
    }
}
