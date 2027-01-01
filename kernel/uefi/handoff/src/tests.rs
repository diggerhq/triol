extern crate std;
use super::*;
use std::vec::Vec;

const STRIDE: usize = 48; // what EDK2 reports

fn desc(ty: u32, start: u64, pages: u64) -> [u8; STRIDE] {
    let mut d = [0u8; STRIDE];
    d[0..4].copy_from_slice(&ty.to_le_bytes());
    d[8..16].copy_from_slice(&start.to_le_bytes());
    d[16..24].copy_from_slice(&start.to_le_bytes());
    d[24..32].copy_from_slice(&pages.to_le_bytes());
    d[32..40].copy_from_slice(&0xfu64.to_le_bytes());
    d
}

fn map(ds: &[(u32, u64, u64)]) -> Vec<u8> {
    ds.iter().flat_map(|&(t, s, p)| desc(t, s, p)).collect()
}

#[test]
fn header_layout_is_pinned() {
    assert_eq!(HEADER_LEN, 120);
    let i = BootInfo {
        magic: MAGIC,
        version: 0,
        header_len: 120,
        block_len: 0x2000,
        system_table: 0x5fff_0018,
        rsdp: 0x5c00_0018,
        dtb: 0,
        map: 0x4700_0078,
        map_len: 48 * 3,
        desc_size: 48,
        desc_version: 1,
        flags: FLAG_EBS_DONE,
        map_key: 0x1234,
        kernel_start: 0x4020_0000,
        kernel_end: 0x4024_0000,
        entry: 0x4020_0000,
        stub_el: 1,
        ebs_attempts: 1,
    };
    let mut enc = [0u8; HEADER_LEN];
    encode_header(&i, &mut enc);
    // The in-memory repr(C) struct is exactly the documented byte layout.
    let raw: [u8; HEADER_LEN] = unsafe { core::mem::transmute(i) };
    assert_eq!(enc, raw);
    assert_eq!(&enc[..8], b"TIROLUEF");
    assert_eq!(parse_header(&enc), Ok(i));
    let mut bad = enc;
    bad[0] ^= 1;
    assert_eq!(parse_header(&bad), Err(Error::Magic));
    let mut bad = enc;
    bad[8] = 1;
    assert_eq!(parse_header(&bad), Err(Error::Version));
    let mut bad = enc;
    bad[12] = 112;
    assert_eq!(parse_header(&bad), Err(Error::Header));
    assert_eq!(parse_header(&enc[..100]), Err(Error::Header));
}

#[test]
fn map_shape() {
    use mem_type::*;
    let good = map(&[
        (CONVENTIONAL, 0x4000_0000, 0x200),
        (LOADER_DATA, 0x4020_0000, 0x40),
        (MMIO, 0x0900_0000, 1),
    ]);
    let m = Map::new(&good, 48).unwrap();
    assert_eq!(m.len(), 3);
    let s = m.summary();
    assert_eq!(
        (s.count, s.ram_pages, s.conventional_pages, s.loader_pages),
        (3, 0x240, 0x200, 0x40)
    );
    assert_eq!(Map::new(&good, 44).err(), Some(Error::DescSize));
    assert_eq!(Map::new(&good, 32).err(), Some(Error::DescSize));
    assert_eq!(Map::new(&good[..100], 48).err(), Some(Error::MapLen));
    assert_eq!(Map::new(&[], 48).err(), Some(Error::MapEmpty));
    let overlap = map(&[
        (CONVENTIONAL, 0x4000_0000, 0x201),
        (LOADER_DATA, 0x4020_0000, 0x40),
    ]);
    assert_eq!(Map::new(&overlap, 48).err(), Some(Error::Overlap));
    assert_eq!(
        Map::new(&map(&[(CONVENTIONAL, 0x4000_0800, 1)]), 48).err(),
        Some(Error::Unaligned)
    );
    assert_eq!(
        Map::new(&map(&[(CONVENTIONAL, 0x4000_0000, 0)]), 48).err(),
        Some(Error::Unaligned)
    );
    assert_eq!(
        Map::new(&map(&[(16, 0x4000_0000, 1)]), 48).err(),
        Some(Error::MemType)
    );
    assert_eq!(
        Map::new(&map(&[(CONVENTIONAL, 0xffff_ffff_ffff_f000, 2)]), 48).err(),
        Some(Error::Overflow)
    );
    // Digest depends on order and content.
    let swapped = map(&[
        (LOADER_DATA, 0x4020_0000, 0x40),
        (CONVENTIONAL, 0x4000_0000, 0x200),
        (MMIO, 0x0900_0000, 1),
    ]);
    assert_ne!(Map::new(&swapped, 48).unwrap().summary().digest, s.digest);
}

