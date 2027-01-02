//! Synchronous task and host RPC for the single-CPU C05 harness. Routine numbers and
//! argument order from runtime/libsystem_kernel/facts/xnu-l04.json.
use crate::Ports;
use tirol_mach::{abi::*, msg::parse_send, MsgErr};
use tirol_machvm::abi as vm;
use tirol_mig::wire::{MIG_BAD_ARGUMENTS, MIG_BAD_ID, NDR, REPLY_ID_DELTA};

const SPACE_ROWS: usize = tirol_mach::MAX_NAMES + 1;
const SPACE_WORDS: usize = SPACE_ROWS * 7;
// The C caller reserves exactly 231 words in its kernel stack frame.
const _: () = assert!(SPACE_WORDS == 231);

fn word(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}

fn wide(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().unwrap())
}

// The harness provides the reserved arena and its live level-three entries.
// Validate every argument before returning any pages to install.
fn anonymous(data: &[u8], base: u64, pages: &[u64]) -> Result<(u64, u64), u32> {
    let size = wide(data, 16);
    let flags = word(data, 32);
    let current = word(data, 48);
    let maximum = word(data, 52);
    if flags & !vm::VM_FLAGS_ALIAS_MASK != vm::VM_FLAGS_ANYWHERE
        || wide(data, 36) != 0
        || word(data, 44) != 0
        || current != vm::VM_PROT_DEFAULT
        || !matches!(maximum, vm::VM_PROT_DEFAULT | vm::VM_PROT_ALL)
        || word(data, 56) != vm::VM_INHERIT_DEFAULT
    {
        return Err(vm::KERN_NOT_SUPPORTED);
    }
    if size == 0 {
        return Err(vm::KERN_INVALID_ARGUMENT);
    }
    free_range(wide(data, 8), size, wide(data, 24), base, pages)
}

fn free_range(
    address: u64,
    size: u64,
    mask: u64,
    base: u64,
    pages: &[u64],
) -> Result<(u64, u64), u32> {
    // Match K02 placement, rejecting masks whose alignment overflows.
    let alignment = mask
        .checked_add(1)
        .and_then(u64::checked_next_power_of_two)
        .ok_or(vm::KERN_INVALID_ARGUMENT)?
        .max(0x4000);
    let bytes = size.checked_add(0x3fff).ok_or(vm::KERN_INVALID_ARGUMENT)? & !0x3fff;
    // K02 find_space searches from the truncated hint, then from the
    // bottom. A nonzero leaf includes an untouched reservation.
    let hint = address.saturating_sub(base) >> 14;
    // In sparse windows, prefer the first 128 MiB for requests
    // smaller than 128 MiB. An ANYWHERE hint in the upper half
    // must not fragment the last large aligned run unnecessarily.
    let end = pages.len();
    let low = end.min(8192);
    let prefer_low = end > 2048 && bytes < (low as u64) << 14;
    let hint = hint as usize;
    let starts = [(hint, low), (0, low), (hint, end), (0, end)];
    for &(start, limit) in &starts[if prefer_low { 0 } else { 2 }..] {
        let mut run = 0;
        for (index, entry) in pages[..limit].iter().enumerate().skip(start) {
            if *entry != 0 {
                run = 0;
                continue;
            }
            // Only the first page of a free run must satisfy the mask.
            if run == 0 && (base + ((index as u64) << 14)) & (alignment - 1) != 0 {
                continue;
            }
            run += 0x4000;
            if run == bytes {
                return Ok(((((index + 1) as u64) << 14) - bytes, bytes));
            }
        }
    }
    Err(vm::KERN_NO_SPACE)
}

