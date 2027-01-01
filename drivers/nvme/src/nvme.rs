//! Bounded NVMe driver: one admin queue pair, namespace 1, one I/O queue pair, one command in
//! flight, at most [`MAX_IO`] bytes per command through a bounce page (PRP1 only).
//!
//! Written from the NVM Express Base Specification 2.0 and NVM Command Set Specification 1.0
//! (public). FreeBSD nvme(4) (BSD-2-Clause) was read for the order of controller bring-up; no
//! code was copied.
//!
//! Completion rules (the EC02 negative control):
//! - An entry is only consumed when its phase bit equals the queue's current phase. A stale
//!   entry (old phase) is never taken: the command times out, and if that slot carries the
//!   expected command id the error is [`Error::StalePhase`].
//! - A consumed entry must carry the command id just submitted and the submission queue it was
//!   submitted on, else [`Error::BadCompletion`].
//! - With MSI-X, the vector's message must arrive before the entry is read, else
//!   [`Error::NoInterrupt`].
//!
//! After `Timeout`, `StalePhase`, `BadCompletion`, `NoInterrupt` or `Fatal` the queue state is
//! unknown: every call returns `NeedsRecover` until [`Nvme::recover`] has reset the controller.
//! A non-zero completion status ([`Error::Status`]), and `Range` leave it usable.
//! Read data is copied out of the bounce page only after a successful completion, and the page
//! is poisoned before every command, so a failed or short read never returns stale bytes.

use crate::regs::*;
use crate::BlockIo;
use core::mem::offset_of;
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use core::sync::atomic::{fence, Ordering};

pub const PAGE: usize = 4096;
/// Bytes per command: one PRP entry, one page.
pub const MAX_IO: usize = PAGE;
/// Entries in each queue this driver creates.
pub const QD: usize = 16;
pub const DEFAULT_POLL_LIMIT: u32 = 20_000_000;
/// Byte written to the bounce page before every command.
pub const POISON: u8 = 0xa5;

const OP_ADMIN_CREATE_SQ: u8 = 0x01;
const OP_ADMIN_CREATE_CQ: u8 = 0x05;
const OP_ADMIN_IDENTIFY: u8 = 0x06;
const OP_FLUSH: u8 = 0x00;
const OP_WRITE: u8 = 0x01;
const OP_READ: u8 = 0x02;

const CNS_NAMESPACE: u32 = 0;
const CNS_CONTROLLER: u32 = 1;
const NSID: u32 = 1;
const ADMIN: usize = 0;
const IO: usize = 1;

/// Status code type 0 (generic), status code 0x80: LBA out of range.
pub const SC_LBA_RANGE: u8 = 0x80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// CAP says the controller has no NVM command set, no 4 KiB pages, or too short queues.
    Capabilities(u64),
    /// CSTS.RDY did not follow CC.EN within the poll limit.
    ResetTimeout,
    /// CSTS.CFS: controller fatal status.
    Fatal,
    /// Namespace 1 is absent or empty.
    NoNamespace,
    /// The namespace's LBA format: metadata, a block size other than 512 or 4096 bytes, or an
    /// index past the format count.
    Format { flbas: u8, lbads: u8, ms: u16 },
    /// Request outside the namespace, not whole blocks, or empty. Refused before submission.
    Range,
    /// No completion within the poll limit.
    Timeout,
    /// The completion slot holds the expected command id with the old phase bit.
    StalePhase { cid: u16 },
    /// A completion with the current phase carried the wrong command or queue id.
    BadCompletion {
        cid: u16,
        want_cid: u16,
        sqid: u16,
        want_sqid: u16,
    },
    /// MSI-X is configured but the vector's message never arrived.
    NoInterrupt { vector: u16 },
    /// The command completed with a non-zero status (type, code). The device stays usable.
    Status { sct: u8, sc: u8 },
    /// An earlier failure left the queues in an unknown state; call `recover`.
    NeedsRecover,
}

