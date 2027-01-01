//! Host tests over synthetic tables built here (original bytes) and over the
//! tables QEMU virt-8.2 publishes (vectors/qemu-virt, captured by the guest).

use crate::aml::{self, Id, Namespace};
use crate::loader::{self, Files};
use crate::*;

/// Blobs at fixed fake physical addresses.
struct Mem(Vec<(u64, Vec<u8>)>);

impl Phys for Mem {
    fn bytes(&self, addr: u64, len: usize) -> Option<&[u8]> {
        self.0.iter().find_map(|(a, b)| {
            let o = addr.checked_sub(*a)? as usize;
            b.get(o..o.checked_add(len)?)
        })
    }
}

fn fix(t: &mut [u8]) {
    t[9] = 0;
    t[9] = 0u8.wrapping_sub(sum8(t));
}

fn sdt(sig: &[u8; 4], rev: u8, body: &[u8]) -> Vec<u8> {
    let mut t = Vec::new();
    t.extend_from_slice(sig);
    t.extend_from_slice(&((36 + body.len()) as u32).to_le_bytes());
    t.push(rev);
    t.push(0);
    t.extend_from_slice(b"TIROL ");
    t.extend_from_slice(b"SYNTHETC");
    t.extend_from_slice(&1u32.to_le_bytes());
    t.extend_from_slice(b"TRL ");
    t.extend_from_slice(&1u32.to_le_bytes());
    t.extend_from_slice(body);
    fix(&mut t);
    t
}

fn rsdp_bytes(xsdt: u64) -> Vec<u8> {
    let mut r = Vec::new();
    r.extend_from_slice(b"RSD PTR ");
    r.push(0);
    r.extend_from_slice(b"TIROL ");
    r.push(2);
    r.extend_from_slice(&0u32.to_le_bytes());
    r.extend_from_slice(&36u32.to_le_bytes());
    r.extend_from_slice(&xsdt.to_le_bytes());
    r.extend_from_slice(&[0; 4]);
    r[8] = 0u8.wrapping_sub(sum8(&r[..20]));
    r[32] = 0u8.wrapping_sub(sum8(&r));
    r
}

fn gicc(uid: u32, mpidr: u64, flags: u32) -> Vec<u8> {
    let mut e = vec![0u8; 80];
    e[0] = 0x0b;
    e[1] = 80;
    e[4..8].copy_from_slice(&uid.to_le_bytes());
    e[8..12].copy_from_slice(&uid.to_le_bytes());
    e[12..16].copy_from_slice(&flags.to_le_bytes());
    e[68..76].copy_from_slice(&mpidr.to_le_bytes());
    e
}

fn gicd(base: u64, version: u8) -> Vec<u8> {
    let mut e = vec![0u8; 24];
    e[0] = 0x0c;
    e[1] = 24;
    e[8..16].copy_from_slice(&base.to_le_bytes());
    e[20] = version;
    e
}

fn gicr(base: u64, len: u32) -> Vec<u8> {
    let mut e = vec![0u8; 16];
    e[0] = 0x0e;
    e[1] = 16;
    e[4..12].copy_from_slice(&base.to_le_bytes());
    e[12..16].copy_from_slice(&len.to_le_bytes());
    e
}

fn madt_body(entries: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0u8; 8];
    for e in entries {
        b.extend_from_slice(e);
    }
    b
}

fn gtdt_body() -> Vec<u8> {
    let mut b = vec![0u8; 60];
    b[8..12].copy_from_slice(&29u32.to_le_bytes()); // secure EL1 (offset 48)
    b[20..24].copy_from_slice(&30u32.to_le_bytes()); // non-secure EL1 (56)
    b[24..28].copy_from_slice(&4u32.to_le_bytes());
    b[28..32].copy_from_slice(&27u32.to_le_bytes()); // virtual EL1 (64)
    b[36..40].copy_from_slice(&26u32.to_le_bytes()); // EL2 (72)
    b[44..52].copy_from_slice(&u64::MAX.to_le_bytes()); // CntReadBase (80)
    b
}

