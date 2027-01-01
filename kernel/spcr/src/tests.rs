use super::standin::{apply_loader, find_spcr, Blob, StandInError};
use super::*;

/// An original SPCR table: header, interface type, GAS, baud code 7.
fn spcr(rev: u8, len: usize, iface: u8, width: u8, access: u8, base: u64) -> Vec<u8> {
    let mut t = vec![0u8; len];
    t[..4].copy_from_slice(b"SPCR");
    t[4..8].copy_from_slice(&(len as u32).to_le_bytes());
    t[8] = rev;
    t[10..16].copy_from_slice(b"TIROL ");
    t[36] = iface;
    t[40] = 0; // system memory
    t[41] = width;
    t[43] = access;
    t[44..52].copy_from_slice(&base.to_le_bytes());
    t[52] = 0x08; // GIC interrupt
    t[54..58].copy_from_slice(&33u32.to_le_bytes());
    t[58] = 7;
    if len >= 80 {
        t[76..80].copy_from_slice(&24_000_000u32.to_le_bytes());
    }
    fix(&mut t);
    t
}

fn fix(t: &mut [u8]) {
    t[9] = 0;
    t[9] = 0u8.wrapping_sub(checksum(t));
}

fn pl011() -> Vec<u8> {
    spcr(2, 80, TYPE_PL011, 32, 3, 0x0900_0000)
}

#[test]
fn parses_pl011() {
    let c = parse(&pl011()).unwrap();
    assert_eq!(c.interface, Interface::Pl011);
    assert_eq!(c.base, 0x0900_0000);
    assert_eq!(c.baud, Some(115200));
    assert_eq!(c.gsiv, 33);
    assert_eq!(c.clock, None, "revision 2 has no clock field");
}

#[test]
fn parses_sbsa_revision_4_with_clock() {
    // Hypothetical SBSA console above RAM; not a captured Azure table.
    let c = parse(&spcr(4, 90, TYPE_SBSA, 32, 3, 0xeffe_c000)).unwrap();
    assert_eq!(c.interface, Interface::Sbsa);
    assert_eq!(c.clock, Some(24_000_000));
    let c = parse(&spcr(2, 80, TYPE_SBSA_32, 32, 0, 0xeffe_c000)).unwrap();
    assert_eq!(c.interface, Interface::Sbsa32);
}

#[test]
fn trailing_bytes_beyond_length_are_ignored() {
    let mut t = pl011();
    t.extend_from_slice(&[0xff; 16]);
    assert!(parse(&t).is_ok());
}

#[test]
fn refuses_other_interface_types() {
    for ty in [0x00u8, 0x01, 0x0f, 0x12, 0xff] {
        assert_eq!(
            parse(&spcr(2, 80, ty, 32, 3, 0x0900_0000)),
            Err(SpcrError::Interface(ty))
        );
    }
    assert_eq!(SpcrError::Interface(0).name(), "SPCR_INTERFACE");
}

#[test]
fn refuses_bad_checksum_signature_length() {
    let mut t = pl011();
    t[44] ^= 1;
    assert_eq!(parse(&t), Err(SpcrError::Checksum));
    let mut t = pl011();
    t[0] = b'X';
    assert_eq!(parse(&t), Err(SpcrError::Signature));
    assert_eq!(parse(&pl011()[..79]), Err(SpcrError::Length));
    assert_eq!(
        parse(&spcr(2, 72, TYPE_PL011, 32, 3, 0x0900_0000)),
        Err(SpcrError::Length)
    );
    let mut t = pl011();
    t[4..8].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
    assert_eq!(parse(&t), Err(SpcrError::Length));
    assert_eq!(parse(&[]), Err(SpcrError::Length));
}

#[test]
fn refuses_revision_0() {
    assert_eq!(
        parse(&spcr(0, 80, TYPE_PL011, 32, 3, 0x0900_0000)),
        Err(SpcrError::Revision(0))
    );
}

#[test]
fn refuses_io_space_and_bad_access() {
    let mut t = pl011();
    t[40] = 1;
    fix(&mut t);
    assert_eq!(parse(&t), Err(SpcrError::AddressSpace(1)));
    // SBSA needs 32-bit access.
    assert_eq!(
        parse(&spcr(2, 80, TYPE_SBSA, 8, 1, 0xeffe_c000)),
        Err(SpcrError::Access)
    );
    assert_eq!(
        parse(&spcr(2, 80, TYPE_PL011, 16, 2, 0x0900_0000)),
        Err(SpcrError::Access)
    );
    let mut t = pl011();
    t[42] = 8; // bit offset
    fix(&mut t);
    assert_eq!(parse(&t), Err(SpcrError::Access));
    // PL011 with byte access is accepted; the driver still uses 32-bit.
    assert!(parse(&spcr(2, 80, TYPE_PL011, 8, 1, 0x0900_0000)).is_ok());
}

