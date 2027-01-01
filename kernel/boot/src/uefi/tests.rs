//! Host tests for the AZ02 block checks. A fake physical memory holds a
//! block, its map, a system table and an RSDP built here from the UEFI and
//! ACPI layouts; every check is hit by one targeted corruption.

use super::*;
use std::{vec, vec::Vec};

const BASE: u64 = RAM_BASE;
const BLOCK: u64 = 0x4030_0000;
const RSDP_AT: u64 = 0x4030_1018;
const ST_AT: u64 = 0x4030_2018;
const RAM_END: u64 = 0x6000_0000;
const KERNEL: Span = Span {
    start: 0x4020_0000,
    end: 0x4023_8000,
};
// CurrentEL-independent ID_AA64MMFR0_EL1 with PARange = 48 bits.
const MMFR0: u64 = 0x0010_0005;

struct Mem {
    bytes: Vec<u8>,
}

impl Phys for Mem {
    fn read(&self, addr: u64, len: usize) -> Option<&[u8]> {
        let off = usize::try_from(addr.checked_sub(BASE)?).ok()?;
        self.bytes.get(off..)?.get(..len)
    }
}

impl Mem {
    fn at(&mut self, addr: u64) -> &mut [u8] {
        &mut self.bytes[(addr - BASE) as usize..]
    }
    fn put64(&mut self, addr: u64, v: u64) {
        self.at(addr)[..8].copy_from_slice(&v.to_le_bytes());
    }
    fn put32(&mut self, addr: u64, v: u32) {
        self.at(addr)[..4].copy_from_slice(&v.to_le_bytes());
    }
    /// Recompute the system table CRC after an edit.
    fn reseal_st(&mut self) {
        self.put32(ST_AT + 16, 0);
        let crc = header_crc(&self.at(ST_AT)[..120]);
        self.put32(ST_AT + 16, crc);
    }
    fn reseal_rsdp(&mut self) {
        let r = self.at(RSDP_AT);
        r[8] = 0;
        r[8] = 0u8.wrapping_sub(sum8(&r[..20]));
        r[32] = 0;
        r[32] = 0u8.wrapping_sub(sum8(&r[..36]));
    }
}

const MAP: [(u32, u64, u64); 8] = [
    (ty::CONVENTIONAL, 0x4000_0000, 0x4020_0000),
    (ty::LOADER_CODE, 0x4020_0000, 0x4023_8000),
    (ty::CONVENTIONAL, 0x4023_8000, 0x4030_0000),
    (ty::LOADER_DATA, 0x4030_0000, 0x4030_1000),
    (ty::ACPI_RECLAIM, 0x4030_1000, 0x4030_2000),
    (ty::RUNTIME_DATA, 0x4030_2000, 0x4030_3000),
    (ty::BOOT_DATA, 0x4030_3000, 0x4100_0000),
    (ty::CONVENTIONAL, 0x4100_0000, RAM_END),
];
const DESC: u64 = 48;

fn header(map_len: u64) -> tirol_uefi_handoff::BootInfo {
    tirol_uefi_handoff::BootInfo {
        magic: tirol_uefi_handoff::MAGIC,
        version: 0,
        header_len: tirol_uefi_handoff::HEADER_LEN as u32,
        block_len: 0x1000,
        system_table: ST_AT,
        rsdp: RSDP_AT,
        dtb: 0,
        map: BLOCK + 120,
        map_len,
        desc_size: DESC,
        desc_version: 1,
        flags: tirol_uefi_handoff::FLAG_EBS_DONE,
        map_key: 0x7a5,
        kernel_start: KERNEL.start,
        kernel_end: KERNEL.end,
        entry: KERNEL.start,
        stub_el: 1,
        ebs_attempts: 1,
    }
}

/// A block in its producer's encoding (AZ02's `encode_header`, a
/// dev-dependency only), so both sides agree on every offset.
fn good() -> Mem {
    let mut m = Mem {
        bytes: vec![0; (0x4030_3000 - BASE) as usize],
    };
    let mut head = [0u8; tirol_uefi_handoff::HEADER_LEN];
    tirol_uefi_handoff::encode_header(&header(MAP.len() as u64 * DESC), &mut head);
    m.at(BLOCK)[..head.len()].copy_from_slice(&head);
    for (i, (kind, start, end)) in MAP.iter().enumerate() {
        let d = BLOCK + 120 + i as u64 * DESC;
        m.put32(d, *kind);
        m.put64(d + 8, *start);
        m.put64(d + 24, (end - start) / EFI_PAGE);
        m.put64(d + 32, 0x8);
    }
    m.at(ST_AT)[..8].copy_from_slice(b"IBI SYST");
    m.put32(ST_AT + 8, 0x0002_0046);
    m.put32(ST_AT + 12, 120);
    m.put64(ST_AT + 88, 0x4030_2800); // RuntimeServices stays
    m.reseal_st();
    let r = m.at(RSDP_AT);
    r[..8].copy_from_slice(b"RSD PTR ");
    r[9..15].copy_from_slice(b"TIROL ");
    r[15] = 2;
    r[20..24].copy_from_slice(&36u32.to_le_bytes());
    r[24..32].copy_from_slice(&0x4030_1f18u64.to_le_bytes());
    m.reseal_rsdp();
    m
}

