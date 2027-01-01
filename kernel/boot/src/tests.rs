use super::*;
use std::{string::String, vec, vec::Vec};

fn word(buf: &mut Vec<u8>, n: u32) {
    buf.extend(n.to_be_bytes());
}

fn pad(buf: &mut Vec<u8>) {
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
}

fn node(buf: &mut Vec<u8>, name: &str) {
    word(buf, 1);
    buf.extend(name.bytes());
    buf.push(0);
    pad(buf);
}

fn prop(buf: &mut Vec<u8>, index: u32, value: &[u8]) {
    word(buf, 3);
    word(buf, value.len() as u32);
    word(buf, index);
    buf.extend_from_slice(value);
    pad(buf);
}

fn dtb(ram: u64, uart: u64) -> Vec<u8> {
    let names = b"#address-cells\0#size-cells\0reg\0device_type\0compatible\0";
    let mut tree = Vec::new();
    node(&mut tree, "");
    prop(&mut tree, 0, &2u32.to_be_bytes());
    prop(&mut tree, 15, &2u32.to_be_bytes());
    word(&mut tree, 4);
    node(&mut tree, "memory@40000000");
    prop(&mut tree, 31, b"memory\0");
    let mut reg = RAM_BASE.to_be_bytes().to_vec();
    reg.extend(ram.to_be_bytes());
    prop(&mut tree, 27, &reg);
    word(&mut tree, 2);
    node(&mut tree, "pl011@9000000");
    let mut mmio = uart.to_be_bytes().to_vec();
    mmio.extend(4096u64.to_be_bytes());
    prop(&mut tree, 27, &mmio);
    prop(&mut tree, 43, b"arm,pl011\0arm,primecell\0");
    word(&mut tree, 2);
    word(&mut tree, 2);
    word(&mut tree, 9);
    let mut bytes = vec![0u8; 56]; // header and empty reserve map
    let mut field = |at: usize, value: u32| {
        bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
    };
    field(0, 0xd00d_feed);
    field(4, (56 + tree.len() + names.len()) as u32);
    field(8, 56);
    field(12, (56 + tree.len()) as u32);
    field(16, 40);
    field(20, 17);
    field(24, 16);
    field(32, names.len() as u32);
    field(36, tree.len() as u32);
    bytes.extend(tree);
    bytes.extend_from_slice(names);
    bytes
}

#[test]
fn accepts_two_ram_profiles_and_trailing_storage() {
    for mib in [256, 512] {
        let mut blob = dtb(mib << 20, UART_BASE);
        let len = blob.len();
        blob.extend([0xaa; 17]);
        assert_eq!(
            parse_virt(&blob),
            Some(DtbFacts {
                ram_bytes: mib << 20,
                dtb_bytes: len,
                console: Span {
                    start: UART_BASE,
                    end: UART_BASE + UART_LEN,
                },
            })
        );
    }
}

#[test]
fn rejects_every_short_prefix() {
    let blob = dtb(512 << 20, UART_BASE);
    for end in 0..blob.len() {
        assert!(parse_virt(&blob[..end]).is_none());
    }
}

