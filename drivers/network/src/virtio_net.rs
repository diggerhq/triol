//! Bounded, polled virtio-net driver over virtio-mmio version 2 (modern devices only).
//!
//! Negotiates VERSION_1 and MAC, nothing else: no offloads, no mergeable buffers, no
//! control queue (so the device stays promiscuous, which the fixture host relies on).
//! Queue 0 holds [`RX_N`] receive buffers of [`BUF`] bytes, always reposted after a frame is
//! copied out. Queue 1 sends one frame at a time and polls for its completion at most
//! `poll_limit` times. Every used-ring entry is checked (id in range, length between the
//! 12-byte header and the buffer, `num_buffers <= 1`); a bad entry, a timeout or
//! DEVICE_NEEDS_RESET marks the driver broken, and every later call fails until [`VirtioNet::recover`].
//!
//! Unsafe: the driver reads and writes its [`NetDma`] area through a raw pointer with
//! volatile accesses because the device writes it concurrently. The area is owned by the
//! driver for its whole life (see [`VirtioNet::init`]).
use crate::mmio::*;
use crate::wire::{ETH_HDR, MAX_FRAME};
use crate::{NetError, Nic};
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use core::sync::atomic::{fence, Ordering};

pub const RX_N: usize = 8;
pub const TX_N: usize = 2;
/// virtio_net_hdr for VERSION_1 devices (flags, gso_type, hdr_len, gso_size, csum_start,
/// csum_offset, num_buffers).
pub const NET_HDR: usize = 12;
pub const BUF: usize = 1536;
pub const DEFAULT_POLL_LIMIT: u32 = 10_000_000;

pub const F_MAC: u64 = 1 << 5;
pub const F_VERSION_1: u64 = 1 << 32;

const D_WRITE: u16 = 2;
const AVAIL_NO_INTERRUPT: u16 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NoDevice,
    Version(u32),
    NotNet(u32),
    NoVersion1,
    NoMac,
    FeaturesRejected,
    Queue(u32),
    ResetTimeout,
    Timeout,
    NeedsReset,
    /// A used-ring entry with a bad id, length or buffer count.
    Protocol,
    TooLong,
    Broken,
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
struct Avail<const N: usize> {
    flags: u16,
    idx: u16,
    ring: [u16; N],
    used_event: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct UsedElem {
    id: u32,
    len: u32,
}

#[repr(C, align(4))]
struct Used<const N: usize> {
    flags: u16,
    idx: u16,
    ring: [UsedElem; N],
    avail_event: u16,
}

#[repr(C)]
struct Queue<const N: usize> {
    desc: [Desc; N],
    avail: Avail<N>,
    used: Used<N>,
}

impl<const N: usize> Queue<N> {
    const fn new() -> Self {
        const D: Desc = Desc {
            addr: 0,
            len: 0,
            flags: 0,
            next: 0,
        };
        const U: UsedElem = UsedElem { id: 0, len: 0 };
        Self {
            desc: [D; N],
            avail: Avail {
                flags: 0,
                idx: 0,
                ring: [0; N],
                used_event: 0,
            },
            used: Used {
                flags: 0,
                idx: 0,
                ring: [U; N],
                avail_event: 0,
            },
        }
    }
}

/// Everything the device reads or writes. It must be reachable by the device at the
/// physical address given to [`VirtioNet::init`] and seen coherently by CPU and device.
#[repr(C, align(4096))]
pub struct NetDma {
    rx: Queue<RX_N>,
    tx: Queue<TX_N>,
    rxbuf: [[u8; BUF]; RX_N],
    txbuf: [u8; BUF],
}

impl NetDma {
    pub const fn new() -> Self {
        Self {
            rx: Queue::new(),
            tx: Queue::new(),
            rxbuf: [[0; BUF]; RX_N],
            txbuf: [0; BUF],
        }
    }
}

impl Default for NetDma {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NicStats {
    pub tx: u64,
    pub rx: u64,
    pub bad_rx: u64,
}

pub struct VirtioNet<R: Regs> {
    regs: R,
    area: *mut NetDma,
    phys: u64,
    mac: [u8; 6],
    rx_last_used: u16,
    rx_avail: u16,
    tx_avail: u16,
    broken: bool,
    pub poll_limit: u32,
    pub last_error: Option<Error>,
    pub stats: NicStats,
}

impl<R: Regs> VirtioNet<R> {
    /// Reset and bring up the device.
    ///
    /// # Safety
    /// `area` must be valid, exclusively owned by the returned driver for its whole life, and
    /// visible to the device at `phys` (identity mapped when the MMU is off).
    pub unsafe fn init(regs: R, area: *mut NetDma, phys: u64) -> Result<Self, Error> {
        let mut n = Self {
            regs,
            area,
            phys,
            mac: [0; 6],
            rx_last_used: 0,
            rx_avail: 0,
            tx_avail: 0,
            broken: true,
            poll_limit: DEFAULT_POLL_LIMIT,
            last_error: None,
            stats: NicStats::default(),
        };
        n.bring_up()?;
        Ok(n)
    }

