//! Walk ECAM from the host bridge's first bus, number the buses behind
//! bridges depth first, size every BAR and expansion ROM, read the MSI-X
//! capability, then place BARs and bridge windows inside the host windows
//! and program them. Placement is computed completely before the first BAR
//! or window is written, so a refusal leaves the hardware as it was scanned.
//!
//! Policy (the one firmware commonly uses, restated from the PCI-to-PCI
//! Bridge Architecture 1.2 and PCIe Base 6.0 register definitions):
//! - I/O BARs go in the I/O window; bridge I/O windows are 4 KiB granular.
//! - Non-prefetchable memory BARs (32- or 64-bit) and ROMs go below 4 GiB;
//!   bridge memory windows are 1 MiB granular.
//! - 64-bit prefetchable BARs go in the host's 64-bit window through bridges'
//!   64-bit prefetchable windows, when every bridge above them has one;
//!   otherwise below 4 GiB with the rest.
//! - Within a window, items are placed largest alignment first, so each is
//!   naturally aligned without holes between equal sizes.

use crate::config::*;
use crate::crs::Range;
use crate::host::HostBridge;
use crate::{Error, Kind};

pub const MAX_FUNCTIONS: usize = 64;
const MAX_ITEMS: usize = 64;
const CAP_LIMIT: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BarKind {
    #[default]
    Io,
    Mem32,
    Mem64,
    Rom,
}

impl BarKind {
    pub fn name(self) -> &'static str {
        match self {
            BarKind::Io => "io",
            BarKind::Mem32 => "mem32",
            BarKind::Mem64 => "mem64",
            BarKind::Rom => "rom",
        }
    }
}

/// Which window a BAR or bridge window is placed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    Io,
    Mem,
    Pref,
}

