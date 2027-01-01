//! AZ06 host tests: the storvsc driver against the storvsp host model, and the GPT/FAT32
//! path on the disk image `tools/mkdisk.sh` builds with sgdisk, mkfs.fat and mtools.
//! `check.sh` builds the image first; set AZ06_DISK_DIR to use another copy.

mod model;

use model::{Faults, Host, Mem, PAGE};
use tirol_storvsc::storvsc::{Address, POISON};
use tirol_storvsc::{fat, gpt, BlockDevice, Error, Storvsc};

const GPA: u64 = 0x8000_0000;
const BOUNCE_PAGES: usize = 16;

type Drv = Storvsc<Host, Mem>;

fn patterned(blocks: usize, bs: usize) -> Vec<u8> {
    (0..blocks * bs)
        .map(|i| (i as u32).wrapping_mul(2654435761).to_le_bytes()[1])
        .collect()
}

fn start(disk: Vec<u8>, bs: u32, f: impl FnOnce(&mut Faults)) -> Result<Drv, Error> {
    let mem = Mem::new(GPA, BOUNCE_PAGES);
    let mut h = Host::new(disk, bs, mem.clone());
    f(&mut h.faults);
    Storvsc::init(h, mem, Address::OS_DISK)
}

fn up(disk: Vec<u8>) -> Drv {
    let d = start(disk, 512, |_| {}).expect("init");
    assert!(d.t.violations.is_empty(), "{:?}", d.t.violations);
    d
}

fn clean(d: &Drv) {
    assert!(d.t.violations.is_empty(), "model saw: {:?}", d.t.violations);
}

fn disk_dir() -> std::path::PathBuf {
    let d = std::env::var("AZ06_DISK_DIR").unwrap_or_else(|_| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/az06-disk").to_string()
    });
    let p = std::path::PathBuf::from(d);
    assert!(
        p.join("disk.img").exists(),
        "no test disk at {p:?}: run drivers/storvsc/check.sh (or tools/mkdisk.sh <dir>)"
    );
    p
}

