//! Bounded, polled virtio-blk driver over virtio-mmio version 2.
//!
//! Bounds: one queue of [`QUEUE_SIZE`] descriptors, one request in flight (a three-descriptor
//! chain: header, data, status), at most [`MAX_IO`] data bytes per request, and at most
//! `poll_limit` polls of the used ring before a request is declared timed out. Data moves
//! through a bounce buffer inside the caller's DMA area, so callers never lend memory to the
//! device.
//!
//! After `Timeout`, `NeedsReset`, `ShortIo` or `Protocol` the device state is unknown: the
//! driver refuses further I/O (`NeedsRecover`) until [`Blk::recover`] has reset and
//! re-initialised it. `IoError`, `Unsupported`, `Range` and `ReadOnly` leave the device usable.

use crate::mmio::*;
use crate::{BlockIo, SECTOR};
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use core::sync::atomic::{fence, Ordering};

pub const QUEUE_SIZE: usize = 4;
pub const MAX_IO: usize = 4096;
pub const DEFAULT_POLL_LIMIT: u32 = 50_000_000;

pub const F_RO: u64 = 1 << 5;
pub const F_FLUSH: u64 = 1 << 9;
pub const F_VERSION_1: u64 = 1 << 32;

const T_IN: u32 = 0;
const T_OUT: u32 = 1;
const T_FLUSH: u32 = 4;

const D_NEXT: u16 = 1;
const D_WRITE: u16 = 2;
const AVAIL_NO_INTERRUPT: u16 = 1;

const ST_OK: u8 = 0;
const ST_IOERR: u8 = 1;
const ST_UNSUPP: u8 = 2;
/// Written before submission; a device that never wrote the status leaves it.
const ST_UNSET: u8 = 0xff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// No virtio-mmio magic at this window.
    NoDevice,
    /// Legacy (version 1) or unknown transport version.
    Version(u32),
    /// Not a block device (the device ID).
    NotBlock(u32),
    /// The device does not offer VIRTIO_F_VERSION_1.
    NoVersion1,
    /// The device cleared FEATURES_OK.
    FeaturesRejected,
    /// Queue 0 is already live or smaller than QUEUE_SIZE.
    Queue(u32),
    /// The device did not acknowledge a reset in time.
    ResetTimeout,
    /// Request outside the device, not whole sectors, or empty.
    Range,
    /// Write or flush to a read-only device refused before submission.
    ReadOnly,
    /// No completion within the poll limit.
    Timeout,
    /// The device set DEVICE_NEEDS_RESET.
    NeedsReset,
    /// The device reported fewer bytes than the request needs.
    ShortIo { got: u32, want: u32 },
    /// VIRTIO_BLK_S_IOERR.
    IoError,
    /// VIRTIO_BLK_S_UNSUPP.
    Unsupported,
    /// Wrong descriptor id in the used ring, or an invalid status byte.
    Protocol,
    /// An earlier failure left the device in an unknown state; call `recover`.
    NeedsRecover,
}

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

#[repr(C)]
struct ReqHdr {
    kind: u32,
    reserved: u32,
    sector: u64,
}

/// Everything the device may read or write. Place it in memory the device can reach by the
/// physical address given to [`Blk::init`], not cached differently from the CPU's view.
#[repr(C, align(4096))]
pub struct DmaArea {
    desc: [Desc; QUEUE_SIZE],
    avail: Avail,
    used: Used,
    req: ReqHdr,
    status: u8,
    data: [u8; MAX_IO],
}

impl DmaArea {
    pub const fn new() -> Self {
        const D: Desc = Desc {
            addr: 0,
            len: 0,
            flags: 0,
            next: 0,
        };
        const U: UsedElem = UsedElem { id: 0, len: 0 };
        Self {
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
            req: ReqHdr {
                kind: 0,
                reserved: 0,
                sector: 0,
            },
            status: 0,
            data: [0; MAX_IO],
        }
    }
}

impl Default for DmaArea {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub requests: u32,
    pub recoveries: u32,
    pub errors: u32,
}