fn spcr_body(kind: u8, space: u8, base: u64) -> Vec<u8> {
    let mut b = vec![0u8; 44];
    b[0] = kind;
    b[4] = space;
    b[5] = 32;
    b[7] = 3;
    b[8..16].copy_from_slice(&base.to_le_bytes());
    b[16] = 8;
    b[18..22].copy_from_slice(&33u32.to_le_bytes());
    b[22] = 7;
    b
}

/// AML PkgLength + body.
fn pkg(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let n = body.len();
    if n + 1 < 64 {
        out.push((n + 1) as u8);
    } else if n + 2 < 1 << 12 {
        let t = n + 2;
        out.push(0x40 | (t & 0xf) as u8);
        out.push((t >> 4) as u8);
    } else {
        let t = n + 3;
        out.push(0x80 | (t & 0xf) as u8);
        out.push((t >> 4) as u8);
        out.push((t >> 12) as u8);
    }
    out.extend_from_slice(body);
    out
}

fn scope(name: &[u8], body: &[u8]) -> Vec<u8> {
    let mut inner = name.to_vec();
    inner.extend_from_slice(body);
    let mut v = vec![0x10];
    v.extend(pkg(&inner));
    v
}

fn device(name: &[u8], body: &[u8]) -> Vec<u8> {
    let mut inner = name.to_vec();
    inner.extend_from_slice(body);
    let mut v = vec![0x5b, 0x82];
    v.extend(pkg(&inner));
    v
}

fn name_str(name: &[u8], s: &str) -> Vec<u8> {
    let mut v = vec![0x08];
    v.extend_from_slice(name);
    v.push(0x0d);
    v.extend_from_slice(s.as_bytes());
    v.push(0);
    v
}

fn name_eisa(name: &[u8], v32: u32) -> Vec<u8> {
    let mut v = vec![0x08];
    v.extend_from_slice(name);
    v.push(0x0c);
    v.extend_from_slice(&v32.to_le_bytes());
    v
}

/// Method(_STA) { Return (0x0F) }
fn method_sta() -> Vec<u8> {
    let mut v = vec![0x14];
    v.extend(pkg(&[b'_', b'S', b'T', b'A', 0x00, 0xa4, 0x0a, 0x0f]));
    v
}

/// A DSDT shaped like a Hyper-V guest's: \_SB.VMOD (ACPI0004) holding
/// VMBS with _HID "VMBUS", plus a UART, an OperationRegion, a Field and a
/// Mutex that the walk must skip.
fn hyperv_like_aml() -> Vec<u8> {
    let mut vmbs = name_str(b"_HID", "VMBUS");
    vmbs.extend(name_str(b"_CID", "VMBus"));
    vmbs.extend(method_sta());
    let mut vmod = name_str(b"_HID", "ACPI0004");
    vmod.extend(name_eisa(b"_UID", 0)); // not an id field: ignored
    vmod.extend(device(b"VMBS", &vmbs));
    let mut uart = name_str(b"_HID", "ARMH0011");
    // OperationRegion (UREG, SystemMemory, 0xeffec000, 0x1000)
    uart.extend([0x5b, 0x80, b'U', b'R', b'E', b'G', 0x00, 0x0c]);
    uart.extend(0xeffe_c000u32.to_le_bytes());
    uart.extend([0x0b, 0x00, 0x10]);
    // Field (UREG, DWordAcc, NoLock, Preserve) { DR, 32 }
    let mut f = vec![0x5b, 0x81];
    f.extend(pkg(&[
        b'U', b'R', b'E', b'G', 0x03, b'D', b'R', b'_', b'_', 0x20,
    ]));
    uart.extend(f);
    uart.extend([0x5b, 0x01, b'U', b'L', b'C', b'K', 0x00]);
    let mut sb = device(b"VMOD", &vmod);
    sb.extend(device(b"COM0", &uart));
    // PNP0A08 as EISAID, compressed little-endian 0x080AD041.
    sb.extend(device(b"PCI0", &name_eisa(b"_HID", 0x080a_d041)));
    let mut root = vec![0x5c]; // '\'
    root.extend_from_slice(b"_SB_");
    scope(&root, &sb)
}