/// How completions are signalled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Irq {
    /// Poll the completion queue only.
    Poll,
    /// MSI-X vector 0 (admin) and 1 (I/O) are programmed by the caller to write
    /// [`Irq::message`] to the mailbox words in the DMA area ([`Nvme::mailbox_addr`]). Until
    /// EC01 routes MSI-X through the GICv3 ITS, the message lands in RAM and the driver waits
    /// for it before it reads the completion entry.
    Msix,
}

impl Irq {
    /// The MSI-X message data the caller programs for `vector`.
    pub const fn message(vector: u16) -> u32 {
        0x7e02_0000 | vector as u32
    }
}

#[repr(C, align(4096))]
struct SqPage([[u32; 16]; PAGE / 64]);
#[repr(C, align(4096))]
struct CqPage([[u32; 4]; PAGE / 16]);
#[repr(C, align(4096))]
struct DataPage([u8; PAGE]);
#[repr(C, align(4096))]
struct MailPage([u32; 4]);

/// Everything the controller may read or write. Place it where the device reaches it at the
/// bus address given to [`Nvme::init`], with no cache incoherence against the CPU's view.
#[repr(C, align(4096))]
pub struct DmaArea {
    asq: SqPage,
    acq: CqPage,
    iosq: SqPage,
    iocq: CqPage,
    data: DataPage,
    mail: MailPage,
}

impl DmaArea {
    pub const fn new() -> Self {
        Self {
            asq: SqPage([[0; 16]; PAGE / 64]),
            acq: CqPage([[0; 4]; PAGE / 16]),
            iosq: SqPage([[0; 16]; PAGE / 64]),
            iocq: CqPage([[0; 4]; PAGE / 16]),
            data: DataPage([0; PAGE]),
            mail: MailPage([0; 4]),
        }
    }
}

impl Default for DmaArea {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Stats {
    pub commands: u32,
    pub interrupts: u32,
    pub errors: u32,
    pub rejected: u32,
    pub recoveries: u32,
}

/// Identify data this driver keeps.
#[derive(Clone, Copy, Debug)]
pub struct Info {
    pub vid: u16,
    pub serial: [u8; 20],
    pub model: [u8; 40],
    pub mdts: u8,
    pub namespaces: u32,
    pub nsze: u64,
    pub lba_shift: u8,
    pub version: u32,
}

#[derive(Clone, Copy)]
struct Queue {
    tail: u16,
    head: u16,
    phase: bool,
}

const Q0: Queue = Queue {
    tail: 0,
    head: 0,
    phase: true,
};

/// A wall-clock bound for waits: `now()` is a free-running counter and `ticks` the longest
/// wait. Without one, waits are bounded by `poll_limit` spin iterations, whose duration
/// depends on the host (QEMU TCG runs them far slower than hardware).
#[derive(Clone, Copy)]
pub struct Clock {
    pub now: fn() -> u64,
    pub ticks: u64,
}

pub struct Nvme<R: Regs> {
    regs: R,
    area: *mut DmaArea,
    bus: u64,
    irq: Irq,
    stride: usize,
    q: [Queue; 2],
    next_cid: u16,
    broken: bool,
    pub poll_limit: u32,
    pub clock: Option<Clock>,
    pub info: Info,
    pub stats: Stats,
}

fn cdw0(op: u8) -> u32 {
    u32::from(op)
}

impl<R: Regs> Nvme<R> {
    /// Reset the controller, set up the admin queue, identify controller and namespace 1,
    /// and create I/O queue pair 1.
    ///
    /// # Safety
    /// `area` must be valid, exclusively owned by the returned driver, and reachable by the
    /// controller at bus address `bus`, coherently with the CPU. With `Irq::Msix` the caller
    /// has enabled MSI-X with vectors 0 and 1 pointing at [`Self::mailbox_addr`] words 0 and 1.
    pub unsafe fn init(regs: R, area: *mut DmaArea, bus: u64, irq: Irq) -> Result<Self, Error> {
        // SAFETY: the caller upholds the contract of `init_timed`.
        unsafe { Self::init_timed(regs, area, bus, irq, None) }
    }

