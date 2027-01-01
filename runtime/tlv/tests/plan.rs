//! Planner tests on small synthetic Mach-O images (original fixtures, built here).
use tirol_tlv::{blob, plan, Kind, Thunk, BLOB_MAGIC};

/// What the fixture contains; each negative test changes one field.
#[derive(Clone)]
struct Fx {
    flag: bool,
    symbol: &'static str,
    descs: Vec<(u64, u64)>, // (key, offset) per descriptor
    vars_size: Option<u64>, // override __thread_vars size
    init_functions: bool,
    prot: u32,
    bind: bool,     // chain-bind the thunks (else leave them raw)
    bss_align: u32, // log2
}

fn good() -> Fx {
    Fx {
        flag: true,
        symbol: "__tlv_bootstrap",
        descs: vec![(0, 0), (0, 8)],
        vars_size: None,
        init_functions: false,
        prot: 3,
        bind: true,
        bss_align: 3,
    }
}

const VM: u64 = 0x1_0000_4000;
const DATA_OFF: u64 = 0x1000;
const FIX_OFF: u64 = 0x2000;

fn p32(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn p64(b: &mut Vec<u8>, v: u64) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn name16(b: &mut Vec<u8>, n: &str) {
    let mut a = [0u8; 16];
    a[..n.len()].copy_from_slice(n.as_bytes());
    b.extend_from_slice(&a);
}
fn section(b: &mut Vec<u8>, name: &str, addr: u64, size: u64, off: u32, align: u32, flags: u32) {
    name16(b, name);
    name16(b, "__DATA");
    p64(b, addr);
    p64(b, size);
    p32(b, off);
    p32(b, align);
    p32(b, 0);
    p32(b, 0);
    p32(b, flags);
    p32(b, 0);
    p32(b, 0);
    p32(b, 0);
}

/// __DATA (one page): __thread_vars at +0, __thread_data (8 bytes 0x0123456789abcdef) at
/// +0x40, __thread_bss (8 bytes) at +0x48, optional __thread_init at +0x50; chained
/// fixups (PTR_64_OFFSET, imports format 1) binding each thunk to `symbol` in libSystem.
fn build(f: &Fx) -> Vec<u8> {
    let nsect = 3 + f.init_functions as u32;
    let mut lc = Vec::new();
    // LC_SEGMENT_64
    p32(&mut lc, 0x19);
    p32(&mut lc, 72 + 80 * nsect);
    name16(&mut lc, "__DATA");
    p64(&mut lc, VM);
    p64(&mut lc, 0x1000);
    p64(&mut lc, DATA_OFF);
    p64(&mut lc, 0x1000);
    p32(&mut lc, 3);
    p32(&mut lc, f.prot);
    p32(&mut lc, nsect);
    p32(&mut lc, 0);
    let vsize = f.vars_size.unwrap_or(24 * f.descs.len() as u64);
    section(
        &mut lc,
        "__thread_vars",
        VM,
        vsize,
        DATA_OFF as u32,
        3,
        0x13,
    );
    section(
        &mut lc,
        "__thread_data",
        VM + 0x40,
        8,
        DATA_OFF as u32 + 0x40,
        3,
        0x11,
    );
    section(&mut lc, "__thread_bss", VM + 0x48, 8, 0, f.bss_align, 0x12);
    if f.init_functions {
        section(
            &mut lc,
            "__thread_init",
            VM + 0x50,
            8,
            DATA_OFF as u32 + 0x50,
            3,
            0x15,
        );
    }
    // LC_LOAD_DYLIB
    let lib = b"/usr/lib/libSystem.B.dylib\0";
    let sz = (24 + lib.len() as u32 + 7) & !7;
    p32(&mut lc, 0xc);
    p32(&mut lc, sz);
    p32(&mut lc, 24);
    p32(&mut lc, 2);
    p32(&mut lc, 0x10000);
    p32(&mut lc, 0x10000);
    lc.extend_from_slice(lib);
    while lc.len() % 8 != 0 {
        lc.push(0);
    }
    // Chained fixups payload.
    let mut fx = Vec::new();
    let (starts, imports, symbols) = (32u32, 64u32, 68u32);
    for v in [0, starts, imports, symbols, 1, 1, 0] {
        p32(&mut fx, v);
    }
    p32(&mut fx, 0);
    p32(&mut fx, 1); // seg_count
    p32(&mut fx, 8); // seg_info_offset[0]
    p32(&mut fx, 24); // starts_in_segment.size
    fx.extend_from_slice(&0x1000u16.to_le_bytes());
    fx.extend_from_slice(&6u16.to_le_bytes()); // DYLD_CHAINED_PTR_64_OFFSET
    p64(&mut fx, 0);
    p32(&mut fx, 0);
    fx.extend_from_slice(&1u16.to_le_bytes());
    let start: u16 = if f.bind { 0 } else { 0xffff };
    fx.extend_from_slice(&start.to_le_bytes());
    assert_eq!(fx.len(), imports as usize);
    p32(&mut fx, 1); // ordinal 1, name offset 0
    fx.extend_from_slice(f.symbol.as_bytes());
    fx.push(0);
    p32(&mut lc, 0x8000_0034);
    p32(&mut lc, 16);
    p32(&mut lc, FIX_OFF as u32);
    p32(&mut lc, fx.len() as u32);

    let mut b = Vec::new();
    p32(&mut b, 0xfeed_facf);
    p32(&mut b, 0x0100_000c);
    p32(&mut b, 0);
    p32(&mut b, 2);
    p32(&mut b, 3);
    p32(&mut b, lc.len() as u32);
    p32(&mut b, if f.flag { 0x80_0000 } else { 0 });
    p32(&mut b, 0);
    b.extend_from_slice(&lc);
    b.resize(DATA_OFF as usize, 0);
    let mut data = vec![0u8; 0x1000];
    let n = f.descs.len();
    for (k, (key, off)) in f.descs.iter().enumerate() {
        let next = if k + 1 < n { 24 / 4 } else { 0 };
        let thunk: u64 = if f.bind { 1 << 63 | next << 51 } else { 0x1234 };
        let o = 24 * k;
        data[o..o + 8].copy_from_slice(&thunk.to_le_bytes());
        data[o + 8..o + 16].copy_from_slice(&key.to_le_bytes());
        data[o + 16..o + 24].copy_from_slice(&off.to_le_bytes());
    }
    data[0x40..0x48].copy_from_slice(&0x0123_4567_89ab_cdefu64.to_le_bytes());
    b.extend_from_slice(&data);
    assert_eq!(b.len(), FIX_OFF as usize);
    b.extend_from_slice(&fx);
    b
}

fn reason(f: &Fx) -> (Kind, &'static str) {
    let e = plan(&build(f)).expect_err("planner accepted a bad image");
    (e.kind, e.reason)
}

#[test]
fn good_image_plans() {
    let bytes = build(&good());
    let p = plan(&bytes).unwrap();
    assert!(p.flag);
    let t = p.template.as_ref().unwrap();
    assert_eq!(
        (t.vmaddr, t.size, t.init_size, t.align_log2),
        (VM + 0x40, 16, 8, 3)
    );
    assert_eq!(p.descriptors.len(), 2);
    assert_eq!(p.descriptors[1].offset, 8);
    match &p.descriptors[1].thunk {
        Thunk::Bind {
            symbol,
            dylib,
            addend,
        } => {
            assert_eq!(symbol, "__tlv_bootstrap");
            assert_eq!(dylib, "/usr/lib/libSystem.B.dylib");
            assert_eq!(*addend, 0);
        }
        t => panic!("{t:?}"),
    }
    let b = blob(&bytes, &p).unwrap();
    assert_eq!(&b[..8], BLOB_MAGIC);
    let w = |i: usize| u64::from_le_bytes(b[8 * i..8 * i + 8].try_into().unwrap());
    assert_eq!((w(1), w(2), w(3), w(4), w(5)), (0, 16, 8, 3, 2));
    assert_eq!(w(6), 0x0123_4567_89ab_cdef);
    // descriptors: thunk zeroed, key 0, offsets 0 and 8
    assert_eq!((w(7), w(8), w(9), w(10), w(11), w(12)), (0, 0, 0, 0, 0, 8));
    assert_eq!(b.len(), 8 * 13);
}

#[test]
fn json_is_stable() {
    let p = plan(&build(&good())).unwrap();
    let j = tirol_tlv::plan_json(&p);
    assert!(j.starts_with("{\"v\":0,\"status\":\"ok\""), "{j}");
    assert!(j.contains("\"bind\":\"__tlv_bootstrap\""), "{j}");
}

#[test]
fn flag_missing() {
    let f = Fx {
        flag: false,
        ..good()
    };
    assert_eq!(reason(&f), (Kind::Fail, "tlv_flag_missing"));
}

#[test]
fn thunk_bound_elsewhere() {
    let f = Fx {
        symbol: "_malloc",
        ..good()
    };
    assert_eq!(reason(&f), (Kind::Fail, "thunk_target"));
}

#[test]
fn thunk_not_bound() {
    let f = Fx {
        bind: false,
        ..good()
    };
    assert_eq!(reason(&f), (Kind::Fail, "thunk_not_bound"));
}

#[test]
fn offset_out_of_template() {
    let f = Fx {
        descs: vec![(0, 0), (0, 16)],
        ..good()
    };
    assert_eq!(reason(&f), (Kind::Fail, "descriptor_offset"));
}

#[test]
fn key_already_set() {
    let f = Fx {
        descs: vec![(0, 0), (0x70, 8)],
        ..good()
    };
    assert_eq!(reason(&f), (Kind::Fail, "descriptor_key"));
}

#[test]
fn descriptor_section_size() {
    let f = Fx {
        vars_size: Some(40),
        ..good()
    };
    assert_eq!(reason(&f), (Kind::Fail, "descriptor_section_size"));
}

#[test]
fn init_functions_unsupported() {
    let f = Fx {
        init_functions: true,
        ..good()
    };
    assert_eq!(reason(&f), (Kind::Unsupported, "tlv_init_functions"));
}

#[test]
fn read_only_descriptors() {
    let f = Fx { prot: 1, ..good() };
    assert_eq!(reason(&f), (Kind::Fail, "descriptor_not_writable"));
}

#[test]
fn huge_alignment_unsupported() {
    let f = Fx {
        bss_align: 13,
        ..good()
    };
    assert_eq!(reason(&f), (Kind::Unsupported, "tlv_alignment"));
}

#[test]
fn truncated_never_panics() {
    let bytes = build(&good());
    for n in 0..bytes.len() {
        let _ = plan(&bytes[..n]);
    }
    let mut b = bytes.clone();
    for i in 0..0x200 {
        b[i] ^= 0xff;
        let _ = plan(&b);
        b[i] ^= 0xff;
    }
}
