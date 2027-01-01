use crate::aml::{self, Crs};
use crate::config::*;
use crate::crs::{self, Range, Resources};
use crate::enumerate::{enumerate, BarKind, Topology};
use crate::host::{host_bridge, HostBridge, Mcfg, McfgEntry};
use crate::model::{qemu_like, B};
use crate::tables::sum8;
use crate::{report, Kind};

const DSDT: &[u8] = include_bytes!("../vectors/qemu-virt-8.2-dsdt.aml");
const RAM: [(u64, u64); 1] = [(0x4000_0000, 0x6000_0000)];

fn qemu_host() -> HostBridge {
    HostBridge {
        name: [*b"_SB_", *b"PCI0"],
        pcie: true,
        ecam: McfgEntry {
            base: 0x40_1000_0000,
            seg: 0,
            start: 0,
            end: 255,
        },
        bus: (0, 255),
        res: Resources {
            bus: Some((0, 255)),
            mem32: Some(Range {
                base: 0x1000_0000,
                len: 0x2eff_0000,
                offset: 0,
            }),
            mem64: Some(Range {
                base: 0x80_0000_0000,
                len: 0x80_0000_0000,
                offset: 0,
            }),
            io: Some(Range {
                base: 0,
                len: 0x1_0000,
                offset: 0x3eff_0000,
            }),
            extra: 0,
        },
        uid: 0,
        prt: Some((0, 2733, 4586)),
    }
}

fn mcfg(entries: &[(u64, u16, u8, u8)]) -> Vec<u8> {
    let mut t = vec![0u8; 44];
    t[..4].copy_from_slice(b"MCFG");
    for &(base, seg, s, e) in entries {
        t.extend_from_slice(&base.to_le_bytes());
        t.extend_from_slice(&seg.to_le_bytes());
        t.extend_from_slice(&[s, e, 0, 0, 0, 0]);
    }
    let n = t.len() as u32;
    t[4..8].copy_from_slice(&n.to_le_bytes());
    t[9] = 0u8.wrapping_sub(sum8(&t));
    t
}

fn text(t: &Topology) -> String {
    let mut s = String::new();
    report::topology(&mut s, t).unwrap();
    s
}

#[test]
fn qemu_dsdt_host_bridge_and_crs() {
    let mut f = aml::Found::new();
    aml::walk(&DSDT[36..], 0, &mut f);
    assert_eq!(f.count, 1, "one host bridge");
    let d = f.dev[0];
    assert_eq!(d.name, [*b"_SB_", *b"PCI0"]);
    assert!(d.pcie);
    let Crs::Buffer(s, l) = d.crs else {
        panic!("_CRS {:?}", d.crs)
    };
    let r = crs::decode(&DSDT[36..][s..s + l]).unwrap();
    assert_eq!(r.bus, Some((0, 255)));
    assert_eq!(r.mem32, qemu_host().res.mem32);
    assert_eq!(r.mem64, qemu_host().res.mem64);
    assert_eq!(r.io, qemu_host().res.io);
    let m = mcfg(&[(0x40_1000_0000, 0, 0, 255)]);
    let mc = Mcfg::parse(&m, 0x1000, &RAM).unwrap();
    let h = host_bridge(&mc.entries[0], &f, &[&DSDT[36..]], &RAM).unwrap();
    assert_eq!(h, qemu_host());
}

#[test]
fn mcfg_refusals() {
    let ok = mcfg(&[(0x40_1000_0000, 0, 0, 255)]);
    assert!(Mcfg::parse(&ok, 0, &RAM).is_ok());
    // ECAM over RAM: 256 buses from 0x3800_0000 reach into 0x4000_0000.
    let e = Mcfg::parse(&mcfg(&[(0x3800_0000, 0, 0, 255)]), 0, &RAM).unwrap_err();
    assert_eq!(e.kind, Kind::McfgOverlapsRam);
    let e = Mcfg::parse(&mcfg(&[(0x4000_0000, 0, 0, 0)]), 0, &RAM).unwrap_err();
    assert_eq!(e.kind, Kind::McfgOverlapsRam);
    // Just below RAM is fine.
    assert!(Mcfg::parse(&mcfg(&[(0x3ff0_0000, 0, 0, 0)]), 0, &RAM).is_ok());
    let e = Mcfg::parse(&mcfg(&[(0x40_1000_8000, 0, 0, 255)]), 0, &RAM).unwrap_err();
    assert_eq!(e.kind, Kind::McfgAlign);
    let e = Mcfg::parse(&mcfg(&[(0x40_1000_0000, 0, 9, 3)]), 0, &RAM).unwrap_err();
    assert_eq!(e.kind, Kind::McfgBusRange);
    let e = Mcfg::parse(&mcfg(&[]), 0, &RAM).unwrap_err();
    assert_eq!(e.kind, Kind::McfgEmpty);
    let mut short = ok.clone();
    short.truncate(50);
    assert_eq!(
        Mcfg::parse(&short, 0, &RAM).unwrap_err().kind,
        Kind::McfgLength
    );
}

