use super::*;
use std::collections::HashMap;
use tirol_acpi::{spcr, sum8, SPCR_SBSA};

const PL011_IDS: [u32; 8] = [0x11, 0x10, 0x34, 0x00, 0x0d, 0xf0, 0x05, 0xb1];
const RTC_IDS: [u32; 8] = [0x31, 0x10, 0x04, 0x00, 0x0d, 0xf0, 0x05, 0xb1];
const RAM: [(u64, u64); 1] = [(0x4000_0000, 0x6000_0000)];

/// A checksummed revision-2 SPCR table as QEMU virt builds it.
fn table(interface: u8, base: u64) -> Vec<u8> {
    let mut t = vec![0u8; 80];
    t[..4].copy_from_slice(b"SPCR");
    t[4..8].copy_from_slice(&80u32.to_le_bytes());
    t[8] = 2;
    t[36] = interface;
    t[40..44].copy_from_slice(&[0, 32, 0, 3]);
    t[44..52].copy_from_slice(&base.to_le_bytes());
    t[52] = 8;
    t[54..58].copy_from_slice(&33u32.to_le_bytes());
    t[58] = 3;
    t[9] = 0u8.wrapping_sub(sum8(&t));
    t
}

/// A fake bus: each device is a base with its eight ID words; FR reads 0.
fn bus(devices: &[(u64, [u32; 8])]) -> impl FnMut(u64) -> Option<u32> {
    let mut regs = HashMap::new();
    for &(base, ids) in devices {
        regs.insert(base + REG_FR, 0);
        for (i, id) in ids.iter().enumerate() {
            regs.insert(base + REG_ID + 4 * i as u64, *id);
        }
    }
    move |a| regs.get(&a).copied()
}

#[test]
fn pl011_ids() {
    assert!(is_pl011(PL011_IDS));
    assert!(!is_pl011(RTC_IDS));
    assert!(!is_pl011([0; 8]));
}

#[test]
fn selects_the_pl011_spcr_names() {
    let s = spcr(&table(SPCR_PL011, 0x0900_0000), 0x5000_0000).unwrap();
    assert_eq!(s.base, 0x0900_0000);
    select(&s, &RAM, bus(&[(0x0900_0000, PL011_IDS)])).unwrap();
    // A second UART is chosen the same way, only because SPCR names it.
    let s = spcr(&table(SPCR_PL011, 0x0904_0000), 0).unwrap();
    select(
        &s,
        &RAM,
        bus(&[(0x0900_0000, PL011_IDS), (0x0904_0000, PL011_IDS)]),
    )
    .unwrap();
}

#[test]
fn sbsa_needs_only_an_answering_window() {
    let s = spcr(&table(SPCR_SBSA, 0x0900_0000), 0).unwrap();
    select(&s, &RAM, bus(&[(0x0900_0000, [0; 8])])).unwrap();
}

#[test]
fn wrong_interface_type_is_named() {
    // AZ03's parser refuses it; the guest prints the name on the early console.
    let e = spcr(&table(0x00, 0x0900_0000), 0x5000_0000).unwrap_err();
    assert_eq!(e.name(), "SPCR_INTERFACE");
    assert_eq!(
        spcr(&table(0x01, 0x0900_0000), 0).unwrap_err().name(),
        "SPCR_INTERFACE"
    );
}

#[test]
fn refusals_are_named() {
    let pl011 = |base| spcr(&table(SPCR_PL011, base), 0).unwrap();
    let one = |base, devs: &[(u64, [u32; 8])]| select(&pl011(base), &RAM, bus(devs)).unwrap_err();
    assert_eq!(
        one(0x0904_0000, &[(0x0900_0000, PL011_IDS)]).name(),
        "SPCR_UNMAPPED"
    );
    let e = one(0x0901_0000, &[(0x0901_0000, RTC_IDS)]);
    assert_eq!((e.name(), e.addr), ("SPCR_NOT_UART", 0x0901_0000));
    assert_eq!(
        one(0x4000_0000, &[(0x4000_0000, PL011_IDS)]).name(),
        "SPCR_ADDRESS"
    );
    // The window may not reach into RAM that starts inside it.
    assert!(!overlaps_ram(0x3fff_f000, &RAM));
    assert!(overlaps_ram(0x3fff_f000, &[(0x3fff_f800, 0x5000_0000)]));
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