    pub fn into_regs(self) -> R {
        self.regs
    }

    fn reset(&mut self) -> Result<(), Error> {
        self.regs.write(STATUS, 0);
        for _ in 0..1_000_000 {
            if self.regs.read(STATUS) == 0 {
                return Ok(());
            }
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
        if id != DEVICE_NET {
            return Err(Error::NotNet(id));
        }
        self.reset()?;
        self.regs.write(STATUS, S_ACKNOWLEDGE);
        self.regs.write(STATUS, S_ACKNOWLEDGE | S_DRIVER);
        self.regs.write(DEVICE_FEATURES_SEL, 0);
        let lo = u64::from(self.regs.read(DEVICE_FEATURES));
        self.regs.write(DEVICE_FEATURES_SEL, 1);
        let hi = u64::from(self.regs.read(DEVICE_FEATURES));
        let offered = lo | hi << 32;
        if offered & F_VERSION_1 == 0 {
            return Err(self.fail(Error::NoVersion1));
        }
        if offered & F_MAC == 0 {
            return Err(self.fail(Error::NoMac));
        }
        let want = F_VERSION_1 | F_MAC;
        self.regs.write(DRIVER_FEATURES_SEL, 0);
        self.regs.write(DRIVER_FEATURES, want as u32);
        self.regs.write(DRIVER_FEATURES_SEL, 1);
        self.regs.write(DRIVER_FEATURES, (want >> 32) as u32);
        self.regs
            .write(STATUS, S_ACKNOWLEDGE | S_DRIVER | S_FEATURES_OK);
        if self.regs.read(STATUS) & S_FEATURES_OK == 0 {
            return Err(self.fail(Error::FeaturesRejected));
        }
        // SAFETY: `init`'s contract: the area is ours; the device is reset and not using it.
        unsafe {
            write_volatile(self.area, NetDma::new());
        }
        let a = self.area;
        // SAFETY: field addresses inside the owned area; no references are formed.
        let (rxq, txq) = unsafe { (addr_of!((*a).rx) as u64, addr_of!((*a).tx) as u64) };
        let base = a as u64;
        self.setup_queue(0, RX_N, rxq - base)?;
        self.setup_queue(1, TX_N, txq - base)?;
        let mut mac = [0u8; 6];
        for _ in 0..8 {
            let g = self.regs.read(CONFIG_GENERATION);
            for (i, m) in mac.iter_mut().enumerate() {
                *m = self.regs.read8(CONFIG + i);
            }
            if self.regs.read(CONFIG_GENERATION) == g {
                break;
            }
        }
        self.mac = mac;
        // Post every receive buffer.
        for i in 0..RX_N {
            // SAFETY: owned area, index in bounds.
            unsafe {
                let off = addr_of!((*a).rxbuf[i]) as u64 - base;
                write_volatile(
                    addr_of_mut!((*a).rx.desc[i]),
                    Desc {
                        addr: self.phys + off,
                        len: BUF as u32,
                        flags: D_WRITE,
                        next: 0,
                    },
                );
                write_volatile(addr_of_mut!((*a).rx.avail.ring[i]), i as u16);
                write_volatile(addr_of_mut!((*a).rx.avail.flags), AVAIL_NO_INTERRUPT);
                write_volatile(addr_of_mut!((*a).tx.avail.flags), AVAIL_NO_INTERRUPT);
            }
        }
        self.rx_avail = RX_N as u16;
        self.rx_last_used = 0;
        self.tx_avail = 0;
        fence(Ordering::SeqCst);
        // SAFETY: owned area.
        unsafe { write_volatile(addr_of_mut!((*a).rx.avail.idx), self.rx_avail) };
        fence(Ordering::SeqCst);
        self.regs.write(
            STATUS,
            S_ACKNOWLEDGE | S_DRIVER | S_FEATURES_OK | S_DRIVER_OK,
        );
        self.regs.write(QUEUE_NOTIFY, 0);
        self.broken = false;
        self.last_error = None;
        Ok(())
    }

    fn setup_queue(&mut self, q: u32, n: usize, off: u64) -> Result<(), Error> {
        self.regs.write(QUEUE_SEL, q);
        if self.regs.read(QUEUE_READY) != 0 {
            return Err(self.fail(Error::Queue(q)));
        }
        let max = self.regs.read(QUEUE_NUM_MAX);
        if (max as usize) < n {
            return Err(self.fail(Error::Queue(q)));
        }
        let desc = self.phys + off;
        // Layout inside Queue<N>: desc, then avail, then used (repr(C), checked in tests).
        let avail = desc + (core::mem::size_of::<Desc>() * n) as u64;
        let used = desc + Self::used_offset(n) as u64;
        self.regs.write(QUEUE_NUM, n as u32);
        self.regs.write(QUEUE_DESC_LOW, desc as u32);
        self.regs.write(QUEUE_DESC_HIGH, (desc >> 32) as u32);
        self.regs.write(QUEUE_DRIVER_LOW, avail as u32);
        self.regs.write(QUEUE_DRIVER_HIGH, (avail >> 32) as u32);
        self.regs.write(QUEUE_DEVICE_LOW, used as u32);
        self.regs.write(QUEUE_DEVICE_HIGH, (used >> 32) as u32);
        self.regs.write(QUEUE_READY, 1);
        Ok(())
    }

    fn used_offset(n: usize) -> usize {
        if n == RX_N {
            core::mem::offset_of!(Queue<RX_N>, used)
        } else {
            core::mem::offset_of!(Queue<TX_N>, used)
        }
    }

    /// Reset and re-initialise after a failure.
    pub fn recover(&mut self) -> Result<(), Error> {
        self.bring_up()
    }

    fn broke(&mut self, e: Error) -> Error {
        self.broken = true;
        self.last_error = Some(e);
        e
    }

    fn check_live(&mut self) -> Result<(), Error> {
        if self.broken {
            return Err(Error::Broken);
        }
        if self.regs.read(STATUS) & S_NEEDS_RESET != 0 {
            return Err(self.broke(Error::NeedsReset));
        }
        Ok(())
    }

    pub fn send(&mut self, frame: &[u8]) -> Result<(), Error> {
        self.check_live()?;
        if frame.len() > MAX_FRAME || frame.len() < ETH_HDR {
            return Err(Error::TooLong);
        }
        let a = self.area;
        let base = a as u64;
        // SAFETY: owned area; the one tx buffer is idle (the previous send completed).
        unsafe {
            let buf = addr_of_mut!((*a).txbuf) as *mut u8;
            for i in 0..NET_HDR {
                write_volatile(buf.add(i), 0);
            }
            for (i, &b) in frame.iter().enumerate() {
                write_volatile(buf.add(NET_HDR + i), b);
            }
            let off = addr_of!((*a).txbuf) as u64 - base;
            write_volatile(
                addr_of_mut!((*a).tx.desc[0]),
                Desc {
                    addr: self.phys + off,
                    len: (NET_HDR + frame.len()) as u32,
                    flags: 0,
                    next: 0,
                },
            );
            let slot = usize::from(self.tx_avail) % TX_N;
            write_volatile(addr_of_mut!((*a).tx.avail.ring[slot]), 0);
        }
        self.tx_avail = self.tx_avail.wrapping_add(1);
        fence(Ordering::SeqCst);
        // SAFETY: owned area.
        unsafe { write_volatile(addr_of_mut!((*a).tx.avail.idx), self.tx_avail) };
        fence(Ordering::SeqCst);
        self.regs.write(QUEUE_NOTIFY, 1);
        for _ in 0..self.poll_limit {
            // SAFETY: owned area; the device writes `used`, so read it volatile.
            let idx = unsafe { read_volatile(addr_of!((*a).tx.used.idx)) };
            if idx == self.tx_avail {
                fence(Ordering::SeqCst);
                let slot = usize::from(idx.wrapping_sub(1)) % TX_N;
                // SAFETY: as above.
                let e = unsafe { read_volatile(addr_of!((*a).tx.used.ring[slot])) };
                if e.id != 0 {
                    return Err(self.broke(Error::Protocol));
                }
                self.stats.tx += 1;
                return Ok(());
            }
            if idx != self.tx_avail.wrapping_sub(1) {
                return Err(self.broke(Error::Protocol));
            }
            core::hint::spin_loop();
        }
        let e = if self.regs.read(STATUS) & S_NEEDS_RESET != 0 {
            Error::NeedsReset
        } else {
            Error::Timeout
        };
        Err(self.broke(e))
    }

    /// Copy one waiting frame (without the virtio header) into `out`.
    pub fn recv(&mut self, out: &mut [u8]) -> Result<Option<usize>, Error> {
        self.check_live()?;
        let a = self.area;
        // SAFETY: owned area; device-written index.
        let idx = unsafe { read_volatile(addr_of!((*a).rx.used.idx)) };
        if idx == self.rx_last_used {
            return Ok(None);
        }
        if idx.wrapping_sub(self.rx_last_used) as usize > RX_N {
            return Err(self.broke(Error::Protocol));
        }
        fence(Ordering::SeqCst);
        let slot = usize::from(self.rx_last_used) % RX_N;
        // SAFETY: as above.
        let e = unsafe { read_volatile(addr_of!((*a).rx.used.ring[slot])) };
        self.rx_last_used = self.rx_last_used.wrapping_add(1);
        let id = e.id as usize;
        let len = e.len as usize;
        if id >= RX_N || !(NET_HDR + ETH_HDR..=BUF).contains(&len) {
            self.stats.bad_rx += 1;
            return Err(self.broke(Error::Protocol));
        }
        // SAFETY: owned area, id checked.
        let nbuf = unsafe {
            let b = addr_of!((*a).rxbuf[id]) as *const u8;
            u16::from_le_bytes([read_volatile(b.add(10)), read_volatile(b.add(11))])
        };
        // Without MRG_RXBUF every frame is one buffer. The spec asks the device to write 1
        // here; QEMU leaves 0 when the frame came from a peer without a vnet header, so
        // only a claim of more than one buffer is a protocol error.
        if nbuf > 1 {
            self.stats.bad_rx += 1;
            return Err(self.broke(Error::Protocol));
        }
        let n = len - NET_HDR;
        let copied = n <= out.len();
        if copied {
            // SAFETY: owned area, bounds checked against BUF above.
            unsafe {
                let b = addr_of!((*a).rxbuf[id]) as *const u8;
                for (i, o) in out[..n].iter_mut().enumerate() {
                    *o = read_volatile(b.add(NET_HDR + i));
                }
            }
        }
        // Repost the buffer.
        let aslot = usize::from(self.rx_avail) % RX_N;
        // SAFETY: owned area.
        unsafe { write_volatile(addr_of_mut!((*a).rx.avail.ring[aslot]), id as u16) };
        self.rx_avail = self.rx_avail.wrapping_add(1);
        fence(Ordering::SeqCst);
        // SAFETY: owned area.
        unsafe { write_volatile(addr_of_mut!((*a).rx.avail.idx), self.rx_avail) };
        fence(Ordering::SeqCst);
        self.regs.write(QUEUE_NOTIFY, 0);
        if !copied {
            return Err(Error::TooLong);
        }
        self.stats.rx += 1;
        Ok(Some(n))
    }
}

impl<R: Regs> Nic for VirtioNet<R> {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn transmit(&mut self, frame: &[u8]) -> Result<(), NetError> {
        self.send(frame).map_err(|e| match e {
            Error::TooLong => NetError::MsgSize,
            _ => NetError::NicFault,
        })
    }
    fn receive(&mut self, buf: &mut [u8]) -> Result<Option<usize>, NetError> {
        match self.recv(buf) {
            Ok(n) => Ok(n),
            Err(Error::TooLong) => Ok(None), // dropped: larger than the caller's buffer
            Err(_) => Err(NetError::NicFault),
        }
    }
}

#[cfg(test)]
mod tests {
    //! A software model of the device side, written from the same specification. It reads
    //! the rings through the addresses the driver programmed (host pointers here).
    use super::*;