struct Platform1 {
    mem: Mem,
    rsdp: u64,
}

const RAM: [(u64, u64); 1] = [(0x4000_0000, 0x6000_0000)];

fn build(
    madt: Vec<u8>,
    gtdt: Option<Vec<u8>>,
    spcr: Option<Vec<u8>>,
    dsdt_aml: Vec<u8>,
) -> Platform1 {
    let mut blobs: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut ptrs = Vec::new();
    let mut at = 0x7000_0000u64;
    let mut put = |blobs: &mut Vec<(u64, Vec<u8>)>, t: Vec<u8>| {
        let a = at;
        at += 0x1_0000;
        blobs.push((a, t));
        a
    };
    let dsdt = put(&mut blobs, sdt(b"DSDT", 2, &dsdt_aml));
    let mut facp = vec![0u8; 276 - 36];
    facp[140 - 36..148 - 36].copy_from_slice(&dsdt.to_le_bytes());
    ptrs.push(put(&mut blobs, sdt(b"FACP", 6, &facp)));
    ptrs.push(put(&mut blobs, sdt(b"APIC", 4, &madt)));
    if let Some(g) = gtdt {
        ptrs.push(put(&mut blobs, sdt(b"GTDT", 2, &g)));
    }
    if let Some(s) = spcr {
        ptrs.push(put(&mut blobs, sdt(b"SPCR", 2, &s)));
    }
    let body: Vec<u8> = ptrs.iter().flat_map(|p| p.to_le_bytes()).collect();
    let xsdt = put(&mut blobs, sdt(b"XSDT", 1, &body));
    let rsdp = put(&mut blobs, rsdp_bytes(xsdt));
    Platform1 {
        mem: Mem(blobs),
        rsdp,
    }
}

fn good_madt() -> Vec<u8> {
    madt_body(&[
        gicd(0x0800_0000, 3),
        gicr(0x080a_0000, 0x00f6_0000),
        gicc(0, 0, 1),
        gicc(1, 1, 1),
        gicc(2, 2, 0), // disabled, not online capable
    ])
}

fn good() -> Platform1 {
    build(
        good_madt(),
        Some(gtdt_body()),
        Some(spcr_body(SPCR_PL011, 0, 0x0900_0000)),
        hyperv_like_aml(),
    )
}

fn err(p: &Platform1) -> Error {
    match discover(&p.mem, p.rsdp, &RAM) {
        Ok(_) => panic!("accepted"),
        Err(e) => e,
    }
}

fn find_blob<'a>(p: &'a mut Platform1, sig: &[u8; 4]) -> &'a mut Vec<u8> {
    &mut p.mem.0.iter_mut().find(|(_, b)| &b[..4] == sig).unwrap().1
}

