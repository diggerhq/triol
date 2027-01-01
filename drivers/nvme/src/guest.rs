//! QEMU virt harness: MMU off (VA = PA), EL1, one vCPU, interrupts masked.
//!
//! Finds the NVMe controller on PCIe bus 0 (EC01 stub), brings it up with MSI-X messages
//! aimed at RAM mailboxes, reads the disk's GPT, mounts the FAT32 ESP, checks every file in
//! `/TIROL/MANIFEST.TXT` against its SHA-256, imports `/TIROL/HELLO.TXT` into F01's VFS and
//! reads it back, writes and reads back the scratch partition, and probes out-of-range reads.
//! The host checker recomputes every digest itself; these lines are cross-checked, not
//! trusted.
use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use tirol_nvme::fat::{self, Fat32};
use tirol_nvme::gpt::{self, PartDev};
use tirol_nvme::nvme::{Clock, DmaArea, Error as IoError, Irq, Nvme};
use tirol_nvme::pci_stub::{self, CLASS_NVME};
use tirol_nvme::regs::Mmio;
use tirol_nvme::sha256::Sha256;
use tirol_nvme::{vfs_import, BlockIo};
use tirol_vfs::consts::{AT_FDCWD, O_RDONLY};
use tirol_vfs::Vfs;

global_asm!(include_str!("entry.S"));

const UART: usize = 0x0900_0000;
/// QEMU virt with `highmem=off`: ECAM for buses 0-15 and the 32-bit PCIe MMIO window.
const ECAM: usize = 0x3f00_0000;
const MMIO_WINDOW: (u64, u64) = (0x1000_0000, 0x2eff_0000);
/// Tirol scratch partition type 5a1c7e02-0d15-4c0a-8e02-736372617463, on-disk byte order.
const SCRATCH: [u8; 16] = [
    0x02, 0x7e, 0x1c, 0x5a, 0x15, 0x0d, 0x0a, 0x4c, 0x8e, 0x02, 0x73, 0x63, 0x72, 0x61, 0x74, 0x63,
];

static mut AREA: DmaArea = DmaArea::new();
static mut VFS: Vfs = Vfs::new();

struct Console;
impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: QEMU virt has a PL011 at UART; FR (0x18) and DR are 32-bit MMIO.
            unsafe {
                while read_volatile((UART + 0x18) as *const u32) & (1 << 5) != 0 {}
                write_volatile(UART as *mut u32, u32::from(b));
            }
        }
        Ok(())
    }
}

macro_rules! say {
    ($($t:tt)*) => {{ let _ = writeln!(Console, $($t)*); }};
}

struct Hex<'a>(&'a [u8]);
impl fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

struct Text<'a>(&'a [u8]);
impl fmt::Display for Text<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let t = self.0;
        let end = t
            .iter()
            .rposition(|&c| c != b' ' && c != 0)
            .map_or(0, |i| i + 1);
        for &c in &t[..end] {
            f.write_char(if (0x20..0x7f).contains(&c) {
                c as char
            } else {
                '?'
            })?;
        }
        Ok(())
    }
}

fn power_off() -> ! {
    // SAFETY: PSCI SYSTEM_OFF through the HVC conduit QEMU virt advertises at EL1.
    unsafe { asm!("hvc #0", in("x0") 0x8400_0008u64, options(nostack)) };
    loop {
        // SAFETY: nothing else to do; the host stops QEMU if PSCI did not.
        unsafe { asm!("wfe", options(nostack, nomem)) }
    }
}

fn off() -> ! {
    say!("EC02 OFF");
    power_off()
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    say!("EC02 PANIC {info}");
    power_off()
}

#[no_mangle]
extern "C" fn harness_exception(esr: u64, elr: u64, far: u64) -> ! {
    say!("EC02 PANIC exception esr={esr:#x} elr={elr:#x} far={far:#x}");
    power_off()
}

fn parse_hex(s: &[u8]) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut o = [0u8; 32];
    for (i, p) in s.chunks(2).enumerate() {
        let v = |c: u8| (c as char).to_digit(16);
        o[i] = (v(p[0])? * 16 + v(p[1])?) as u8;
    }
    Some(o)
}