    #[derive(Default)]
    struct Model {
        version: u32,
        id: u32,
        features: u64,
        refuse_features: bool,
        status: u32,
        sel: u32,
        fsel: u32,
        drv_features: [u32; 2],
        qnum: [u32; 2],
        qready: [u32; 2],
        qaddr: [[u64; 3]; 2],
        mac: [u8; 6],
        /// Complete transmits when notified.
        tx_works: bool,
        sent: Vec<Vec<u8>>,
        tx_seen: u16,
        rx_seen: u16,
        rx_used: u16,
    }

    struct Fake(std::rc::Rc<std::cell::RefCell<Model>>);

    fn lo(v: &mut u64, x: u32) {
        *v = (*v & !0xffff_ffff) | u64::from(x);
    }
    fn hi(v: &mut u64, x: u32) {
        *v = (*v & 0xffff_ffff) | u64::from(x) << 32;
    }

    impl Regs for Fake {
        fn read(&mut self, off: usize) -> u32 {
            let m = self.0.borrow();
            let q = m.sel as usize;
            match off {
                MAGIC => MAGIC_VALUE,
                VERSION => m.version,
                DEVICE_ID => m.id,
                DEVICE_FEATURES => (m.features >> (32 * m.fsel)) as u32,
                QUEUE_NUM_MAX => 16,
                QUEUE_READY => m.qready[q],
                STATUS => m.status,
                CONFIG_GENERATION => 0,
                _ => 0,
            }
        }
        fn write(&mut self, off: usize, v: u32) {
            let mut m = self.0.borrow_mut();
            let q = m.sel as usize;
            match off {
                DEVICE_FEATURES_SEL => m.fsel = v,
                DRIVER_FEATURES_SEL => m.sel = v,
                DRIVER_FEATURES => {
                    let s = m.sel as usize;
                    m.drv_features[s] = v;
                }
                QUEUE_SEL => m.sel = v,
                QUEUE_NUM => m.qnum[q] = v,
                QUEUE_READY => m.qready[q] = v,
                QUEUE_DESC_LOW => lo(&mut m.qaddr[q][0], v),
                QUEUE_DESC_HIGH => hi(&mut m.qaddr[q][0], v),
                QUEUE_DRIVER_LOW => lo(&mut m.qaddr[q][1], v),
                QUEUE_DRIVER_HIGH => hi(&mut m.qaddr[q][1], v),
                QUEUE_DEVICE_LOW => lo(&mut m.qaddr[q][2], v),
                QUEUE_DEVICE_HIGH => hi(&mut m.qaddr[q][2], v),
                STATUS => {
                    if v == 0 {
                        *m = Model {
                            sent: std::mem::take(&mut m.sent),
                            ..Model { ..clone_cfg(&m) }
                        };
                    } else if v & S_FEATURES_OK != 0
                        && m.status & S_FEATURES_OK == 0
                        && m.refuse_features
                    {
                        m.status = v & !S_FEATURES_OK;
                    } else {
                        m.status = v;
                    }
                }
                QUEUE_NOTIFY if v == 1 && m.tx_works => {
                    // Consume new tx avail entries.
                    let [d, a, u] = m.qaddr[1];
                    let n = m.qnum[1] as usize;
                    unsafe {
                        let aidx = read_volatile((a + 2) as *const u16);
                        while m.tx_seen != aidx {
                            let slot = usize::from(m.tx_seen) % n;
                            let id = read_volatile((a + 4 + 2 * slot as u64) as *const u16);
                            let desc = read_volatile((d + 16 * u64::from(id)) as *const Desc);
                            let bytes = std::slice::from_raw_parts(
                                desc.addr as *const u8,
                                desc.len as usize,
                            )
                            .to_vec();
                            assert!(bytes[..NET_HDR].iter().all(|&b| b == 0));
                            m.sent.push(bytes[NET_HDR..].to_vec());
                            write_volatile(
                                (u + 4 + 8 * slot as u64) as *mut UsedElem,
                                UsedElem {
                                    id: u32::from(id),
                                    len: 0,
                                },
                            );
                            m.tx_seen = m.tx_seen.wrapping_add(1);
                            write_volatile((u + 2) as *mut u16, m.tx_seen);
                        }
                    }
                }
                _ => {}
            }
        }
        fn read8(&mut self, off: usize) -> u8 {
            self.0.borrow().mac[off - CONFIG]
        }
    }

