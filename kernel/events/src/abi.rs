//! Public Darwin surface: call numbers, constants and wire layouts.
//!
//! Sources (public interface facts, see PROVENANCE.json): XNU
//! `bsd/kern/syscalls.master` (numbers), `bsd/sys/event.h`, `bsd/sys/poll.h`,
//! `bsd/sys/errno.h` (APSL-2.0 headers, read as data; nothing copied beyond
//! numeric constants). Every layout is encoded and decoded field by field from
//! little-endian bytes; input bytes are never cast to a host struct.
//!
//! Only what F07 implements is listed as supported. The other known filters
//! are named so they can be refused with an explicit error instead of
//! `EINVAL` for an unknown number.

/// BSD call numbers (selector in x16, `svc #0x80`).
pub const SYS_POLL: u64 = 230;
pub const SYS_KQUEUE: u64 = 362;
pub const SYS_KEVENT: u64 = 363;
/// Known, deliberately unsupported (ENOSYS): select, kevent64, kevent_qos,
/// kevent_id and the workqueue calls libdispatch uses.
pub const SYS_SELECT: u64 = 93;
pub const SYS_KEVENT64: u64 = 369;
pub const SYS_KEVENT_QOS: u64 = 374;
pub const SYS_KEVENT_ID: u64 = 375;
pub const SYS_WORKQ_OPEN: u64 = 367;
pub const SYS_WORKQ_KERNRETURN: u64 = 368;

/// Darwin errno values used here.
pub mod errno {
    pub const ENOENT: i32 = 2;
    pub const EINTR: i32 = 4;
    pub const EBADF: i32 = 9;
    pub const ENOMEM: i32 = 12;
    pub const EFAULT: i32 = 14;
    pub const EINVAL: i32 = 22;
    pub const EMFILE: i32 = 24;
    pub const ENOTSUP: i32 = 45;
    pub const ENOSYS: i32 = 78;
}

// ---- kevent ---------------------------------------------------------------

pub const EVFILT_READ: i16 = -1;
pub const EVFILT_WRITE: i16 = -2;
pub const EVFILT_AIO: i16 = -3;
pub const EVFILT_VNODE: i16 = -4;
pub const EVFILT_PROC: i16 = -5;
pub const EVFILT_SIGNAL: i16 = -6;
pub const EVFILT_TIMER: i16 = -7;
pub const EVFILT_MACHPORT: i16 = -8;
pub const EVFILT_FS: i16 = -9;
pub const EVFILT_USER: i16 = -10;
pub const EVFILT_VM: i16 = -12;
pub const EVFILT_EXCEPT: i16 = -15;

pub const EV_ADD: u16 = 0x0001;
pub const EV_DELETE: u16 = 0x0002;
pub const EV_ENABLE: u16 = 0x0004;
pub const EV_DISABLE: u16 = 0x0008;
pub const EV_ONESHOT: u16 = 0x0010;
pub const EV_CLEAR: u16 = 0x0020;
pub const EV_RECEIPT: u16 = 0x0040;
pub const EV_DISPATCH: u16 = 0x0080;
pub const EV_UDATA_SPECIFIC: u16 = 0x0100;
pub const EV_ERROR: u16 = 0x4000;
pub const EV_EOF: u16 = 0x8000;

/// Flags a knote keeps and reports back (action bits are stripped).
pub const EV_PERSIST: u16 = EV_ONESHOT | EV_CLEAR | EV_RECEIPT | EV_DISPATCH;
/// Flags F07 accepts in a change. Anything else is refused with ENOTSUP.
pub const EV_SUPPORTED: u16 =
    EV_ADD | EV_DELETE | EV_ENABLE | EV_DISABLE | EV_ONESHOT | EV_CLEAR | EV_RECEIPT | EV_DISPATCH;

pub const NOTE_TRIGGER: u32 = 0x0100_0000;
pub const NOTE_FFNOP: u32 = 0x0000_0000;
pub const NOTE_FFAND: u32 = 0x4000_0000;
pub const NOTE_FFOR: u32 = 0x8000_0000;
pub const NOTE_FFCOPY: u32 = 0xc000_0000;
pub const NOTE_FFCTRLMASK: u32 = 0xc000_0000;
pub const NOTE_FFLAGSMASK: u32 = 0x00ff_ffff;

/// EVFILT_TIMER units. No unit bit means milliseconds.
pub const NOTE_SECONDS: u32 = 0x0000_0001;
pub const NOTE_USECONDS: u32 = 0x0000_0002;
pub const NOTE_NSECONDS: u32 = 0x0000_0004;
pub const NOTE_ABSOLUTE: u32 = 0x0000_0008;

/// `struct kevent` on arm64: ident (uintptr_t), filter (int16), flags
/// (uint16), fflags (uint32), data (intptr_t), udata (void *). 32 bytes.
pub const KEVENT_SIZE: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KEvent {
    pub ident: u64,
    pub filter: i16,
    pub flags: u16,
    pub fflags: u32,
    pub data: i64,
    pub udata: u64,
}