pub struct Blk<R: Regs> {
    regs: R,
    mem: *mut DmaArea,
    pa: u64,
    capacity: u64,
    features: u64,
    next_avail: u16,
    last_used: u16,
    broken: bool,
    pub poll_limit: u32,
    pub stats: Stats,
}

fn field_pa<T>(base_va: *mut DmaArea, pa: u64, field: *const T) -> u64 {
    pa + (field as usize - base_va as usize) as u64
}

impl<R: Regs> Blk<R> {
    /// Reset the device and bring queue 0 up.
    ///
    /// # Safety
    /// `mem` must be valid, exclusively owned by this driver for its lifetime, and visible to
    /// the device at physical address `pa` (identity while the MMU is off). Nothing else may
    /// touch it while the returned driver lives; the device may write it at any time until
    /// the next reset.
    pub unsafe fn init(regs: R, mem: *mut DmaArea, pa: u64) -> Result<Self, Error> {
        let mut b = Self {
            regs,
            mem,
            pa,
            capacity: 0,
            features: 0,
            next_avail: 0,
            last_used: 0,
            broken: true,
            poll_limit: DEFAULT_POLL_LIMIT,
            stats: Stats::default(),
        };
        b.bring_up()?;
        Ok(b)
    }

    pub fn capacity(&self) -> u64 {
        self.capacity
    }
    pub fn features(&self) -> u64 {
        self.features
    }
    pub fn is_broken(&self) -> bool {
        self.broken
    }

    fn reset(&mut self) -> Result<(), Error> {
        self.regs.write(STATUS, 0);
        for _ in 0..1_000_000 {
            if self.regs.read(STATUS) == 0 {
                return Ok(());
            }
            core::hint::spin_loop();
        }
        Err(Error::ResetTimeout)
    }

    fn fail(&mut self, e: Error) -> Error {
        let s = self.regs.read(STATUS);
        self.regs.write(STATUS, s | S_FAILED);
        e
    }

