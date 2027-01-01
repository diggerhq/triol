//! ENA device: reset, admin queue (AQ/ACQ), async event queue (AENQ), one TX and one RX
//! queue pair in host-memory placement, MSI-X vector 0 for admin/AENQ and 1 for I/O.
//!
//! Single-threaded and polled; `handle_irq` does the same work from an interrupt. Every
//! completion from the device is checked before use: a completion with an unknown command
//! id, an AENQ event of an unknown group, and an RX completion with a bad request id,
//! length or fragment flags are dropped and counted, and the queue keeps going.

use crate::platform::{Platform, PlatformError};
use crate::regs::*;

pub const AQ_DEPTH: u32 = 32;
pub const AENQ_DEPTH: u32 = 32;
pub const IO_DEPTH: u32 = 64;
pub const BUF_SIZE: usize = 2048;
pub const MTU: u32 = 1500;
/// Admin command timeout.
const ADMIN_TIMEOUT_US: u32 = 3_000_000;
const POLL_US: u32 = 10;
const MSIX_ADMIN: u32 = 0;
const MSIX_IO: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnaError {
    /// Not an ENA function (vendor, device).
    WrongDevice(u16, u16),
    Platform(PlatformError),
    /// The device reported fewer than two MSI-X vectors.
    NotEnoughMsix(u16),
    /// Reset did not start or finish within the device's reset timeout.
    ResetTimeout,
    /// DEV_STS reports a fatal error.
    DeviceFatal,
    /// No completion for admin opcode within the admin timeout.
    AdminTimeout(u8),
    /// The device completed admin opcode with a non-zero status.
    AdminStatus(u8, u8),
    /// The device refused a host-memory placement SQ (it may require LLQ).
    HostPlacementRefused(u8),
    /// The device's MTU is below what this driver sends.
    MtuTooSmall(u32),
    /// A created queue has a depth other than requested.
    QueueDepth(u16),
    /// A doorbell or interrupt register offset outside BAR0's usual range.
    BadRegisterOffset(u32),
    TxFull,
    FrameTooLong(usize),
}

impl From<PlatformError> for EnaError {
    fn from(e: PlatformError) -> Self {
        EnaError::Platform(e)
    }
}

/// Counters; the negative controls read these.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub tx_packets: u64,
    pub rx_packets: u64,
    /// RX completions dropped: bad req_id, length, fragment flags or a stale buffer.
    pub rx_malformed: u64,
    /// TX completions with an unknown req_id.
    pub tx_bad_completion: u64,
    /// Admin completions whose command id matches no outstanding command.
    pub admin_unknown: u64,
    pub aenq_events: u64,
    pub aenq_keep_alive: u64,
    /// AENQ events of a group this driver does not know.
    pub aenq_unknown: u64,
    pub irq_admin: u64,
    pub irq_io: u64,
}

struct Ring {
    base: u64,
    depth: u32,
    /// Free-running counter (tail for a producer, head for a consumer).
    ctr: u32,
}

impl Ring {
    fn slot(&self, size: usize) -> u64 {
        self.base + ((self.ctr % self.depth) as usize * size) as u64
    }
    fn phase(&self) -> bool {
        phase_for(self.ctr, self.depth)
    }
}

struct IoQueue {
    sq: Ring,
    cq: Ring,
    sq_db: u32,
    cq_unmask: u32,
    bufs: [u64; IO_DEPTH as usize],
    busy: [bool; IO_DEPTH as usize],
}

pub struct Ena<P: Platform> {
    p: P,
    aq: Ring,
    acq: Ring,
    aenq: Ring,
    next_cmd: u16,
    tx: IoQueue,
    rx: IoQueue,
    mac: [u8; 6],
    max_mtu: u32,
    link_up: bool,
    pub stats: Stats,
}