impl KEvent {
    pub fn decode(b: &[u8; KEVENT_SIZE]) -> Self {
        let u64at = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        Self {
            ident: u64at(0),
            filter: i16::from_le_bytes([b[8], b[9]]),
            flags: u16::from_le_bytes([b[10], b[11]]),
            fflags: u32::from_le_bytes(b[12..16].try_into().unwrap()),
            data: u64at(16) as i64,
            udata: u64at(24),
        }
    }

    pub fn encode(&self) -> [u8; KEVENT_SIZE] {
        let mut b = [0u8; KEVENT_SIZE];
        b[0..8].copy_from_slice(&self.ident.to_le_bytes());
        b[8..10].copy_from_slice(&self.filter.to_le_bytes());
        b[10..12].copy_from_slice(&self.flags.to_le_bytes());
        b[12..16].copy_from_slice(&self.fflags.to_le_bytes());
        b[16..24].copy_from_slice(&self.data.to_le_bytes());
        b[24..32].copy_from_slice(&self.udata.to_le_bytes());
        b
    }
}

// ---- poll -----------------------------------------------------------------

pub const POLLIN: i16 = 0x0001;
pub const POLLPRI: i16 = 0x0002;
pub const POLLOUT: i16 = 0x0004;
pub const POLLRDNORM: i16 = 0x0040;
pub const POLLWRNORM: i16 = POLLOUT;
pub const POLLRDBAND: i16 = 0x0080;
pub const POLLWRBAND: i16 = 0x0100;
pub const POLLERR: i16 = 0x0008;
pub const POLLHUP: i16 = 0x0010;
pub const POLLNVAL: i16 = 0x0020;

/// `struct pollfd`: int fd, short events, short revents. 8 bytes.
pub const POLLFD_SIZE: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PollFd {
    pub fd: i32,
    pub events: i16,
    pub revents: i16,
}

impl PollFd {
    pub fn decode(b: &[u8; POLLFD_SIZE]) -> Self {
        Self {
            fd: i32::from_le_bytes(b[0..4].try_into().unwrap()),
            events: i16::from_le_bytes([b[4], b[5]]),
            revents: i16::from_le_bytes([b[6], b[7]]),
        }
    }

    pub fn encode(&self) -> [u8; POLLFD_SIZE] {
        let mut b = [0u8; POLLFD_SIZE];
        b[0..4].copy_from_slice(&self.fd.to_le_bytes());
        b[4..6].copy_from_slice(&self.events.to_le_bytes());
        b[6..8].copy_from_slice(&self.revents.to_le_bytes());
        b
    }
}

// ---- time -----------------------------------------------------------------

pub const NSEC_PER_SEC: u64 = 1_000_000_000;

/// `struct timespec` (tv_sec: long, tv_nsec: long) to nanoseconds, saturating.
/// Negative seconds or nanoseconds outside 0..1e9 are EINVAL.
pub fn timespec_ns(sec: i64, nsec: i64) -> Result<u64, i32> {
    if sec < 0 || !(0..NSEC_PER_SEC as i64).contains(&nsec) {
        return Err(errno::EINVAL);
    }
    Ok((sec as u64)
        .saturating_mul(NSEC_PER_SEC)
        .saturating_add(nsec as u64))
}

/// poll's int timeout in milliseconds: negative means forever.
pub fn poll_timeout_ns(ms: i32) -> Option<u64> {
    if ms < 0 {
        None
    } else {
        Some(ms as u64 * 1_000_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kevent_round_trip_and_offsets() {
        let e = KEvent {
            ident: 0x0102_0304_0506_0708,
            filter: EVFILT_USER,
            flags: EV_ADD | EV_CLEAR,
            fflags: NOTE_TRIGGER | 5,
            data: -2,
            udata: 0xdead_beef,
        };
        let b = e.encode();
        assert_eq!(&b[0..8], &[8, 7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(&b[8..10], &[0xf6, 0xff]);
        assert_eq!(&b[10..12], &[0x21, 0]);
        assert_eq!(
            &b[16..24],
            &[0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]
        );
        assert_eq!(KEvent::decode(&b), e);
    }

    #[test]
    fn pollfd_round_trip() {
        let p = PollFd {
            fd: -1,
            events: POLLIN | POLLOUT,
            revents: POLLNVAL,
        };
        let b = p.encode();
        assert_eq!(b, [0xff, 0xff, 0xff, 0xff, 5, 0, 0x20, 0]);
        assert_eq!(PollFd::decode(&b), p);
    }

    #[test]
    fn timespec_bounds() {
        assert_eq!(timespec_ns(0, 0), Ok(0));
        assert_eq!(timespec_ns(1, 5), Ok(1_000_000_005));
        assert_eq!(timespec_ns(-1, 0), Err(errno::EINVAL));
        assert_eq!(timespec_ns(0, 1_000_000_000), Err(errno::EINVAL));
        assert_eq!(timespec_ns(i64::MAX, 0), Ok(u64::MAX));
        assert_eq!(poll_timeout_ns(-1), None);
        assert_eq!(poll_timeout_ns(3), Some(3_000_000));
    }
}