    /// [`Self::init`] with waits bounded by `clock` instead of a spin count.
    ///
    /// # Safety
    /// As for [`Self::init`].
    pub unsafe fn init_timed(
        regs: R,
        area: *mut DmaArea,
        bus: u64,
        irq: Irq,
        clock: Option<Clock>,
    ) -> Result<Self, Error> {
        let info = Info {
            vid: 0,
            serial: [0; 20],
            model: [0; 40],
            mdts: 0,
            namespaces: 0,
            nsze: 0,
            lba_shift: 9,
            version: 0,
        };
        let mut d = Self {
            regs,
            area,
            bus,
            irq,
            stride: 4,
            q: [Q0; 2],
            next_cid: 1,
            broken: false,
            poll_limit: DEFAULT_POLL_LIMIT,
            clock,
            info,
            stats: Stats::default(),
        };
        d.bring_up()?;
        Ok(d)
    }

    /// Bus address of MSI-X mailbox word `vector` (0 or 1).
    pub fn mailbox_addr(bus: u64, vector: u16) -> u64 {
        bus + offset_of!(DmaArea, mail) as u64 + 4 * u64::from(vector)
    }

    fn addr(&self, off: usize) -> u64 {
        self.bus + off as u64
    }

    fn start(&self) -> u64 {
        self.clock.map_or(0, |c| (c.now)())
    }

    /// Whether a wait that began at `start` and has spun `i` times is over.
    fn expired(&self, start: u64, i: u32) -> bool {
        match self.clock {
            Some(c) => (c.now)().wrapping_sub(start) > c.ticks,
            None => i >= self.poll_limit,
        }
    }

    fn wait_rdy(&mut self, want: bool) -> Result<(), Error> {
        let t0 = self.start();
        let mut i = 0u32;
        while !self.expired(t0, i) {
            i = i.wrapping_add(1);
            let s = self.regs.read32(CSTS);
            if s != u32::MAX && s & CSTS_CFS != 0 && want {
                return Err(Error::Fatal);
            }
            if (s & CSTS_RDY != 0) == want {
                return Ok(());
            }
            core::hint::spin_loop();
        }
        Err(Error::ResetTimeout)
    }

    fn disable(&mut self) -> Result<(), Error> {
        let cc = self.regs.read32(CC);
        if cc & CC_EN != 0 {
            self.regs.write32(CC, cc & !CC_EN);
        }
        self.wait_rdy(false)
    }

    fn zero_queues(&mut self) {
        let a = self.area;
        // SAFETY: `init`'s contract: `area` is valid and ours. The controller is disabled, so
        // it does not touch the queues while they are cleared.
        unsafe {
            for i in 0..PAGE / 64 {
                write_volatile(addr_of_mut!((*a).asq.0[i]), [0; 16]);
                write_volatile(addr_of_mut!((*a).iosq.0[i]), [0; 16]);
            }
            for i in 0..PAGE / 16 {
                write_volatile(addr_of_mut!((*a).acq.0[i]), [0; 4]);
                write_volatile(addr_of_mut!((*a).iocq.0[i]), [0; 4]);
            }
            write_volatile(addr_of_mut!((*a).mail.0), [0; 4]);
        }
    }