    fn bring_up(&mut self) -> Result<(), Error> {
        self.broken = true;
        if self.regs.read(MAGIC) != MAGIC_VALUE {
            return Err(Error::NoDevice);
        }
        let v = self.regs.read(VERSION);
        if v != 2 {
            return Err(Error::Version(v));
        }
        let id = self.regs.read(DEVICE_ID);
        if id != DEVICE_BLOCK {
            return Err(Error::NotBlock(id));
        }
        self.reset()?;
        // The device no longer owns the area; clear any stale ring state before reuse.
        // SAFETY: `init`'s contract; the device was just reset, so it holds no reference.
        unsafe { write_volatile(self.mem, DmaArea::new()) };
        self.next_avail = 0;
        self.last_used = 0;
        self.regs.write(STATUS, S_ACKNOWLEDGE);
        self.regs.write(STATUS, S_ACKNOWLEDGE | S_DRIVER);

        self.regs.write(DEVICE_FEATURES_SEL, 0);
        let lo = self.regs.read(DEVICE_FEATURES) as u64;
        self.regs.write(DEVICE_FEATURES_SEL, 1);
        let hi = self.regs.read(DEVICE_FEATURES) as u64;
        let offered = lo | hi << 32;
        if offered & F_VERSION_1 == 0 {
            return Err(self.fail(Error::NoVersion1));
        }
        // Accept only what this driver implements; everything else stays off.
        let accept = offered & (F_VERSION_1 | F_RO | F_FLUSH);
        self.regs.write(DRIVER_FEATURES_SEL, 0);
        self.regs.write(DRIVER_FEATURES, accept as u32);
        self.regs.write(DRIVER_FEATURES_SEL, 1);
        self.regs.write(DRIVER_FEATURES, (accept >> 32) as u32);
        self.regs
            .write(STATUS, S_ACKNOWLEDGE | S_DRIVER | S_FEATURES_OK);
        if self.regs.read(STATUS) & S_FEATURES_OK == 0 {
            return Err(self.fail(Error::FeaturesRejected));
        }
        self.features = accept;

        self.regs.write(QUEUE_SEL, 0);
        if self.regs.read(QUEUE_READY) != 0 {
            return Err(self.fail(Error::Queue(1)));
        }
        let max = self.regs.read(QUEUE_NUM_MAX);
        if (max as usize) < QUEUE_SIZE {
            return Err(self.fail(Error::Queue(max)));
        }
        self.regs.write(QUEUE_NUM, QUEUE_SIZE as u32);
        let m = self.mem;
        // SAFETY: field addresses only; nothing is read through them.
        let (d, a, u) = unsafe {
            (
                addr_of!((*m).desc),
                addr_of!((*m).avail),
                addr_of!((*m).used),
            )
        };
        let (d, a, u) = (
            field_pa(m, self.pa, d),
            field_pa(m, self.pa, a),
            field_pa(m, self.pa, u),
        );
        self.regs.write(QUEUE_DESC_LOW, d as u32);
        self.regs.write(QUEUE_DESC_HIGH, (d >> 32) as u32);
        self.regs.write(QUEUE_DRIVER_LOW, a as u32);
        self.regs.write(QUEUE_DRIVER_HIGH, (a >> 32) as u32);
        self.regs.write(QUEUE_DEVICE_LOW, u as u32);
        self.regs.write(QUEUE_DEVICE_HIGH, (u >> 32) as u32);
        // SAFETY: the device does not use the rings until QueueReady.
        unsafe { write_volatile(addr_of_mut!((*m).avail.flags), AVAIL_NO_INTERRUPT) };
        fence(Ordering::SeqCst);
        self.regs.write(QUEUE_READY, 1);

        // Capacity (le64 at config offset 0), re-read until the generation is stable.
        let mut ok = false;
        for _ in 0..16 {
            let g = self.regs.read(CONFIG_GENERATION);
            let lo = self.regs.read(CONFIG) as u64;
            let hi = self.regs.read(CONFIG + 4) as u64;
            if self.regs.read(CONFIG_GENERATION) == g {
                self.capacity = lo | hi << 32;
                ok = true;
                break;
            }
        }
        if !ok {
            return Err(self.fail(Error::Protocol));
        }
        self.regs.write(
            STATUS,
            S_ACKNOWLEDGE | S_DRIVER | S_FEATURES_OK | S_DRIVER_OK,
        );
        self.broken = false;
        Ok(())
    }

    /// Reset the device (discarding anything in flight) and initialise it again.
    pub fn recover(&mut self) -> Result<(), Error> {
        self.stats.recoveries += 1;
        self.bring_up()
    }

    /// Reset the device now, as a host or watchdog reset would, without re-initialising.
    pub fn reset_now(&mut self) {
        self.broken = true;
        self.regs.write(STATUS, 0);
    }

    fn check(&self, sector: u64, len: usize) -> Result<(), Error> {
        if len == 0 || len % SECTOR != 0 || len > MAX_IO {
            return Err(Error::Range);
        }
        let n = (len / SECTOR) as u64;
        match sector.checked_add(n) {
            Some(end) if end <= self.capacity => Ok(()),
            _ => Err(Error::Range),
        }
    }

    /// Submit one request and poll for it. `len` is the data length (0 for flush).
    fn submit(&mut self, kind: u32, sector: u64, len: usize) -> Result<(), Error> {
        self.post(kind, sector, len)?;
        self.complete(kind == T_IN, len)
    }

