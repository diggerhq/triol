//! A polled virtio-fs transport (virtio device 26) over F09's virtio-mmio registers: the
//! [`Transport`] the FUSE [`Client`](crate::fuse::Client) uses for host shares.
//!
//! Original code, modelled on F09's `blk.rs`. One request is in flight at a time, on the
//! first request queue (queue 1); the high-priority queue (0) is set up but never used,
//! since FORGET is never sent. Every request is two descriptors: the request, readable by
//! the device, and the reply buffer, writable by it.

use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use core::sync::atomic::{fence, Ordering};

use crate::err::{Errno, Error, Result};
use crate::fuse::{Transport, REQ_MAX, RESP_MAX};
use tirol_virtio::mmio::*;

pub const DEVICE_FS: u32 = 26;
pub const TAG_MAX: usize = 36;
const QUEUE_SIZE: usize = 4;
const F_VERSION_1: u64 = 1 << 32;
const D_NEXT: u16 = 1;
const D_WRITE: u16 = 2;
const AVAIL_NO_INTERRUPT: u16 = 1;
const POLL_LIMIT: u32 = 200_000_000;

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct Desc {
    addr: u64,
    len: u32,
    flags: u16,
    next: u16,
}

#[repr(C, align(2))]
struct Avail {
    flags: u16,
    idx: u16,
    ring: [u16; QUEUE_SIZE],
    used_event: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct UsedElem {
    id: u32,
    len: u32,
}

#[repr(C, align(4))]
struct Used {
    flags: u16,
    idx: u16,
    ring: [UsedElem; QUEUE_SIZE],
    avail_event: u16,
}

#[repr(C, align(16))]
struct Ring {
    desc: [Desc; QUEUE_SIZE],
    avail: Avail,
    used: Used,
}

impl Ring {
    const fn new() -> Ring {
        const D: Desc = Desc {
            addr: 0,
            len: 0,
            flags: 0,
            next: 0,
        };
        const U: UsedElem = UsedElem { id: 0, len: 0 };
        Ring {
            desc: [D; QUEUE_SIZE],
            avail: Avail {
                flags: 0,
                idx: 0,
                ring: [0; QUEUE_SIZE],
                used_event: 0,
            },
            used: Used {
                flags: 0,
                idx: 0,
                ring: [U; QUEUE_SIZE],
                avail_event: 0,
            },
        }
    }
}

/// Everything the device may read or write. Same placement rules as F09's `DmaArea`.
#[repr(C, align(4096))]
pub struct FsArea {
    rings: [Ring; 2],
    req: [u8; REQ_MAX],
    resp: [u8; RESP_MAX],
}

impl FsArea {
    pub const fn new() -> Self {
        FsArea {
            rings: [Ring::new(), Ring::new()],
            req: [0; REQ_MAX],
            resp: [0; RESP_MAX],
        }
    }
}

impl Default for FsArea {
    fn default() -> Self {
        Self::new()
    }
}

pub struct VirtioFs<R: Regs> {
    regs: R,
    mem: *mut FsArea,
    pa: u64,
    next_avail: u16,
    last_used: u16,
    broken: bool,
    tag: [u8; TAG_MAX],
    tag_len: usize,
}

fn pa_of<T>(base: *mut FsArea, pa: u64, field: *const T) -> u64 {
    pa + (field as usize - base as usize) as u64
}

impl<R: Regs> VirtioFs<R> {
    /// Resets the device, brings queues 0 and 1 up and reads the tag.
    ///
    /// # Safety
    /// As F09's `Blk::init`: `mem` is valid, owned only by this driver for its lifetime and
    /// visible to the device at physical address `pa`.
    pub unsafe fn init(regs: R, mem: *mut FsArea, pa: u64) -> Result<Self> {
        let mut f = VirtioFs {
            regs,
            mem,
            pa,
            next_avail: 0,
            last_used: 0,
            broken: true,
            tag: [0; TAG_MAX],
            tag_len: 0,
        };
        // SAFETY: the caller's contract; the device is not yet using the area.
        unsafe { write_volatile(mem, FsArea::new()) };
        f.bring_up().map_err(|_| {
            let s = f.regs.read(STATUS);
            f.regs.write(STATUS, s | S_FAILED);
            Error::Errno(Errno::EIO)
        })?;
        Ok(f)
    }

    /// The share's tag from the device configuration.
    pub fn tag(&self) -> &[u8] {
        &self.tag[..self.tag_len]
    }