#[test]
fn covers_spans_adjacent_descriptors() {
    use mem_type::*;
    let b = map(&[
        (LOADER_CODE, 0x4020_0000, 4),
        (LOADER_DATA, 0x4020_4000, 4),
        (CONVENTIONAL, 0x4020_8000, 4),
    ]);
    let m = Map::new(&b, 48).unwrap();
    let l = [LOADER_CODE, LOADER_DATA];
    assert!(m.covers(0x4020_0000, 0x4020_8000, &l));
    assert!(!m.covers(0x4020_0000, 0x4020_9000, &l));
    assert!(!m.covers(0x401f_f000, 0x4020_1000, &l));
}

fn block_with(
    map_descs: &[(u32, u64, u64)],
    block_addr: u64,
    kernel: (u64, u64),
) -> (BootInfo, Vec<u8>) {
    let m = map(map_descs);
    let i = BootInfo {
        magic: MAGIC,
        version: 0,
        header_len: HEADER_LEN as u32,
        block_len: 0x1000,
        map: block_addr + HEADER_LEN as u64,
        map_len: m.len() as u64,
        desc_size: 48,
        desc_version: 1,
        flags: FLAG_EBS_DONE,
        kernel_start: kernel.0,
        kernel_end: kernel.1,
        ..Default::default()
    };
    let mut hdr = [0u8; HEADER_LEN];
    encode_header(&i, &mut hdr);
    let mut b = hdr.to_vec();
    b.extend_from_slice(&m);
    b.resize(0x1000, 0);
    (i, b)
}

#[test]
fn stale_map_is_detected() {
    use mem_type::*;
    let fresh = [
        (LOADER_DATA, 0x4020_0000, 0x40),
        (LOADER_DATA, 0x5000_0000, 1),
        (CONVENTIONAL, 0x5000_1000, 10),
    ];
    let (i, b) = block_with(&fresh, 0x5000_0000, (0x4020_0000, 0x4024_0000));
    assert!(check_block(&i, &b, 0x5000_0000).is_ok());
    // The block's page was allocated after the map was taken: still conventional.
    let stale = [
        (LOADER_DATA, 0x4020_0000, 0x40),
        (CONVENTIONAL, 0x5000_0000, 11),
    ];
    let (i, b) = block_with(&stale, 0x5000_0000, (0x4020_0000, 0x4024_0000));
    assert_eq!(
        check_block(&i, &b, 0x5000_0000).err(),
        Some(Error::StaleMap)
    );
    // Kernel pages missing from the map.
    let (i, b) = block_with(&fresh, 0x5000_0000, (0x4020_0000, 0x4025_0000));
    assert_eq!(
        check_block(&i, &b, 0x5000_0000).err(),
        Some(Error::StaleMap)
    );
    // Map pointer outside the block.
    let (mut i, b) = block_with(&fresh, 0x5000_0000, (0x4020_0000, 0x4024_0000));
    i.map = 0x5000_0000;
    assert_eq!(check_block(&i, &b, 0x5000_0000).err(), Some(Error::MapLen));
}

fn system_table(boot_services: u64, con_out: u64) -> Vec<u8> {
    let mut t = std::vec![0u8; 120];
    t[0..8].copy_from_slice(&ST_SIGNATURE.to_le_bytes());
    t[8..12].copy_from_slice(&0x0002_0046u32.to_le_bytes());
    t[12..16].copy_from_slice(&120u32.to_le_bytes());
    t[64..72].copy_from_slice(&con_out.to_le_bytes());
    t[96..104].copy_from_slice(&boot_services.to_le_bytes());
    let c = crc32(&t);
    t[16..20].copy_from_slice(&c.to_le_bytes());
    t
}

#[test]
fn crc32_known_value() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
}

#[test]
fn system_table_after_exit_boot_services() {
    let ok = system_table(0, 0);
    assert_eq!(check_system_table(&ok).unwrap().revision, 0x0002_0046);
    assert_eq!(
        check_system_table(&system_table(0x5fe0_0000, 0)).err(),
        Some(Error::BootServicesLive)
    );
    assert_eq!(
        check_system_table(&system_table(0, 0x5fe0_1000)).err(),
        Some(Error::BootServicesLive)
    );
    let mut bad_crc = ok.clone();
    bad_crc[30] = 1;
    assert_eq!(check_system_table(&bad_crc).err(), Some(Error::SystemTable));
    let mut bad_sig = ok.clone();
    bad_sig[0] = 0;
    assert_eq!(check_system_table(&bad_sig).err(), Some(Error::SystemTable));
    assert_eq!(
        check_system_table(&ok[..100]).err(),
        Some(Error::SystemTable)
    );
}

fn rsdp(rev: u8) -> Vec<u8> {
    let mut r = std::vec![0u8; 36];
    r[..8].copy_from_slice(b"RSD PTR ");
    r[9..15].copy_from_slice(b"BOCHS ");
    r[15] = rev;
    r[16..20].copy_from_slice(&0x5c00_0000u32.to_le_bytes());
    r[20..24].copy_from_slice(&36u32.to_le_bytes());
    r[24..32].copy_from_slice(&0x5c00_1000u64.to_le_bytes());
    let s = r[..20].iter().fold(0u8, |a, x| a.wrapping_add(*x));
    r[8] = 0u8.wrapping_sub(s);
    let s = r.iter().fold(0u8, |a, x| a.wrapping_add(*x));
    r[32] = 0u8.wrapping_sub(s);
    r
}

