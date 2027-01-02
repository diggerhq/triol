//! Host-test model of PCIe config space: functions behind bridges, BARs
//! with read-only low bits and size masks, bus routing that follows the
//! bridges' programmed bus numbers (so a wrong secondary bus hides devices,
//! as on hardware). Shaped after what QEMU virt exposes with two root ports,
//! an NVMe controller and a virtio-net-pci device.

use crate::config::{Bdf, Config};

pub struct MFunc {
    pub parent: Option<usize>,
    pub dev: u8,
    pub func: u8,
    pub regs: [u32; 1024],
    /// Writable bits of BAR0..5 and the ROM (index 6).
    pub mask: [u32; 7],
    pub bridge: bool,
}

#[derive(Default)]
pub struct Model {
    pub f: Vec<MFunc>,
    pub writes: usize,
}

pub enum B {
    None,
    Mem32(u32),
    Mem64(u64, bool),
    Io(u32),
}

impl Model {
    pub fn add(
        &mut self,
        parent: Option<usize>,
        dev: u8,
        id: u32,
        class: u32,
        bridge: bool,
    ) -> usize {
        let mut regs = [0u32; 1024];
        regs[0] = id;
        regs[2] = class << 8 | 1;
        regs[3] = if bridge { 1 << 16 } else { 0 };
        regs[0x3c / 4] = 1 << 8; // INTA
        self.f.push(MFunc {
            parent,
            dev,
            func: 0,
            regs,
            mask: [0; 7],
            bridge,
        });
        self.f.len() - 1
    }
    pub fn bars(&mut self, i: usize, bars: &[B]) {
        let mut k = 0;
        for b in bars {
            let f = &mut self.f[i];
            match *b {
                B::None => k += 1,
                B::Mem32(s) => {
                    f.mask[k] = !(s - 1) & !0xf;
                    k += 1;
                }
                B::Io(s) => {
                    f.regs[4 + k] = 1;
                    f.mask[k] = !(s - 1) & 0xffff & !3;
                    k += 1;
                }
                B::Mem64(s, pref) => {
                    f.regs[4 + k] = 4 | if pref { 8 } else { 0 };
                    f.mask[k] = (!(s - 1) as u32) & !0xf;
                    f.mask[k + 1] = (!(s - 1) >> 32) as u32;
                    k += 2;
                }
            }
        }
    }
    pub fn rom(&mut self, i: usize, size: u32) {
        self.f[i].mask[6] = !(size - 1) | 1;
    }
    /// Append a capability list: (id, extra dwords after the header).
    pub fn caps(&mut self, i: usize, caps: &[(u8, &[u32])]) {
        let f = &mut self.f[i];
        f.regs[1] |= 1 << 20;
        let mut at = 0x40u32;
        f.regs[0x34 / 4] = at;
        for (n, (id, body)) in caps.iter().enumerate() {
            let next = if n + 1 == caps.len() {
                0
            } else {
                at + 4 * (body.len() as u32).max(1)
            };
            f.regs[at as usize / 4] = *id as u32 | next << 8;
            for (j, d) in body.iter().enumerate() {
                if j == 0 {
                    // First body dword shares the header dword's upper half.
                    f.regs[at as usize / 4] |= d << 16;
                } else {
                    f.regs[at as usize / 4 + j] = *d;
                }
            }
            at = next.max(at);
        }
    }
    fn reachable_bus(&self, parent: Option<usize>) -> Option<u8> {
        match parent {
            None => Some(0),
            Some(p) => {
                self.reachable_bus(self.f[p].parent)?;
                let sec = (self.f[p].regs[6] >> 8) as u8;
                (sec != 0).then_some(sec)
            }
        }
    }
    fn find(&self, a: Bdf) -> Option<usize> {
        self.f.iter().position(|m| {
            m.dev == a.dev && m.func == a.func && self.reachable_bus(m.parent) == Some(a.bus)
        })
    }
    pub fn at(&self, a: Bdf) -> &MFunc {
        &self.f[self.find(a).expect("function")]
    }
}

impl Config for Model {
    fn read32(&mut self, a: Bdf, off: u16) -> u32 {
        match self.find(a) {
            Some(i) => self.f[i].regs[off as usize / 4],
            None => 0xffff_ffff,
        }
    }
    fn write32(&mut self, a: Bdf, off: u16, v: u32) {
        let Some(i) = self.find(a) else { return };
        self.writes += 1;
        let f = &mut self.f[i];
        let r = off as usize / 4;
        let bar_slots = if f.bridge { 2 } else { 6 };
        let rom = if f.bridge { 0x38 / 4 } else { 0x30 / 4 };
        match r {
            0 | 2 => {}
            3 => {}
            _ if (4..4 + bar_slots).contains(&r) => {
                let m = f.mask[r - 4];
                let ro = f.regs[r] & !m & 0xf;
                f.regs[r] = (v & m) | ro;
            }
            _ if r == rom => f.regs[r] = v & f.mask[6],
            // Bridge: I/O base/limit low nibbles read 0 (16-bit decode);
            // prefetchable base/limit low nibbles read 1 (64-bit).
            7 if f.bridge => f.regs[r] = v & 0xf0f0,
            9 if f.bridge => f.regs[r] = (v & 0xfff0_fff0) | 0x0001_0001,
            1 => f.regs[r] = (f.regs[r] & 0xffff_0000) | (v & 0xffff),
            _ => f.regs[r] = v,
        }
    }
}

/// The QEMU-like topology: host bridge, two root ports, NVMe behind the
/// first, virtio-net behind the second. Returns the model and the indices.
pub fn qemu_like() -> Model {
    let mut m = Model::default();
    m.add(None, 0, 0x0008_1b36, 0x060000, false);
    let rp = |m: &mut Model, dev| {
        let i = m.add(None, dev, 0x000c_1b36, 0x060400, true);
        m.bars(i, &[B::Mem32(0x1000)]);
        // PCIe root port (type 4), MSI-X 1 vector in BAR0.
        m.caps(
            i,
            &[
                (0x10, &[0x0042]),
                (0x11, &[0x0000, 0x0000_0000, 0x0000_0800]),
            ],
        );
        i
    };
    let rp0 = rp(&mut m, 1);
    let rp1 = rp(&mut m, 2);
    let nvme = m.add(Some(rp0), 0, 0x0010_1b36, 0x010802, false);
    m.bars(nvme, &[B::Mem64(0x4000, false)]);
    m.caps(
        nvme,
        &[(0x11, &[0x0040, 0x2000, 0x3000]), (0x10, &[0x0002])],
    );
    let net = m.add(Some(rp1), 0, 0x1041_1af4, 0x020000, false);
    m.bars(
        net,
        &[
            B::None,
            B::Mem32(0x1000),
            B::None,
            B::None,
            B::Mem64(0x4000, true),
        ],
    );
    m.rom(net, 0x40000);
    m.caps(
        net,
        &[
            (0x11, &[0x0002, 0x0000_0001, 0x0000_0801]),
            (0x10, &[0x0002]),
        ],
    );
    m
}