#[test]
fn crs_refusals() {
    let mut f = aml::Found::new();
    aml::walk(&DSDT[36..], 0, &mut f);
    let Crs::Buffer(s, l) = f.dev[0].crs else {
        panic!()
    };
    let body = &DSDT[36..];
    // Every truncation of the template is refused or decodes a prefix,
    // never panics or reads past the end.
    for n in 0..l {
        let _ = crs::decode(&body[s..s + n]);
    }
    assert!(crs::decode(&body[s..s + l - 2]).is_none(), "no End Tag");
    // _CRS window over RAM.
    let mut b = body.to_vec();
    let mem = b[s..s + l]
        .windows(4)
        .position(|w| w == [0, 0, 0, 0x10])
        .unwrap()
        + s;
    b[mem..mem + 4].copy_from_slice(&0x4000_0000u32.to_le_bytes());
    let mut f2 = aml::Found::new();
    aml::walk(&b, 0, &mut f2);
    let mc = Mcfg::parse(&mcfg(&[(0x40_1000_0000, 0, 0, 255)]), 0, &RAM).unwrap();
    let e = host_bridge(&mc.entries[0], &f2, &[&b], &RAM).unwrap_err();
    // min moved without length: the descriptor is inconsistent first.
    assert_eq!(e.kind, Kind::CrsMalformed);
    // No host bridge in segment 1.
    let mc1 = Mcfg::parse(&mcfg(&[(0x40_1000_0000, 1, 0, 255)]), 0, &RAM).unwrap();
    let e = host_bridge(&mc1.entries[0], &f, &[body], &RAM).unwrap_err();
    assert_eq!(e.kind, Kind::NoHostBridge);
    // _CRS bus range beyond the MCFG's.
    let mc2 = Mcfg::parse(&mcfg(&[(0x40_1000_0000, 0, 0, 15)]), 0, &RAM).unwrap();
    let e = host_bridge(&mc2.entries[0], &f, &[body], &RAM).unwrap_err();
    assert_eq!(e.kind, Kind::CrsBusRange);
}

#[test]
fn crs_method_is_named() {
    // Device (PCI0) { Name (_HID, EisaId ("PNP0A08")) Method (_CRS, 0) { Return (0) } }
    let aml = [
        0x5b, 0x82, 0x17, b'P', b'C', b'I', b'0', 0x08, b'_', b'H', b'I', b'D', 0x0c, 0x41, 0xd0,
        0x0a, 0x08, 0x14, 0x08, b'_', b'C', b'R', b'S', 0x00, 0xa4, 0x00,
    ];
    let mut f = aml::Found::new();
    aml::walk(&aml, 0, &mut f);
    assert_eq!(f.count, 1);
    assert_eq!(f.dev[0].crs, Crs::Method);
    let mc = Mcfg::parse(&mcfg(&[(0x40_1000_0000, 0, 0, 255)]), 0, &RAM).unwrap();
    let e = host_bridge(&mc.entries[0], &f, &[&aml], &RAM).unwrap_err();
    assert_eq!(e.kind, Kind::CrsMethod);
}

#[test]
fn aml_damage_never_panics() {
    let body = &DSDT[36..];
    for cut in (0..body.len()).step_by(7) {
        let mut f = aml::Found::new();
        aml::walk(&body[..cut], 0, &mut f);
    }
    let mut b = body.to_vec();
    for i in (0..b.len()).step_by(13) {
        b[i] ^= 0xff;
        let mut f = aml::Found::new();
        aml::walk(&b, 0, &mut f);
        b[i] ^= 0xff;
    }
}

