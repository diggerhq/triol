// SPDX-License-Identifier: Apache-2.0
//! Optional single-task memory entry RPC. Only whole, aligned allocations
//! from the dedicated K02 window are eligible for accounting.
mod backing;
use crate::Ports;
pub use backing::State;
use backing::VA;
use tirol_mach::{
    abi::{BITS_COMPLEX, COPY_SEND, PORT_SEND, PORT_SEND_ONCE, RCV_INVALID_DATA, RCV_TOO_LARGE},
    msg::SendMsg,
    Ipc, TaskId,
};
use tirol_machvm::{abi::*, vm::PAGE, Fail, Ret};
use tirol_mig::wire::{MIG_BAD_ARGUMENTS, NDR, REPLY_ID_DELTA};

pub fn update(entry: &mut Option<State>, ipc: &mut Ipc, f: impl FnOnce(&mut Ipc) -> u32) -> u32 {
    match entry {
        Some(s) => s.update(ipc, f).unwrap_or_else(|e| e.kr()),
        None => f(ipc),
    }
}

#[no_mangle]
pub extern "C" fn c05_entry_finish(ports: &mut Ports) -> u32 {
    let Some((owner, _, task)) = ports.thread else {
        return KERN_FAILURE;
    };
    match ports.entry.as_mut() {
        Some(state) => state
            .finish(&mut ports.ipc, task, owner)
            .err()
            .map_or(0, |e| e.kr()),
        None => 0,
    }
}

fn word(d: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(d[i..i + 4].try_into().unwrap())
}
fn wide(d: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(d[i..i + 8].try_into().unwrap())
}

enum Reply {
    Address,
    Token(u32),
    Entry(u32, u64),
    Done,
}

fn claim(s: &mut State, ipc: &mut Ipc, task: TaskId, server: TaskId, m: &SendMsg) -> Ret<Reply> {
    let owner = m.desc[0].name;
    if ipc.task_of_name(task, owner).is_none() && ipc.identity_target(task, owner).is_none() {
        return Err(Fail::Kern(KERN_INVALID_RIGHT));
    }
    // The synchronous server holds a COPY_SEND independently of the caller.
    // Always release it, including when the object or ledger checks reject.
    let copy = ipc
        .insert_send(task, owner, server)
        .ok_or(Fail::Kern(KERN_RESOURCE_SHORTAGE))?;
    let tag = word(&m.data, 8) as i32;
    let result =
        s.vm.claim_entry(ipc, task, m.remote, owner, tag, word(&m.data, 12));
    if s.update(ipc, |i| i.deallocate(server, copy))? != KERN_SUCCESS
        || ipc.task_of_name(server, copy).is_some()
        || ipc.identity_target(server, copy).is_some()
    {
        return Err(Fail::Kern(KERN_FAILURE));
    }
    result?;
    let balance = s.vm.ledger(ipc, task, tag)?;
    if balance.objects != 1
        || balance.nonvolatile_bytes != s.vm.resident_frames() as u64 * PAGE
        || balance.nonvolatile_bytes == 0
    {
        return Err(Fail::Kern(KERN_FAILURE));
    }
    Ok(Reply::Done)
}

