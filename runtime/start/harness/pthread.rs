//! K01 registration shared by the Unix and child-first harnesses.
use tirol_pthread::abi::{errno::*, sys};
use tirol_pthread::dispatch::{setup_dispatch, SetupError};
use tirol_pthread::env::Fault;
use tirol_pthread::process::Process;

extern "C" {
    fn c05_copyin(src: u64, dst: *mut u8, len: usize) -> u32;
    fn c05_copyout(dst: u64, src: *const u8, len: usize) -> u32;
}

pub(crate) struct Guest;
impl Guest {
    pub(crate) fn copyin(&self, addr: u64, out: &mut [u8]) -> bool {
        // SAFETY: EL0 is stopped. C checks every source page before writing
        // the borrowed destination slice and retains neither pointer.
        out.is_empty() || unsafe { c05_copyin(addr, out.as_mut_ptr(), out.len()) == 0 }
    }
    pub(crate) fn copyout(&mut self, addr: u64, data: &[u8]) -> bool {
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
// WQOPS_SETUP_DISPATCH registers queue inspection offsets, not workers.
// Keep the values per task. Never retain or dereference a guest pointer.
fn register_dispatch(pthread: &mut Process, addr: u64, size: u64) -> i64 {
    match setup_dispatch(pthread.wq.dispatch_offsets, addr, size, |at| {
        let mut bytes = [0; 8];
        Guest
            .copyin(at, &mut bytes)
            .then(|| u64::from_le_bytes(bytes))
    }) {
        Ok(offsets) => {
            pthread.wq.dispatch_offsets = Some(offsets);
            0
        }
        Err(SetupError::Invalid) => -(EINVAL as i64),
        Err(SetupError::Fault) => -(EFAULT as i64),
        Err(SetupError::Busy) => -(EBUSY as i64),
    }
}

pub(crate) fn registration(pthread: &mut Process, nr: u64, regs: &[u64; 8]) -> Option<i64> {
    match nr {
        sys::WORKQ_KERNRETURN if regs[0] == 0x400 => {
            Some(register_dispatch(pthread, regs[1], regs[2]))
        }
        // No optional priority controls. K01 validates and copies the packed record.
        sys::BSDTHREAD_REGISTER => Some(
            pthread
                .register(&mut Guest, regs[..6].try_into().unwrap())
                .map_or_else(|e| -(e as i64), |()| 0),
        ),
        _ => None,
    }
}