#[test]
fn enumerates_qemu_like_topology() {
    let mut m = qemu_like();
    let mut t = Topology::new(qemu_host());
    enumerate(&mut m, &mut t).unwrap();
    let s = text(&t);
    println!("{s}");
    assert_eq!(t.count, 5);
    assert_eq!(t.last_bus, 2);
    let rp0 = t.find(0x1b36, 0x000c).unwrap();
    let br = rp0.bridge.unwrap();
    assert_eq!((br.secondary, br.subordinate), (1, 1));
    let nvme = t.find(0x1b36, 0x0010).unwrap();
    assert_eq!(nvme.bdf, Bdf::new(1, 0, 0));
    assert_eq!(nvme.msix.unwrap().vectors, 65);
    let b0 = nvme.bar(0).unwrap();
    assert_eq!((b0.kind, b0.size), (BarKind::Mem64, 0x4000));
    let (lo, hi) = br.mem.unwrap();
    assert!(b0.addr >= lo && b0.addr + b0.size - 1 <= hi, "{s}");
    let net = t.find(0x1af4, 0x1041).unwrap();
    assert_eq!(net.bdf, Bdf::new(2, 0, 0));
    assert_eq!(net.msix.unwrap().vectors, 3);
    let p = net.bar(4).unwrap();
    assert!(
        p.addr >= 0x80_0000_0000,
        "prefetchable 64-bit BAR above 4G: {s}"
    );
    assert_eq!(net.bar(6).unwrap().kind, BarKind::Rom);
    // Hardware holds what the topology says.
    let hw = m.at(Bdf::new(1, 0, 0));
    assert_eq!(hw.regs[4] & !0xf, b0.addr as u32);
    assert_eq!(hw.regs[5], (b0.addr >> 32) as u32);
    assert_eq!(hw.regs[1] & 7, CMD_MEM as u32);
    let hw = m.at(Bdf::new(0, 2, 0));
    assert_eq!(hw.regs[1] & 7, 7);
    let (pl, ph) = net_bridge_pref(&t);
    assert_eq!(hw.regs[9] & 0xfff0, ((pl >> 16) as u32) & 0xfff0);
    assert_eq!(hw.regs[10], (pl >> 32) as u32);
    assert_eq!(hw.regs[11], (ph >> 32) as u32);
    assert_no_overlap(&t);
}

fn net_bridge_pref(t: &Topology) -> (u64, u64) {
    t.iter()
        .find(|f| f.bdf == Bdf::new(0, 2, 0))
        .unwrap()
        .bridge
        .unwrap()
        .pref
        .unwrap()
}

fn assert_no_overlap(t: &Topology) {
    let mut v = vec![];
    for f in t.iter() {
        for b in f.bars() {
            assert_eq!(b.addr % b.size, 0, "{} bar {} aligned", f.bdf, b.index);
            v.push((b.kind == BarKind::Io, b.addr, b.addr + b.size - 1, f.bdf));
        }
    }
    for (i, a) in v.iter().enumerate() {
        for b in &v[i + 1..] {
            assert!(a.0 != b.0 || a.2 < b.1 || b.2 < a.1, "{a:?} overlaps {b:?}");
        }
    }
}

#[test]
fn small_window_names_the_bar() {
    // Negative control: a host window too small for the NVMe BAR.
    let mut h = qemu_host();
    h.res.mem32 = Some(Range {
        base: 0x1000_0000,
        len: 0x1000,
        offset: 0,
    });
    let mut m = qemu_like();
    let mut t = Topology::new(h);
    let e = enumerate(&mut m, &mut t).unwrap_err();
    assert_eq!(e.kind, Kind::BarNoFit);
    assert_eq!(e.bdf, Some(Bdf::new(1, 0, 0)));
    assert_eq!((e.bar, e.size), (0, 0x4000));
    assert_eq!(
        e.window,
        Some((0x1000_0000, 0x1000_0fff, Some(Bdf::new(0, 1, 0))))
    );
    let mut s = String::new();
    report::fail(&mut s, &e).unwrap();
    assert_eq!(
        s,
        "TIROL PCI FAIL BAR_NO_FIT 01:00.0 bar=0 size=0x4000 window=0x10000000-0x10000fff of=00:01.0\n"
    );
    // Nothing was programmed: BAR0 still reads 0 and decoding is off.
    assert_eq!(m.at(Bdf::new(1, 0, 0)).regs[4] & !0xf, 0);
    assert_eq!(m.at(Bdf::new(1, 0, 0)).regs[1] & 3, 0);
}

#[test]
fn bar_on_root_bus_too_big() {
    let mut h = qemu_host();
    h.res.mem32 = Some(Range {
        base: 0x1000_0000,
        len: 0x20_0000,
        offset: 0,
    });
    let mut m = qemu_like();
    let big = m.add(None, 3, 0x1234_5678, 0x0b4000, false);
    m.bars(big, &[B::Mem32(0x40_0000)]);
    let mut t = Topology::new(h);
    let e = enumerate(&mut m, &mut t).unwrap_err();
    assert_eq!(e.kind, Kind::BarNoFit);
    assert_eq!(e.bdf, Some(Bdf::new(0, 3, 0)));
    assert_eq!(e.window.unwrap().2, None);
}