    fn bring_up(&mut self) -> Result<(), Error> {
        let cap = self.regs.read64(CAP);
        let mqes = (cap & 0xffff) as usize + 1;
        let css_nvm = cap & (1 << 37) != 0;
        let mpsmin = (cap >> 48) & 0xf;
        if cap == u64::MAX || !css_nvm || mpsmin != 0 || mqes < QD {
            return Err(Error::Capabilities(cap));
        }
        self.stride = 4 << ((cap >> 32) & 0xf);
        self.info.version = self.regs.read32(VS);
        self.disable()?;
        self.zero_queues();
        self.q = [Q0; 2];
        self.next_cid = 1;
        let qd = (QD - 1) as u32;
        self.regs.write32(AQA, (qd << 16) | qd);
        self.regs.write64(ASQ, self.addr(offset_of!(DmaArea, asq)));
        self.regs.write64(ACQ, self.addr(offset_of!(DmaArea, acq)));
        // Mask pin interrupts: completions are polled or signalled through MSI-X.
        self.regs.write32(INTMS, u32::MAX);
        fence(Ordering::SeqCst);
        self.regs.write32(CC, CC_EN | CC_IOSQES | CC_IOCQES);
        self.wait_rdy(true)?;
        self.broken = false;

        // Identify controller.
        let mut sqe = [0u32; 16];
        sqe[0] = cdw0(OP_ADMIN_IDENTIFY);
        sqe[10] = CNS_CONTROLLER;
        self.set_prp_data(&mut sqe);
        self.command(ADMIN, sqe, true)?;
        let page = self.data();
        self.info.vid = u16::from_le_bytes([page[0], page[1]]);
        self.info.serial.copy_from_slice(&page[4..24]);
        self.info.model.copy_from_slice(&page[24..64]);
        self.info.mdts = page[77];
        self.info.namespaces = u32::from_le_bytes([page[516], page[517], page[518], page[519]]);
        if self.info.namespaces < NSID {
            return Err(Error::NoNamespace);
        }

        // Identify namespace 1.
        let mut sqe = [0u32; 16];
        sqe[0] = cdw0(OP_ADMIN_IDENTIFY);
        sqe[1] = NSID;
        sqe[10] = CNS_NAMESPACE;
        self.set_prp_data(&mut sqe);
        self.command(ADMIN, sqe, true)?;
        let page = self.data();
        let nsze = u64::from_le_bytes(page[0..8].try_into().unwrap());
        let nlbaf = page[25] as usize;
        let flbas = (page[26] & 0xf) as usize;
        if nsze == 0 {
            return Err(Error::NoNamespace);
        }
        let f = 128 + 4 * flbas;
        let ms = u16::from_le_bytes([page[f], page[f + 1]]);
        let lbads = page[f + 2];
        if flbas > nlbaf || ms != 0 || !(lbads == 9 || lbads == 12) {
            return Err(Error::Format {
                flbas: flbas as u8,
                lbads,
                ms,
            });
        }
        self.info.nsze = nsze;
        self.info.lba_shift = lbads;

        // I/O completion queue 1, then I/O submission queue 1 bound to it.
        let (ien, iv) = match self.irq {
            Irq::Poll => (0u32, 0u32),
            Irq::Msix => (1, 1),
        };
        let mut sqe = [0u32; 16];
        sqe[0] = cdw0(OP_ADMIN_CREATE_CQ);
        let prp = self.addr(offset_of!(DmaArea, iocq));
        sqe[6] = prp as u32;
        sqe[7] = (prp >> 32) as u32;
        sqe[10] = (qd << 16) | IO as u32;
        sqe[11] = (iv << 16) | (ien << 1) | 1;
        self.command(ADMIN, sqe, false)?;
        let mut sqe = [0u32; 16];
        sqe[0] = cdw0(OP_ADMIN_CREATE_SQ);
        let prp = self.addr(offset_of!(DmaArea, iosq));
        sqe[6] = prp as u32;
        sqe[7] = (prp >> 32) as u32;
        sqe[10] = (qd << 16) | IO as u32;
        sqe[11] = ((IO as u32) << 16) | 1;
        self.command(ADMIN, sqe, false)?;
        Ok(())
    }

    /// Reset the controller and build every queue again.
    pub fn recover(&mut self) -> Result<(), Error> {
        self.stats.recoveries += 1;
        self.broken = true;
        self.bring_up()
    }

    pub fn needs_recover(&self) -> bool {
        self.broken
    }

    fn data(&self) -> [u8; PAGE] {
        // SAFETY: `area` is valid; the device wrote the page before the completion we checked.
        unsafe { read_volatile(addr_of!((*self.area).data.0)) }
    }

    fn poison(&mut self) {
        // SAFETY: `area` is valid and no command is in flight.
        unsafe { write_volatile(addr_of_mut!((*self.area).data.0), [POISON; PAGE]) }
    }

    fn sq_ptr(&self, q: usize, slot: usize) -> *mut [u32; 16] {
        // SAFETY (of the projection): `area` is valid; `slot < QD`.
        unsafe {
            if q == ADMIN {
                addr_of_mut!((*self.area).asq.0[slot])
            } else {
                addr_of_mut!((*self.area).iosq.0[slot])
            }
        }
    }

