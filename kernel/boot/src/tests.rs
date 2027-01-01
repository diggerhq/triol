use super::*;
use std::{vec, vec::Vec};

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
            Some(BootInfo {
                ram_bytes: mib << 20,
                dtb_bytes: len,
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