#[test]
fn io_bars_and_bus_exhaustion() {
    let mut m = qemu_like();
    let io = m.add(None, 4, 0x0001_8086, 0x010100, false);
    m.bars(io, &[B::Io(0x20), B::Io(0x8)]);
    let mut t = Topology::new(qemu_host());
    enumerate(&mut m, &mut t).unwrap();
    let f = t.find(0x8086, 1).unwrap();
    let b = f.bar(0).unwrap();
    assert_eq!(b.kind, BarKind::Io);
    assert!(b.addr >= 0x1000 && b.addr < 0x1_0000);
    assert_eq!(t.cpu(b), 0x3eff_0000 + b.addr);
    assert_no_overlap(&t);
    let mut h = qemu_host();
    h.bus = (0, 1);
    let mut t = Topology::new(h);
    let e = enumerate(&mut qemu_like(), &mut t).unwrap_err();
    assert_eq!(e.kind, Kind::TooManyBuses);
    assert_eq!(e.bdf, Some(Bdf::new(0, 2, 0)));
}

#[test]
fn no_mem64_window_puts_prefetchable_low() {
    let mut h = qemu_host();
    h.res.mem64 = None;
    let mut m = qemu_like();
    let mut t = Topology::new(h);
    enumerate(&mut m, &mut t).unwrap();
    let p = t.find(0x1af4, 0x1041).unwrap().bar(4).unwrap();
    assert!(p.addr < 0x1_0000_0000);
    assert_no_overlap(&t);
}

#[test]
fn capability_loop_and_bad_msix_are_named() {
    let mut m = qemu_like();
    // Point the NVMe's last capability back at its first.
    let i = m.f.iter().position(|f| f.regs[0] == 0x0010_1b36).unwrap();
    let last = 0x40 + 12;
    m.f[i].regs[last / 4] |= 0x40 << 8;
    let e = enumerate(&mut m, &mut Topology::new(qemu_host())).unwrap_err();
    assert_eq!((e.kind, e.bdf), (Kind::CapLoop, Some(Bdf::new(1, 0, 0))));
    let mut m = qemu_like();
    // 65 vectors need 1040 bytes; put the table at the end of the 16K BAR.
    m.f[i].regs[0x44 / 4] = 0x3e00;
    let e = enumerate(&mut m, &mut Topology::new(qemu_host())).unwrap_err();
    assert_eq!((e.kind, e.bdf), (Kind::MsixTable, Some(Bdf::new(1, 0, 0))));
}

#[test]
fn enumeration_is_repeatable() {
    let mut m = qemu_like();
    let mut t = Topology::new(qemu_host());
    enumerate(&mut m, &mut t).unwrap();
    let a = text(&t);
    enumerate(&mut m, &mut t).unwrap();
    assert_eq!(a, text(&t));
}

const MADT: &[u8] = include_bytes!("../vectors/qemu-virt-8.2-apic.aml");
const IORT: &[u8] = include_bytes!("../vectors/qemu-virt-8.2-iort.aml");

#[test]
fn qemu_madt_names_its() {
    use crate::gic;
    let g = gic::madt(MADT, 0).unwrap();
    assert_eq!((g.gicd, g.gicr), (0x0800_0000, 0x080a_0000));
    assert_eq!(g.its(), &[(0, 0x0808_0000)]);
    // Without its ITS structure the MADT still parses: INTx only.
    let mut b = MADT.to_vec();
    let i = b.len() - 20;
    assert_eq!(b[i], 0x0f);
    b.truncate(i);
    assert_eq!(gic::madt(&b, 0).unwrap().nits, 0);
    let mut b = MADT.to_vec();
    b[44 + 1] = 200;
    assert_eq!(gic::madt(&b, 0).unwrap_err().kind, Kind::MadtMalformed);
}