fn image() -> ImageSpans {
    ImageSpans {
        kernel: Span {
            start: 0x4020_0000,
            end: 0x4021_8000,
        },
        stack: Span {
            start: 0x4021_8000,
            end: 0x4023_8000,
        },
    }
}

const CPU: CpuFeatures = CpuFeatures {
    midr: 0,
    mmfr0: MMFR0 | (1 << 20),
    pfr0: 0,
};

fn err(m: &Mem) -> UefiError {
    accept(BLOCK, m, MMFR0).unwrap_err()
}

#[test]
fn producer_layout_matches() {
    assert_eq!(tirol_uefi_handoff::HEADER_LEN, HEADER_LEN);
    assert_eq!(tirol_uefi_handoff::MAGIC.to_le_bytes(), MAGIC);
}

#[test]
fn accepts_a_fresh_block_and_plans_from_its_map() {
    let m = good();
    let h = accept(BLOCK, &m, MMFR0).unwrap();
    assert_eq!(h.rsdp, RSDP_AT);
    assert_eq!((h.rsdp_revision, h.xsdt), (2, 0x4030_1f18));
    assert_eq!(h.system_table, ST_AT);
    assert_eq!(h.block, Span::new(BLOCK, 0x1000).unwrap());
    assert_eq!(h.ram, Span::new(RAM_BASE, RAM_END - RAM_BASE).unwrap());
    assert_eq!((h.desc_count, h.fdt, h.map_key), (MAP.len(), 0, 0x7a5));
    let map = h.memory_map(&m).unwrap();
    assert_eq!(map.iter().count(), MAP.len());
    let info = plan_uefi(&h, &map, &image(), 1, CPU).unwrap();
    assert_eq!(info.dtb, h.block);
    assert_eq!(info.dtb_reserved, Span::new(BLOCK, PAGE).unwrap());
    assert_eq!(
        info.free,
        Span {
            start: INPUT_BASE + PAGE,
            end: RAM_END
        }
    );
    assert_eq!(info.console, Span::new(UART_BASE, UART_LEN).unwrap());
    let mut out = std::string::String::new();
    write_records(&h, &mut out).unwrap();
    assert!(out.contains("TIROL UEFI RSDP 0x40301018 rev=2 rsdt=0x0 xsdt=0x40301f18\n"));
}

#[test]
fn zero_and_dtb_pointers_keep_the_a01_path() {
    assert_eq!(source(0), Source::Dtb);
    assert_eq!(source(RAM_BASE), Source::Dtb);
    assert_eq!(source(BLOCK), Source::Uefi(BLOCK));
}

#[test]
fn rejects_bad_pointers() {
    let m = good();
    for p in [BLOCK + 8, 0x1000, 1 << 48] {
        assert_eq!(accept(p, &m, MMFR0), Err(UefiError::Pointer), "{p:#x}");
    }
    // A pointer into RAM the fake cannot read: header unreadable.
    assert_eq!(accept(0x5000_0000, &m, MMFR0), Err(UefiError::Header));
}

#[test]
fn wrong_magic_is_not_trusted() {
    for i in 0..8 {
        let mut m = good();
        m.at(BLOCK)[i] ^= 0x20;
        assert_eq!(err(&m), UefiError::Magic, "byte {i}");
    }
}

#[test]
fn rejects_header_fields() {
    let cases: [(u64, u64, u8, UefiError); 8] = [
        (8, 1, 4, UefiError::Version),
        (12, 112, 4, UefiError::Header),
        (12, 124, 4, UefiError::Header),
        (16, 0x1800, 8, UefiError::Block),
        (16, 32 << 20, 8, UefiError::Block),
        (64, 32, 8, UefiError::Map),
        (72, 2, 4, UefiError::Map),
        (56, 0x1000, 8, UefiError::Map),
    ];
    for (off, v, size, want) in cases {
        let mut m = good();
        if size == 4 {
            m.put32(BLOCK + off, v as u32);
        } else {
            m.put64(BLOCK + off, v);
        }
        assert_eq!(err(&m), want, "offset {off} = {v:#x}");
    }
    let mut m = good();
    m.put64(BLOCK + 48, BLOCK + 8); // map overlaps the header
    assert_eq!(err(&m), UefiError::Map);
}