#[no_mangle]
extern "C" fn harness_main() -> ! {
    say!("EC02 BOOT");
    // SAFETY: QEMU virt maps bus 0 of the ECAM here with highmem=off; we are its only user.
    let f = match unsafe { pci_stub::scan(ECAM, CLASS_NVME) } {
        Ok(f) => f,
        Err(e) => {
            say!("EC02 PCI ERR {e:?}");
            off()
        }
    };
    let (bar0, size) = match f.assign_bar0(MMIO_WINDOW) {
        Ok(b) => b,
        Err(e) => {
            say!("EC02 PCI ERR {e:?}");
            off()
        }
    };
    f.enable();
    say!(
        "EC02 PCI 00:{:02x}.{} {:04x}:{:04x} class={:06x} bar0={bar0:#x} size={size:#x}",
        f.dev,
        f.func,
        f.vendor,
        f.device,
        f.class
    );
    let area = addr_of_mut!(AREA);
    let bus = area as u64;
    let msgs = [
        (Nvme::<Mmio>::mailbox_addr(bus, 0), Irq::message(0)),
        (Nvme::<Mmio>::mailbox_addr(bus, 1), Irq::message(1)),
    ];
    // SAFETY: bar0 was just assigned and decodes; the mailboxes are words of our DMA area.
    match unsafe { f.msix(bar0, &msgs) } {
        Ok(n) => say!("EC02 MSIX table={n} vectors=2 target=ram-mailbox"),
        Err(e) => {
            say!("EC02 PCI ERR {e:?}");
            off()
        }
    }
    // SAFETY: BAR0 is identity-mapped device memory (MMU off) and owned by the driver; the
    // DMA area is a static used only by it, reachable at its physical address.
    let mut d = match unsafe {
        Nvme::init_timed(
            Mmio::new(bar0 as usize, size as usize),
            area,
            bus,
            Irq::Msix,
            Some(Clock {
                now: counter,
                ticks: WAIT_SECONDS * frequency(),
            }),
        )
    } {
        Ok(d) => d,
        Err(e) => {
            say!("EC02 NVME ERR {e:?}");
            off()
        }
    };
    let i = d.info;
    say!(
        "EC02 NVME vid={:04x} vs={:#x} sn={} mn={} nn={} nsze={} lba={}",
        i.vid,
        i.version,
        Text(&i.serial),
        Text(&i.model),
        i.namespaces,
        i.nsze,
        d.block_size()
    );

    let mut ok = true;
    let hdr = match gpt::header(&mut d) {
        Ok(h) => h,
        Err(e) => {
            say!("EC02 GPT ERR {e:?}");
            stats(&d);
            say!("EC02 RESULT fail");
            off()
        }
    };
    say!(
        "EC02 GPT disk={} entries={} usable={}..{}",
        Hex(&hdr.disk_guid),
        hdr.entries,
        hdr.first_usable,
        hdr.last_usable
    );
    let esp = match gpt::find(&mut d, &hdr, &gpt::ESP) {
        Ok(p) => p,
        Err(e) => {
            say!("EC02 GPT ERR {e:?}");
            stats(&d);
            say!("EC02 RESULT fail");
            off()
        }
    };
    say!(
        "EC02 ESP index={} lba={}..{}",
        esp.index,
        esp.first_lba,
        esp.last_lba
    );
    let scratch = gpt::find(&mut d, &hdr, &SCRATCH);

    {
        let mut pd = PartDev::new(&mut d, &esp);
        match Fat32::mount(&mut pd) {
            Ok(fs) => ok &= check_files(&fs, &mut pd),
            Err(e) => {
                say!("EC02 FAT ERR {e:?}");
                ok = false;
            }
        }
    }

    match scratch {
        Ok(p) => ok &= write_probe(&mut d, &p),
        Err(e) => {
            say!("EC02 WRITE ERR {e:?}");
            ok = false;
        }
    }
    ok &= range_probes(&mut d);
    stats(&d);
    say!("EC02 RESULT {}", if ok { "ok" } else { "fail" });
    off()
}

/// Longest wait for the controller (reset, interrupt, completion). NVMe CAP.TO allows
/// up to 127.5 s for ready; QEMU and EC2 are far below this.
const WAIT_SECONDS: u64 = 10;

/// The ARM generic timer's physical count.
fn counter() -> u64 {
    let v: u64;
    // SAFETY: CNTPCT_EL0 is readable at EL1.
    unsafe { asm!("isb", "mrs {}, cntpct_el0", out(reg) v, options(nomem, nostack)) };
    v
}

fn frequency() -> u64 {
    let v: u64;
    // SAFETY: CNTFRQ_EL0 is readable at EL1.
    unsafe { asm!("mrs {}, cntfrq_el0", out(reg) v, options(nomem, nostack)) };
    v
}

fn stats<R: tirol_nvme::regs::Regs>(d: &Nvme<R>) {
    let s = d.stats;
    say!(
        "EC02 STATS commands={} interrupts={} errors={} rejected={} recoveries={}",
        s.commands,
        s.interrupts,
        s.errors,
        s.rejected,
        s.recoveries
    );
}