    fn clone_cfg(m: &Model) -> Model {
        Model {
            version: m.version,
            id: m.id,
            features: m.features,
            refuse_features: m.refuse_features,
            mac: m.mac,
            tx_works: m.tx_works,
            ..Model::default()
        }
    }

    impl Model {
        /// Deliver a frame into the next posted rx buffer with the given used length and
        /// header `num_buffers`, or a forged id.
        fn deliver(
            &mut self,
            frame: &[u8],
            used_len: Option<u32>,
            nbuf: u16,
            id_override: Option<u32>,
        ) {
            let [d, a, u] = self.qaddr[0];
            let n = self.qnum[0] as usize;
            unsafe {
                let slot = usize::from(self.rx_seen) % n;
                let id = read_volatile((a + 4 + 2 * slot as u64) as *const u16);
                self.rx_seen = self.rx_seen.wrapping_add(1);
                let desc = read_volatile((d + 16 * u64::from(id)) as *const Desc);
                assert_eq!(desc.flags, D_WRITE);
                let b = desc.addr as *mut u8;
                for i in 0..NET_HDR {
                    write_volatile(b.add(i), 0);
                }
                let nb = nbuf.to_le_bytes();
                write_volatile(b.add(10), nb[0]);
                write_volatile(b.add(11), nb[1]);
                for (i, &x) in frame.iter().enumerate() {
                    write_volatile(b.add(NET_HDR + i), x);
                }
                let uslot = usize::from(self.rx_used) % n;
                let len = used_len.unwrap_or((NET_HDR + frame.len()) as u32);
                write_volatile(
                    (u + 4 + 8 * uslot as u64) as *mut UsedElem,
                    UsedElem {
                        id: id_override.unwrap_or(u32::from(id)),
                        len,
                    },
                );
                self.rx_used = self.rx_used.wrapping_add(1);
                write_volatile((u + 2) as *mut u16, self.rx_used);
            }
        }
    }