#[test]
fn synthetic_platform_is_discovered() {
    let p = good();
    let d = discover(&p.mem, p.rsdp, &RAM).expect("discover");
    assert_eq!(d.tables.count, 5);
    assert_eq!(d.gic.gicd, 0x0800_0000);
    assert_eq!(d.gic.gicr, 0x080a_0000);
    assert_eq!(d.gic.gicr_len, 0x00f6_0000);
    assert_eq!(d.gic.cpus, 2);
    assert_eq!(d.gic.version, 3);
    assert_eq!(d.timer.el1_phys, 30);
    assert_eq!(d.timer.el1_virt, 27);
    assert_eq!(d.timer.el2_phys, 26);
    assert_eq!(d.spcr.base, 0x0900_0000);
    assert_eq!(d.spcr.gsiv, 33);
    let v = d.namespace.vmbus().expect("vmbus");
    let mut s = String::new();
    v.path.write(&mut s).unwrap();
    assert_eq!(s, "\\_SB_.VMOD.VMBS");
    assert_eq!(d.namespace.partial, 0);
    let mut out = String::new();
    report::write(&mut out, &d).unwrap();
    assert!(out.contains("TIROL ACPI GIC v=3 gicd=0x8000000 gicr=0x80a0000 gicr_len=0xf60000 gicr_ranges=1 its=0 cpus=2\n"), "{out}");
    assert!(out.contains("TIROL ACPI SPCR type=pl011 base=0x9000000 access=3 gsiv=33 baud=7\n"));
    assert!(out.contains("TIROL ACPI DEVICE \\_SB_.PCI0 hid=PNP0A08 cid=-\n"));
    assert!(out.contains("TIROL ACPI DEVICE \\_SB_.VMOD.VMBS hid=VMBUS cid=VMBus\n"));
    assert!(out.ends_with("TIROL ACPI VMBUS \\_SB_.VMOD.VMBS\n"));
}

#[test]
fn every_table_checksum_is_enforced() {
    for sig in [b"XSDT", b"FACP", b"APIC", b"GTDT", b"SPCR", b"DSDT"] {
        let mut p = good();
        let t = find_blob(&mut p, sig);
        let last = t.len() - 1;
        t[last] ^= 0x40;
        let e = err(&p);
        assert_eq!((e.kind, &e.sig), (Kind::TableChecksum, sig), "{sig:?}");
    }
}

#[test]
fn rsdp_is_checked() {
    let mut p = good();
    let a = p.rsdp;
    let r = &mut p.mem.0.iter_mut().find(|(x, _)| *x == a).unwrap().1;
    r[0] = b'X';
    assert_eq!(err(&p).kind, Kind::RsdpSignature);
    let mut p = good();
    p.mem.0.last_mut().unwrap().1[10] ^= 1; // oem id, inside the v1 checksum
    assert_eq!(err(&p).kind, Kind::RsdpChecksum);
    let mut p = good();
    p.mem.0.last_mut().unwrap().1[30] ^= 1; // xsdt high bytes: extended only
    assert_eq!(err(&p).kind, Kind::RsdpExtChecksum);
    let p = good();
    assert_eq!(
        discover(&p.mem, 0x1234, &RAM).unwrap_err().kind,
        Kind::RsdpUnmapped
    );
}

#[test]
fn xsdt_pointer_to_nothing_is_unmapped() {
    let mut p = good();
    let x = find_blob(&mut p, b"XSDT");
    x[36..44].copy_from_slice(&0xdead_0000u64.to_le_bytes());
    fix(x);
    let e = err(&p);
    assert_eq!((e.kind, e.addr), (Kind::TableUnmapped, 0xdead_0000));
}

#[test]
fn length_past_mapping_is_refused() {
    let mut p = good();
    let t = find_blob(&mut p, b"GTDT");
    t[4..8].copy_from_slice(&0x10_0000u32.to_le_bytes());
    let e = err(&p);
    assert_eq!((e.kind, &e.sig), (Kind::TableUnmapped, b"GTDT"));
}

#[test]
fn missing_tables_are_named() {
    let p = build(
        good_madt(),
        None,
        Some(spcr_body(3, 0, 0x0900_0000)),
        vec![],
    );
    assert_eq!((err(&p).kind, err(&p).sig), (Kind::MissingTable, *b"GTDT"));
    let p = build(good_madt(), Some(gtdt_body()), None, vec![]);
    assert_eq!((err(&p).kind, err(&p).sig), (Kind::MissingTable, *b"SPCR"));
}