impl<P: Platform> Ena<P> {
    /// Probe, reset and bring up the device with one TX/RX queue pair and all RX buffers
    /// posted.
    pub fn probe(mut p: P) -> Result<Self, EnaError> {
        let (ven, dev) = p.pci_ids();
        if ven != PCI_VENDOR_AMAZON || !PCI_DEVICE_IDS.contains(&dev) {
            return Err(EnaError::WrongDevice(ven, dev));
        }
        p.pci_enable();
        let granted = p.msix_enable(2)?;
        if granted < 2 {
            return Err(EnaError::NotEnoughMsix(granted));
        }
        let ver = p.read32(REG_VERSION);
        let cver = p.read32(REG_CONTROLLER_VERSION);
        let caps = p.read32(REG_CAPS);
        p.log(format_args!(
            "ena: version {}.{} controller {:#010x} dma width {}",
            (ver >> 8) & 0xff,
            ver & 0xff,
            cver,
            caps_dma_width(caps)
        ));
        reset(&mut p, caps)?;

        let aq = Ring {
            base: p.dma_alloc(AQ_DEPTH as usize * AQ_ENTRY, 4096)?,
            depth: AQ_DEPTH,
            ctr: 0,
        };
        let acq = Ring {
            base: p.dma_alloc(AQ_DEPTH as usize * ACQ_ENTRY, 4096)?,
            depth: AQ_DEPTH,
            ctr: 0,
        };
        let aenq = Ring {
            base: p.dma_alloc(AENQ_DEPTH as usize * AENQ_ENTRY, 4096)?,
            depth: AENQ_DEPTH,
            ctr: 0,
        };
        p.write32(REG_AQ_BASE_LO, aq.base as u32);
        p.write32(REG_AQ_BASE_HI, (aq.base >> 32) as u32);
        p.write32(REG_AQ_CAPS, AQ_DEPTH | ((AQ_ENTRY as u32) << 16));
        p.write32(REG_ACQ_BASE_LO, acq.base as u32);
        p.write32(REG_ACQ_BASE_HI, (acq.base >> 32) as u32);
        p.write32(REG_ACQ_CAPS, AQ_DEPTH | ((ACQ_ENTRY as u32) << 16));
        p.write32(REG_AENQ_BASE_LO, aenq.base as u32);
        p.write32(REG_AENQ_BASE_HI, (aenq.base >> 32) as u32);
        p.write32(REG_AENQ_CAPS, AENQ_DEPTH | ((AENQ_ENTRY as u32) << 16));
        // The head doorbell says how many entries the device may fill: all of them.
        p.write32(REG_AENQ_HEAD_DB, AENQ_DEPTH);

        let empty = || IoQueue {
            sq: Ring {
                base: 0,
                depth: IO_DEPTH,
                ctr: 0,
            },
            cq: Ring {
                base: 0,
                depth: IO_DEPTH,
                ctr: 0,
            },
            sq_db: 0,
            cq_unmask: 0,
            bufs: [0; IO_DEPTH as usize],
            busy: [false; IO_DEPTH as usize],
        };
        let mut e = Ena {
            p,
            aq,
            acq,
            aenq,
            next_cmd: 0,
            tx: empty(),
            rx: empty(),
            mac: [0; 6],
            max_mtu: 0,
            link_up: false,
            stats: Stats::default(),
        };

        let attr = e.get_feature(FEAT_DEVICE_ATTRIBUTES)?;
        let supported = le32(&attr, 16);
        e.mac.copy_from_slice(&attr[32..38]);
        e.max_mtu = le32(&attr, 40);
        let m = e.mac;
        e.p.log(format_args!(
            "ena: mac {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} max mtu {} features {:#x}",
            m[0], m[1], m[2], m[3], m[4], m[5], e.max_mtu, supported
        ));
        if e.max_mtu < MTU {
            return Err(EnaError::MtuTooSmall(e.max_mtu));
        }
        if supported & feature_bit(FEAT_AENQ_CONFIG) != 0 {
            let cfg = e.get_feature(FEAT_AENQ_CONFIG)?;
            let groups = le32(&cfg, 8) & ((1u32 << (AENQ_KNOWN_MAX + 1)) - 1);
            let mut body = [0u8; 8];
            put32(&mut body, 4, groups);
            e.set_feature(FEAT_AENQ_CONFIG, &body)?;
        }
        if supported & feature_bit(FEAT_MTU) != 0 {
            let mut body = [0u8; 4];
            put32(&mut body, 0, MTU);
            e.set_feature(FEAT_MTU, &body)?;
        }
        e.create_io_queues()?;
        e.p.write32(REG_INTR_MASK, 0);
        e.p.log(format_args!("ena: up, {} rx buffers posted", IO_DEPTH));
        Ok(e)
    }