#[test]
fn refuses_zero_unaligned_wrapping_base() {
    for base in [0u64, 0x0900_0002, u64::MAX - 3] {
        assert_eq!(
            parse(&spcr(2, 80, TYPE_PL011, 32, 3, base)),
            Err(SpcrError::Address(base))
        );
    }
}

#[test]
fn placement() {
    let ram = [Range {
        start: 0x4000_0000,
        end: 0x6000_0000,
    }];
    let c = parse(&pl011()).unwrap();
    assert_eq!(check_placement(&c, &ram), Ok(()));
    let inside = parse(&spcr(2, 80, TYPE_PL011, 32, 3, 0x4000_0000)).unwrap();
    assert_eq!(
        check_placement(&inside, &ram),
        Err(SpcrError::InRam(0x4000_0000))
    );
    // A window straddling the start of RAM also overlaps.
    let straddle = parse(&spcr(2, 80, TYPE_PL011, 32, 3, 0x3fff_f800)).unwrap();
    assert!(check_placement(&straddle, &ram).is_err());
    let after = parse(&spcr(2, 80, TYPE_PL011, 32, 3, 0x6000_0000)).unwrap();
    assert!(check_placement(&after, &ram).is_ok());
}

#[test]
fn pl011_ids() {
    let ok = [0x11, 0x10, 0x34, 0x00, 0x0d, 0xf0, 0x05, 0xb1];
    assert!(is_pl011(ok));
    let rtc = [0x31, 0x10, 0x04, 0x00, 0x0d, 0xf0, 0x05, 0xb1];
    assert!(!is_pl011(rtc));
    assert!(!is_pl011([0; 8]));
}

#[test]
fn uart_writes_dr_with_32_bit_stores() {
    // Fake register file: FR reads zero (FIFO not full), DR records the last byte.
    let mut regs = [0u32; 1024];
    let mut u = unsafe { Uart::at(regs.as_mut_ptr() as u64) };
    core::fmt::Write::write_str(&mut u, "AZ").unwrap();
    assert_eq!(regs[0], u32::from(b'Z'));
    assert_eq!(regs[(REG_FR / 4) as usize], 0);
}

// --- stand-in loader -------------------------------------------------------

fn cmd_pointer(dst: &str, src: &str, offset: u32, size: u8) -> [u8; 128] {
    let mut c = [0u8; 128];
    c[0] = 2;
    c[4..4 + dst.len()].copy_from_slice(dst.as_bytes());
    c[60..60 + src.len()].copy_from_slice(src.as_bytes());
    c[116..120].copy_from_slice(&offset.to_le_bytes());
    c[120] = size;
    c
}

fn cmd_checksum(file: &str, offset: u32, start: u32, len: u32) -> [u8; 128] {
    let mut c = [0u8; 128];
    c[0] = 3;
    c[4..4 + file.len()].copy_from_slice(file.as_bytes());
    c[60..64].copy_from_slice(&offset.to_le_bytes());
    c[64..68].copy_from_slice(&start.to_le_bytes());
    c[68..72].copy_from_slice(&len.to_le_bytes());
    c
}

fn header(sig: &[u8; 4], len: usize) -> Vec<u8> {
    let mut t = vec![0u8; len];
    t[..4].copy_from_slice(sig);
    t[4..8].copy_from_slice(&(len as u32).to_le_bytes());
    t[8] = 1;
    t
}

