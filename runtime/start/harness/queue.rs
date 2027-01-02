//! Single-task kqueue adapter. K04 owns the registrations, K06 the fd slots.
use super::*;
use tirol_kevent_ext::{
    abi::{
        EVFILT_USER, KEVENT64_SIZE, KEVENT_FLAG_WORKQ, KEVENT_QOS_SIZE, SYS_KEVENT64,
        SYS_KEVENT_QOS,
    },
    calls::{self, Sys},
    engine::{Engine, Ports, Rcv, Target},
};
use tirol_net::{fdt::Files as FileOps, stack::R};

pub type Queues = Engine<32, 64, 1>;
// F01 descriptors are nonnegative i32s. Keep this private K06 tag out of
// F01 operations, including duplication on behalf of SCM_RIGHTS.
pub const TAG: u32 = u32::MAX;
pub struct Backing<'a, T>(pub &'a mut T);
impl<T: FileOps> FileOps for Backing<'_, T> {
    fn dup(&mut self, h: u32) -> R<u32> {
        if h == TAG {
            return Err(EOPNOTSUPP.into());
        }
        self.0.dup(h)
    }
    fn close(&mut self, h: u32) {
        if h != TAG {
            self.0.close(h);
        }
    }
    fn read(&mut self, h: u32, buf: &mut [u8]) -> R<usize> {
        if h == TAG {
            return Err(EOPNOTSUPP.into());
        }
        self.0.read(h, buf)
    }
    fn write(&mut self, h: u32, buf: &[u8]) -> R<usize> {
        if h == TAG {
            return Err(EOPNOTSUPP.into());
        }
        self.0.write(h, buf)
    }
}

// Only USER filters are connected. K04 copies in a 16-byte timeout or one
// complete record at a time, before applying any changes.
#[derive(Default)]
struct Memory {
    unsupported: core::cell::Cell<bool>,
}
impl calls::UserMem for Memory {
    fn read(&self, addr: u64, b: &mut [u8]) -> bool {
        if !Guest.copyin(addr, b) {
            return false;
        }
        if matches!(b.len(), KEVENT64_SIZE | KEVENT_QOS_SIZE)
            && i16::from_le_bytes([b[8], b[9]]) != EVFILT_USER
        {
            self.unsupported.set(true);
            return false;
        }
        true
    }
    fn write(&mut self, addr: u64, b: &[u8]) -> bool {
        Guest.copyout(addr, b)
    }
}

struct UserOnly;
impl tirol_events::events::Files for UserOnly {
    fn probe(&self, _: i32) -> Option<tirol_events::events::Probe> {
        None
    }
}
impl Ports for UserOnly {
    fn queued(&self, _: u32) -> Option<usize> {
        None
    }
    fn receive(&mut self, _: u32, _: u64, _: u64, _: bool) -> Rcv {
        unreachable!("USER events never receive Mach messages")
    }
}

impl Local {
    pub fn queue_call(&mut self, nr: u64, args: &[u64; 8]) -> Option<Result<u64, i32>> {
        let fd = args[0] as i32;
        match nr {
            tirol_events::abi::SYS_KQUEUE => {
                let Ok(slot) = self.proc.fdt.install(Obj::File(TAG), false, 0) else {
                    return Some(Err(EMFILE));
                };
                if let Err(e) = self.queues.kqueue(slot) {
                    let _ = self.proc.fdt.take(slot);
                    return Some(Err(e));
                }
                Some(Ok(slot as u64))
            }
            CLOSE | CLOSE_NOCANCEL if self.queues.exists(Target::Fd(fd)) => {
                self.proc.fdt.take(fd).ok()?;
                self.queues.fd_closed(fd, &mut |_| {});
                Some(Ok(0))
            }
            SYS_KEVENT64 | SYS_KEVENT_QOS => {
                if nr == SYS_KEVENT_QOS && args[7] as u32 & KEVENT_FLAG_WORKQ != 0 {
                    return Some(Err(ENOTSUP));
                }
                let mut mem = Memory::default();
                let r = calls::syscall(
                    &mut self.queues,
                    &UserOnly,
                    &mut UserOnly,
                    &mut mem,
                    nr,
                    *args,
                    0,
                    &mut |_| {},
                )?;
                Some(match r {
                    Sys::Ret(_) if mem.unsupported.get() => Err(ENOTSUP),
                    Sys::Ret(r) => r,
                    Sys::Block(p) => {
                        self.queues.cancel(p.id);
                        Err(EAGAIN)
                    }
                })
            }
            _ => None,
        }
    }
}