    fn cq_ptr(&self, q: usize, slot: usize) -> *mut [u32; 4] {
        // SAFETY (of the projection): `area` is valid; `slot < QD`.
        unsafe {
            if q == ADMIN {
                addr_of_mut!((*self.area).acq.0[slot])
            } else {
                addr_of_mut!((*self.area).iocq.0[slot])
            }
        }
    }

    fn mail_ptr(&self, vector: usize) -> *mut u32 {
        // SAFETY (of the projection): `area` is valid; `vector < 4`.
        unsafe { addr_of_mut!((*self.area).mail.0[vector]) }
    }

    /// Submit one command on queue `q` and wait for its completion. With `poison` the bounce
    /// page is filled with [`POISON`] first.
    fn command(&mut self, q: usize, mut sqe: [u32; 16], poison: bool) -> Result<u32, Error> {
        if self.broken {
            // `bring_up` clears `broken` only after the controller reset.
            return Err(Error::NeedsRecover);
        }
        let r = self.command_inner(q, &mut sqe, poison);
        match r {
            Ok(_) => {}
            Err(Error::Status { .. }) => self.stats.errors += 1,
            Err(Error::StalePhase { .. } | Error::BadCompletion { .. }) => {
                self.stats.rejected += 1;
                self.stats.errors += 1;
                self.broken = true;
            }
            Err(_) => {
                self.stats.errors += 1;
                self.broken = true;
            }
        }
        r
    }

    fn command_inner(&mut self, q: usize, sqe: &mut [u32; 16], poison: bool) -> Result<u32, Error> {
        let cid = self.next_cid;
        self.next_cid = if cid >= 0xfffe { 1 } else { cid + 1 };
        sqe[0] = (sqe[0] & 0xffff) | (u32::from(cid) << 16);
        if poison {
            self.poison();
        }
        let vector = q; // admin CQ uses vector 0, I/O CQ 1
        let msix = self.irq == Irq::Msix;
        if msix {
            // SAFETY: mailbox word inside the valid area.
            unsafe { write_volatile(self.mail_ptr(vector), 0) };
        }
        let tail = self.q[q].tail as usize;
        // SAFETY: slot `tail < QD` of our queue; the device reads it only after the doorbell.
        unsafe { write_volatile(self.sq_ptr(q, tail), *sqe) };
        let tail = (tail + 1) % QD;
        self.q[q].tail = tail as u16;
        fence(Ordering::SeqCst);
        self.stats.commands += 1;
        self.regs
            .write32(DOORBELL + 2 * q * self.stride, tail as u32);

        if msix {
            let mut got = false;
            let t0 = self.start();
            let mut i = 0u32;
            while !self.expired(t0, i) {
                i = i.wrapping_add(1);
                // SAFETY: mailbox word inside the valid area.
                if unsafe { read_volatile(self.mail_ptr(vector)) } == Irq::message(vector as u16) {
                    got = true;
                    break;
                }
                core::hint::spin_loop();
            }
            if !got {
                return Err(Error::NoInterrupt {
                    vector: vector as u16,
                });
            }
            self.stats.interrupts += 1;
        }

        let head = self.q[q].head as usize;
        let phase = self.q[q].phase;
        let mut cqe = [0u32; 4];
        let mut found = false;
        // With MSI-X the entry is already posted: look briefly. Polled: wait the full limit.
        let t0 = self.start();
        let mut i = 0u32;
        while if msix { i < 1000 } else { !self.expired(t0, i) } {
            i = i.wrapping_add(1);
            fence(Ordering::SeqCst);
            // SAFETY: slot `head < QD` of our completion queue.
            cqe = unsafe { read_volatile(self.cq_ptr(q, head)) };
            let p = cqe[3] & (1 << 16) != 0;
            let take = p == phase
                || (cfg!(feature = "trust-completion") && (cqe[3] & 0xffff) as u16 == cid);
            if take {
                found = true;
                break;
            }
            core::hint::spin_loop();
        }
        let got_cid = (cqe[3] & 0xffff) as u16;
        if !found {
            if got_cid == cid {
                return Err(Error::StalePhase { cid });
            }
            return Err(Error::Timeout);
        }
        let sqid = (cqe[2] >> 16) as u16;
        if !cfg!(feature = "trust-completion") && (got_cid != cid || sqid != q as u16) {
            return Err(Error::BadCompletion {
                cid: got_cid,
                want_cid: cid,
                sqid,
                want_sqid: q as u16,
            });
        }
        let head = (head + 1) % QD;
        if head == 0 {
            self.q[q].phase = !phase;
        }
        self.q[q].head = head as u16;
        self.regs
            .write32(DOORBELL + (2 * q + 1) * self.stride, head as u32);
        let status = (cqe[3] >> 17) & 0x7fff;
        if status != 0 {
            return Err(Error::Status {
                sct: ((status >> 8) & 0x7) as u8,
                sc: (status & 0xff) as u8,
            });
        }
        Ok(cqe[0])
    }

