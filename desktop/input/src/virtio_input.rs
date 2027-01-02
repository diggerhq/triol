//! virtio-input driver (virtio 1.x, MMIO transport): identifies the device from its config
//! space and delivers eventq events. Queue 0 (eventq) holds QUEUE_SIZE device-writable 8-byte
//! buffers, re-posted as soon as each event is read. The status queue (LEDs) is not set up.
use crate::evdev::{self, Event};
use crate::{AbsRange, DeviceKind};
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use core::sync::atomic::{fence, Ordering};
use tirol_virtio::mmio::*;

pub const DEVICE_INPUT: u32 = 18;
pub const QUEUE_SIZE: usize = 64;
const F_VERSION_1: u64 = 1 << 32;
const DESC_WRITE: u16 = 2;

const CFG_ID_NAME: u8 = 0x01;
const CFG_EV_BITS: u8 = 0x11;
const CFG_ABS_INFO: u8 = 0x12;

#[repr(C)]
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

/// Memory the device reads and writes, reachable at the physical address given to `init`.
#[repr(C, align(4096))]
pub struct DmaArea {
    desc: [Desc; QUEUE_SIZE],
    avail: Avail,
    used: Used,
    events: [[u8; 8]; QUEUE_SIZE],
}

impl DmaArea {
    pub const fn new() -> Self {
        Self {
            desc: [Desc {
                addr: 0,
                len: 0,
                flags: 0,
                next: 0,
            }; QUEUE_SIZE],
            avail: Avail {
                flags: 0,
                idx: 0,
                ring: [0; QUEUE_SIZE],
                used_event: 0,
            },
            used: Used {
                flags: 0,
                idx: 0,
                ring: [UsedElem { id: 0, len: 0 }; QUEUE_SIZE],
                avail_event: 0,
            },
            events: [[0; 8]; QUEUE_SIZE],
        }
    }
}

impl Default for DmaArea {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NoDevice,
    Version(u32),
    NotInput(u32),
    NoVersion1,
    FeaturesRejected,
    Queue(u32),
    /// Capability bits match no known device kind.
    Kind,
    /// A used element named a descriptor the driver never posted, or a short event.
    Protocol,
}

pub struct VirtioInput<R: Regs> {
    regs: R,
    mem: *mut DmaArea,
    pub kind: DeviceKind,
    pub name: [u8; 32],
    pub name_len: usize,
    pub abs_x: AbsRange,
    pub abs_y: AbsRange,
    last_used: u16,
    next_avail: u16,
}

fn pa_of<T>(base: *mut DmaArea, pa: u64, field: *const T) -> u64 {
    pa + (field as usize - base as usize) as u64
}

impl<R: Regs> VirtioInput<R> {
    /// Reset the device, identify it and bring the event queue up.
    ///
    /// # Safety
    /// `mem` must be valid, exclusively owned by this driver for its lifetime and visible to
    /// the device at physical address `pa`.
    pub unsafe fn init(mut regs: R, mem: *mut DmaArea, pa: u64) -> Result<Self, Error> {
        if regs.read(MAGIC) != MAGIC_VALUE {
            return Err(Error::NoDevice);
        }
        let v = regs.read(VERSION);
        if v != 2 {
            return Err(Error::Version(v));
        }
        let id = regs.read(DEVICE_ID);
        if id != DEVICE_INPUT {
            return Err(Error::NotInput(id));
        }
        regs.write(STATUS, 0);
        while regs.read(STATUS) != 0 {
            core::hint::spin_loop();
        }
        // SAFETY: the caller's contract; the device was reset and holds no reference.
        unsafe { write_volatile(mem, DmaArea::new()) };
        regs.write(STATUS, S_ACKNOWLEDGE);
        regs.write(STATUS, S_ACKNOWLEDGE | S_DRIVER);
        regs.write(DEVICE_FEATURES_SEL, 1);
        let hi = regs.read(DEVICE_FEATURES) as u64;
        if (hi << 32) & F_VERSION_1 == 0 {
            return Err(Error::NoVersion1);
        }
        regs.write(DRIVER_FEATURES_SEL, 0);
        regs.write(DRIVER_FEATURES, 0);
        regs.write(DRIVER_FEATURES_SEL, 1);
        regs.write(DRIVER_FEATURES, (F_VERSION_1 >> 32) as u32);
        regs.write(STATUS, S_ACKNOWLEDGE | S_DRIVER | S_FEATURES_OK);
        if regs.read(STATUS) & S_FEATURES_OK == 0 {
            return Err(Error::FeaturesRejected);
        }
        let mut d = Self {
            regs,
            mem,
            kind: DeviceKind::Keyboard,
            name: [0; 32],
            name_len: 0,
            abs_x: AbsRange::QEMU,
            abs_y: AbsRange::QEMU,
            last_used: 0,
            next_avail: 0,
        };
        d.identify()?;
        d.queue(pa)?;
        d.regs.write(
            STATUS,
            S_ACKNOWLEDGE | S_DRIVER | S_FEATURES_OK | S_DRIVER_OK,
        );
        d.regs.write(QUEUE_NOTIFY, 0);
        Ok(d)
    }

    /// Select a config item; returns its size and copies up to `buf.len()` bytes of it.
    fn config(&mut self, select: u8, subsel: u8, buf: &mut [u8]) -> usize {
        // select and subsel are the first two bytes; the device recomputes size and data.
        self.regs
            .write(CONFIG, u32::from(select) | u32::from(subsel) << 8);
        let size = (self.regs.read(CONFIG) >> 16 & 0xff) as usize;
        let n = size.min(buf.len());
        for i in (0..n).step_by(4) {
            let w = self.regs.read(CONFIG + 8 + i).to_le_bytes();
            for (j, b) in w.iter().enumerate() {
                if i + j < n {
                    buf[i + j] = *b;
                }
            }
        }
        size
    }

