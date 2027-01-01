//! Public Darwin surface K04 adds: call numbers, `KEVENT_FLAG_*`, the
//! dispatch-era filter and note bits, and the `kevent64_s` / `kevent_qos_s`
//! wire layouts.
//!
//! Sources (public interface facts, see PROVENANCE.json): the numeric values
//! in Darwin's `sys/event.h`, `sys/syscall.h` and `mach/message.h` as
//! documented publicly; nothing beyond numeric constants and field order is
//! taken. Every layout is encoded and decoded field by field from
//! little-endian bytes; input bytes are never cast to a host struct.

pub use tirol_events::abi::errno;
pub use tirol_events::abi::{
    EVFILT_AIO, EVFILT_EXCEPT, EVFILT_FS, EVFILT_MACHPORT, EVFILT_PROC, EVFILT_READ, EVFILT_SIGNAL,
    EVFILT_TIMER, EVFILT_USER, EVFILT_VM, EVFILT_VNODE, EVFILT_WRITE, EV_ADD, EV_CLEAR, EV_DELETE,
    EV_DISABLE, EV_DISPATCH, EV_ENABLE, EV_EOF, EV_ERROR, EV_ONESHOT, EV_RECEIPT,
    EV_UDATA_SPECIFIC, NOTE_ABSOLUTE, NOTE_FFAND, NOTE_FFCOPY, NOTE_FFCTRLMASK, NOTE_FFLAGSMASK,
    NOTE_FFNOP, NOTE_FFOR, NOTE_NSECONDS, NOTE_SECONDS, NOTE_TRIGGER, NOTE_USECONDS, NSEC_PER_SEC,
};

/// Errno values K04 adds to F07's list.
pub const EEXIST: i32 = 17;

/// BSD call numbers (x16, `svc #0x80`).
pub const SYS_KEVENT64: u64 = 369;
pub const SYS_KEVENT_QOS: u64 = 374;
pub const SYS_KEVENT_ID: u64 = 375;

pub const EVFILT_WORKLOOP: i16 = -17;

/// `EV_VANISHED`: report a Mach source whose port died.
pub const EV_VANISHED: u16 = 0x0200;

/// Change flags K04 accepts; any other bit is ENOTSUP.
pub const EV_ACCEPT: u16 = EV_ADD
    | EV_DELETE
    | EV_ENABLE
    | EV_DISABLE
    | EV_ONESHOT
    | EV_CLEAR
    | EV_RECEIPT
    | EV_DISPATCH
    | EV_UDATA_SPECIFIC
    | EV_VANISHED;
/// Flags a knote keeps.
pub const EV_KEEP: u16 =
    EV_ONESHOT | EV_CLEAR | EV_RECEIPT | EV_DISPATCH | EV_UDATA_SPECIFIC | EV_VANISHED;
/// Kept flags that are reported back on every event.
pub const EV_REPORT: u16 = EV_ONESHOT | EV_CLEAR | EV_RECEIPT | EV_DISPATCH | EV_UDATA_SPECIFIC;

// ---- call flags -----------------------------------------------------------

pub const KEVENT_FLAG_IMMEDIATE: u32 = 0x1;
pub const KEVENT_FLAG_ERROR_EVENTS: u32 = 0x2;
pub const KEVENT_FLAG_STACK_DATA: u32 = 0x4;
pub const KEVENT_FLAG_WORKQ: u32 = 0x20;
pub const KEVENT_FLAG_WORKLOOP: u32 = 0x400;
pub const KEVENT_FLAG_PARKING: u32 = 0x800;
pub const KEVENT_FLAG_DYNAMIC_KQ_MUST_EXIST: u32 = 0x4000;
pub const KEVENT_FLAG_DYNAMIC_KQ_MUST_NOT_EXIST: u32 = 0x8000;
pub const KEVENT_FLAG_DYNAMIC: u32 =
    KEVENT_FLAG_DYNAMIC_KQ_MUST_EXIST | KEVENT_FLAG_DYNAMIC_KQ_MUST_NOT_EXIST;
