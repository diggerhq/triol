//! The three calls as the trap layer sees them: x16 number and x0..x7,
//! lists and the timeout copied through [`UserMem`] with explicit
//! little-endian layouts, results as x0 or errno (carry), blocking as a
//! [`Pending`] the trap layer parks and later passes to [`resume`].

use crate::abi::{self, errno::*, Kev, KEVENT64_SIZE, KEVENT_QOS_SIZE};
use crate::engine::{Call, Engine, Files, Outcome, Ports, WaitId, Wake, MAX_LIST};

/// Checked copies to and from the calling task's memory.
pub trait UserMem {
    /// Fill `buf` from user address `va`. False on a fault.
    fn read(&self, va: u64, buf: &mut [u8]) -> bool;
    /// Copy `buf` to user address `va`. False on a fault.
    fn write(&mut self, va: u64, buf: &[u8]) -> bool;
}

/// Which wire form a call's lists use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    K64,
    Qos,
}

/// A blocked call: resume it with [`resume`] after a `Wake::Wait(id)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pending {
    pub id: WaitId,
    pub form: Form,
    pub list: u64,
    pub nevents: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sys {
    /// x0 = value, carry clear; or errno with carry set.
    Ret(Result<u64, i32>),
    Block(Pending),
}

/// Whether `nr` is one of K04's calls.
pub fn is_kevent_ext(nr: u64) -> bool {
    matches!(
        nr,
        abi::SYS_KEVENT64 | abi::SYS_KEVENT_QOS | abi::SYS_KEVENT_ID
    )
}

fn size(f: Form) -> usize {
    match f {
        Form::K64 => KEVENT64_SIZE,
        Form::Qos => KEVENT_QOS_SIZE,
    }
}

fn read_list(mem: &dyn UserMem, f: Form, va: u64, out: &mut [Kev]) -> Result<(), i32> {
    let sz = size(f) as u64;
    for (i, e) in out.iter_mut().enumerate() {
        let a = va.checked_add(i as u64 * sz).ok_or(EFAULT)?;
        *e = match f {
            Form::K64 => {
                let mut b = [0u8; KEVENT64_SIZE];
                if !mem.read(a, &mut b) {
                    return Err(EFAULT);
                }
                Kev::decode64(&b)
            }
            Form::Qos => {
                let mut b = [0u8; KEVENT_QOS_SIZE];
                if !mem.read(a, &mut b) {
                    return Err(EFAULT);
                }
                Kev::decode_qos(&b)
            }
        };
    }
    Ok(())
}

fn write_list(mem: &mut dyn UserMem, f: Form, va: u64, evs: &[Kev]) -> Result<(), i32> {
    let sz = size(f) as u64;
    for (i, e) in evs.iter().enumerate() {
        let a = va.checked_add(i as u64 * sz).ok_or(EFAULT)?;
        let ok = match f {
            Form::K64 => mem.write(a, &e.encode64()),
            Form::Qos => mem.write(a, &e.encode_qos()),
        };
        if !ok {
            return Err(EFAULT);
        }
    }
    Ok(())
}

fn finish(
    mem: &mut dyn UserMem,
    f: Form,
    list: u64,
    nevents: usize,
    out: &[Kev],
    r: Result<Outcome, i32>,
) -> Sys {
    match r {
        Err(e) => Sys::Ret(Err(e)),
        Ok(Outcome::Done(n)) => Sys::Ret(write_list(mem, f, list, &out[..n]).map(|_| n as u64)),
        Ok(Outcome::Block(id)) => Sys::Block(Pending {
            id,
            form: f,
            list,
            nevents,
        }),
    }
}

/// Serve call `nr` (369, 374 or 375) with arguments x0..x7. None if `nr`
/// is not one of them.
#[allow(clippy::too_many_arguments)]
pub fn syscall<const Q: usize, const K: usize, const W: usize>(
    eng: &mut Engine<Q, K, W>,
    files: &dyn Files,
    ports: &mut dyn Ports,
    mem: &mut dyn UserMem,
    nr: u64,
    a: [u64; 8],
    now: u64,
    wake: &mut dyn FnMut(Wake),
) -> Option<Sys> {
    let (form, call, kflags) = match nr {
        abi::SYS_KEVENT64 => {
            let timeout = if a[6] == 0 {
                None
            } else {
                let mut b = [0u8; 16];
                if !mem.read(a[6], &mut b) {
                    return Some(Sys::Ret(Err(EFAULT)));
                }
                let sec = i64::from_le_bytes(b[0..8].try_into().unwrap());
                let nsec = i64::from_le_bytes(b[8..16].try_into().unwrap());
                match tirol_events::abi::timespec_ns(sec, nsec) {
                    Ok(t) => Some(t),
                    Err(e) => return Some(Sys::Ret(Err(e))),
                }
            };
            let call = Call::Kevent64 {
                kq: a[0] as i32,
                timeout,
            };
            (Form::K64, call, a[5] as u32)
        }
        abi::SYS_KEVENT_QOS => (Form::Qos, Call::KeventQos { kq: a[0] as i32 }, a[7] as u32),
        abi::SYS_KEVENT_ID => (Form::Qos, Call::KeventId { id: a[0] }, a[7] as u32),
        _ => return None,
    };
    // nchanges and nevents are C ints.
    let (nc, ne) = (a[2] as i32, a[4] as i32);
    if nc < 0 || ne < 0 || nc as usize > MAX_LIST || ne as usize > MAX_LIST {
        return Some(Sys::Ret(Err(EINVAL)));
    }
    let (nc, ne) = (nc as usize, ne as usize);
    let mut changes = [Kev::default(); MAX_LIST];
    if let Err(e) = read_list(mem, form, a[1], &mut changes[..nc]) {
        return Some(Sys::Ret(Err(e)));
    }
    let mut out = [Kev::default(); MAX_LIST];
    let r = eng.kevent(
        files,
        ports,
        call,
        kflags,
        &changes[..nc],
        &mut out[..ne],
        now,
        wake,
    );
    Some(finish(mem, form, a[3], ne, &out, r))
}

/// Continue a blocked call after a wake (or spuriously).
pub fn resume<const Q: usize, const K: usize, const W: usize>(
    eng: &mut Engine<Q, K, W>,
    files: &dyn Files,
    ports: &mut dyn Ports,
    mem: &mut dyn UserMem,
    p: Pending,
    now: u64,
) -> Sys {
    let mut out = [Kev::default(); MAX_LIST];
    let r = eng.resume(files, ports, p.id, &mut out[..p.nevents], now);
    finish(mem, p.form, p.list, p.nevents, &out, r)
}