    fn model() -> std::rc::Rc<std::cell::RefCell<Model>> {
        std::rc::Rc::new(std::cell::RefCell::new(Model {
            version: 2,
            id: 1,
            features: F_VERSION_1 | F_MAC | (1 << 0) | (1 << 17),
            mac: [2, 0, 0, 0, 0, 7],
            tx_works: true,
            ..Model::default()
        }))
    }

    fn up(
        m: &std::rc::Rc<std::cell::RefCell<Model>>,
    ) -> (Box<NetDma>, Result<VirtioNet<Fake>, Error>) {
        let mut area = Box::new(NetDma::new());
        let p: *mut NetDma = &mut *area;
        let r = unsafe { VirtioNet::init(Fake(m.clone()), p, p as u64) };
        (area, r)
    }

    fn frame(n: usize) -> Vec<u8> {
        (0..n).map(|i| i as u8).collect()
    }

    #[test]
    fn layout() {
        assert_eq!(core::mem::size_of::<Desc>(), 16);
        assert_eq!(core::mem::offset_of!(Queue<RX_N>, avail), 16 * RX_N);
        assert_eq!(core::mem::offset_of!(Queue<RX_N>, used) % 4, 0);
        assert_eq!(core::mem::offset_of!(Queue<TX_N>, avail), 16 * TX_N);
    }

