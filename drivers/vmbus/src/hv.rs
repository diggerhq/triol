//! Hyper-V hypercalls over SMCCC `hvc #0` and the synthetic interrupt controller (SynIC).

use crate::abi::*;
use crate::mem::{barrier, Platform, Region};
use crate::Error;

/// Status from bits 15:0 of a hypercall result.
pub fn status(x0: u64) -> u16 {
    x0 as u16
}

/// Ask the hypervisor for its vendor UID and check it is Hyper-V.
/// Returns the four UID words either way so a run can record what it saw.
pub fn detect<P: Platform>(p: &mut P) -> Result<[u32; 4], ([u32; 4], Error)> {
    let r = p.hvc([SMCCC_VENDOR_HYP_CALL_UID, 0, 0, 0, 0, 0, 0, 0]);
    let uid = [r[0] as u32, r[1] as u32, r[2] as u32, r[3] as u32];
    if r[0] == SMCCC_NOT_SUPPORTED || r[0] as u32 == u32::MAX {
        return Err((uid, Error::NotHyperV));
    }
    if uid != HYPERV_UID {
        return Err((uid, Error::NotHyperV));
    }
    Ok(uid)
}

fn check(code: u64, x0: u64) -> Result<(), Error> {
    match status(x0) {
        HV_STATUS_SUCCESS => Ok(()),
        s => Err(Error::Hypercall {
            code: code as u16,
            status: s,
        }),
    }
}

/// HvCallSetVpRegisters, fast form, one register, current partition and VP.
pub fn set_reg<P: Platform>(p: &mut P, reg: u32, value: u64) -> Result<(), Error> {
    let control = HVCALL_SET_VP_REGISTERS | HV_CONTROL_FAST | HV_CONTROL_REP_COUNT_1;
    let r = p.hvc([
        HV_FUNC_ID,
        control,
        HV_PARTITION_ID_SELF,
        HV_VP_INDEX_SELF,
        reg as u64,
        0,
        value,
        0,
    ]);
    check(HVCALL_SET_VP_REGISTERS, r[0])
}

/// HvCallGetVpRegisters, fast form with extended output: value returned in x6 (low 64 bits).
pub fn get_reg<P: Platform>(p: &mut P, reg: u32) -> Result<u64, Error> {
    let control = HVCALL_GET_VP_REGISTERS | HV_CONTROL_FAST | HV_CONTROL_REP_COUNT_1;
    let r = p.hvc([
        HV_FUNC_ID,
        control,
        HV_PARTITION_ID_SELF,
        HV_VP_INDEX_SELF,
        reg as u64,
        0,
        0,
        0,
    ]);
    check(HVCALL_GET_VP_REGISTERS, r[0])?;
    Ok(r[6])
}

/// HvCallPostMessage (slow form): `page` is the input page, filled here.
pub fn post_message<P: Platform>(
    p: &mut P,
    page: &Region,
    connection_id: u32,
    payload: &[u8],
) -> Result<(), Error> {
    if payload.is_empty() || payload.len() > HV_MESSAGE_PAYLOAD {
        return Err(Error::BadMessage("post size"));
    }
    page.write_u32(POST_CONNECTION_ID, connection_id);
    page.write_u32(POST_CONNECTION_ID + 4, 0);
    page.write_u32(POST_MESSAGE_TYPE, HVMSG_VMBUS);
    page.write_u32(POST_PAYLOAD_SIZE, payload.len() as u32);
    page.write_bytes(POST_PAYLOAD, payload);
    barrier();
    // The host may be briefly out of message buffers; retry a bounded number of times.
    for _ in 0..crate::POLL_LIMIT {
        let r = p.hvc([HV_FUNC_ID, HVCALL_POST_MESSAGE, page.gpa(), 0, 0, 0, 0, 0]);
        match status(r[0]) {
            HV_STATUS_INSUFFICIENT_BUFFERS => p.relax(),
            _ => return check(HVCALL_POST_MESSAGE, r[0]),
        }
    }
    Err(Error::Timeout("post_message buffers"))
}

