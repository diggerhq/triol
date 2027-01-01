//! QEMU virt harness: MMU off (VA = PA), EL1, one vCPU, no interrupts.
//!
//! QEMU has no Arm64 VMBus, so the storvsc path cannot run here: the harness reports it as
//! unsupported. It then runs the rest of the AZ06 positive on target: the same GPT, FAT32
//! and SHA-256 code reads the test disk through F09's virtio-blk driver and prints the
//! kernel file's size and digest. The host grades the digest against the disk manifest
//! (`tools/mkdisk.sh`), not against anything the guest says about itself.
use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use tirol_storvsc::{gpt, BlockDevice, Error};
use tirol_virtio::blk::{Blk, DmaArea};
use tirol_virtio::mmio::{Mmio, Regs, DEVICE_ID, MAGIC, MAGIC_VALUE};
use tirol_virtio::BlockIo;

global_asm!(include_str!("entry.S"));

const UART: usize = 0x0900_0000;
const VIRTIO_BASE: usize = 0x0a00_0000;
const VIRTIO_STRIDE: usize = 0x200;
const VIRTIO_SLOTS: usize = 32;
/// AZ08's provisional kernel path on the ESP.
const KERNEL_PATH: &str = "TIROL/KERNEL.ELF";

static mut AREA: DmaArea = DmaArea::new();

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

fn power_off() -> ! {
    // SAFETY: PSCI SYSTEM_OFF through the HVC conduit QEMU virt advertises at EL1.
    unsafe { asm!("hvc #0", in("x0") 0x8400_0008u64, options(nostack)) };
    loop {
        // SAFETY: nothing else to do; the host stops QEMU if PSCI did not.
        unsafe { asm!("wfe", options(nostack, nomem)) }
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    say!("T0 PANIC storvsc harness {}", info.message());
    power_off()
}

#[no_mangle]
extern "C" fn harness_exception(esr: u64, elr: u64, far: u64) -> ! {
    say!("T0 PANIC exception esr={esr:#x} elr={elr:#x} far={far:#x}");
    power_off()
}

/// F09's virtio-blk as the block device storvsc will be on Azure.
struct VirtioDisk(Blk<Mmio>);

impl BlockDevice for VirtioDisk {
    fn block_size(&self) -> u32 {
        512
    }
    fn blocks(&self) -> u64 {
        self.0.sectors()
    }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), Error> {
        self.0
            .read(lba, buf)
            .map_err(|_| Error::Transport("virtio read"))
    }
    fn write(&mut self, lba: u64, buf: &[u8]) -> Result<(), Error> {
        self.0
            .write(lba, buf)
            .map_err(|_| Error::Transport("virtio write"))
    }
    fn flush(&mut self) -> Result<(), Error> {
        self.0.flush().map_err(|_| Error::Transport("virtio flush"))
    }
}

fn find_disk() -> Option<(usize, VirtioDisk)> {
    for slot in 0..VIRTIO_SLOTS {
        let base = VIRTIO_BASE + slot * VIRTIO_STRIDE;
        // SAFETY: QEMU virt maps 32 virtio-mmio windows of 0x200 bytes here; the harness is
        // their only user.
        let mut regs = unsafe { Mmio::new(base) };
        if regs.read(MAGIC) != MAGIC_VALUE || regs.read(DEVICE_ID) == 0 {
            continue;
        }
        // One static area, identity-mapped (MMU off), used only by this device.
        let area = addr_of_mut!(AREA);
        // SAFETY: `area` is the only DMA area, valid for the program's life, and VA = PA.
        return match unsafe { Blk::init(regs, area, area as u64) } {
            Ok(b) => Some((slot, VirtioDisk(b))),
            Err(_) => None,
        };
    }
    None
}

fn run(d: &mut VirtioDisk) -> Result<(), Error> {
    let g = gpt::read(d)?;
    let esp = g.find(&gpt::ESP_TYPE).ok_or(Error::NotFound)?;
    say!(
        "STORVSC GPT esp {} {} parts {}",
        esp.first_lba,
        esp.last_lba,
        g.parts.iter().flatten().count()
    );
    let (n, h) = tirol_storvsc::hash_esp_file(d, KERNEL_PATH)?;
    let _ = write!(Console, "STORVSC FILE {KERNEL_PATH} size {n} sha256 ");
    for b in h {
        let _ = write!(Console, "{b:02x}");
    }
    say!("");
    Ok(())
}

#[no_mangle]
extern "C" fn harness_main() -> ! {
    say!("STORVSC BOOT");
    // QEMU has no VMBus; storvsc over tirol-vmbus runs on Hyper-V only (host model here).
    say!("T0 UNSUPPORTED 0 storvsc_needs_vmbus");
    match find_disk() {
        None => say!("STORVSC ERR no_disk"),
        Some((slot, mut d)) => {
            say!("STORVSC DISK virtio {slot} blocks {}", d.blocks());
            if let Err(e) = run(&mut d) {
                say!("STORVSC ERR {} {:?}", e.code(), e);
            }
        }
    }
    say!("STORVSC OFF");
    power_off()
}