#[test]
fn qemu_iort_maps_rids_to_its() {
    use crate::gic::{iort_map, MsiTarget};
    let t = iort_map(IORT, 0, 0, Bdf::new(1, 0, 0).rid()).unwrap();
    assert_eq!(
        t,
        MsiTarget {
            its_id: 0,
            device_id: 0x100
        }
    );
    assert_eq!(
        iort_map(IORT, 0, 1, 0).unwrap_err().kind,
        Kind::IortNoMapping
    );
    // Output base moved: DeviceID follows.
    let mut b = IORT.to_vec();
    let m = 0x48 + 0x24;
    b[m + 8..m + 12].copy_from_slice(&0x1_0000u32.to_le_bytes());
    assert_eq!(iort_map(&b, 0, 0, 0x208).unwrap().device_id, 0x1_0208);
    // Mapping points at the root complex node itself, not an ITS group.
    b[m + 12..m + 16].copy_from_slice(&0x48u32.to_le_bytes());
    assert_eq!(iort_map(&b, 0, 0, 0).unwrap_err().kind, Kind::IortNotIts);
    for cut in 0..IORT.len() {
        let _ = iort_map(&IORT[..cut], 0, 0, 0x100);
    }
}

#[test]
fn its_commands_encode() {
    use crate::gic::*;
    assert_eq!(mapd(0x100, 0x4410_0000, 5)[0], 0x100_0000_0008);
    assert_eq!(mapd(0x100, 0x4410_0000, 5)[1], 4);
    assert_eq!(mapd(0x100, 0x4410_0000, 5)[2], 1 << 63 | 0x4410_0000);
    assert_eq!(mapti(0x100, 2, 8194, 0)[1], 8194 << 32 | 2);
    assert_eq!(mapc(0, 0x080a_0000, true)[2], 1 << 63 | 0x080a_0000);
    assert_eq!(mapc(3, 0, false)[2], 1 << 63 | 3);
    assert_eq!(prop_size(14), 8192);
    assert_eq!(baser_type(0x0107_0000_0000_0000), BASER_TYPE_DEVICE);
    assert_eq!(baser_entry_size(0x0107_0000_0000_0000), 8);
}

#[test]
fn qemu_prt_routes_slot_pins_to_link_gsis() {
    let body = &DSDT[36..];
    let mut f = aml::Found::new();
    aml::walk(body, 0, &mut f);
    let d = f.dev[0];
    let at = d.prt.expect("PCI0 has a _PRT");
    // QEMU virt: GSI = 35 + (slot + pin) % 4 through links L000-L003.
    for slot in 0..4u8 {
        for pin in 0..4u8 {
            let s = aml::prt_lookup(body, at, slot, pin).expect("entry");
            let aml::PrtSource::Link(n, 0) = s else {
                panic!("{s:?}")
            };
            let mut g = aml::Found::new();
            g.want = Some(n);
            aml::walk(body, 0, &mut g);
            let Crs::Buffer(o, l) = g.want_crs else {
                panic!("{:?} _CRS {:?}", n, g.want_crs)
            };
            let gsi = aml::crs_interrupt(&body[o..o + l], 0).unwrap();
            assert_eq!(gsi, 35 + ((slot + pin) % 4) as u32, "slot {slot} pin {pin}");
        }
    }
    assert_eq!(aml::prt_lookup(body, at, 0, 4), None);
}

#[test]
fn intx_swizzle_and_event_bits() {
    use crate::irq::{event_bits, intx_root};
    use crate::{Bridge, Function};
    let mut t = Topology::new(qemu_host());
    let bridge = |bdf, sec| Function {
        bdf,
        header: 1,
        bridge: Some(Bridge {
            secondary: sec,
            subordinate: sec,
            ..Bridge::default()
        }),
        ..Function::default()
    };
    t.funcs[0] = bridge(Bdf::new(0, 2, 0), 1);
    t.funcs[1] = bridge(Bdf::new(1, 3, 0), 2);
    t.funcs[2] = Function {
        bdf: Bdf::new(2, 1, 0),
        pin: 2, // INTB
        ..Function::default()
    };
    t.funcs[3] = Function {
        bdf: Bdf::new(0, 4, 0),
        pin: 4,
        ..Function::default()
    };
    t.funcs[4] = Function {
        bdf: Bdf::new(7, 0, 0),
        pin: 1,
        ..Function::default()
    };
    t.count = 5;
    // INTB (1) +1 at bus 2 dev 1 -> 2, +3 at bus 1 dev 3 -> 1; slot 2.
    assert_eq!(intx_root(&t, &t.funcs[2]), Some((2, 1)));
    assert_eq!(intx_root(&t, &t.funcs[3]), Some((4, 3)));
    assert_eq!(intx_root(&t, &t.funcs[0]), None, "no pin");
    assert_eq!(intx_root(&t, &t.funcs[4]), None, "orphan bus");
    assert_eq!(
        [1, 2, 3, 4, 9, 16, 17].map(event_bits),
        [1, 1, 2, 2, 4, 4, 5]
    );
}