    fn set_prp_data(&self, sqe: &mut [u32; 16]) {
        let prp = self.addr(offset_of!(DmaArea, data));
        sqe[6] = prp as u32;
        sqe[7] = (prp >> 32) as u32;
    }

    fn io_sqe(&self, op: u8, lba: u64, nblocks: usize) -> [u32; 16] {
        let mut sqe = [0u32; 16];
        sqe[0] = cdw0(op);
        sqe[1] = NSID;
        self.set_prp_data(&mut sqe);
        sqe[10] = lba as u32;
        sqe[11] = (lba >> 32) as u32;
        sqe[12] = (nblocks - 1) as u32;
        sqe
    }

    fn check_range(&self, lba: u64, len: usize, checked: bool) -> Result<usize, Error> {
        let bs = self.block_size();
        if len == 0 || len % bs != 0 {
            return Err(Error::Range);
        }
        let n = (len / bs) as u64;
        if checked && lba.checked_add(n).is_none_or(|end| end > self.info.nsze) {
            return Err(Error::Range);
        }
        Ok(bs)
    }

    fn read_blocks(&mut self, lba: u64, buf: &mut [u8], checked: bool) -> Result<(), Error> {
        if self.broken {
            return Err(Error::NeedsRecover);
        }
        let bs = self.check_range(lba, buf.len(), checked)?;
        let mut lba = lba;
        for chunk in buf.chunks_mut(MAX_IO) {
            let n = chunk.len() / bs;
            let sqe = self.io_sqe(OP_READ, lba, n);
            self.command(IO, sqe, true)?;
            chunk.copy_from_slice(&self.data()[..chunk.len()]);
            lba += n as u64;
        }
        Ok(())
    }

    /// Read without the driver's namespace bound, so the controller itself must refuse.
    pub fn diag_read_unchecked(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), Error> {
        self.read_blocks(lba, buf, false)
    }
}

impl<R: Regs> BlockIo for Nvme<R> {
    fn block_size(&self) -> usize {
        1 << self.info.lba_shift
    }
    fn blocks(&self) -> u64 {
        self.info.nsze
    }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), Error> {
        self.read_blocks(lba, buf, true)
    }
    fn write(&mut self, lba: u64, buf: &[u8]) -> Result<(), Error> {
        if self.broken {
            return Err(Error::NeedsRecover);
        }
        let bs = self.check_range(lba, buf.len(), true)?;
        let mut lba = lba;
        for chunk in buf.chunks(MAX_IO) {
            let n = chunk.len() / bs;
            let mut page = [0u8; PAGE];
            page[..chunk.len()].copy_from_slice(chunk);
            // SAFETY: `area` is valid and no command is in flight.
            unsafe { write_volatile(addr_of_mut!((*self.area).data.0), page) };
            let sqe = self.io_sqe(OP_WRITE, lba, n);
            self.command(IO, sqe, false)?;
            lba += n as u64;
        }
        Ok(())
    }
    fn flush(&mut self) -> Result<(), Error> {
        if self.broken {
            return Err(Error::NeedsRecover);
        }
        let mut sqe = [0u32; 16];
        sqe[0] = cdw0(OP_FLUSH);
        sqe[1] = NSID;
        self.command(IO, sqe, false).map(|_| ())
    }
}