#[test]
fn madt_errors() {
    let spcr = || Some(spcr_body(3, 0, 0x0900_0000));
    let case = |m| err(&build(m, Some(gtdt_body()), spcr(), vec![])).kind;
    assert_eq!(
        case(madt_body(&[gicr(1 << 27, 1), gicc(0, 0, 1)])),
        Kind::NoGicd
    );
    assert_eq!(
        case(madt_body(&[
            gicd(1 << 27, 2),
            gicr(1 << 27, 1),
            gicc(0, 0, 1)
        ])),
        Kind::GicVersion
    );
    assert_eq!(
        case(madt_body(&[gicd(1 << 27, 3), gicc(0, 0, 1)])),
        Kind::NoGicr
    );
    assert_eq!(
        case(madt_body(&[gicd(1 << 27, 3), gicr(1 << 27, 1)])),
        Kind::NoCpu
    );
    let mut short = gicc(0, 0, 1);
    short[1] = 200; // runs past the table
    assert_eq!(
        case(madt_body(&[gicd(1 << 27, 3), gicr(1, 1), short])),
        Kind::MadtEntry
    );
    let mut zero = gicd(1 << 27, 3);
    zero[1] = 0; // would loop forever without the length check
    assert_eq!(case(madt_body(&[zero])), Kind::MadtEntry);
    // Redistributor base from the GICC entry when no GICR range exists.
    let mut c = gicc(0, 0, 1);
    c[60..68].copy_from_slice(&0x080a_0000u64.to_le_bytes());
    let p = build(
        madt_body(&[gicd(1 << 27, 0), c]),
        Some(gtdt_body()),
        spcr(),
        vec![],
    );
    let d = discover(&p.mem, p.rsdp, &RAM).unwrap();
    assert_eq!((d.gic.gicr, d.gic.gicr_ranges), (0x080a_0000, 0));
}

#[test]
fn spcr_errors() {
    let case = |s| err(&build(good_madt(), Some(gtdt_body()), Some(s), vec![]));
    assert_eq!(
        case(spcr_body(0x00, 0, 0x0900_0000)).kind,
        Kind::SpcrInterface
    ); // 16550
    assert_eq!(case(spcr_body(3, 1, 0x3f8)).kind, Kind::SpcrAddressSpace); // port I/O
    assert_eq!(case(spcr_body(3, 0, 0)).kind, Kind::SpcrAddress);
    let e = case(spcr_body(3, 0, 0x4800_0000)); // inside RAM
    assert_eq!((e.kind, e.addr), (Kind::SpcrAddress, 0x4800_0000));
    let mut s = spcr_body(3, 0, 0x0900_0000);
    s.truncate(40);
    assert_eq!(case(s).kind, Kind::SpcrLength);
    let mut g = gtdt_body();
    g.truncate(40);
    let p = build(
        good_madt(),
        Some(g),
        Some(spcr_body(3, 0, 0x0900_0000)),
        vec![],
    );
    assert_eq!(err(&p).kind, Kind::GtdtLength);
}

#[test]
fn eisa_ids_decode() {
    assert_eq!(Id::eisa(0x080a_d041).as_str(), "PNP0A08");
    assert_eq!(Id::eisa(0x0c0c_d041).as_str(), "PNP0C0C");
}

#[test]
fn aml_absent_vmbus_and_unknown_opcodes() {
    let mut ns = Namespace::new();
    let mut body = name_str(b"_HID", "ARMH0011");
    body.extend([0x70, 0x0a, 0x01, b'X', b'X', b'X', b'X']); // Store: not skipped
    body.extend(name_str(b"_CID", "VMBUS")); // unreachable after the Store
    aml::walk(&scope(b"_SB_", &device(b"COM0", &body)), &mut ns);
    assert!(ns.vmbus().is_none());
    assert_eq!(ns.count, 1);
    assert_eq!(ns.partial, 1);
    assert_eq!(ns.first_unknown, 0x70);
    assert_eq!(ns.devices[0].hid.as_str(), "ARMH0011");
}