fn manifest() -> (Vec<u8>, String, u64, String) {
    let d = disk_dir();
    let img = std::fs::read(d.join("disk.img")).unwrap();
    let j = std::fs::read_to_string(d.join("disk.json")).unwrap();
    let field = |k: &str| -> String {
        let at = j.find(&format!("\"{k}\": ")).unwrap() + k.len() + 4;
        let rest = &j[at..];
        let end = rest.find([',', '\n']).unwrap();
        rest[..end].trim_matches('"').to_string()
    };
    (
        img,
        field("path"),
        field("size").parse().unwrap(),
        field("sha256"),
    )
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ---- positive ----

#[test]
fn positive_init_negotiates_newest_version() {
    let d = up(patterned(64, 512));
    assert_eq!(d.version, 0x0602);
    assert_eq!(d.block_size(), 512);
    assert_eq!(d.blocks(), 64);
    assert_eq!(d.max_transfer, 0x20000);
    let ops: Vec<_> =
        d.t.log
            .iter()
            .filter(|l| l.starts_with("op"))
            .cloned()
            .collect();
    assert_eq!(ops[..4], ["op 7", "op 9", "op 10", "op 8"]);
}

#[test]
fn positive_version_fallback() {
    let d = start(patterned(8, 512), 512, |f| f.refuse_versions = vec![0x0602]).unwrap();
    assert_eq!(d.version, 0x0600);
    clean(&d);
}

#[test]
fn positive_capacity_16_and_4k_blocks() {
    let d = start(patterned(40, 4096), 4096, |f| f.force_rc16 = true).unwrap();
    assert_eq!((d.block_size(), d.blocks()), (4096, 40));
    assert!(d.t.log.iter().any(|l| l.starts_with("scsi 0x9e")));
    clean(&d);
}

#[test]
fn positive_read_write_across_chunks() {
    let disk = patterned(1024, 512);
    let mut d = up(disk.clone());
    // 200 KiB: more than the 64 KiB bounce, so four requests.
    let mut buf = vec![0u8; 400 * 512];
    d.read(100, &mut buf).unwrap();
    assert_eq!(buf, disk[100 * 512..500 * 512]);
    assert_eq!(d.t.ios, 4);
    assert_eq!(d.t.max_request_bytes, (BOUNCE_PAGES * PAGE) as u32);
    let w: Vec<u8> = (0..300 * 512).map(|i| (i % 251) as u8).collect();
    d.write(600, &w).unwrap();
    d.flush().unwrap();
    assert_eq!(d.t.flushes, 1);
    let mut back = vec![0u8; w.len()];
    d.read(600, &mut back).unwrap();
    assert_eq!(back, w);
    assert_eq!(d.t.disk[600 * 512..900 * 512], w[..]);
    assert_eq!(d.t.disk[..600 * 512], disk[..600 * 512]);
    clean(&d);
}

#[test]
fn positive_host_max_transfer_respected() {
    let mut d = start(patterned(256, 512), 512, |f| f.max_transfer = 8192).unwrap();
    let mut buf = vec![0u8; 100 * 512];
    d.read(3, &mut buf).unwrap();
    assert_eq!(d.t.max_request_bytes, 8192);
    clean(&d);
}

#[test]
fn positive_unit_attention_retried() {
    let d = start(patterned(8, 512), 512, |f| f.unit_attentions = 2).unwrap();
    assert_eq!(d.stats.unit_attentions, 2);
    clean(&d);
}

#[test]
fn positive_unsolicited_enumerate_bus_ignored() {
    let disk = patterned(16, 512);
    let mut d = up(disk.clone());
    d.t.faults.enumerate_before_next = true;
    let mut b = [0u8; 512];
    d.read(5, &mut b).unwrap();
    assert_eq!(b[..], disk[5 * 512..6 * 512]);
    assert_eq!(d.stats.unsolicited, 1);
}

#[test]
fn positive_gpt_and_kernel_checksum() {
    let (img, path, size, sha) = manifest();
    let mut d = up(img);
    let g = gpt::read(&mut d).unwrap();
    let esp = g.find(&gpt::ESP_TYPE).expect("ESP");
    assert_eq!((esp.first_lba, esp.last_lba), (2048, 141311));
    assert_eq!(g.parts.iter().flatten().count(), 2);
    let (n, h) = tirol_storvsc::hash_esp_file(&mut d, &path).unwrap();
    println!(
        "STORVSC gpt esp {}..{} file {path} size {n} sha256 {}",
        esp.first_lba,
        esp.last_lba,
        hex(&h)
    );
    assert_eq!(n, size);
    assert_eq!(hex(&h), sha);
    clean(&d);
}

#[test]
fn positive_fat_lookup_is_case_insensitive_83() {
    let (img, _, size, _) = manifest();
    let mut d = up(img);
    let part = gpt::read(&mut d).unwrap().find(&gpt::ESP_TYPE).unwrap();
    let mut pd = gpt::PartDev { dev: &mut d, part };
    let mut fs = fat::Fat32::open(&mut pd).unwrap();
    assert_eq!(fs.lookup("/tirol/kernel.elf").unwrap().size as u64, size);
    assert!(fs.lookup("EFI/BOOT").unwrap().dir);
}

// ---- negative: the ticket's controls ----

#[test]
fn negative_stray_completion_rejected_then_real_accepted() {
    let disk = patterned(32, 512);
    let mut d = up(disk.clone());
    d.t.faults.stray_before_next_io = true;
    let mut b = vec![0u8; 4 * 512];
    d.read(8, &mut b).unwrap();
    assert_eq!(
        b,
        disk[8 * 512..12 * 512],
        "data must come from the real completion"
    );
    assert_eq!(d.stats.stray_completions, 1);
    assert!(matches!(
        d.stats.last_reject,
        Some(Error::BadRequestId { .. })
    ));
}

#[test]
fn negative_stray_only_times_out() {
    let mut d = up(patterned(32, 512));
    d.t.faults.stray_before_next_io = true;
    d.t.faults.drop_real = true;
    let mut b = vec![0x11u8; 512];
    let r = d.read(2, &mut b);
    assert_eq!(r, Err(Error::Timeout("storvsc completion")));
    assert_eq!(b, vec![0x11u8; 512], "no data may be returned");
    assert_eq!(d.stats.stray_completions, 1);
}

#[test]
fn negative_short_read_is_error() {
    let mut d = up(patterned(32, 512));
    d.t.faults.short_next_io = Some(1024);
    let mut b = vec![0u8; 4 * 512];
    let r = d.read(0, &mut b);
    assert_eq!(
        r,
        Err(Error::ShortTransfer {
            want: 2048,
            got: 1024
        })
    );
    // The device stays usable and the next read is whole.
    let mut b2 = vec![0u8; 512];
    d.read(1, &mut b2).unwrap();
}

#[test]
fn negative_short_write_is_error() {
    let mut d = up(patterned(32, 512));
    d.t.faults.short_next_io = Some(512);
    let r = d.write(4, &[7u8; 1024]);
    assert_eq!(
        r,
        Err(Error::ShortTransfer {
            want: 1024,
            got: 512
        })
    );
}

// ---- negative: other failures ----

#[test]
fn negative_poison_never_leaks_on_error() {
    let mut d = up(patterned(32, 512));
    d.t.faults.medium_error_next_io = true;
    let mut b = vec![0u8; 512];
    assert!(d.read(0, &mut b).is_err());
    assert_eq!(b, vec![0u8; 512]);
    assert!(!b.contains(&POISON));
}

#[test]
fn negative_scsi_error_carries_sense() {
    let mut d = up(patterned(32, 512));
    d.t.faults.medium_error_next_io = true;
    let mut b = [0u8; 512];
    assert_eq!(
        d.read(3, &mut b),
        Err(Error::Scsi {
            srb: 0x84,
            scsi: 2,
            sense_key: 3,
            asc: 0x11,
            ascq: 0
        })
    );
}

#[test]
fn negative_truncated_completion() {
    let mut d = up(patterned(32, 512));
    d.t.faults.truncate_next_completion = true;
    let mut b = [0u8; 512];
    assert_eq!(
        d.read(0, &mut b),
        Err(Error::BadCompletion("shorter than header"))
    );
}

#[test]
fn negative_range_checked_before_send() {
    let mut d = up(patterned(32, 512));
    let before = d.t.log.len();
    let mut b = vec![0u8; 512];
    assert_eq!(d.read(32, &mut b), Err(Error::Range));
    assert_eq!(d.read(u64::MAX, &mut b), Err(Error::Range));
    assert_eq!(d.read(0, &mut b[..100]), Err(Error::Range));
    assert_eq!(d.write(31, &[0u8; 1024]), Err(Error::Range));
    assert_eq!(d.t.log.len(), before, "nothing may reach the host");
}

#[test]
fn negative_all_versions_refused() {
    let r = start(patterned(8, 512), 512, |f| {
        f.refuse_versions = vec![0x0602, 0x0600, 0x0501]
    });
    assert_eq!(r.err(), Some(Error::VersionRejected));
}

#[test]
fn negative_device_removed() {
    let mut d = up(patterned(8, 512));
    d.t.faults.remove_on_next_io = true;
    let mut b = [0u8; 512];
    assert_eq!(d.read(0, &mut b), Err(Error::Removed));
    assert_eq!(d.read(0, &mut b), Err(Error::Removed));
}

#[test]
fn negative_unimplemented_entry_points_unsupported() {
    let mut d = up(patterned(8, 512));
    assert_eq!(d.discard(0, 1).unwrap_err().code(), "storvsc_unmap");
    assert_eq!(
        d.open_subchannels().unwrap_err().code(),
        "storvsc_subchannels"
    );
}

#[test]
fn negative_gpt_header_crc() {
    let (mut img, path, _, _) = manifest();
    img[512 + 40] ^= 1; // first usable LBA, covered by the header CRC
    let mut d = up(img);
    assert_eq!(
        gpt::read(&mut d).err(),
        Some(Error::Corrupt("gpt: header crc"))
    );
    assert!(tirol_storvsc::hash_esp_file(&mut d, &path).is_err());
}

#[test]
fn negative_gpt_entry_crc() {
    let (mut img, _, _, _) = manifest();
    img[1024 + 32] ^= 1; // ESP first LBA in the entry array
    let mut d = up(img);
    assert_eq!(
        gpt::read(&mut d).err(),
        Some(Error::Corrupt("gpt: entry array crc"))
    );
}

#[test]
fn negative_gpt_on_truncated_disk() {
    let (img, _, _, _) = manifest();
    let mut d = up(img[..64 * 512].to_vec());
    assert_eq!(
        gpt::read(&mut d).err(),
        Some(Error::Corrupt("gpt: usable range"))
    );
}

#[test]
fn negative_missing_file() {
    let (img, _, _, _) = manifest();
    let mut d = up(img);
    assert_eq!(
        tirol_storvsc::hash_esp_file(&mut d, "TIROL/NOPE.ELF").err(),
        Some(Error::NotFound)
    );
    assert_eq!(
        tirol_storvsc::hash_esp_file(&mut d, "TIROL/averylongname.elf").err(),
        Some(Error::Unsupported("fat_long_name"))
    );
}

/// Rewrite the FAT entry of the kernel's last cluster in every FAT copy.
fn patch_kernel_chain(img: &mut [u8], path: &str, f: impl Fn(u32, u32) -> u32) {
    let mut d = up(img.to_vec());
    let part = gpt::read(&mut d).unwrap().find(&gpt::ESP_TYPE).unwrap();
    let e = {
        let mut pd = gpt::PartDev { dev: &mut d, part };
        fat::Fat32::open(&mut pd).unwrap().lookup(path).unwrap()
    };
    let base = part.first_lba as usize * 512;
    let bpb = &img[base..base + 512];
    let rsvd = u16::from_le_bytes([bpb[14], bpb[15]]) as usize;
    let nfats = bpb[16] as usize;
    let fatsz = u32::from_le_bytes(bpb[36..40].try_into().unwrap()) as usize;
    let first = e.first_cluster;
    let last = first + (e.size as u32).div_ceil(512) - 1; // mtools allocates contiguously
    for k in 0..nfats {
        let at = base + (rsvd + k * fatsz) * 512 + last as usize * 4;
        let v = f(first, last);
        img[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
}

#[test]
fn negative_fat_chain_loop_detected() {
    let (mut img, path, _, _) = manifest();
    patch_kernel_chain(&mut img, &path, |first, _| first);
    let mut d = up(img);
    assert_eq!(
        tirol_storvsc::hash_esp_file(&mut d, &path).err(),
        Some(Error::Corrupt("fat: chain longer than file"))
    );
}

#[test]
fn negative_fat_chain_out_of_range() {
    let (mut img, path, _, _) = manifest();
    patch_kernel_chain(&mut img, &path, |_, _| 0x0fff_fff0);
    let mut d = up(img);
    assert_eq!(
        tirol_storvsc::hash_esp_file(&mut d, &path).err(),
        Some(Error::Corrupt("fat: cluster out of range"))
    );
}

#[test]
fn negative_fat_file_changed_checksum_differs() {
    let (mut img, path, size, sha) = manifest();
    let mut d = up(img.clone());
    let part = gpt::read(&mut d).unwrap().find(&gpt::ESP_TYPE).unwrap();
    let e = {
        let mut pd = gpt::PartDev { dev: &mut d, part };
        fat::Fat32::open(&mut pd).unwrap().lookup(&path).unwrap()
    };
    let bpb = &img[part.first_lba as usize * 512..];
    let rsvd = u16::from_le_bytes([bpb[14], bpb[15]]) as u64;
    let fatsz = u32::from_le_bytes(bpb[36..40].try_into().unwrap()) as u64;
    let data = part.first_lba + rsvd + bpb[16] as u64 * fatsz;
    let at = ((data + (e.first_cluster as u64 - 2) * bpb[13] as u64) * 512) as usize + 1000;
    img[at] ^= 0x40;
    let mut d = up(img);
    let (n, h) = tirol_storvsc::hash_esp_file(&mut d, &path).unwrap();
    assert_eq!(n, size);
    assert_ne!(hex(&h), sha);
}