    #[test]
    fn negotiates_only_version1_and_mac() {
        let m = model();
        let (_a, r) = up(&m);
        let n = r.unwrap();
        assert_eq!(n.mac(), [2, 0, 0, 0, 0, 7]);
        let mm = m.borrow();
        assert_eq!(mm.drv_features, [F_MAC as u32, 1]);
        assert_eq!(mm.status & S_DRIVER_OK, S_DRIVER_OK);
        assert_eq!(mm.qnum, [RX_N as u32, TX_N as u32]);
    }

    #[test]
    fn rejects_bad_devices() {
        type Mutate = fn(&mut Model);
        let cases: [(Mutate, Error); 5] = [
            (|m| m.version = 1, Error::Version(1)),
            (|m| m.id = 2, Error::NotNet(2)),
            (|m| m.features = F_MAC, Error::NoVersion1),
            (|m| m.features = F_VERSION_1, Error::NoMac),
            (|m| m.refuse_features = true, Error::FeaturesRejected),
        ];
        for (f, want) in cases {
            let m = model();
            f(&mut m.borrow_mut());
            assert_eq!(up(&m).1.err(), Some(want));
        }
    }

    #[test]
    fn send_and_receive() {
        let m = model();
        let (_a, r) = up(&m);
        let mut n = r.unwrap();
        for k in 0..5 {
            n.transmit(&frame(60 + k)).unwrap();
        }
        assert_eq!(m.borrow().sent.len(), 5);
        assert_eq!(m.borrow().sent[4], frame(64));
        assert_eq!(n.transmit(&frame(MAX_FRAME + 1)), Err(NetError::MsgSize));
        let mut out = [0u8; MAX_FRAME];
        assert_eq!(n.receive(&mut out), Ok(None));
        // More frames than buffers over time: reposting keeps the ring going.
        for k in 0..3 * RX_N {
            m.borrow_mut().deliver(&frame(42 + k), None, 1, None);
            assert_eq!(n.receive(&mut out), Ok(Some(42 + k)));
            assert_eq!(&out[..42 + k], &frame(42 + k)[..]);
        }
    }