    /// Publish one request and notify the device.
    fn post(&mut self, kind: u32, sector: u64, len: usize) -> Result<(), Error> {
        if self.broken {
            return Err(Error::NeedsRecover);
        }
        self.stats.requests += 1;
        let m = self.mem;
        let device_writes = kind == T_IN;
        // SAFETY: `init`'s contract. One request is in flight at a time, so the device does
        // not read these fields until the QueueNotify below.
        unsafe {
            write_volatile(
                addr_of_mut!((*m).req),
                ReqHdr {
                    kind,
                    reserved: 0,
                    sector,
                },
            );
            write_volatile(addr_of_mut!((*m).status), ST_UNSET);
            let hdr = field_pa(m, self.pa, addr_of!((*m).req));
            let data = field_pa(m, self.pa, addr_of!((*m).data));
            let st = field_pa(m, self.pa, addr_of!((*m).status));
            let mut n = 0u16;
            write_volatile(
                addr_of_mut!((*m).desc[0]),
                Desc {
                    addr: hdr,
                    len: 16,
                    flags: D_NEXT,
                    next: 1,
                },
            );
            n += 1;
            let mut last = 0u16;
            if len > 0 {
                let f = D_NEXT | if device_writes { D_WRITE } else { 0 };
                write_volatile(
                    addr_of_mut!((*m).desc[1]),
                    Desc {
                        addr: data,
                        len: len as u32,
                        flags: f,
                        next: 2,
                    },
                );
                n += 1;
                last = 1;
            }
            write_volatile(addr_of_mut!((*m).desc[last as usize].next), n);
            write_volatile(
                addr_of_mut!((*m).desc[n as usize]),
                Desc {
                    addr: st,
                    len: 1,
                    flags: D_WRITE,
                    next: 0,
                },
            );
            let slot = self.next_avail as usize % QUEUE_SIZE;
            write_volatile(addr_of_mut!((*m).avail.ring[slot]), 0);
            fence(Ordering::SeqCst);
            self.next_avail = self.next_avail.wrapping_add(1);
            write_volatile(addr_of_mut!((*m).avail.idx), self.next_avail);
            fence(Ordering::SeqCst);
        }
        self.regs.write(QUEUE_NOTIFY, 0);
        Ok(())
    }

    /// Poll for the request `post` published and check its completion.
    fn complete(&mut self, device_writes: bool, len: usize) -> Result<(), Error> {
        let m = self.mem;
        let mut polls = 0u32;
        loop {
            fence(Ordering::SeqCst);
            // SAFETY: device-written field, read volatile.
            let idx = unsafe { read_volatile(addr_of!((*m).used.idx)) };
            if idx != self.last_used {
                break;
            }
            if self.regs.read(STATUS) & S_NEEDS_RESET != 0 {
                return Err(self.broke(Error::NeedsReset));
            }
            polls += 1;
            if polls >= self.poll_limit {
                return Err(self.broke(Error::Timeout));
            }
            core::hint::spin_loop();
        }
        fence(Ordering::SeqCst);
        let slot = self.last_used as usize % QUEUE_SIZE;
        // SAFETY: the device published this element before advancing used.idx.
        let (elem, status) = unsafe {
            (
                read_volatile(addr_of!((*m).used.ring[slot])),
                read_volatile(addr_of!((*m).status)),
            )
        };
        self.last_used = self.last_used.wrapping_add(1);
        // Interrupts are suppressed; acknowledge anything the device raised anyway.
        let isr = self.regs.read(INTERRUPT_STATUS);
        if isr != 0 {
            self.regs.write(INTERRUPT_ACK, isr);
        }
        if elem.id != 0 {
            return Err(self.broke(Error::Protocol));
        }
        // The status byte decides first: a device may report an error with a short length.
        match status {
            ST_IOERR => {
                self.stats.errors += 1;
                return Err(Error::IoError);
            }
            ST_UNSUPP => {
                self.stats.errors += 1;
                return Err(Error::Unsupported);
            }
            ST_OK => {}
            _ => return Err(self.broke(Error::Protocol)),
        }
        let want = if device_writes { len as u32 + 1 } else { 1 };
        if elem.len < want && !cfg!(feature = "trust-length") {
            return Err(self.broke(Error::ShortIo {
                got: elem.len,
                want,
            }));
        }
        if elem.len > want {
            return Err(self.broke(Error::Protocol));
        }
        Ok(())
    }

    fn broke(&mut self, e: Error) -> Error {
        self.stats.errors += 1;
        self.broken = true;
        e
    }

    fn data(&mut self) -> *mut [u8; MAX_IO] {
        // SAFETY: field address only.
        unsafe { addr_of_mut!((*self.mem).data) }
    }