#[test]
fn aml_long_pkglength_and_parent_prefix() {
    // A device body past 64 and 4096 bytes forces 2- and 3-byte PkgLengths.
    for pad in [100usize, 5000] {
        let mut body = name_str(b"_HID", "VMBus");
        let mut buf = vec![0x11];
        buf.extend(pkg(&vec![0u8; pad]));
        let mut n = vec![0x08, b'B', b'U', b'F', b'_'];
        n.extend(buf);
        body.extend(n);
        let mut ns = Namespace::new();
        let mut t = scope(b"\\_SB_", &device(b"VMBS", &body));
        t.extend(device(b"LAST", &[]));
        aml::walk(&t, &mut ns);
        assert_eq!(ns.partial, 0, "pad {pad}");
        assert!(ns.vmbus().is_some());
        assert_eq!(ns.count, 2);
    }
    // Device(^PEER) inside \_SB.A resolves to \_SB.PEER.
    let mut ns = Namespace::new();
    let inner = device(b"^PEER", &name_str(b"_HID", "X0"));
    aml::walk(&scope(b"\\_SB_", &device(b"A___", &inner)), &mut ns);
    let mut s = String::new();
    ns.devices[1].path.write(&mut s).unwrap();
    assert_eq!(s, "\\_SB_.PEER");
    assert_eq!(ns.devices[1].hid.as_str(), "X0");
}

#[test]
fn damaged_inputs_never_panic() {
    let p = good();
    let aml = hyperv_like_aml();
    for n in 0..aml.len() {
        aml::walk(&aml[..n], &mut Namespace::new());
        for bit in 0..8 {
            let mut a = aml.clone();
            a[n] ^= 1 << bit;
            aml::walk(&a, &mut Namespace::new());
        }
    }
    let madt = sdt(b"APIC", 4, &good_madt());
    for n in 36..madt.len() {
        let _ = crate::madt(&madt[..n], 0);
        let mut m = madt.clone();
        m[n] = m[n].wrapping_add(0x55);
        let _ = crate::madt(&m, 0);
    }
    let _ = discover(&p.mem, p.rsdp, &RAM).unwrap();
}

/// A minimal loader script: two files, one pointer, one checksum.
struct TwoFiles {
    addrs: [u64; 2],
    data: [Vec<u8>; 2],
}

impl Files for TwoFiles {
    fn index(&self, name: &[u8]) -> Option<usize> {
        match name {
            b"etc/acpi/rsdp" => Some(0),
            b"etc/acpi/tables" => Some(1),
            _ => None,
        }
    }
    fn addr(&self, i: usize) -> u64 {
        self.addrs[i]
    }
    fn data(&mut self, i: usize) -> &mut [u8] {
        &mut self.data[i]
    }
}

fn cmd(c: u32, f: impl FnOnce(&mut [u8])) -> Vec<u8> {
    let mut e = vec![0u8; loader::ENTRY];
    e[..4].copy_from_slice(&c.to_le_bytes());
    f(&mut e[4..]);
    e
}

fn nm(buf: &mut [u8], s: &str) {
    buf[..s.len()].copy_from_slice(s.as_bytes());
}