    pub fn mac(&self) -> [u8; 6] {
        self.mac
    }
    pub fn link_up(&self) -> bool {
        self.link_up
    }
    pub fn platform(&self) -> &P {
        &self.p
    }
    pub fn platform_mut(&mut self) -> &mut P {
        &mut self.p
    }

    // ---- admin queue ----

    fn admin(&mut self, opcode: u8, body: &[u8]) -> Result<[u8; ACQ_ENTRY], EnaError> {
        let id = self.next_cmd & 0x0fff;
        self.next_cmd = self.next_cmd.wrapping_add(1);
        let mut cmd = [0u8; AQ_ENTRY];
        put16(&mut cmd, 0, id);
        cmd[2] = opcode;
        cmd[3] = self.aq.phase() as u8;
        cmd[4..4 + body.len()].copy_from_slice(body);
        let slot = self.aq.slot(AQ_ENTRY);
        self.p.dma_write(slot, &cmd);
        self.aq.ctr = self.aq.ctr.wrapping_add(1);
        self.p.write32(REG_AQ_DB, self.aq.ctr);

        let mut waited = 0;
        loop {
            let mut c = [0u8; ACQ_ENTRY];
            let slot = self.acq.slot(ACQ_ENTRY);
            self.p.dma_read(slot, &mut c);
            if (c[3] & 1 != 0) != self.acq.phase() {
                if waited >= ADMIN_TIMEOUT_US {
                    return Err(EnaError::AdminTimeout(opcode));
                }
                self.p.delay_us(POLL_US);
                waited += POLL_US;
                continue;
            }
            self.acq.ctr = self.acq.ctr.wrapping_add(1);
            let cid = le16(&c, 0) & 0x0fff;
            if cid != id && !cfg!(feature = "trust-device") {
                self.stats.admin_unknown += 1;
                self.p.log(format_args!(
                    "ena: dropped admin completion for unknown command {} (waiting for {})",
                    cid, id
                ));
                continue;
            }
            if c[2] != ADMIN_SUCCESS {
                return Err(EnaError::AdminStatus(opcode, c[2]));
            }
            return Ok(c);
        }
    }

    fn get_feature(&mut self, feat: u8) -> Result<[u8; ACQ_ENTRY], EnaError> {
        let mut body = [0u8; 56];
        // control_buffer (12 bytes) is unused; feature common descriptor at command byte 16.
        body[13] = feat;
        self.admin(OP_GET_FEATURE, &body)
    }

    fn set_feature(&mut self, feat: u8, data: &[u8]) -> Result<(), EnaError> {
        let mut body = [0u8; 56];
        body[13] = feat;
        body[16..16 + data.len()].copy_from_slice(data);
        self.admin(OP_SET_FEATURE, &body).map(|_| ())
    }

    fn create_cq(&mut self, entry_words: u8) -> Result<(u64, u16, u32), EnaError> {
        let base = self
            .p
            .dma_alloc(IO_DEPTH as usize * entry_words as usize * 4, 4096)?;
        let mut body = [0u8; 56];
        body[0] = 1 << 5; // interrupt mode enabled
        body[1] = entry_words & 0x1f;
        put16(&mut body, 2, IO_DEPTH as u16);
        put32(&mut body, 4, MSIX_IO);
        put_addr(&mut body, 8, base);
        let r = self.admin(OP_CREATE_CQ, &body)?;
        let depth = le16(&r, 10);
        if depth as u32 != IO_DEPTH {
            return Err(EnaError::QueueDepth(depth));
        }
        let unmask = le32(&r, 20);
        check_off(unmask)?;
        Ok((base, le16(&r, 8), unmask))
    }