    fn bring_up(&mut self) -> core::result::Result<(), ()> {
        let r = &mut self.regs;
        if r.read(MAGIC) != MAGIC_VALUE || r.read(VERSION) != 2 || r.read(DEVICE_ID) != DEVICE_FS {
            return Err(());
        }
        r.write(STATUS, 0);
        let mut n = 0;
        while r.read(STATUS) != 0 {
            n += 1;
            if n > 1_000_000 {
                return Err(());
            }
        }
        r.write(STATUS, S_ACKNOWLEDGE);
        r.write(STATUS, S_ACKNOWLEDGE | S_DRIVER);
        r.write(DEVICE_FEATURES_SEL, 1);
        let hi = r.read(DEVICE_FEATURES) as u64;
        if (hi << 32) & F_VERSION_1 == 0 {
            return Err(());
        }
        // Only VERSION_1: no notification queue, no DAX window.
        r.write(DRIVER_FEATURES_SEL, 0);
        r.write(DRIVER_FEATURES, 0);
        r.write(DRIVER_FEATURES_SEL, 1);
        r.write(DRIVER_FEATURES, (F_VERSION_1 >> 32) as u32);
        r.write(STATUS, S_ACKNOWLEDGE | S_DRIVER | S_FEATURES_OK);
        if r.read(STATUS) & S_FEATURES_OK == 0 {
            return Err(());
        }
        for q in 0..2usize {
            r.write(QUEUE_SEL, q as u32);
            if r.read(QUEUE_READY) != 0 || (r.read(QUEUE_NUM_MAX) as usize) < QUEUE_SIZE {
                return Err(());
            }
            r.write(QUEUE_NUM, QUEUE_SIZE as u32);
            let m = self.mem;
            // SAFETY: field addresses only.
            let (d, a, u) = unsafe {
                (
                    addr_of!((*m).rings[q].desc),
                    addr_of!((*m).rings[q].avail),
                    addr_of!((*m).rings[q].used),
                )
            };
            let (d, a, u) = (
                pa_of(m, self.pa, d),
                pa_of(m, self.pa, a),
                pa_of(m, self.pa, u),
            );
            r.write(QUEUE_DESC_LOW, d as u32);
            r.write(QUEUE_DESC_HIGH, (d >> 32) as u32);
            r.write(QUEUE_DRIVER_LOW, a as u32);
            r.write(QUEUE_DRIVER_HIGH, (a >> 32) as u32);
            r.write(QUEUE_DEVICE_LOW, u as u32);
            r.write(QUEUE_DEVICE_HIGH, (u >> 32) as u32);
            // SAFETY: the device does not use the ring until QueueReady.
            unsafe { write_volatile(addr_of_mut!((*m).rings[q].avail.flags), AVAIL_NO_INTERRUPT) };
            fence(Ordering::SeqCst);
            r.write(QUEUE_READY, 1);
        }
        // Config: tag[36] (NUL-padded), then le32 num_request_queues.
        let mut ok = false;
        for _ in 0..16 {
            let g = r.read(CONFIG_GENERATION);
            for i in 0..TAG_MAX / 4 {
                let w = r.read(CONFIG + 4 * i).to_le_bytes();
                self.tag[4 * i..4 * i + 4].copy_from_slice(&w);
            }
            let queues = r.read(CONFIG + TAG_MAX);
            if r.read(CONFIG_GENERATION) == g {
                if queues == 0 {
                    return Err(());
                }
                ok = true;
                break;
            }
        }
        if !ok {
            return Err(());
        }
        self.tag_len = self.tag.iter().position(|c| *c == 0).unwrap_or(TAG_MAX);
        r.write(
            STATUS,
            S_ACKNOWLEDGE | S_DRIVER | S_FEATURES_OK | S_DRIVER_OK,
        );
        self.broken = false;
        Ok(())
    }
}

impl<R: Regs> Transport for VirtioFs<R> {
    fn call(&mut self, req: &[u8], resp: &mut [u8]) -> Result<usize> {
        let eio = Error::Errno(Errno::EIO);
        if self.broken || req.len() > REQ_MAX {
            return Err(eio);
        }
        let want = resp.len().min(RESP_MAX);
        let m = self.mem;
        // SAFETY: `init`'s contract. One request is in flight at a time, so the device does
        // not read these fields until the QueueNotify below.
        unsafe {
            let rq = addr_of_mut!((*m).req) as *mut u8;
            for (i, b) in req.iter().enumerate() {
                write_volatile(rq.add(i), *b);
            }
            let req_pa = pa_of(m, self.pa, addr_of!((*m).req));
            let resp_pa = pa_of(m, self.pa, addr_of!((*m).resp));
            write_volatile(
                addr_of_mut!((*m).rings[1].desc[0]),
                Desc {
                    addr: req_pa,
                    len: req.len() as u32,
                    flags: D_NEXT,
                    next: 1,
                },
            );
            write_volatile(
                addr_of_mut!((*m).rings[1].desc[1]),
                Desc {
                    addr: resp_pa,
                    len: want as u32,
                    flags: D_WRITE,
                    next: 0,
                },
            );
            let slot = self.next_avail as usize % QUEUE_SIZE;
            write_volatile(addr_of_mut!((*m).rings[1].avail.ring[slot]), 0);
            fence(Ordering::SeqCst);
            self.next_avail = self.next_avail.wrapping_add(1);
            write_volatile(addr_of_mut!((*m).rings[1].avail.idx), self.next_avail);
            fence(Ordering::SeqCst);
        }
        self.regs.write(QUEUE_NOTIFY, 1);
        let mut polls = 0u32;
        loop {
            fence(Ordering::SeqCst);
            // SAFETY: device-written field, read volatile.
            let idx = unsafe { read_volatile(addr_of!((*m).rings[1].used.idx)) };
            if idx != self.last_used {
                break;
            }
            polls += 1;
            if polls >= POLL_LIMIT || self.regs.read(STATUS) & S_NEEDS_RESET != 0 {
                self.broken = true;
                return Err(eio);
            }
            core::hint::spin_loop();
        }
        fence(Ordering::SeqCst);
        let slot = self.last_used as usize % QUEUE_SIZE;
        // SAFETY: the device published this element before advancing used.idx.
        let elem = unsafe { read_volatile(addr_of!((*m).rings[1].used.ring[slot])) };
        self.last_used = self.last_used.wrapping_add(1);
        let n = elem.len as usize;
        if elem.id != 0 || n > want {
            self.broken = true;
            return Err(eio);
        }
        // SAFETY: the device is done with the reply buffer (the element was published).
        unsafe {
            let rp = addr_of!((*m).resp) as *const u8;
            for (i, b) in resp[..n].iter_mut().enumerate() {
                *b = read_volatile(rp.add(i));
            }
        }
        Ok(n)
    }
}