pub const KEVENT_FLAG_ACCEPT: u32 = KEVENT_FLAG_IMMEDIATE
    | KEVENT_FLAG_ERROR_EVENTS
    | KEVENT_FLAG_WORKQ
    | KEVENT_FLAG_WORKLOOP
    | KEVENT_FLAG_DYNAMIC;

// ---- EVFILT_TIMER ---------------------------------------------------------

pub const NOTE_LEEWAY: u32 = 0x10;
pub const NOTE_CRITICAL: u32 = 0x20;
pub const NOTE_BACKGROUND: u32 = 0x40;
pub const NOTE_MACH_CONTINUOUS_TIME: u32 = 0x80;
pub const NOTE_MACHTIME: u32 = 0x100;
pub const NOTE_TIMER_UNITS: u32 = NOTE_SECONDS | NOTE_USECONDS | NOTE_NSECONDS | NOTE_MACHTIME;
pub const NOTE_TIMER_ACCEPT: u32 = NOTE_TIMER_UNITS
    | NOTE_ABSOLUTE
    | NOTE_LEEWAY
    | NOTE_CRITICAL
    | NOTE_BACKGROUND
    | NOTE_MACH_CONTINUOUS_TIME;

// ---- EVFILT_MACHPORT ------------------------------------------------------

pub const MACH_RCV_MSG: u32 = 0x2;
pub const MACH_RCV_LARGE: u32 = 0x4;
pub const MACH_RCV_VOUCHER: u32 = 0x800;
pub const MACH_RCV_TRAILER_MASK: u32 = 0xff00_0000;
pub const MACH_RCV_ACCEPT: u32 =
    MACH_RCV_MSG | MACH_RCV_LARGE | MACH_RCV_VOUCHER | MACH_RCV_TRAILER_MASK;
pub const MACH_MSG_SUCCESS: u32 = 0;
pub const MACH_RCV_TOO_LARGE: u32 = 0x1000_4004;

// ---- layouts --------------------------------------------------------------

/// The union of both wire forms; the engine works on this.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kev {
    pub ident: u64,
    pub filter: i16,
    pub flags: u16,
    pub qos: i32,
    pub udata: u64,
    pub fflags: u32,
    pub xflags: u32,
    pub data: i64,
    pub ext: [u64; 4],
}

pub const KEVENT64_SIZE: usize = 48;
pub const KEVENT_QOS_SIZE: usize = 72;

fn u64at(b: &[u8], o: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[o..o + 8]);
    u64::from_le_bytes(a)
}
fn u32at(b: &[u8], o: usize) -> u32 {
    let mut a = [0u8; 4];
    a.copy_from_slice(&b[o..o + 4]);
    u32::from_le_bytes(a)
}
fn u16at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

impl Kev {
    /// `struct kevent64_s`: ident, filter, flags, fflags, data, udata, ext[2].
    pub fn decode64(b: &[u8; KEVENT64_SIZE]) -> Self {
        Self {
            ident: u64at(b, 0),
            filter: u16at(b, 8) as i16,
            flags: u16at(b, 10),
            fflags: u32at(b, 12),
            data: u64at(b, 16) as i64,
            udata: u64at(b, 24),
            ext: [u64at(b, 32), u64at(b, 40), 0, 0],
            qos: 0,
            xflags: 0,
        }
    }

    pub fn encode64(&self) -> [u8; KEVENT64_SIZE] {
        let mut b = [0u8; KEVENT64_SIZE];
        b[0..8].copy_from_slice(&self.ident.to_le_bytes());
        b[8..10].copy_from_slice(&self.filter.to_le_bytes());
        b[10..12].copy_from_slice(&self.flags.to_le_bytes());
        b[12..16].copy_from_slice(&self.fflags.to_le_bytes());
        b[16..24].copy_from_slice(&self.data.to_le_bytes());
        b[24..32].copy_from_slice(&self.udata.to_le_bytes());
        b[32..40].copy_from_slice(&self.ext[0].to_le_bytes());
        b[40..48].copy_from_slice(&self.ext[1].to_le_bytes());
        b
    }