impl Window {
    pub fn name(self) -> &'static str {
        match self {
            Window::Io => "io",
            Window::Mem => "mem",
            Window::Pref => "pref",
        }
    }
    fn granule(self) -> u64 {
        match self {
            Window::Io => 0x1000,
            _ => 0x10_0000,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Bar {
    /// 0..=5, or 6 for the expansion ROM.
    pub index: u8,
    pub kind: BarKind,
    pub prefetch: bool,
    pub size: u64,
    /// Bus address once placed (CPU address = `Topology::cpu`).
    pub addr: u64,
}

impl Bar {
    fn window(&self, pref_ok: bool) -> Window {
        match self.kind {
            BarKind::Io => Window::Io,
            BarKind::Mem64 if self.prefetch && pref_ok => Window::Pref,
            _ => Window::Mem,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Bridge {
    pub secondary: u8,
    pub subordinate: u8,
    pub pref64: bool,
    /// Programmed windows (bus addresses, inclusive), None when closed.
    pub io: Option<(u64, u64)>,
    pub mem: Option<(u64, u64)>,
    pub pref: Option<(u64, u64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Msix {
    /// Config offset of the capability.
    pub cap: u8,
    pub vectors: u16,
    pub table_bar: u8,
    pub table_off: u32,
    pub pba_bar: u8,
    pub pba_off: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Function {
    pub bdf: Bdf,
    pub vendor: u16,
    pub device: u16,
    /// Base class, subclass, programming interface.
    pub class: u32,
    pub revision: u8,
    pub header: u8,
    /// PCIe device/port type (capability 0x10, bits 7:4), if PCIe.
    pub pcie_type: Option<u8>,
    pub bars: [Bar; 7],
    pub nbars: usize,
    pub bridge: Option<Bridge>,
    pub msix: Option<Msix>,
    pub msi: Option<u8>,
    /// Legacy interrupt pin, 1..=4 for INTA..INTD, 0 for none.
    pub pin: u8,
    /// Whether every bridge above this function has a 64-bit prefetchable window.
    pub(crate) pref_ok: bool,
}

impl Function {
    pub fn bars(&self) -> &[Bar] {
        &self.bars[..self.nbars]
    }
    pub fn bar(&self, index: u8) -> Option<&Bar> {
        self.bars().iter().find(|b| b.index == index)
    }
}

pub struct Topology {
    pub host: HostBridge,
    pub funcs: [Function; MAX_FUNCTIONS],
    pub count: usize,
    /// Highest bus number assigned.
    pub last_bus: u8,
}

impl Topology {
    pub fn new(host: HostBridge) -> Self {
        Topology {
            host,
            funcs: [Function::default(); MAX_FUNCTIONS],
            count: 0,
            last_bus: host.bus.0,
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = &Function> {
        self.funcs[..self.count].iter()
    }
    pub fn find(&self, vendor: u16, device: u16) -> Option<&Function> {
        self.iter()
            .find(|f| f.vendor == vendor && f.device == device)
    }
    fn host_range(&self, w: Window) -> Option<Range> {
        let r = &self.host.res;
        match w {
            Window::Io => r.io,
            Window::Mem => r.mem32.or(r.mem64),
            Window::Pref => r.mem64,
        }
    }
    /// CPU physical address of a placed BAR.
    pub fn cpu(&self, bar: &Bar) -> u64 {
        let w = match bar.kind {
            BarKind::Io => Window::Io,
            _ if self
                .host
                .res
                .mem32
                .is_some_and(|r| bar.addr >= r.base && bar.addr <= r.end()) =>
            {
                Window::Mem
            }
            _ => Window::Pref,
        };
        self.host_range(w).map_or(bar.addr, |r| r.cpu(bar.addr))
    }
}

/// Scan, place and program everything under `host`. On success every BAR
/// has an address, every bridge its bus numbers and windows, and decoding
/// is enabled; bus mastering is left to drivers.
pub fn enumerate<C: Config>(cfg: &mut C, topo: &mut Topology) -> Result<(), Error> {
    let host = topo.host;
    topo.count = 0;
    topo.last_bus = host.bus.0;
    let pref_ok = host.res.mem64.is_some();
    scan_bus(cfg, topo, host.bus.0, pref_ok, 0)?;
    for w in [Window::Io, Window::Mem, Window::Pref] {
        let (size, _) = need(topo, host.bus.0, w)?;
        if size == 0 {
            continue;
        }
        let r = topo.host_range(w).ok_or(Error {
            window: None,
            ..first_item_error(topo, host.bus.0, w)
        })?;
        // I/O port 0 is never handed out (it reads as "unassigned").
        let base = if w == Window::Io {
            r.base.max(0x1000)
        } else {
            r.base
        };
        place(topo, host.bus.0, w, base, r.end(), None)?;
    }
    commit(cfg, topo);
    Ok(())
}

fn first_item_error(topo: &Topology, bus: u8, w: Window) -> Error {
    let mut it = [Item::default(); MAX_ITEMS];
    let n = items(topo, bus, w, &mut it).unwrap_or(0);
    let mut e = Error::table(Kind::BarNoFit, *b"----", 0);
    if n > 0 {
        let f = &topo.funcs[it[0].func];
        e.bdf = Some(f.bdf);
        e.bar = it[0].bar;
        e.size = it[0].size;
    }
    e
}

fn scan_bus<C: Config>(
    cfg: &mut C,
    topo: &mut Topology,
    bus: u8,
    pref_ok: bool,
    depth: usize,
) -> Result<(), Error> {
    for dev in 0..32u8 {
        let f0 = Bdf::new(bus, dev, 0);
        if cfg.read16(f0, VENDOR) == 0xffff {
            continue;
        }
        let multi = cfg.read8(f0, HEADER + 2) & 0x80 != 0;
        for func in 0..if multi { 8 } else { 1 } {
            let bdf = Bdf::new(bus, dev, func);
            if cfg.read16(bdf, VENDOR) == 0xffff {
                continue;
            }
            scan_function(cfg, topo, bdf, pref_ok, depth)?;
        }
    }
    Ok(())
}

fn scan_function<C: Config>(
    cfg: &mut C,
    topo: &mut Topology,
    bdf: Bdf,
    pref_ok: bool,
    depth: usize,
) -> Result<(), Error> {
    if topo.count == MAX_FUNCTIONS {
        return Err(Error::at(Kind::TooManyFunctions, bdf));
    }
    let id = cfg.read32(bdf, VENDOR);
    let cr = cfg.read32(bdf, CLASS_REV);
    let header = cfg.read8(bdf, HEADER + 2) & 0x7f;
    if header > 1 {
        return Err(Error::at(Kind::HeaderType, bdf));
    }
    // No decoding while BARs are sized.
    let cmd = cfg.read16(bdf, COMMAND);
    cfg.write16(bdf, COMMAND, cmd & !(CMD_IO | CMD_MEM));
    let mut f = Function {
        bdf,
        vendor: id as u16,
        device: (id >> 16) as u16,
        class: cr >> 8,
        revision: cr as u8,
        header,
        pin: cfg.read8(bdf, INTERRUPT + 1),
        pref_ok,
        ..Function::default()
    };
    let nbar = if header == 0 { 6 } else { 2 };
    let mut i = 0;
    while i < nbar {
        let off = BAR0 + 4 * i as u16;
        let (bar, used) = size_bar(cfg, bdf, off, i as u8)?;
        if let Some(b) = bar {
            f.bars[f.nbars] = b;
            f.nbars += 1;
        }
        i += used;
    }
    let rom = if header == 0 { ROM0 } else { ROM1 };
    let orig = cfg.read32(bdf, rom);
    cfg.write32(bdf, rom, 0xffff_f800);
    let v = cfg.read32(bdf, rom) & 0xffff_f800;
    cfg.write32(bdf, rom, orig & !1);
    if v != 0 {
        f.bars[f.nbars] = Bar {
            index: 6,
            kind: BarKind::Rom,
            prefetch: false,
            size: (!v).wrapping_add(1) as u64,
            addr: 0,
        };
        f.nbars += 1;
    }
    caps(cfg, &mut f)?;
    let me = topo.count;
    topo.funcs[me] = f;
    topo.count += 1;

    if header == 1 {
        let next = topo.last_bus.checked_add(1);
        let secondary = match next {
            Some(n) if n <= topo.host.bus.1 && depth < 32 => n,
            _ => return Err(Error::at(Kind::TooManyBuses, bdf)),
        };
        topo.last_bus = secondary;
        let lat = cfg.read32(bdf, BUS_NUMBERS) & 0xff00_0000;
        let bus_reg = |sub: u8| lat | (sub as u32) << 16 | (secondary as u32) << 8 | bdf.bus as u32;
        cfg.write32(bdf, BUS_NUMBERS, bus_reg(topo.host.bus.1));
        // A prefetchable window whose type field reads 1 decodes 64 bits.
        cfg.write32(bdf, PREF_BASE, 0xfff0_fff0);
        let p = cfg.read32(bdf, PREF_BASE);
        let pref64 = p != 0 && p & 0xf == 1;
        scan_bus(cfg, topo, secondary, pref_ok && pref64, depth + 1)?;
        let sub = topo.last_bus;
        cfg.write32(bdf, BUS_NUMBERS, bus_reg(sub));
        topo.funcs[me].bridge = Some(Bridge {
            secondary,
            subordinate: sub,
            pref64,
            ..Bridge::default()
        });
    }
    Ok(())
}

/// Size the BAR at `off`. Returns the BAR (None when unimplemented) and how
/// many BAR slots it used (2 for a 64-bit BAR).
fn size_bar<C: Config>(
    cfg: &mut C,
    bdf: Bdf,
    off: u16,
    index: u8,
) -> Result<(Option<Bar>, usize), Error> {
    let bad = || Error {
        bar: index,
        ..Error::at(Kind::BarSize, bdf)
    };
    let orig = cfg.read32(bdf, off);
    cfg.write32(bdf, off, 0xffff_ffff);
    let v = cfg.read32(bdf, off);
    cfg.write32(bdf, off, orig);
    if v == 0 || v == 0xffff_ffff && orig == 0xffff_ffff {
        return Ok((None, 1));
    }
    if v & 1 == 1 {
        let mut mask = v & !3;
        if mask & 0xffff_0000 == 0 {
            mask |= 0xffff_0000;
        }
        let size = (!mask).wrapping_add(1) as u64;
        if size == 0 || !size.is_power_of_two() {
            return Err(bad());
        }
        let b = Bar {
            index,
            kind: BarKind::Io,
            prefetch: false,
            size,
            addr: 0,
        };
        return Ok((Some(b), 1));
    }
    let prefetch = v & 8 != 0;
    let (kind, mask, used) = match (v >> 1) & 3 {
        0 => (BarKind::Mem32, 0xffff_ffff_0000_0000 | (v & !0xf) as u64, 1),
        2 if index < 5 => {
            let hi_orig = cfg.read32(bdf, off + 4);
            cfg.write32(bdf, off + 4, 0xffff_ffff);
            let hi = cfg.read32(bdf, off + 4);
            cfg.write32(bdf, off + 4, hi_orig);
            (BarKind::Mem64, (hi as u64) << 32 | (v & !0xf) as u64, 2)
        }
        _ => return Err(bad()),
    };
    let size = (!mask).wrapping_add(1);
    if mask == 0 || size == 0 || !size.is_power_of_two() {
        return Err(bad());
    }
    let b = Bar {
        index,
        kind,
        prefetch,
        size,
        addr: 0,
    };
    Ok((Some(b), used))
}

fn caps<C: Config>(cfg: &mut C, f: &mut Function) -> Result<(), Error> {
    let bdf = f.bdf;
    if cfg.read16(bdf, COMMAND + 2) & (1 << 4) == 0 {
        return Ok(());
    }
    let mut p = cfg.read8(bdf, CAP_PTR) & 0xfc;
    let mut n = 0;
    while p != 0 {
        if p < 0x40 || n == CAP_LIMIT {
            return Err(Error::at(Kind::CapLoop, bdf));
        }
        n += 1;
        let id = cfg.read8(bdf, p as u16);
        match id {
            CAP_PCIE => f.pcie_type = Some(cfg.read8(bdf, p as u16 + 2) >> 4),
            CAP_MSI => f.msi = Some(p),
            CAP_MSIX => {
                let ctl = cfg.read16(bdf, p as u16 + 2);
                let t = cfg.read32(bdf, p as u16 + 4);
                let b = cfg.read32(bdf, p as u16 + 8);
                let m = Msix {
                    cap: p,
                    vectors: (ctl & 0x7ff) + 1,
                    table_bar: (t & 7) as u8,
                    table_off: t & !7,
                    pba_bar: (b & 7) as u8,
                    pba_off: b & !7,
                };
                let fits = |bar: u8, off: u32, len: u64| {
                    f.bar(bar).is_some_and(|x| {
                        x.kind != BarKind::Io
                            && x.kind != BarKind::Rom
                            && off as u64 + len <= x.size
                    })
                };
                let v = m.vectors as u64;
                if !fits(m.table_bar, m.table_off, 16 * v)
                    || !fits(m.pba_bar, m.pba_off, v.div_ceil(64) * 8)
                {
                    return Err(Error::at(Kind::MsixTable, bdf));
                }
                f.msix = Some(m);
            }
            _ => {}
        }
        p = cfg.read8(bdf, p as u16 + 1) & 0xfc;
    }
    Ok(())
}

#[derive(Clone, Copy, Default)]
struct Item {
    func: usize,
    /// BAR index, or 0xff for the function's bridge window.
    bar: u8,
    size: u64,
    align: u64,
}

/// The BARs and bridge windows on `bus` that go in window `w`, in placement
/// order (largest alignment first, then config order).
fn items(topo: &Topology, bus: u8, w: Window, out: &mut [Item; MAX_ITEMS]) -> Result<usize, Error> {
    let mut n = 0;
    for (i, f) in topo.iter().enumerate().filter(|(_, f)| f.bdf.bus == bus) {
        let mut push = |it: Item| {
            if n == MAX_ITEMS {
                return Err(Error::at(Kind::TooManyFunctions, f.bdf));
            }
            out[n] = it;
            n += 1;
            Ok(())
        };
        for b in f.bars().iter().filter(|b| b.window(f.pref_ok) == w) {
            push(Item {
                func: i,
                bar: b.index,
                size: b.size,
                align: b.size,
            })?;
        }
        if let Some(br) = f.bridge {
            let (size, align) = need(topo, br.secondary, w)?;
            if size != 0 {
                let g = w.granule();
                push(Item {
                    func: i,
                    bar: 0xff,
                    size: size.div_ceil(g) * g,
                    align: align.max(g),
                })?;
            }
        }
    }
    // Stable insertion sort by alignment, descending.
    for i in 1..n {
        let mut j = i;
        while j > 0 && out[j - 1].align < out[j].align {
            out.swap(j - 1, j);
            j -= 1;
        }
    }
    Ok(n)
}

/// Size and alignment a window for `bus` needs to hold everything under it.
fn need(topo: &Topology, bus: u8, w: Window) -> Result<(u64, u64), Error> {
    let mut it = [Item::default(); MAX_ITEMS];
    let n = items(topo, bus, w, &mut it)?;
    let (mut end, mut align) = (0u64, 1u64);
    for x in &it[..n] {
        end = end.next_multiple_of(x.align) + x.size;
        align = align.max(x.align);
    }
    Ok((end, align))
}

fn place(
    topo: &mut Topology,
    bus: u8,
    w: Window,
    base: u64,
    limit: u64,
    owner: Option<Bdf>,
) -> Result<(), Error> {
    let mut it = [Item::default(); MAX_ITEMS];
    let n = items(topo, bus, w, &mut it)?;
    let mut cur = base;
    for x in &it[..n] {
        let a = cur.next_multiple_of(x.align);
        let end = a + x.size - 1;
        let f = topo.funcs[x.func];
        let err = |kind| Error {
            kind,
            bar: x.bar,
            size: x.size,
            addr: a,
            window: Some((base, limit, owner)),
            ..Error::at(kind, f.bdf)
        };
        if x.bar == 0xff {
            let br = f.bridge.unwrap_or_default();
            // Children first, inside what is actually left, so a BAR that
            // cannot fit is named rather than only its bridge.
            if a > limit {
                return Err(err(Kind::BridgeWindowNoFit));
            }
            place(topo, br.secondary, w, a, end.min(limit), Some(f.bdf))?;
            if end > limit {
                return Err(err(Kind::BridgeWindowNoFit));
            }
            let b = topo.funcs[x.func].bridge.as_mut().unwrap();
            match w {
                Window::Io => b.io = Some((a, end)),
                Window::Mem => b.mem = Some((a, end)),
                Window::Pref => b.pref = Some((a, end)),
            }
        } else {
            if end > limit || a < base {
                return Err(err(Kind::BarNoFit));
            }
            let fm = &mut topo.funcs[x.func];
            if let Some(b) = fm.bars[..fm.nbars].iter_mut().find(|b| b.index == x.bar) {
                b.addr = a;
            }
        }
        cur = end + 1;
    }
    Ok(())
}

/// Write every placed BAR and window, then enable decoding.
fn commit<C: Config>(cfg: &mut C, topo: &Topology) {
    for f in topo.iter() {
        let bdf = f.bdf;
        let (mut io, mut mem) = (false, false);
        for b in f.bars() {
            let off = match b.kind {
                BarKind::Rom if f.header == 0 => ROM0,
                BarKind::Rom => ROM1,
                _ => BAR0 + 4 * b.index as u16,
            };
            match b.kind {
                BarKind::Io => io = true,
                BarKind::Rom => {}
                _ => mem = true,
            }
            // ROM decode stays off (enable bit 0 clear) until a driver wants it.
            cfg.write32(bdf, off, b.addr as u32);
            if b.kind == BarKind::Mem64 {
                cfg.write32(bdf, off + 4, (b.addr >> 32) as u32);
            }
        }
        let mut cmd = cfg.read16(bdf, COMMAND) & !(CMD_IO | CMD_MEM);
        if let Some(br) = f.bridge {
            let (ib, il) = br.io.unwrap_or((0xf000, 0x0fff));
            cfg.write32(
                bdf,
                IO_BASE,
                ((il >> 8) as u32 & 0xf0) << 8 | ((ib >> 8) as u32 & 0xf0),
            );
            cfg.write32(
                bdf,
                IO_UPPER,
                ((il >> 16) as u32 & 0xffff) << 16 | ((ib >> 16) as u32 & 0xffff),
            );
            let (mb, ml) = br.mem.unwrap_or((0xfff0_0000, 0x000f_ffff));
            cfg.write32(
                bdf,
                MEM_BASE,
                ((ml >> 16) as u32 & 0xfff0) << 16 | ((mb >> 16) as u32 & 0xfff0),
            );
            let (pb, pl) = br.pref.unwrap_or((0xfff0_0000, 0x000f_ffff));
            cfg.write32(
                bdf,
                PREF_BASE,
                ((pl >> 16) as u32 & 0xfff0) << 16 | ((pb >> 16) as u32 & 0xfff0),
            );
            if br.pref64 {
                cfg.write32(bdf, PREF_BASE_UPPER, (pb >> 32) as u32);
                cfg.write32(bdf, PREF_LIMIT_UPPER, (pl >> 32) as u32);
            }
            // A bridge forwards its children's MSI writes and DMA upstream
            // only with bus mastering on.
            cmd |= CMD_IO | CMD_MEM | CMD_MASTER;
        } else {
            if io {
                cmd |= CMD_IO;
            }
            if mem {
                cmd |= CMD_MEM;
            }
        }
        cfg.write16(bdf, COMMAND, cmd);
    }
}