#[test]
fn rsdp_checks() {
    let r = check_rsdp(&rsdp(2)).unwrap();
    assert_eq!((r.revision, &r.oem, r.xsdt), (2, b"BOCHS ", 0x5c00_1000));
    let mut bad = rsdp(2);
    bad[30] ^= 1; // breaks only the extended checksum
    assert_eq!(check_rsdp(&bad).err(), Some(Error::Rsdp));
    let mut bad = rsdp(2);
    bad[10] ^= 1;
    assert_eq!(check_rsdp(&bad).err(), Some(Error::Rsdp));
    let mut bad = rsdp(2);
    bad[0] = b'X';
    assert_eq!(check_rsdp(&bad).err(), Some(Error::Rsdp));
    assert_eq!(check_rsdp(&rsdp(2)[..30]).err(), Some(Error::Rsdp));
}

#[test]
fn table_selection() {
    let e = [
        (guid::ACPI_10, 0x10),
        (guid::DTB, 0x30),
        (guid::ACPI_20, 0x20),
    ];
    assert_eq!(pick_tables(e.into_iter()), (0x20, 0x30));
    assert_eq!(pick_tables([(guid::ACPI_10, 0x10)].into_iter()), (0x10, 0));
    assert_eq!(pick_tables([].into_iter()), (0, 0));
    // Byte form of a well-known GUID: 8868e871-e4f1-11d3-bc22-0080c73c8881.
    assert_eq!(guid::ACPI_20[..4], [0x71, 0xe8, 0x68, 0x88]);
}

fn elf(phdrs: &[(u32, u64, u64, u64, u64)], entry: u64) -> Vec<u8> {
    let mut f = std::vec![0u8; 64 + 56 * phdrs.len()];
    f[..4].copy_from_slice(b"\x7fELF");
    f[4] = 2;
    f[5] = 1;
    f[16..18].copy_from_slice(&2u16.to_le_bytes());
    f[18..20].copy_from_slice(&183u16.to_le_bytes());
    f[24..32].copy_from_slice(&entry.to_le_bytes());
    f[32..40].copy_from_slice(&64u64.to_le_bytes());
    f[54..56].copy_from_slice(&56u16.to_le_bytes());
    f[56..58].copy_from_slice(&(phdrs.len() as u16).to_le_bytes());
    for (i, &(ty, off, paddr, filesz, memsz)) in phdrs.iter().enumerate() {
        let o = 64 + 56 * i;
        f[o..o + 4].copy_from_slice(&ty.to_le_bytes());
        f[o + 8..o + 16].copy_from_slice(&off.to_le_bytes());
        f[o + 16..o + 24].copy_from_slice(&paddr.to_le_bytes());
        f[o + 24..o + 32].copy_from_slice(&paddr.to_le_bytes());
        f[o + 32..o + 40].copy_from_slice(&filesz.to_le_bytes());
        f[o + 40..o + 48].copy_from_slice(&memsz.to_le_bytes());
    }
    f.resize(0x400, 0);
    f
}

#[test]
fn elf_plan() {
    let f = elf(
        &[
            (1, 0x100, 0x4020_0000, 0x100, 0x100),
            (6, 0, 0, 0, 0),
            (1, 0x200, 0x4020_4000, 0x10, 0x2_4000),
        ],
        0x4020_0000,
    );
    let p = plan_elf(&f).unwrap();
    assert_eq!(
        (p.count, p.start, p.end, p.entry),
        (2, 0x4020_0000, 0x4022_8000, 0x4020_0000)
    );
    // Entry outside every segment.
    assert_eq!(
        plan_elf(&elf(&[(1, 0x100, 0x4020_0000, 0x100, 0x100)], 0x5000_0000)).err(),
        Some(Error::Elf)
    );
    // File range past EOF.
    assert_eq!(
        plan_elf(&elf(&[(1, 0x300, 0x4020_0000, 0x200, 0x200)], 0x4020_0000)).err(),
        Some(Error::Elf)
    );
    // filesz > memsz.
    assert_eq!(
        plan_elf(&elf(&[(1, 0x100, 0x4020_0000, 0x200, 0x100)], 0x4020_0000)).err(),
        Some(Error::Elf)
    );
    // Overlapping segments.
    let o = elf(
        &[
            (1, 0x100, 0x4020_0000, 0x100, 0x2000),
            (1, 0x100, 0x4020_1000, 0x100, 0x100),
        ],
        0x4020_0000,
    );
    assert_eq!(plan_elf(&o).err(), Some(Error::Elf));
    // Wrong machine.
    let mut m = f.clone();
    m[18] = 62;
    assert_eq!(plan_elf(&m).err(), Some(Error::Elf));
    assert_eq!(plan_elf(&f[..40]).err(), Some(Error::Elf));
}