    /// `struct kevent_qos_s`: ident, filter, flags, qos, udata, fflags,
    /// xflags, data, ext[4].
    pub fn decode_qos(b: &[u8; KEVENT_QOS_SIZE]) -> Self {
        Self {
            ident: u64at(b, 0),
            filter: u16at(b, 8) as i16,
            flags: u16at(b, 10),
            qos: u32at(b, 12) as i32,
            udata: u64at(b, 16),
            fflags: u32at(b, 24),
            xflags: u32at(b, 28),
            data: u64at(b, 32) as i64,
            ext: [u64at(b, 40), u64at(b, 48), u64at(b, 56), u64at(b, 64)],
        }
    }

    pub fn encode_qos(&self) -> [u8; KEVENT_QOS_SIZE] {
        let mut b = [0u8; KEVENT_QOS_SIZE];
        b[0..8].copy_from_slice(&self.ident.to_le_bytes());
        b[8..10].copy_from_slice(&self.filter.to_le_bytes());
        b[10..12].copy_from_slice(&self.flags.to_le_bytes());
        b[12..16].copy_from_slice(&self.qos.to_le_bytes());
        b[16..24].copy_from_slice(&self.udata.to_le_bytes());
        b[24..28].copy_from_slice(&self.fflags.to_le_bytes());
        b[28..32].copy_from_slice(&self.xflags.to_le_bytes());
        b[32..40].copy_from_slice(&self.data.to_le_bytes());
        for (i, e) in self.ext.iter().enumerate() {
            b[40 + 8 * i..48 + 8 * i].copy_from_slice(&e.to_le_bytes());
        }
        b
    }
}

/// Mach time to ns with the timebase `numer/denom`, floor, saturating.
pub fn mach_to_ns(ticks: u64, numer: u32, denom: u32) -> u64 {
    if denom == 0 {
        return u64::MAX;
    }
    let v = ticks as u128 * numer as u128 / denom as u128;
    v.min(u64::MAX as u128) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kevent64_offsets_and_round_trip() {
        let e = Kev {
            ident: 0x0102_0304_0506_0708,
            filter: EVFILT_MACHPORT,
            flags: EV_ADD | EV_UDATA_SPECIFIC,
            fflags: MACH_RCV_MSG,
            data: -3,
            udata: 0xaa,
            ext: [0x1000, 0x40, 0, 0],
            ..Default::default()
        };
        let b = e.encode64();
        assert_eq!(&b[0..8], &[8, 7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(&b[8..10], &[0xf8, 0xff]);
        assert_eq!(&b[10..12], &[0x01, 0x01]);
        assert_eq!(&b[12..16], &[2, 0, 0, 0]);
        assert_eq!(b[16], 0xfd);
        assert_eq!(&b[24..32], &[0xaa, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&b[32..34], &[0x00, 0x10]);
        assert_eq!(b[40], 0x40);
        assert_eq!(Kev::decode64(&b), e);
    }

    #[test]
    fn kevent_qos_offsets_and_round_trip() {
        let e = Kev {
            ident: 7,
            filter: EVFILT_TIMER,
            flags: EV_ADD | EV_DISPATCH,
            qos: 0x2100,
            udata: 0xbeef,
            fflags: NOTE_LEEWAY | NOTE_MACHTIME | NOTE_ABSOLUTE,
            xflags: 5,
            data: 24_000_000,
            ext: [1, 2, 3, 4],
        };
        let b = e.encode_qos();
        assert_eq!(&b[8..10], &[0xf9, 0xff]);
        assert_eq!(&b[12..16], &[0x00, 0x21, 0, 0]);
        assert_eq!(&b[16..18], &[0xef, 0xbe]);
        assert_eq!(&b[24..28], &[0x18, 0x01, 0, 0]);
        assert_eq!(b[28], 5);
        assert_eq!(&b[32..36], &24_000_000u32.to_le_bytes());
        assert_eq!(b[40], 1);
        assert_eq!(b[64], 4);
        assert_eq!(Kev::decode_qos(&b), e);
    }

    #[test]
    fn mach_time() {
        assert_eq!(mach_to_ns(24_000_000, 125, 3), 1_000_000_000);
        assert_eq!(mach_to_ns(1, 125, 3), 41);
        assert_eq!(mach_to_ns(u64::MAX, 125, 3), u64::MAX);
        assert_eq!(mach_to_ns(5, 1, 1), 5);
    }
}