fn perform(ports: &mut Ports, m: &SendMsg, buf: &[u8], reply: u64) -> Ret<Reply> {
    let (server, _, task) = ports.thread.ok_or(Fail::Kern(KERN_FAILURE))?;
    let d = &m.data;
    let bad = Fail::Kern(MIG_BAD_ARGUMENTS as u32);
    let complex = matches!(m.id, 3825 | 4817 | 4902);
    if d[..8] != NDR
        || m.complex != complex
        || word(buf, 0) != (0x1513 | if complex { BITS_COMPLEX } else { 0 })
        || (complex
            && (m.ndesc != 1
                || m.desc[0].disp != COPY_SEND
                || word(buf, 32) != 0
                || word(buf, 36) != 0x00130000))
    {
        return Err(bad);
    }
    if m.id == 3457 {
        if m.len != 8 {
            return Err(bad);
        }
        return ports
            .ipc
            .create_identity_token(task)
            .map(Reply::Token)
            .ok_or(Fail::Kern(KERN_RESOURCE_SHORTAGE));
    }
    if matches!(m.id, 3801 | 4800) && m.len == 28 {
        let size = wide(d, 16);
        if wide(d, 8) != 0
            || word(d, 24) != VM_FLAGS_ANYWHERE | VM_FLAGS_PURGABLE
            || ![PAGE, 2 * PAGE].contains(&size)
        {
            return Err(Fail::Kern(KERN_NOT_SUPPORTED));
        }
        if ports.entry.is_none() {
            ports.entry = Some(State::new()?);
        }
        ports
            .entry
            .as_mut()
            .unwrap()
            .allocate(&ports.ipc, task, size)?;
        return Ok(Reply::Address);
    }
    let s = ports
        .entry
        .as_mut()
        .ok_or(Fail::Kern(KERN_INVALID_ADDRESS))?;
    match m.id {
        4902 if m.len == 16 => claim(s, &mut ports.ipc, task, server, m),
        3825 | 4817 if m.len == 28 => {
            let size = wide(d, 8);
            let va = wide(d, 16);
            let perm = word(d, 24);
            let prot = perm & VM_PROT_ALL;
            // Aligned addresses have zero data displacement. The requested
            // mask is already a subset of this RW mapping's protection.
            const IS_MASK: u32 = 0x40;
            if m.desc[0].name != 0
                || !matches!(prot, VM_PROT_READ | VM_PROT_DEFAULT)
                || ![
                    MAP_MEM_VM_SHARE,
                    MAP_MEM_VM_SHARE | MAP_MEM_USE_DATA_ADDR | IS_MASK,
                ]
                .contains(&(perm & !VM_PROT_ALL))
            {
                return Err(Fail::Kern(KERN_NOT_SUPPORTED));
            }
            if va < VA
                || !va.is_multiple_of(PAGE)
                || size == 0
                || !size.is_multiple_of(PAGE)
                || va.checked_add(size).is_none_or(|end| end > VA + s.mapped)
            {
                return Err(Fail::Kern(KERN_INVALID_ARGUMENT));
            }
            Ok(Reply::Entry(
                s.publish(&mut ports.ipc, task, va, size, prot)?,
                size,
            ))
        }
        3802 | 4801 if m.len == 24 => {
            if wide(d, 8) != VA
                || s.mapped == 0
                || wide(d, 16) != s.mapped
                || (reply < VA + s.mapped && reply.saturating_add(44) > VA)
            {
                return Err(Fail::Kern(KERN_INVALID_ARGUMENT));
            }
            s.unmap()?;
            Ok(Reply::Done)
        }
        _ => Err(bad),
    }
}

// The shared RPC parser has checked destination kind, reply right, voucher
// and the first 44 writable bytes. Preflight all larger successes here.
pub fn dispatch(
    ports: &mut Ports,
    m: &SendMsg,
    buf: &mut [u8; 112],
    args: &[u64; 7],
    writable: u32,
    out: &mut [u64; 5],
) -> Option<u32> {
    let need = match m.id {
        3801 | 4800 if word(&m.data, 24) & VM_FLAGS_PURGABLE != 0 => 52,
        3802 | 4801
            if (VA..VA + 2 * PAGE).contains(&wide(&m.data, 8))
                && ports.entry.as_ref().is_some_and(|s| s.mapped != 0) =>
        {
            44
        }
        3825 | 4817 => 64,
        3457 => 56,
        4902 => 44,
        _ => return None,
    };
    if (args[3] as u32) < need {
        return Some(RCV_TOO_LARGE);
    }
    if need > 44 && writable < need {
        return Some(RCV_INVALID_DATA);
    }
    let result = perform(ports, m, buf, args[0]);
    let mut bits = u32::from(PORT_SEND_ONCE) << 8;
    buf.fill(0);
    let mut put = |at: usize, v: u32| buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let size = match result {
        Ok(Reply::Token(name)) => {
            bits |= BITS_COMPLEX;
            put(24, 1);
            put(28, name);
            put(36, u32::from(PORT_SEND) << 16);
            put(44, 1);
            48
        }
        Ok(Reply::Entry(name, size)) => {
            bits |= BITS_COMPLEX;
            put(24, 1);
            put(28, name);
            put(36, u32::from(PORT_SEND) << 16);
            put(44, 1);
            put(48, size as u32);
            56
        }
        Ok(Reply::Address) => {
            put(28, 1);
            put(36, VA as u32);
            put(40, (VA >> 32) as u32);
            44
        }
        status => {
            put(28, 1);
            put(32, status.err().map_or(0, |e| e.kr()));
            36
        }
    };
    put(0, bits);
    put(4, size as u32);
    put(12, m.local);
    put(20, (m.id + REPLY_ID_DELTA) as u32);
    put(size + 4, 8);
    *out = [size as u64 + 8, 0, 0, 0, 0];
    Some(0)
}