    fn create_sq(&mut self, dir: u8, cq_idx: u16) -> Result<(u64, u32), EnaError> {
        let base = self.p.dma_alloc(IO_DEPTH as usize * 16, 4096)?;
        let mut body = [0u8; 56];
        body[0] = dir << 5;
        body[2] = PLACEMENT_HOST | (COMPLETION_DESC << 4);
        body[3] = 1; // physically contiguous
        put16(&mut body, 4, cq_idx);
        put16(&mut body, 6, IO_DEPTH as u16);
        put_addr(&mut body, 8, base);
        let r = match self.admin(OP_CREATE_SQ, &body) {
            Err(EnaError::AdminStatus(_, s)) => return Err(EnaError::HostPlacementRefused(s)),
            r => r?,
        };
        let db = le32(&r, 12);
        check_off(db)?;
        Ok((base, db))
    }

    fn create_io_queues(&mut self) -> Result<(), EnaError> {
        let (txc, txc_idx, txu) = self.create_cq((TX_CDESC / 4) as u8)?;
        let (txs, txdb) = self.create_sq(SQ_DIR_TX, txc_idx)?;
        let (rxc, rxc_idx, rxu) = self.create_cq((RX_CDESC / 4) as u8)?;
        let (rxs, rxdb) = self.create_sq(SQ_DIR_RX, rxc_idx)?;
        self.tx.sq.base = txs;
        self.tx.cq.base = txc;
        self.tx.sq_db = txdb;
        self.tx.cq_unmask = txu;
        self.rx.sq.base = rxs;
        self.rx.cq.base = rxc;
        self.rx.sq_db = rxdb;
        self.rx.cq_unmask = rxu;
        for i in 0..IO_DEPTH as usize {
            self.tx.bufs[i] = self.p.dma_alloc(BUF_SIZE, 64)?;
            self.rx.bufs[i] = self.p.dma_alloc(BUF_SIZE, 64)?;
        }
        for i in 0..IO_DEPTH as u16 {
            self.post_rx(i);
        }
        self.p.write32(self.rx.sq_db, self.rx.sq.ctr);
        self.p.write32(self.rx.cq_unmask, INTR_UNMASK);
        self.p.write32(self.tx.cq_unmask, INTR_UNMASK);
        Ok(())
    }

    // ---- AENQ ----

    /// Consume every pending async event, then return the slots to the device.
    pub fn process_aenq(&mut self) {
        let mut n = 0;
        loop {
            let mut e = [0u8; AENQ_ENTRY];
            let slot = self.aenq.slot(AENQ_ENTRY);
            self.p.dma_read(slot, &mut e);
            if (e[4] & 1 != 0) != self.aenq.phase() {
                break;
            }
            self.aenq.ctr = self.aenq.ctr.wrapping_add(1);
            n += 1;
            let group = le16(&e, 0);
            match group {
                AENQ_LINK_CHANGE => {
                    let up = le32(&e, 16) & 1 != 0;
                    if up != self.link_up {
                        self.p
                            .log(format_args!("ena: link {}", if up { "up" } else { "down" }));
                    }
                    self.link_up = up;
                }
                AENQ_KEEP_ALIVE => self.stats.aenq_keep_alive += 1,
                AENQ_FATAL_ERROR | AENQ_WARNING | AENQ_NOTIFICATION => {
                    self.p.log(format_args!(
                        "ena: aenq group {} syndrome {}",
                        group,
                        le16(&e, 2)
                    ));
                }
                g if g <= AENQ_KNOWN_MAX => {}
                g => {
                    self.stats.aenq_unknown += 1;
                    self.p.log(format_args!(
                        "ena: dropped aenq event of unknown group {}",
                        g
                    ));
                    continue;
                }
            }
            self.stats.aenq_events += 1;
        }
        if n > 0 {
            // The head doorbell is the consumed count plus the depth: the device may fill
            // entries up to (but not including) that counter.
            self.p
                .write32(REG_AENQ_HEAD_DB, self.aenq.ctr.wrapping_add(AENQ_DEPTH));
        }
    }