/// QEMU-shaped blobs: tables = [DSDT-ish filler][SPCR][XSDT -> filler, SPCR],
/// with unpatched offsets and zero checksums, and the matching loader script.
fn qemu_like(spcr_table: &[u8]) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut tables = header(b"DSDT", 40);
    let spcr_off = tables.len();
    let mut s = spcr_table.to_vec();
    s[9] = 0;
    tables.extend_from_slice(&s);
    let xsdt_off = tables.len();
    let mut x = header(b"XSDT", 36 + 16);
    x[36..44].copy_from_slice(&0u64.to_le_bytes());
    x[44..52].copy_from_slice(&(spcr_off as u64).to_le_bytes());
    tables.extend_from_slice(&x);
    let mut rsdp = vec![0u8; 36];
    rsdp[..8].copy_from_slice(b"RSD PTR ");
    rsdp[15] = 2;
    rsdp[20..24].copy_from_slice(&36u32.to_le_bytes());
    rsdp[24..32].copy_from_slice(&(xsdt_off as u64).to_le_bytes());
    let mut script = Vec::new();
    let mut alloc = [0u8; 128];
    alloc[0] = 1;
    alloc[4..19].copy_from_slice(b"etc/acpi/tables");
    script.extend_from_slice(&alloc);
    script.extend_from_slice(&cmd_checksum("etc/acpi/tables", 9, 0, 40));
    script.extend_from_slice(&cmd_checksum(
        "etc/acpi/tables",
        spcr_off as u32 + 9,
        spcr_off as u32,
        s.len() as u32,
    ));
    script.extend_from_slice(&cmd_pointer(
        "etc/acpi/tables",
        "etc/acpi/tables",
        xsdt_off as u32 + 36,
        8,
    ));
    script.extend_from_slice(&cmd_pointer(
        "etc/acpi/tables",
        "etc/acpi/tables",
        xsdt_off as u32 + 44,
        8,
    ));
    script.extend_from_slice(&cmd_checksum(
        "etc/acpi/tables",
        xsdt_off as u32 + 9,
        xsdt_off as u32,
        52,
    ));
    script.extend_from_slice(&cmd_pointer("etc/acpi/rsdp", "etc/acpi/tables", 24, 8));
    script.extend_from_slice(&cmd_checksum("etc/acpi/rsdp", 8, 0, 20));
    script.extend_from_slice(&cmd_checksum("etc/acpi/rsdp", 32, 0, 36));
    script.extend_from_slice(&[0u8; 128]); // padding
    (rsdp, tables, script)
}

fn run(rsdp: &mut [u8], tables: &mut [u8], script: &[u8]) -> Result<(u64, Console), StandInError> {
    let mut blobs = [
        Blob {
            name: b"etc/acpi/rsdp",
            addr: 0x4800_0000,
            data: rsdp,
        },
        Blob {
            name: b"etc/acpi/tables",
            addr: 0x4810_0000,
            data: tables,
        },
    ];
    apply_loader(script, &mut blobs)?;
    let (addr, t) = find_spcr(&blobs, 0)?;
    Ok((addr, parse(t).map_err(StandInError::Table)?))
}

#[test]
fn standin_walks_rsdp_xsdt_to_spcr() {
    let (mut r, mut t, s) = qemu_like(&pl011());
    let (addr, c) = run(&mut r, &mut t, &s).unwrap();
    assert_eq!(addr, 0x4810_0000 + 40);
    assert_eq!(c.base, 0x0900_0000);
}

#[test]
fn standin_without_loader_fails_checksum() {
    // Skipping the firmware's loader step leaves offsets and zero checksums.
    let (mut r, mut t, _) = qemu_like(&pl011());
    assert_eq!(run(&mut r, &mut t, &[]).unwrap_err(), StandInError::Rsdp);
}

#[test]
fn standin_refusals() {
    let (mut r, mut t, s) = qemu_like(&pl011());
    assert_eq!(
        run(&mut r, &mut t, &s[..100]).unwrap_err(),
        StandInError::LoaderRange
    );
    let mut bad = s.clone();
    bad[4] = b'x'; // ALLOCATE of an unknown file
    let (mut r, mut t, _) = qemu_like(&pl011());
    assert_eq!(
        run(&mut r, &mut t, &bad).unwrap_err(),
        StandInError::LoaderFile
    );
    let mut wp = [0u8; 128];
    wp[0] = 4;
    let (mut r, mut t, _) = qemu_like(&pl011());
    assert_eq!(
        run(&mut r, &mut t, &wp).unwrap_err(),
        StandInError::LoaderCommand(4)
    );
    // An XSDT entry pointing outside the blobs is named, not dereferenced.
    let (mut r, mut t, s) = qemu_like(&pl011());
    let x = t.len() - 16;
    t[x + 8..x + 16].copy_from_slice(&0x1000_0000u64.to_le_bytes());
    assert!(matches!(
        run(&mut r, &mut t, &s).unwrap_err(),
        StandInError::Pointer(_)
    ));
    // A wrong interface type surfaces as the SPCR error name.
    let (mut r, mut t, s) = qemu_like(&spcr(2, 80, 0x00, 32, 3, 0x0900_0000));
    let e = run(&mut r, &mut t, &s).unwrap_err();
    assert_eq!(e, StandInError::Table(SpcrError::Interface(0)));
    assert_eq!(e.name(), "SPCR_INTERFACE");
}