#[test]
fn loader_links_pointers_and_checksums() {
    let mut script = Vec::new();
    script.extend(cmd(1, |e| nm(e, "etc/acpi/rsdp")));
    script.extend(cmd(1, |e| nm(e, "etc/acpi/tables")));
    script.extend(cmd(2, |e| {
        nm(&mut e[..56], "etc/acpi/rsdp");
        nm(&mut e[56..112], "etc/acpi/tables");
        e[112..116].copy_from_slice(&24u32.to_le_bytes());
        e[116] = 8;
    }));
    script.extend(cmd(3, |e| {
        nm(e, "etc/acpi/rsdp");
        e[56..60].copy_from_slice(&32u32.to_le_bytes());
        e[60..64].copy_from_slice(&0u32.to_le_bytes());
        e[64..68].copy_from_slice(&36u32.to_le_bytes());
    }));
    script.extend(cmd(4, |_| {}));
    let mut r = rsdp_bytes(0x40); // offset of the XSDT inside the tables blob
    r[32] = 0x77; // stale: the loader recomputes it
    let mut f = TwoFiles {
        addrs: [0x4200_0000, 0x4201_0000],
        data: [r, vec![0; 64]],
    };
    let names: Vec<_> = loader::allocations(&script)
        .map(|(n, _)| n.to_vec())
        .collect();
    assert_eq!(
        names,
        [b"etc/acpi/rsdp".to_vec(), b"etc/acpi/tables".to_vec()]
    );
    assert_eq!(loader::link(&script, &mut f), Ok(1));
    assert_eq!(u64_at(&f.data[0], 24), 0x4201_0040);
    assert_eq!(sum8(&f.data[0]), 0);
    let mut bad = script.clone();
    bad[loader::ENTRY * 2 + 4 + 112] = 0xff; // pointer offset out of range
    assert_eq!(loader::link(&bad, &mut f), Err(loader::LoaderError::Bounds));
    let mut bad = script.clone();
    bad[0] = 9;
    assert_eq!(
        loader::link(&bad, &mut f),
        Err(loader::LoaderError::UnknownCommand(9))
    );
    assert_eq!(
        loader::link(&script[..100], &mut f),
        Err(loader::LoaderError::Truncated)
    );
}

// ---- captured vector: QEMU virt-8.2 tables dumped by the guest (mode d) ----

const QEMU_VIRT: &str = include_str!("../vectors/qemu-virt-8.2.acpidump.txt");

fn qemu_dump() -> crate::acpidump::Dump {
    crate::acpidump::Dump::parse(QEMU_VIRT).expect("vector parses")
}

#[test]
fn qemu_vector_is_discovered() {
    let d = qemu_dump();
    let p = discover(&d, d.rsdp().unwrap(), &[]).expect("discover");
    // Same facts as QEMU's own DTB for virt-8.2 (check.py grades the guest
    // against it live; these are the values it produced).
    assert_eq!(
        (p.gic.gicd, p.gic.gicr, p.gic.gicr_len),
        (0x0800_0000, 0x080a_0000, 0xf6_0000)
    );
    assert_eq!(
        (p.timer.el1_phys, p.timer.el1_virt, p.timer.el2_phys),
        (30, 27, 26)
    );
    assert_eq!(
        (p.spcr.interface, p.spcr.base, p.spcr.gsiv),
        (3, 0x0900_0000, 33)
    );
    assert_eq!(p.namespace.count, 45);
    assert_eq!((p.namespace.partial, p.namespace.dropped), (0, 0));
    assert!(p.namespace.vmbus().is_none());
    let com0 = p.namespace.iter().find(|d| d.hid.as_str() == "ARMH0011");
    assert!(com0.is_some(), "PL011 device in the DSDT");
}

#[test]
fn qemu_vector_round_trips() {
    let d = qemu_dump();
    assert_eq!(
        crate::acpidump::Dump::parse(&d.write()).unwrap().blobs,
        d.blobs
    );
}

#[test]
fn qemu_vector_damage_is_named() {
    // Negative controls on real tables: one flipped byte, and SPCR moved into RAM.
    let mut d = qemu_dump();
    let apic = d.blobs.iter_mut().find(|b| b.0 == "APIC").unwrap();
    apic.2[60] ^= 1;
    let e = discover(&d, d.rsdp().unwrap(), &[]).unwrap_err();
    assert_eq!((e.kind, &e.sig), (Kind::TableChecksum, b"APIC"));

    let mut d = qemu_dump();
    let spcr = d.blobs.iter_mut().find(|b| b.0 == "SPCR").unwrap();
    spcr.2[44..52].copy_from_slice(&0x4000_1000u64.to_le_bytes());
    fix(&mut spcr.2);
    let e = discover(&d, d.rsdp().unwrap(), &[(0x4000_0000, 0x6000_0000)]).unwrap_err();
    assert_eq!((e.kind, &e.sig), (Kind::SpcrAddress, b"SPCR"));
}