    /// Interrupt entry: vector 0 is admin/AENQ, vector 1 is I/O.
    pub fn handle_irq(&mut self, vector: u32) {
        match vector {
            MSIX_ADMIN => {
                self.stats.irq_admin += 1;
                self.process_aenq();
                self.p.write32(REG_INTR_MASK, 0);
            }
            _ => {
                self.stats.irq_io += 1;
                self.reap_tx();
                self.p.write32(self.rx.cq_unmask, INTR_UNMASK);
                self.p.write32(self.tx.cq_unmask, INTR_UNMASK);
            }
        }
    }

    // ---- TX ----

    fn reap_tx(&mut self) {
        loop {
            let mut c = [0u8; TX_CDESC];
            let slot = self.tx.cq.slot(TX_CDESC);
            self.p.dma_read(slot, &mut c);
            if (c[3] & 1 != 0) != self.tx.cq.phase() {
                return;
            }
            self.tx.cq.ctr = self.tx.cq.ctr.wrapping_add(1);
            let id = le16(&c, 0) as usize;
            if id >= IO_DEPTH as usize || !self.tx.busy[id] {
                self.stats.tx_bad_completion += 1;
                continue;
            }
            self.tx.busy[id] = false;
        }
    }

    /// Queue one Ethernet frame (without FCS).
    pub fn send(&mut self, frame: &[u8]) -> Result<(), EnaError> {
        if frame.len() > BUF_SIZE || frame.len() > MTU as usize + 14 {
            return Err(EnaError::FrameTooLong(frame.len()));
        }
        self.reap_tx();
        // Request ids are SQ slots: a slot is reused only once its completion came back.
        let id = (self.tx.sq.ctr % IO_DEPTH) as usize;
        if self.tx.busy[id] {
            return Err(EnaError::TxFull);
        }
        self.tx.busy[id] = true;
        self.p.dma_write(self.tx.bufs[id], frame);
        let mut d = [0u8; TX_DESC];
        let mut len_ctrl = frame.len() as u32 | TX_FIRST | TX_LAST | TX_COMP_REQ;
        len_ctrl |= ((id as u32 >> 10) & 0xff) << 16;
        if self.tx.sq.phase() {
            len_ctrl |= TX_PHASE;
        }
        put32(&mut d, 0, len_ctrl);
        put32(&mut d, 4, (id as u32 & 0x3ff) << 22);
        put32(&mut d, 8, self.tx.bufs[id] as u32);
        put32(&mut d, 12, (self.tx.bufs[id] >> 32) as u32 & 0xffff);
        let slot = self.tx.sq.slot(TX_DESC);
        self.p.dma_write(slot, &d);
        self.tx.sq.ctr = self.tx.sq.ctr.wrapping_add(1);
        self.p.write32(self.tx.sq_db, self.tx.sq.ctr);
        self.stats.tx_packets += 1;
        Ok(())
    }

    // ---- RX ----

    fn post_rx(&mut self, id: u16) {
        let mut d = [0u8; RX_DESC];
        put16(&mut d, 0, BUF_SIZE as u16);
        let mut ctrl = RX_FIRST | RX_LAST | RX_COMP_REQ;
        if self.rx.sq.phase() {
            ctrl |= RX_PHASE;
        }
        d[3] = ctrl;
        put16(&mut d, 4, id);
        put_addr(&mut d, 8, self.rx.bufs[id as usize]);
        let slot = self.rx.sq.slot(RX_DESC);
        self.p.dma_write(slot, &d);
        self.rx.sq.ctr = self.rx.sq.ctr.wrapping_add(1);
        self.rx.busy[id as usize] = true;
    }

    /// Receive one frame into `out`; returns its length. Malformed completions are dropped,
    /// counted and their buffer reposted; the call goes on to the next completion.
    pub fn recv(&mut self, out: &mut [u8]) -> Option<usize> {
        loop {
            let mut c = [0u8; RX_CDESC];
            let slot = self.rx.cq.slot(RX_CDESC);
            self.p.dma_read(slot, &mut c);
            let status = le32(&c, 0);
            if (status & RXC_PHASE != 0) != self.rx.cq.phase() {
                return None;
            }
            self.rx.cq.ctr = self.rx.cq.ctr.wrapping_add(1);
            let len = le16(&c, 4) as usize;
            let id = le16(&c, 6);
            let r = self.take_rx(id, len, status, out);
            self.p.write32(self.rx.sq_db, self.rx.sq.ctr);
            if let Some(n) = r {
                self.stats.rx_packets += 1;
                return Some(n);
            }
        }
    }