    /// Read one bounded request. Diagnostic `unchecked` skips the capacity check so the
    /// harness can show how the device answers an out-of-range request.
    fn read_one(&mut self, sector: u64, buf: &mut [u8], checked: bool) -> Result<(), Error> {
        if checked {
            self.check(sector, buf.len())?;
        } else if buf.is_empty() || buf.len() % SECTOR != 0 || buf.len() > MAX_IO {
            return Err(Error::Range);
        }
        // Poison the bounce buffer so a device that claims success without writing is caught
        // by the caller's checksums rather than returning stale bytes from an earlier read.
        let d = self.data();
        // SAFETY: no request is in flight; the driver owns the bounce buffer.
        unsafe { core::ptr::write_bytes(d as *mut u8, 0xa5, buf.len()) };
        self.submit(T_IN, sector, buf.len())?;
        // SAFETY: the request completed; the device no longer writes the bounce buffer.
        unsafe { core::ptr::copy_nonoverlapping(d as *const u8, buf.as_mut_ptr(), buf.len()) };
        Ok(())
    }

    fn write_one(&mut self, sector: u64, buf: &[u8], checked: bool) -> Result<(), Error> {
        if checked {
            self.check(sector, buf.len())?;
            if self.features & F_RO != 0 {
                return Err(Error::ReadOnly);
            }
        } else if buf.is_empty() || buf.len() % SECTOR != 0 || buf.len() > MAX_IO {
            return Err(Error::Range);
        }
        let d = self.data();
        // SAFETY: no request is in flight; the driver owns the bounce buffer.
        unsafe { core::ptr::copy_nonoverlapping(buf.as_ptr(), d as *mut u8, buf.len()) };
        self.submit(T_OUT, sector, buf.len())
    }

    /// Diagnostic: post a write and reset the device before polling for it, as a host reset
    /// during I/O would. The driver is left needing `recover`; the write may or may not land.
    pub fn diag_reset_during_write(&mut self, sector: u64, buf: &[u8]) -> Result<(), Error> {
        self.check(sector, buf.len())?;
        let d = self.data();
        // SAFETY: no request is in flight; the driver owns the bounce buffer.
        unsafe { core::ptr::copy_nonoverlapping(buf.as_ptr(), d as *mut u8, buf.len()) };
        self.post(T_OUT, sector, buf.len())?;
        self.reset_now();
        Ok(())
    }

    /// Diagnostic: read without the capacity check (the device must refuse it).
    pub fn diag_read_unchecked(&mut self, sector: u64, buf: &mut [u8]) -> Result<(), Error> {
        self.read_one(sector, buf, false)
    }

    /// Diagnostic: write without the read-only or capacity check (the device must refuse it).
    pub fn diag_write_unchecked(&mut self, sector: u64, buf: &[u8]) -> Result<(), Error> {
        self.write_one(sector, buf, false)
    }
}

impl<R: Regs> BlockIo for Blk<R> {
    fn sectors(&self) -> u64 {
        self.capacity
    }
    fn read_only(&self) -> bool {
        self.features & F_RO != 0
    }
    fn read(&mut self, sector: u64, buf: &mut [u8]) -> Result<(), Error> {
        if buf.len() % SECTOR != 0 {
            return Err(Error::Range);
        }
        for (i, chunk) in buf.chunks_mut(MAX_IO).enumerate() {
            self.read_one(sector + (i * MAX_IO / SECTOR) as u64, chunk, true)?;
        }
        Ok(())
    }
    fn write(&mut self, sector: u64, buf: &[u8]) -> Result<(), Error> {
        if buf.len() % SECTOR != 0 {
            return Err(Error::Range);
        }
        for (i, chunk) in buf.chunks(MAX_IO).enumerate() {
            self.write_one(sector + (i * MAX_IO / SECTOR) as u64, chunk, true)?;
        }
        Ok(())
    }
    fn flush(&mut self) -> Result<(), Error> {
        if self.features & F_RO != 0 {
            return Err(Error::ReadOnly);
        }
        if self.features & F_FLUSH == 0 {
            return if self.broken {
                Err(Error::NeedsRecover)
            } else {
                Ok(())
            };
        }
        self.submit(T_FLUSH, 0, 0)
    }
}
