//! QEMU virt boot-time block transport. No filesystem or VFS dependencies.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]

use core::sync::atomic::{AtomicBool, Ordering};
use tirol_virtio::{
    blk::{Blk, DmaArea, Error, F_FLUSH},
    mmio::{Mmio, Regs, DEVICE_BLOCK, DEVICE_ID, MAGIC, MAGIC_VALUE},
    BlockIo,
};

pub type Disk = Blk<Mmio>;
pub const MMIO_BASE: usize = 0x0a00_0000;
pub const MMIO_SIZE: usize = 32 * 512;

#[derive(Debug, Eq, PartialEq)]
pub enum InitError {
    AlreadyTaken,
    Missing,
    Multiple,
    Transport(Error),
    NoFlush,
}

static CLAIMED: AtomicBool = AtomicBool::new(false);
static mut DMA: DmaArea = DmaArea::new();

/// Claim the sole block device once per boot. Any error consumes the
/// claim too. Dropping a driver does not stop device access to DMA.
///
/// # Safety
/// Call on the QEMU virt boot CPU with exclusive ownership of all 32
/// virtio-mmio slots at MMIO_BASE. They must be device memory accessible
/// only to the kernel. Keep the kernel's static storage in coherent,
/// identity-mapped RAM inaccessible to guests for the entire boot. Do not
/// reset or hotplug devices behind the driver. Attach disposable media only.
pub unsafe fn take() -> Result<Disk, InitError> {
    if CLAIMED.swap(true, Ordering::AcqRel) {
        return Err(InitError::AlreadyTaken);
    }
    let mut selected = None;
    for offset in (0..MMIO_SIZE).step_by(512) {
        // SAFETY: distinct aligned slots exclusively owned by the boot CPU.
        let mut regs = unsafe { Mmio::new(MMIO_BASE + offset) };
        if regs.read(MAGIC) == MAGIC_VALUE && regs.read(DEVICE_ID) == DEVICE_BLOCK {
            if selected.is_some() {
                return Err(InitError::Multiple);
            }
            selected = Some(regs);
        }
    }
    let regs = selected.ok_or(InitError::Missing)?;
    let area = core::ptr::addr_of_mut!(DMA);
    // SAFETY: permanent claim protects the private static even on error.
    // The caller guarantees coherent physical identity and exclusive MMIO.
    let disk = unsafe { Blk::init(regs, area, area as u64) }.map_err(InitError::Transport)?;
    check_flush(disk.read_only(), disk.features())?;
    Ok(disk)
}

fn check_flush(read_only: bool, features: u64) -> Result<(), InitError> {
    if !read_only && features & F_FLUSH == 0 {
        return Err(InitError::NoFlush);
    }
    Ok(())
}

#[test]
fn require_flush_for_writers() {
    use tirol_virtio::blk::F_VERSION_1;
    assert_eq!(check_flush(false, F_VERSION_1), Err(InitError::NoFlush));
    assert_eq!(check_flush(false, F_VERSION_1 | F_FLUSH), Ok(()));
    assert_eq!(check_flush(true, F_VERSION_1), Ok(()));
}