// The caller provides a private kernel copy and verifies both user ranges
// before dispatch. No queued traffic can race this direct send-once reply.
#[no_mangle]
/// # Safety
/// The caller supplies count contiguous initialized L3 entries, held
/// immutable until the RPC returns.
pub unsafe extern "C" fn c05_rpc(
    ports: &mut Ports,
    buf: &mut [u8; 112],
    args: &[u64; 7],
    base: u64,
    entries: *const u64,
    count: usize,
    out: &mut [u64; 5],
    names: &mut [u32; SPACE_WORDS],
    writable_reply_bytes: u32,
) -> u32 {
    // SAFETY: EL1 supplies the active arena while EL0 is stopped.
    let pages = unsafe { core::slice::from_raw_parts(entries, count) };
    let Some((owner, _, task)) = ports.thread else {
        return SEND_INVALID_DEST;
    };
    let len = args[2] as u32 as usize;
    let Some(bytes) = buf.get(..len) else {
        return SEND_TOO_LARGE;
    };
    let m = match parse_send(bytes) {
        Ok(v) => v,
        Err(MsgErr::Ret(e)) => return e,
        Err(_) => return SEND_INVALID_HEADER,
    };
    // A task-name endpoint can only answer the audit query. It cannot
    // enter the task-control dispatcher, even when naming the caller.
    #[cfg(feature = "single-child")]
    let named = if m.id == 3405
        && !m.complex
        && m.len == 16
        && m.data[..8] == NDR
        && word(&m.data, 8) == 15
    {
        ports.named_audit(m.remote)
    } else {
        None
    };
    #[cfg(not(feature = "single-child"))]
    let named: Option<[u32; 8]> = None;
    let destination_ok = match m.id {
        3405 if named.is_some() => true,
        200 | 206 => ports.host.refs != 0 && m.remote == ports.host.send,
        1000 => ports.clock.refs != 0 && m.remote == ports.clock.send,
        _ => ports.ipc.task_of_name(task, m.remote) == Some(task),
    };
    if m.remote_disp != COPY_SEND || !destination_ok {
        return SEND_INVALID_DEST;
    }
    if m.local_disp != MAKE_SEND_ONCE
        || m.local != args[4] as u32
        || ports.ipc.queued(task, m.local) != Some(0)
    {
        return SEND_INVALID_REPLY;
    }
    if m.voucher != 0 {
        return SEND_INVALID_VOUCHER;
    }
    let d = &m.data;
    enum Reply {
        Destroy(u32),
        Member(u32, u32),
        Limit(u32, u32),
        Members(u64, usize),
        Space(u64),
        Mapping(u64, u64),
        Permanent(u64),
        Success,
        Release(u64, u64),
        Port(u32),
        Time(u32, u32),
        Words([u32; 8]),
        DyldInfo(u64),
    }
    let result = match m.id {
        // Both vm_allocate and mach_vm_allocate use 64-bit address and size
        // in L04. The 44-byte reply packs the address at byte 36.
        3801 | 4800 if !m.complex && m.len == 28 && d[..8] == NDR => {
            let flags = word(d, 24);
            let size = wide(d, 16);
            if flags & !vm::VM_FLAGS_USER_ALLOCATE != 0 {
                Err(vm::KERN_INVALID_ARGUMENT)
            } else if flags & !vm::VM_FLAGS_ALIAS_MASK != vm::VM_FLAGS_ANYWHERE {
                Err(vm::KERN_NOT_SUPPORTED)
            } else if size == 0 {
                Ok(Reply::Mapping(0, 0))
            } else {
                free_range(wide(d, 8), size, 0, base, pages)
                    .map(|(offset, len)| Reply::Mapping(offset, len))
            }
        }
        3803 | 4802 if !m.complex && m.len == 32 && d[..8] == NDR => {
            if wide(d, 16) != 0x4000 || word(d, 24) != 1 || word(d, 28) != 1 {
                Err(vm::KERN_NOT_SUPPORTED)
            } else if (args[3] as u32) < 36 + TRAILER_SIZE as u32 {
                return RCV_TOO_LARGE;
            } else {
                extern "C" {
                    fn c05_max_read(va: u64, reply: u64) -> u32;
                }
                // SAFETY: EL0 is stopped. C prechecked 44 writable reply bytes
                // and excludes the borrowed arena and reply from the change.
                match unsafe { c05_max_read(wide(d, 8), args[0]) } {
                    0 => Ok(Reply::Success),
                    code => Err(code),
                }
            }
        }
        3803 | 4802 => Err(MIG_BAD_ARGUMENTS as u32),
        3802 | 4801 if !m.complex && m.len == 24 && d[..8] == NDR => {
            let addr = wide(d, 8);
            let size = wide(d, 16);
            let start = addr & !0x3fff;
            let end = addr.checked_add(size).and_then(|v| v.checked_add(0x3fff));
            match end {
                _ if size == 0 => Ok(Reply::Release(0, 0)),
                None => Err(vm::KERN_INVALID_ARGUMENT),
                Some(limit) => {
                    let end = limit & !0x3fff;
                    // This synchronous transport must retain its own reply buffer.
                    if start < base
                        || end > base + pages.len() as u64 * 0x4000
                        || (args[0] < end && args[0].saturating_add(44) > start)
                    {
                        Err(vm::KERN_NOT_SUPPORTED)
                    } else {
                        Ok(Reply::Release(start - base, end - start))
                    }
                }
            }
        }
        4811 if m.complex
            && m.ndesc == 1
            && m.len == 60
            && d[..8] == NDR
            && m.desc[0].name == PORT_NULL
            && m.desc[0].disp == COPY_SEND =>
        {
            if word(d, 32) == (vm::VM_FLAGS_OVERWRITE | vm::VM_FLAGS_PERMANENT)
                && wide(d, 16) == 0x4000
                && wide(d, 24) <= 0x3fff
                && wide(d, 36) == 0
                && word(d, 44) == 0
                && word(d, 48) == vm::VM_PROT_DEFAULT
                && word(d, 52) == vm::VM_PROT_DEFAULT
                && word(d, 56) == vm::VM_INHERIT_DEFAULT
            {
                if (args[3] as u32) < 44 + TRAILER_SIZE as u32 {
                    return RCV_TOO_LARGE;
                }
                if writable_reply_bytes < 52 {
                    return RCV_INVALID_DATA;
                }
                extern "C" {
                    fn c05_replace_page(va: u64, reply: u64) -> u32;
                }
                let va = wide(d, 8);
                // SAFETY: EL0 is stopped. C checks the existing leaf, excludes
                // the borrowed arena and checks the reply before zeroing.
                match unsafe { c05_replace_page(va, args[0]) } {
                    0 => Ok(Reply::Permanent(va)),
                    code => Err(code),
                }
            } else {
                anonymous(d, base, pages).map(|(offset, len)| Reply::Mapping(offset, len))
            }
        }
        3223 if !m.complex && m.len == 0 => ports.ipc.space_table(task, names).and_then(|()| {
            free_range(0, (SPACE_WORDS * 4) as u64, 0, base, pages)
                .map(|(offset, _)| Reply::Space(offset))
        }),
        3211 if !m.complex && m.len == 12 && d[..8] == NDR => ports
            .ipc
            .set_members(
                task,
                word(d, 8),
                (&mut names[..tirol_mach::MAX_NAMES]).try_into().unwrap(),
            )
            .and_then(|n| {
                if n == 0 {
                    return Ok(Reply::Members(0, 0));
                }
                free_range(0, (n * 4) as u64, 0, base, pages)
                    .map(|(offset, _)| Reply::Members(offset, n))
            }),
        3218 if !m.complex && m.len >= 20 && d[..8] == NDR => {
            let count = word(d, 16);
            if count > 17 || u32::from(m.len) != 20 + 4 * count {
                Err(MIG_BAD_ARGUMENTS as u32)
            } else if word(d, 12) != MACH_PORT_LIMITS_INFO {
                Err(vm::KERN_NOT_SUPPORTED)
            } else if count == 0 {
                Err(vm::KERN_FAILURE)
            } else {
                Ok(Reply::Limit(word(d, 8), word(d, 20)))
            }
        }
        3226 | 3227 if !m.complex && m.len == 16 && d[..8] == NDR => {
            Ok(Reply::Member(word(d, 8), word(d, 12)))
        }
        3205 if !m.complex && m.len == 12 && d[..8] == NDR => {
            let name = word(d, 8);
            // A synchronous reply cannot be delivered to its own destroyed port.
            if name == m.local {
                return SEND_INVALID_REPLY;
            }
            Ok(Reply::Destroy(name))
        }
        3405 if !m.complex && m.len == 16 && d[..8] == NDR => {
            unsafe extern "C" {
                fn c05_task_audit(words: *mut u32);
                fn c05_dyld_info() -> u64;
            }
            // SAFETY: read-only snapshot of the current standalone launch.
            match (word(d, 8), word(d, 12), unsafe { c05_dyld_info() }) {
                (15, 0..=7, _) => Err(vm::KERN_INVALID_ARGUMENT),
                (15, _, _) => {
                    if let Some(token) = named {
                        Ok(Reply::Words(token))
                    } else {
                        let mut token = [0; 8];
                        // SAFETY: synchronous EL1 snapshot writes exactly eight words,
                        // retaining no pointer. The destination was checked as self.
                        unsafe { c05_task_audit(token.as_mut_ptr()) };
                        Ok(Reply::Words(token))
                    }
                }
                (17, 5.., addr) if addr != 0 => Ok(Reply::DyldInfo(addr)),
                (17, 0..=4, _) => Err(vm::KERN_INVALID_ARGUMENT),
                _ => Err(vm::KERN_NOT_SUPPORTED),
            }
        }
        3409 if !m.complex && m.len == 12 && d[..8] == NDR => match word(d, 8) {
            #[cfg(feature = "single-child")]
            4 if ports.bootstrap != PORT_NULL => {
                if (args[3] as u32) < 56 {
                    return RCV_TOO_LARGE;
                }
                if writable_reply_bytes < 56 {
                    return RCV_INVALID_DATA;
                }
                ports.get_bootstrap().map(Reply::Port)
            }
            4 => Ok(Reply::Port(PORT_NULL)),
            _ => Err(vm::KERN_NOT_SUPPORTED),
        },
        #[cfg(feature = "single-child")]
        3410 => {
            if !m.complex
                || m.ndesc != 1
                || m.len != 12
                || d[..8] != NDR
                || m.desc[0].disp != COPY_SEND
            {
                Err(MIG_BAD_ARGUMENTS as u32)
            } else if word(d, 8) != 4 {
                Err(vm::KERN_NOT_SUPPORTED)
            } else if (args[3] as u32) < 44 {
                return RCV_TOO_LARGE;
            } else {
                // The C dispatcher validated the complete 44-byte reply.
                ports.set_bootstrap(m.desc[0].name).map(|()| Reply::Success)
            }
        }
        200 if !m.complex && m.len == 16 && d[..8] == NDR => match (word(d, 8), word(d, 12)) {
            (5, 0..=7) => Err(vm::KERN_FAILURE),
            // HOST_PRIORITY_INFO: kernel, system, server, user, depressed,
            // idle, minimum, maximum.
            (5, _) => Ok(Reply::Words([80, 80, 64, 31, 0, 0, 0, 79])),
            _ => Err(vm::KERN_NOT_SUPPORTED),
        },
        206 | 3418
            if !m.complex && m.len == (if m.id == 206 { 12 } else { 16 }) && d[..8] == NDR =>
        {
            if word(d, 8) != 0 {
                Err(vm::KERN_NOT_SUPPORTED)
            } else if m.id == 3418 && (word(d, 12) as i32) < 0 {
                Err(vm::KERN_INVALID_ARGUMENT)
            } else if (args[3] as u32) < 56 {
                return RCV_TOO_LARGE;
            } else if writable_reply_bytes < 56 {
                return RCV_INVALID_DATA;
            } else {
                // Publish the right only after validating the entire reply range.
                let name = if m.id == 206 {
                    ports.clock.issue(&mut ports.ipc, owner, task)
                } else {
                    ports
                        .semaphores
                        .iter_mut()
                        .find(|(s, _)| s.refs == 0)
                        .and_then(|(s, count)| {
                            let name = s.issue(&mut ports.ipc, owner, task)?;
                            *count = word(d, 12) as i32;
                            Some(name)
                        })
                };
                name.map(Reply::Port).ok_or(vm::KERN_RESOURCE_SHORTAGE)
            }
        }
        1000 if !m.complex && m.len == 0 => {
            let ticks: u64;
            let frequency: u64;
            // SAFETY: EL1 can read the architectural timer on QEMU virt.
            unsafe {
                core::arch::asm!("isb", "mrs {}, cntvct_el0", "mrs {}, cntfrq_el0",
                out(reg) ticks, out(reg) frequency, options(nostack, nomem));
            }
            if frequency == 0 || frequency > u32::MAX as u64 {
                Err(vm::KERN_FAILURE)
            } else {
                Ok(Reply::Time(
                    (ticks / frequency) as u32,
                    ((ticks % frequency) * 1_000_000_000 / frequency) as u32,
                ))
            }
        }
        200 | 206 | 1000 | 3405 | 3205 | 3211 | 3218 | 3223 | 3226 | 3227 | 3418 | 3801 | 3802
        | 4800 | 4801 | 4811 | 3409 => Err(MIG_BAD_ARGUMENTS as u32),
        _ => Err(MIG_BAD_ID as u32),
    };
    let (size, flags) = match result {
        Ok(Reply::Space(_)) => (100, BITS_COMPLEX),
        Ok(Reply::Members(..)) => (56, BITS_COMPLEX),
        Ok(Reply::DyldInfo(_)) => (60, 0),
        Ok(Reply::Words(_)) => (72, 0),
        Ok(Reply::Port(_)) => (48, BITS_COMPLEX),
        Ok(Reply::Time(..) | Reply::Mapping(..) | Reply::Permanent(_)) => (44, 0),
        Ok(Reply::Success) => (36, 0),
        Ok(Reply::Limit(..) | Reply::Member(..) | Reply::Destroy(_) | Reply::Release(..))
        | Err(_) => (36, 0),
    };
    if (args[3] as u32 as usize) < size + TRAILER_SIZE {
        return RCV_TOO_LARGE;
    }
    let insert_member = m.id == 3226;
    buf.fill(0);
    buf[0..4].copy_from_slice(&(flags | ((PORT_SEND_ONCE as u32) << 8)).to_le_bytes());
    buf[4..8].copy_from_slice(&(size as u32).to_le_bytes());
    buf[12..16].copy_from_slice(&m.local.to_le_bytes());
    buf[20..24].copy_from_slice(&m.id.wrapping_add(REPLY_ID_DELTA).to_le_bytes());
    let (offset, bytes) = match result {
        Ok(Reply::Space(offset)) => {
            // Two OOL descriptors. The fixed table has no overflow tree.
            buf[24..28].copy_from_slice(&2u32.to_le_bytes());
            buf[28..36].copy_from_slice(&(base + offset).to_le_bytes());
            buf[36..40].copy_from_slice(&[1, 1, 0, 1]);
            buf[40..44].copy_from_slice(&((SPACE_WORDS * 4) as u32).to_le_bytes());
            buf[52..56].copy_from_slice(&[1, 1, 0, 1]);
            buf[60..68].copy_from_slice(&NDR);
            buf[68..72].copy_from_slice(&255u32.to_le_bytes());
            buf[72..76].copy_from_slice(&(SPACE_ROWS as u32).to_le_bytes());
            buf[92..96].copy_from_slice(&(SPACE_ROWS as u32).to_le_bytes());
            (offset, 0x4000)
        }
        Ok(Reply::Members(offset, n)) => {
            // LP64 out-of-line descriptor followed by NDR and the element count.
            let address = if n == 0 { 0 } else { base + offset };
            buf[24..28].copy_from_slice(&1u32.to_le_bytes());
            buf[28..36].copy_from_slice(&address.to_le_bytes());
            buf[36..40].copy_from_slice(&[1, 1, 0, 1]);
            buf[40..44].copy_from_slice(&((n * 4) as u32).to_le_bytes());
            buf[44..52].copy_from_slice(&NDR);
            buf[52..56].copy_from_slice(&(n as u32).to_le_bytes());
            (offset, if n == 0 { 0 } else { 0x4000 })
        }
        Ok(Reply::Limit(name, limit)) => {
            // Change admission only after validating capacity for the reply.
            let status = ports.ipc.set_queue_limit(task, name, limit);
            buf[24..32].copy_from_slice(&NDR);
            buf[32..36].copy_from_slice(&status.to_le_bytes());
            (0, 0)
        }
        Ok(Reply::Member(name, set)) => {
            let status = ports.ipc.change_member(task, name, set, insert_member);
            buf[24..32].copy_from_slice(&NDR);
            buf[32..36].copy_from_slice(&status.to_le_bytes());
            (0, 0)
        }
        Ok(Reply::Destroy(name)) => {
            // The C entry point checked 44 writable bytes before dispatch.
            // Destroy only after the receive capacity check above.
            #[cfg(any(feature = "unix", feature = "single-child"))]
            let status = ports.destroy_local(task, name);
            #[cfg(not(any(feature = "unix", feature = "single-child")))]
            let status = ports.ipc.destroy_name(task, name);
            if status == KERN_SUCCESS {
                for service in [&mut ports.host, &mut ports.clock]
                    .into_iter()
                    .chain(ports.semaphores.iter_mut().map(|(s, _)| s))
                {
                    if service.send == name {
                        service.send = 0;
                        service.refs = 0;
                    }
                }
            }
            buf[24..32].copy_from_slice(&NDR);
            buf[32..36].copy_from_slice(&status.to_le_bytes());
            (0, 0)
        }
        Ok(Reply::DyldInfo(addr)) => {
            buf[24..32].copy_from_slice(&NDR);
            buf[36..40].copy_from_slice(&5u32.to_le_bytes());
            buf[40..48].copy_from_slice(&addr.to_le_bytes());
            buf[48..56].copy_from_slice(&328u64.to_le_bytes());
            buf[56..60].copy_from_slice(&1u32.to_le_bytes()); // TASK_DYLD_ALL_IMAGE_INFO_64
            (0, 0)
        }
        Ok(Reply::Words(words)) => {
            buf[24..32].copy_from_slice(&NDR);
            buf[36..40].copy_from_slice(&(words.len() as u32).to_le_bytes());
            for (dst, word) in buf[40..72].chunks_exact_mut(4).zip(words) {
                dst.copy_from_slice(&word.to_le_bytes());
            }
            (0, 0)
        }
        Ok(Reply::Time(seconds, nanos)) => {
            buf[24..32].copy_from_slice(&NDR);
            buf[36..40].copy_from_slice(&seconds.to_le_bytes());
            buf[40..44].copy_from_slice(&nanos.to_le_bytes());
            (0, 0)
        }
        Ok(Reply::Port(name)) => {
            buf[28..32].copy_from_slice(&name.to_le_bytes());
            buf[24..28].copy_from_slice(&1u32.to_le_bytes());
            buf[38] = PORT_SEND;
            buf[40..48].copy_from_slice(&NDR);
            (0, 0)
        }
        Ok(Reply::Success) => {
            buf[24..32].copy_from_slice(&NDR);
            (0, 0)
        }
        Ok(Reply::Release(offset, len)) => {
            buf[24..32].copy_from_slice(&NDR);
            (offset, len)
        }
        Ok(Reply::Permanent(address)) => {
            buf[24..32].copy_from_slice(&NDR);
            buf[36..44].copy_from_slice(&address.to_le_bytes());
            (0, 0)
        }
        Ok(Reply::Mapping(offset, len)) => {
            buf[24..32].copy_from_slice(&NDR);
            let address = if len == 0 { 0 } else { base + offset };
            buf[36..44].copy_from_slice(&address.to_le_bytes());
            (offset, len)
        }
        Err(code) => {
            buf[24..32].copy_from_slice(&NDR);
            buf[32..36].copy_from_slice(&code.to_le_bytes());
            (0, 0)
        }
    };
    buf[size + 4..size + 8].copy_from_slice(&(TRAILER_SIZE as u32).to_le_bytes());
    *out = [
        (size + TRAILER_SIZE) as u64,
        bytes,
        offset,
        u64::from(matches!(result, Ok(Reply::Release(..)))),
        if let Ok(Reply::Space(_)) = result {
            SPACE_WORDS as u64
        } else if let Ok(Reply::Members(_, n)) = result {
            n as u64
        } else {
            0
        },
    ];
    MSG_SUCCESS
}