#[test]
fn rejects_invalid_header_offsets_tokens_and_sizes() {
    let blob = dtb(512 << 20, UART_BASE);
    for pos in [0, 4, 8, 12, 20, 32, 36, 56, 68, 72] {
        let mut invalid = blob.clone();
        invalid[pos..pos + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(parse_virt(&invalid).is_none(), "byte {pos}");
    }
}

#[test]
fn rejects_another_console_and_overflowing_ram_span() {
    assert!(parse_virt(&dtb(512 << 20, UART_BASE + 4096)).is_none());
    assert!(parse_virt(&dtb(u64::MAX, UART_BASE)).is_none());
}

#[test]
fn checks_only_the_stage_one_16k_field() {
    for field in 0..16 {
        let register = (u64::MAX & !(0xf << 20)) | (field << 20);
        assert_eq!(supports_16k(register), field == 1 || field == 2);
    }
}

#[test]
fn rejects_reserve_map_entries_and_wrong_console_window() {
    let mut blob = dtb(512 << 20, UART_BASE);
    blob[40..48].copy_from_slice(&0x4800_0000u64.to_be_bytes());
    blob[48..56].copy_from_slice(&0x4000u64.to_be_bytes());
    assert!(
        parse_virt(&blob).is_none(),
        "firmware reservation must fail closed"
    );

    let mut blob = dtb(512 << 20, UART_BASE);
    let at = blob
        .windows(16)
        .position(|w| w[..8] == UART_BASE.to_be_bytes())
        .unwrap();
    blob[at + 8..at + 16].copy_from_slice(&0x2000u64.to_be_bytes());
    assert!(
        parse_virt(&blob).is_none(),
        "console window must match the board contract"
    );
}

const IMAGE: ImageSpans = ImageSpans {
    kernel: Span {
        start: 0x4020_0000,
        end: 0x4021_0000,
    },
    stack: Span {
        start: 0x4021_0000,
        end: 0x4023_0000,
    },
};
const CPU: CpuFeatures = CpuFeatures {
    midr: 0x0000_0000_000f_0510,
    mmfr0: 0x0000_1122_0010_1125,
    pfr0: 0x1,
};

fn facts(mib: u64) -> DtbFacts {
    DtbFacts {
        ram_bytes: mib << 20,
        dtb_bytes: 0x10_0000,
        console: Span {
            start: UART_BASE,
            end: UART_BASE + UART_LEN,
        },
    }
}

fn disjoint(info: &BootInfo) {
    let all = spans(info);
    let reserved = [
        info.dtb_reserved,
        info.kernel,
        info.stack,
        info.input,
        info.free,
    ];
    for (i, a) in reserved.iter().enumerate() {
        assert!(info.ram.contains(a));
        for b in &reserved[i + 1..] {
            assert!(!a.overlaps(b), "{a:?} {b:?}");
        }
    }
    assert!(!info.console.overlaps(&info.ram));
    assert_eq!(all.len(), 8);
}

#[test]
fn plans_disjoint_spans_and_free_frames_at_two_ram_sizes() {
    for mib in [256u64, 512] {
        let info = plan(&facts(mib), &IMAGE, 1, CPU).unwrap();
        disjoint(&info);
        assert_eq!(
            info.input,
            Span {
                start: INPUT_BASE,
                end: INPUT_BASE + PAGE
            }
        );
        assert_eq!(
            info.free,
            Span {
                start: INPUT_BASE + PAGE,
                end: RAM_BASE + (mib << 20)
            }
        );
        assert_eq!(info.page_shift, 14);
    }
}

#[test]
fn rejects_overlap_misalignment_overflow_and_small_ram() {
    let mut image = IMAGE;
    image.kernel.end = image.stack.start + PAGE;
    assert_eq!(plan(&facts(512), &image, 1, CPU), Err(LayoutError::Overlap));

    let mut image = IMAGE;
    image.stack.end = INPUT_BASE + PAGE;
    assert_eq!(plan(&facts(512), &image, 1, CPU), Err(LayoutError::Overlap));

    let mut image = IMAGE;
    image.kernel.start = 0x401f_c000; // reaches into the DTB window
    assert_eq!(plan(&facts(512), &image, 1, CPU), Err(LayoutError::Overlap));

    let mut image = IMAGE;
    image.kernel.end += 16;
    assert_eq!(
        plan(&facts(512), &image, 1, CPU),
        Err(LayoutError::Unaligned)
    );

    let mut image = IMAGE;
    image.stack = Span {
        start: 0x4023_0000,
        end: 0x4021_0000,
    };
    assert_eq!(
        plan(&facts(512), &image, 1, CPU),
        Err(LayoutError::Overflow)
    );

    // 16 MiB ends exactly at the input page, so the page is outside RAM.
    assert_eq!(
        plan(&facts(16), &IMAGE, 1, CPU),
        Err(LayoutError::OutsideRam)
    );
    let mut tiny = facts(16);
    tiny.ram_bytes += PAGE; // input page fits, no frame is left above it
    assert_eq!(plan(&tiny, &IMAGE, 1, CPU), Err(LayoutError::NoFreeFrames));

    let mut big = facts(512);
    big.dtb_bytes = DTB_CAP + 1;
    assert_eq!(plan(&big, &IMAGE, 1, CPU), Err(LayoutError::OutsideRam));

    let mut inside = facts(512);
    inside.console = Span {
        start: 0x4800_0000,
        end: 0x4800_1000,
    };
    assert_eq!(plan(&inside, &IMAGE, 1, CPU), Err(LayoutError::Overlap));

    let mut wrap = facts(512);
    wrap.ram_bytes = u64::MAX;
    assert_eq!(plan(&wrap, &IMAGE, 1, CPU), Err(LayoutError::Overflow));
}

#[test]
fn rejects_ram_beyond_the_physical_address_range() {
    let mut cpu = CPU;
    cpu.mmfr0 &= !0xf; // 32-bit PA: 4 GiB
    assert!(plan(&facts(512), &IMAGE, 1, cpu).is_ok());
    assert_eq!(
        plan(&facts(4 << 10), &IMAGE, 1, cpu),
        Err(LayoutError::AddressRange)
    );
    cpu.mmfr0 |= 0xf; // reserved encoding
    assert_eq!(
        plan(&facts(512), &IMAGE, 1, cpu),
        Err(LayoutError::AddressRange)
    );
}

#[test]
fn recognizes_only_pl011_identification() {
    let good = [0x11, 0x10, 0x14, 0x00, 0x0d, 0xf0, 0x05, 0xb1];
    assert!(is_pl011(good));
    assert!(is_pl011([0x11, 0x10, 0x34, 0x00, 0x0d, 0xf0, 0x05, 0xb1]));
    for i in 0..8 {
        let mut bad = good;
        bad[i] ^= 0x01;
        assert!(!is_pl011(bad), "byte {i}");
    }
    assert!(!is_pl011([0; 8]));
}

#[test]
fn record_matches_the_committed_vector() {
    let info = plan(&facts(512), &IMAGE, 1, CPU).unwrap();
    let input: [u8; 16] = core::array::from_fn(|i| (i as u8) * 17);
    let mut out = String::new();
    write_records(&info, &input, &mut out).unwrap();
    assert_eq!(out, include_str!("../vectors/record-host.txt"));
}