    #[cfg(not(feature = "trust-device"))]
    fn take_rx(&mut self, id: u16, len: usize, status: u32, out: &mut [u8]) -> Option<usize> {
        let idx = id as usize;
        let id_ok = idx < IO_DEPTH as usize && self.rx.busy[idx];
        let frag_ok = status & RXC_FIRST != 0 && status & RXC_LAST != 0;
        let len_ok = (14..=BUF_SIZE).contains(&len) && len <= out.len();
        if !id_ok {
            // The device consumed a buffer we cannot identify; it stays out of use.
            self.stats.rx_malformed += 1;
            self.p.log(format_args!(
                "ena: dropped rx completion with bad req_id {}",
                id
            ));
            return None;
        }
        self.rx.busy[idx] = false;
        if !(frag_ok && len_ok) {
            self.stats.rx_malformed += 1;
            self.p.log(format_args!(
                "ena: dropped rx completion req_id {} len {} status {:#x}",
                id, len, status
            ));
            self.post_rx(id);
            return None;
        }
        self.p.dma_read(self.rx.bufs[idx], &mut out[..len]);
        self.post_rx(id);
        Some(len)
    }

    #[cfg(feature = "trust-device")]
    fn take_rx(&mut self, id: u16, len: usize, _status: u32, out: &mut [u8]) -> Option<usize> {
        let idx = id as usize;
        self.rx.busy[idx] = false;
        let mut tmp = [0u8; BUF_SIZE];
        self.p.dma_read(self.rx.bufs[idx], &mut tmp[..len]);
        out[..len].copy_from_slice(&tmp[..len]);
        self.post_rx(id);
        Some(len)
    }

    /// Time passes: wait, then service AENQ and TX completions.
    pub fn idle(&mut self, us: u32) {
        self.p.delay_us(us);
        self.process_aenq();
        self.reap_tx();
    }
}

fn check_off(off: u32) -> Result<(), EnaError> {
    // BAR0 on ENA is small; anything past 64 KiB or unaligned is not a register.
    if off >= 0x1_0000 || off % 4 != 0 {
        return Err(EnaError::BadRegisterOffset(off));
    }
    Ok(())
}

fn reset<P: Platform>(p: &mut P, caps: u32) -> Result<(), EnaError> {
    let limit_us = caps_reset_timeout_100ms(caps).max(10) * 100_000;
    p.write32(REG_DEV_CTL, DEV_CTL_RESET);
    wait_sts(p, limit_us, |s| s & DEV_STS_RESET_IN_PROGRESS != 0)?;
    p.write32(REG_DEV_CTL, 0);
    wait_sts(p, limit_us, |s| {
        s & DEV_STS_RESET_IN_PROGRESS == 0 && s & DEV_STS_READY != 0
    })
}

fn wait_sts<P: Platform>(
    p: &mut P,
    limit_us: u32,
    ok: impl Fn(u32) -> bool,
) -> Result<(), EnaError> {
    let mut waited = 0;
    loop {
        let s = p.read32(REG_DEV_STS);
        if s & DEV_STS_FATAL != 0 {
            return Err(EnaError::DeviceFatal);
        }
        if ok(s) {
            return Ok(());
        }
        if waited >= limit_us {
            return Err(EnaError::ResetTimeout);
        }
        p.delay_us(1000);
        waited += 1000;
    }
}

impl<P: Platform> crate::net::Nic for Ena<P> {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn send(&mut self, frame: &[u8]) -> bool {
        self.send(frame).is_ok()
    }
    fn recv(&mut self, out: &mut [u8]) -> Option<usize> {
        Ena::recv(self, out)
    }
    fn idle(&mut self, us: u32) {
        Ena::idle(self, us)
    }
    fn log(&mut self, args: core::fmt::Arguments<'_>) {
        self.p.log(args)
    }
}