#[test]
fn rejects_bad_descriptors() {
    let d = |i: u64| BLOCK + 120 + i * DESC;
    let mut m = good();
    m.put32(d(0), 16);
    assert_eq!(err(&m), UefiError::Descriptor, "unknown type");
    let mut m = good();
    m.put64(d(0) + 8, 0x4000_0800);
    assert_eq!(err(&m), UefiError::Descriptor, "unaligned");
    let mut m = good();
    m.put64(d(0) + 24, 0);
    assert_eq!(err(&m), UefiError::Descriptor, "empty");
    let mut m = good();
    m.put64(d(0) + 24, u64::MAX / 2);
    assert_eq!(err(&m), UefiError::Descriptor, "wraps");
    let mut m = good();
    m.put64(d(2) + 8, 0x4022_0000);
    assert_eq!(err(&m), UefiError::Descriptor, "overlap");
}

#[test]
fn stale_map_is_caught() {
    let d = |i: u64| BLOCK + 120 + i * DESC;
    let mut m = good();
    m.put32(d(3), ty::CONVENTIONAL); // map taken before the block existed
    assert_eq!(err(&m), UefiError::StaleMap);
    let mut m = good();
    m.put32(d(1), ty::CONVENTIONAL); // before the kernel pages were allocated
    assert_eq!(err(&m), UefiError::StaleMap);
    let mut m = good();
    m.put32(BLOCK + 76, 0);
    assert_eq!(err(&m), UefiError::NoEbsFlag);
}

#[test]
fn system_table_crc_and_boot_services_are_checked() {
    let mut m = good();
    m.at(ST_AT + 32)[0] ^= 0x20; // wrong checksum
    assert_eq!(err(&m), UefiError::SystemTable);
    let mut m = good();
    m.at(ST_AT)[0] = b'X';
    m.reseal_st();
    assert_eq!(err(&m), UefiError::SystemTable, "signature");
    for field in ST_GONE {
        let mut m = good();
        m.put64(ST_AT + field as u64, 0x4030_2a00);
        m.reseal_st();
        assert_eq!(err(&m), UefiError::BootServicesLive, "offset {field}");
    }
    let mut m = good();
    m.put64(BLOCK + 24, 0x4030_0f00); // system table inside loader data
    assert_eq!(err(&m), UefiError::SystemTable);
}

#[test]
fn rsdp_checksums_and_home_are_checked() {
    let mut m = good();
    m.at(RSDP_AT + 9)[0] ^= 0x20; // 20-byte checksum
    assert_eq!(err(&m), UefiError::Rsdp);
    let mut m = good();
    m.at(RSDP_AT + 24)[0] ^= 0x20; // only the extended checksum covers XSDT
    assert_eq!(err(&m), UefiError::Rsdp);
    let mut m = good();
    m.at(RSDP_AT)[0] = b'X';
    m.reseal_rsdp();
    assert_eq!(err(&m), UefiError::Rsdp, "signature");
    let mut m = good();
    m.put64(BLOCK + 32, 0);
    assert_eq!(err(&m), UefiError::NoRsdp);
    let mut m = good();
    m.put64(BLOCK + 32, 0x4020_0000); // inside the kernel, not ACPI memory
    assert_eq!(err(&m), UefiError::Rsdp);
}

#[test]
fn every_truncated_header_fails_closed() {
    let m = good();
    let full = m.read(BLOCK, HEADER_LEN).unwrap().to_vec();
    for len in 0..HEADER_LEN {
        struct Short<'a>(&'a [u8]);
        impl Phys for Short<'_> {
            fn read(&self, addr: u64, len: usize) -> Option<&[u8]> {
                (addr == BLOCK).then_some(())?;
                self.0.get(..len)
            }
        }
        assert!(accept(BLOCK, &Short(&full[..len]), MMFR0).is_err());
    }
}

#[test]
fn plan_checks_image_input_and_free_memory() {
    let m = good();
    let h = accept(BLOCK, &m, MMFR0).unwrap();
    let map = h.memory_map(&m).unwrap();
    let mut img = image();
    img.stack.end += PAGE;
    assert_eq!(
        plan_uefi(&h, &map, &img, 1, CPU),
        Err(UefiError::Kernel),
        "stack beyond the loaded pages"
    );

    let mut m2 = good();
    m2.put32(BLOCK + 120 + 7 * DESC, ty::RUNTIME_DATA);
    let h2 = accept(BLOCK, &m2, MMFR0).unwrap();
    let map2 = h2.memory_map(&m2).unwrap();
    assert_eq!(
        plan_uefi(&h2, &map2, &image(), 1, CPU),
        Err(UefiError::Input),
        "input page owned by firmware"
    );

    // The longest run skips reserved spans and non-usable memory.
    let reserved = [Span::new(0x4800_0000, PAGE).unwrap()];
    let ram = h.ram;
    assert_eq!(
        longest_free(&map, ram, &reserved),
        Span {
            start: 0x4800_4000,
            end: RAM_END
        }
    );
    // PARange 32 bits still reaches 0x60000000; an unknown PARange does not.
    let mut cpu = CPU;
    cpu.mmfr0 |= 0xf;
    assert_eq!(
        plan_uefi(&h, &map, &image(), 1, cpu),
        Err(UefiError::Layout(LayoutError::AddressRange))
    );
}