    #[test]
    fn tx_timeout_breaks_until_recover() {
        let m = model();
        m.borrow_mut().tx_works = false;
        let (_a, r) = up(&m);
        let mut n = r.unwrap();
        n.poll_limit = 1000;
        assert_eq!(n.send(&frame(60)), Err(Error::Timeout));
        assert_eq!(n.send(&frame(60)), Err(Error::Broken));
        m.borrow_mut().tx_works = true;
        n.recover().unwrap();
        n.send(&frame(60)).unwrap();
    }

    #[test]
    fn rx_rejects_bad_used_entries() {
        let cases: [(Option<u32>, u16, Option<u32>); 4] = [
            (Some(NET_HDR as u32 + 5), 1, None), // shorter than an Ethernet header
            (Some(BUF as u32 + 1), 1, None),     // longer than the buffer
            (None, 2, None),                     // num_buffers > 1
            (None, 1, Some(RX_N as u32)),        // id out of range
        ];
        for (len, nbuf, id) in cases {
            let m = model();
            let (_a, r) = up(&m);
            let mut n = r.unwrap();
            m.borrow_mut().deliver(&frame(60), len, nbuf, id);
            let mut out = [0u8; MAX_FRAME];
            assert_eq!(
                n.recv(&mut out),
                Err(Error::Protocol),
                "{len:?} {nbuf} {id:?}"
            );
            assert_eq!(n.receive(&mut out), Err(NetError::NicFault));
            n.recover().unwrap();
            assert_eq!(n.recv(&mut out), Ok(None));
        }
    }

    #[test]
    fn oversized_for_caller_is_dropped_and_reposted() {
        let m = model();
        let (_a, r) = up(&m);
        let mut n = r.unwrap();
        m.borrow_mut().deliver(&frame(100), None, 1, None);
        let mut small = [0u8; 50];
        assert_eq!(n.receive(&mut small), Ok(None));
        m.borrow_mut().deliver(&frame(40), None, 1, None);
        assert_eq!(n.receive(&mut small), Ok(Some(40)));
        // QEMU leaves num_buffers 0 without MRG_RXBUF; that is one buffer, not an error.
        m.borrow_mut().deliver(&frame(41), None, 0, None);
        assert_eq!(n.receive(&mut small), Ok(Some(41)));
    }
}