    fn has_bit(&mut self, ev_type: u8, bit: u16) -> bool {
        let mut bits = [0u8; 128];
        let n = self.config(CFG_EV_BITS, ev_type, &mut bits);
        (bit as usize) < n * 8 && bits[bit as usize / 8] & 1 << (bit % 8) != 0
    }

    fn abs_info(&mut self, axis: u16) -> AbsRange {
        let mut b = [0u8; 20];
        if self.config(CFG_ABS_INFO, axis as u8, &mut b) < 8 {
            return AbsRange::QEMU;
        }
        AbsRange {
            min: i32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            max: i32::from_le_bytes([b[4], b[5], b[6], b[7]]),
        }
    }

    fn identify(&mut self) -> Result<(), Error> {
        let mut name = [0u8; 32];
        self.name_len = self.config(CFG_ID_NAME, 0, &mut name).min(32);
        self.name = name;
        let abs = evdev::EV_ABS as u8;
        self.kind = if self.has_bit(abs, evdev::ABS_MT_SLOT) {
            self.abs_x = self.abs_info(evdev::ABS_MT_POSITION_X);
            self.abs_y = self.abs_info(evdev::ABS_MT_POSITION_Y);
            DeviceKind::Touch
        } else if self.has_bit(abs, evdev::ABS_X) {
            self.abs_x = self.abs_info(evdev::ABS_X);
            self.abs_y = self.abs_info(evdev::ABS_Y);
            DeviceKind::Tablet
        } else if self.has_bit(evdev::EV_REL as u8, evdev::REL_X) {
            DeviceKind::Mouse
        } else if self.has_bit(evdev::EV_KEY as u8, evdev::KEY_A) {
            DeviceKind::Keyboard
        } else {
            return Err(Error::Kind);
        };
        Ok(())
    }

    fn queue(&mut self, pa: u64) -> Result<(), Error> {
        self.regs.write(QUEUE_SEL, 0);
        let max = self.regs.read(QUEUE_NUM_MAX);
        if (max as usize) < QUEUE_SIZE {
            return Err(Error::Queue(max));
        }
        self.regs.write(QUEUE_NUM, QUEUE_SIZE as u32);
        let m = self.mem;
        // SAFETY: field addresses within the area `init` was given; the device is not live.
        unsafe {
            for i in 0..QUEUE_SIZE {
                let buf = pa_of(m, pa, addr_of!((*m).events[i]));
                write_volatile(
                    addr_of_mut!((*m).desc[i]),
                    Desc {
                        addr: buf,
                        len: 8,
                        flags: DESC_WRITE,
                        next: 0,
                    },
                );
                write_volatile(addr_of_mut!((*m).avail.ring[i]), i as u16);
            }
            self.next_avail = QUEUE_SIZE as u16;
            write_volatile(addr_of_mut!((*m).avail.idx), self.next_avail);
            let (d, a, u) = (
                pa_of(m, pa, addr_of!((*m).desc)),
                pa_of(m, pa, addr_of!((*m).avail)),
                pa_of(m, pa, addr_of!((*m).used)),
            );
            self.regs.write(QUEUE_DESC_LOW, d as u32);
            self.regs.write(QUEUE_DESC_HIGH, (d >> 32) as u32);
            self.regs.write(QUEUE_DRIVER_LOW, a as u32);
            self.regs.write(QUEUE_DRIVER_HIGH, (a >> 32) as u32);
            self.regs.write(QUEUE_DEVICE_LOW, u as u32);
            self.regs.write(QUEUE_DEVICE_HIGH, (u >> 32) as u32);
        }
        fence(Ordering::SeqCst);
        self.regs.write(QUEUE_READY, 1);
        Ok(())
    }

    /// The next event, if the device has delivered one. The buffer goes straight back.
    pub fn poll(&mut self) -> Result<Option<Event>, Error> {
        let m = self.mem;
        // SAFETY: the used ring is device-written memory in the owned area.
        let idx = unsafe { read_volatile(addr_of!((*m).used.idx)) };
        if idx == self.last_used {
            return Ok(None);
        }
        fence(Ordering::SeqCst);
        let slot = self.last_used as usize % QUEUE_SIZE;
        // SAFETY: published by the device before it advanced used.idx.
        let e = unsafe { read_volatile(addr_of!((*m).used.ring[slot])) };
        self.last_used = self.last_used.wrapping_add(1);
        let id = e.id as usize;
        if id >= QUEUE_SIZE || e.len < 8 {
            return Err(Error::Protocol);
        }
        // SAFETY: descriptor `id` was returned by the device; it no longer writes it.
        let bytes = unsafe { read_volatile(addr_of!((*m).events[id])) };
        let slot = self.next_avail as usize % QUEUE_SIZE;
        // SAFETY: re-post the buffer; the device reads avail only after the index update.
        unsafe {
            write_volatile(addr_of_mut!((*m).avail.ring[slot]), id as u16);
            fence(Ordering::SeqCst);
            self.next_avail = self.next_avail.wrapping_add(1);
            write_volatile(addr_of_mut!((*m).avail.idx), self.next_avail);
        }
        fence(Ordering::SeqCst);
        self.regs.write(QUEUE_NOTIFY, 0);
        Ok(Some(Event::from_le(bytes)))
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}