fn check_files<D: BlockIo>(fs: &Fat32, d: &mut D) -> bool {
    let mut man = [0u8; 2048];
    let mut n = 0usize;
    let r = fs.lookup(d, b"/TIROL/MANIFEST.TXT").and_then(|e| {
        if e.size as usize > man.len() {
            return Err(fat::Error::LongChain { want: 0 });
        }
        fs.read_file(d, &e, |c| {
            man[n..n + c.len()].copy_from_slice(c);
            n += c.len();
        })
    });
    if let Err(e) = r {
        say!("EC02 FILE /TIROL/MANIFEST.TXT ERR {e:?}");
        return false;
    }
    let mut ok = true;
    let mut files = 0;
    for line in man[..n].split(|&c| c == b'\n').filter(|l| !l.is_empty()) {
        let mut it = line.splitn(3, |&c| c == b' ');
        let (Some(h), Some(_size), Some(path)) = (it.next(), it.next(), it.next()) else {
            say!("EC02 MANIFEST ERR line");
            return false;
        };
        let Some(want) = parse_hex(h) else {
            say!("EC02 MANIFEST ERR hash");
            return false;
        };
        files += 1;
        let mut h = Sha256::new();
        let r = fs
            .lookup(d, path)
            .and_then(|e| fs.read_file(d, &e, |c| h.update(c)));
        match r {
            Ok(size) => {
                let got = h.finish();
                let m = if got == want { "match" } else { "mismatch" };
                ok &= got == want;
                say!(
                    "EC02 FILE {} size={size} sha256={} {m}",
                    Text(path),
                    Hex(&got)
                );
            }
            Err(e) => {
                ok = false;
                say!("EC02 FILE {} ERR {e:?}", Text(path));
            }
        }
    }
    say!("EC02 MANIFEST files={files}");

    // F01: import HELLO.TXT into the VFS and read it back through a descriptor.
    // SAFETY: single-threaded harness; VFS is used only here.
    let vfs = unsafe { &mut *addr_of_mut!(VFS) };
    let mut p = vfs.new_proc();
    let r = (|| -> Result<(usize, [u8; 32]), vfs_import::Error> {
        vfs.mkdir(&mut p, AT_FDCWD, b"/disk", 0o755)
            .map_err(vfs_import::Error::Vfs)?;
        let e = fs
            .lookup(d, b"/TIROL/HELLO.TXT")
            .map_err(vfs_import::Error::Fat)?;
        vfs_import::import(fs, d, &e, vfs, &mut p, b"/disk/hello.txt")?;
        let fd = vfs
            .open(&mut p, AT_FDCWD, b"/disk/hello.txt", O_RDONLY, 0)
            .map_err(vfs_import::Error::Vfs)?;
        let mut h = Sha256::new();
        let mut buf = [0u8; 700];
        let mut total = 0;
        loop {
            let n = vfs
                .read(&mut p, fd, &mut buf)
                .map_err(vfs_import::Error::Vfs)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
            total += n;
        }
        vfs.close(&mut p, fd).map_err(vfs_import::Error::Vfs)?;
        Ok((total, h.finish()))
    })();
    match r {
        Ok((n, dg)) => say!("EC02 VFS /disk/hello.txt size={n} sha256={}", Hex(&dg)),
        Err(e) => {
            say!("EC02 VFS ERR {e:?}");
            ok = false;
        }
    }
    vfs.exit_proc(&mut p);
    ok
}

fn write_probe<R: tirol_nvme::regs::Regs>(d: &mut Nvme<R>, p: &gpt::Partition) -> bool {
    let bs = d.block_size();
    let mut w = [0u8; 8192];
    for (i, b) in w.iter_mut().enumerate() {
        *b = (i as u32).wrapping_mul(2_654_435_761).rotate_right(13) as u8 ^ 0xec;
    }
    let n = w.len() / bs;
    if p.last_lba - p.first_lba + 1 < n as u64 {
        say!("EC02 WRITE ERR scratch-too-small");
        return false;
    }
    let r = d
        .write(p.first_lba, &w)
        .and_then(|_| d.flush())
        .and_then(|_| {
            let mut r = [0u8; 8192];
            d.read(p.first_lba, &mut r).map(|_| r)
        });
    match r {
        Ok(r) if r == w => {
            say!(
                "EC02 WRITE lba={} bytes={} sha256={} readback=match",
                p.first_lba,
                w.len(),
                Hex(&tirol_nvme::sha256::digest(&w))
            );
            true
        }
        Ok(_) => {
            say!("EC02 WRITE readback=mismatch");
            false
        }
        Err(e) => {
            say!("EC02 WRITE ERR {e:?}");
            false
        }
    }
}

/// A read past the namespace is refused by the driver before submission; the same read
/// without the driver's check is refused by the controller (LBA out of range), and the
/// caller's buffer is left as it was.
fn range_probes<R: tirol_nvme::regs::Regs>(d: &mut Nvme<R>) -> bool {
    let bs = d.block_size();
    let end = d.blocks();
    let mut buf = [0x5au8; 1024];
    let b = &mut buf[..2 * bs.min(512)];
    let a = d.read(end - 1, b);
    let untouched = b.iter().all(|&x| x == 0x5a);
    say!(
        "EC02 PROBE driver-range {:?} buf={}",
        a,
        if untouched { "untouched" } else { "changed" }
    );
    let b2 = &mut buf[..bs.min(1024)];
    let c = d.diag_read_unchecked(end, b2);
    let untouched2 = b2.iter().all(|&x| x == 0x5a);
    say!(
        "EC02 PROBE device-range {:?} buf={}",
        c,
        if untouched2 { "untouched" } else { "changed" }
    );
    // The device stays usable after a status error.
    let mut one = [0u8; 4096];
    let after = d.read(0, &mut one[..bs]);
    say!("EC02 PROBE after {:?}", after);
    a == Err(IoError::Range)
        && untouched
        && matches!(c, Err(IoError::Status { sct: 0, sc: 0x80 }))
        && untouched2
        && after.is_ok()
}