/// HvCallSignalEvent (fast form): connection id in bits 31:0, flag number in 47:32.
pub fn signal_event<P: Platform>(p: &mut P, connection_id: u32) -> Result<(), Error> {
    let r = p.hvc([
        HV_FUNC_ID,
        HVCALL_SIGNAL_EVENT | HV_CONTROL_FAST,
        connection_id as u64,
        0,
        0,
        0,
        0,
        0,
    ]);
    check(HVCALL_SIGNAL_EVENT, r[0])
}

/// The SynIC state of the boot vCPU: message and event-flag pages, VMBus SINT configured.
pub struct Synic {
    pub simp: Region,
    pub siefp: Region,
}

/// A message taken out of the VMBus SINT slot.
pub struct HvMessage {
    pub kind: u32,
    pub len: usize,
    pub payload: [u8; HV_MESSAGE_PAYLOAD],
}

impl Synic {
    /// Register the guest, map SIMP and SIEFP, route the VMBus SINT to `vector` (the PPI
    /// given by ACPI, see `Discovery`) and enable the SynIC.
    pub fn enable<P: Platform>(p: &mut P, vector: u8) -> Result<Synic, Error> {
        set_reg(p, HV_REG_GUEST_OS_ID, TIROL_GUEST_OS_ID)?;
        let simp = p.alloc(1).ok_or(Error::NoMemory)?;
        let siefp = p.alloc(1).ok_or(Error::NoMemory)?;
        let old = get_reg(p, HV_REG_SIMP)?;
        set_reg(
            p,
            HV_REG_SIMP,
            (old & 0xfff & !SIMP_ENABLE) | simp.gpa() | SIMP_ENABLE,
        )?;
        let old = get_reg(p, HV_REG_SIEFP)?;
        set_reg(
            p,
            HV_REG_SIEFP,
            (old & 0xfff & !SIEFP_ENABLE) | siefp.gpa() | SIEFP_ENABLE,
        )?;
        let sint = HV_REG_SINT0 + VMBUS_SINT as u32;
        let old = get_reg(p, sint)?;
        let new = (old & !0xff & !SINT_MASKED) | vector as u64 | SINT_AUTO_EOI;
        set_reg(p, sint, new)?;
        let old = get_reg(p, HV_REG_SCONTROL)?;
        set_reg(p, HV_REG_SCONTROL, old | SCONTROL_ENABLE)?;
        Ok(Synic { simp, siefp })
    }

    fn slot(&self) -> usize {
        VMBUS_SINT as usize * HV_MESSAGE_SIZE
    }

    /// Take the message in the VMBus slot, if any. The slot is always released (type set to
    /// none, end-of-message signalled when another message is pending), including for a
    /// message that is then rejected, so one bad message cannot wedge the SINT.
    pub fn take<P: Platform>(&self, p: &mut P) -> Result<Option<HvMessage>, Error> {
        let s = self.slot();
        let kind = self.simp.read_u32(s + MSG_TYPE);
        if kind == HVMSG_NONE {
            return Ok(None);
        }
        barrier();
        let len = self.simp.read_u8(s + MSG_PAYLOAD_SIZE) as usize;
        let mut m = HvMessage {
            kind,
            len,
            payload: [0; HV_MESSAGE_PAYLOAD],
        };
        let copy = len.min(HV_MESSAGE_PAYLOAD);
        self.simp
            .read_bytes(s + MSG_PAYLOAD, &mut m.payload[..copy]);
        let flags = self.simp.read_u8(s + MSG_FLAGS);
        barrier();
        self.simp.write_u32(s + MSG_TYPE, HVMSG_NONE);
        barrier();
        if flags & MSG_FLAG_PENDING != 0 {
            set_reg(p, HV_REG_EOM, 0)?;
        }
        if cfg!(not(feature = "no-type-check")) && kind != HVMSG_VMBUS {
            return Err(Error::UnknownHvMessage(kind));
        }
        if !(8..=HV_MESSAGE_PAYLOAD).contains(&len) {
            return Err(Error::BadMessage("hv payload size"));
        }
        Ok(Some(m))
    }
}
