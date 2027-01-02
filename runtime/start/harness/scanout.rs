//! Publish the final X01 frame on QEMU virt's optional ramfb.
use core::arch::asm;
use core::ptr::{read_volatile, write_volatile};
use tirol_bootscreen::{
    dma_write_control, find_file, ramfb_config, FW_CFG_FILE_DIR, FW_CFG_ID, FW_CFG_ID_DMA,
    FW_CFG_SIGNATURE, RAMFB_FILE,
};

// Inside kernel.c's EL1-only 32 MiB device block surrounding PL011.
const CFG: usize = 0x0902_0000;
fn select(key: u16) {
    // SAFETY: QEMU virt's aligned, big-endian fw_cfg selector. Single CPU.
    unsafe { write_volatile((CFG + 8) as *mut u16, key.to_be()) }
}
fn byte() -> u8 {
    // SAFETY: reading the device's data port advances its cursor.
    unsafe { read_volatile(CFG as *const u8) }
}
fn word(key: u16) -> [u8; 4] {
    select(key);
    core::array::from_fn(|_| byte())
}

#[repr(C, align(16))]
struct Request {
    control: u32,
    length: u32,
    address: u64,
}

// Launcher mode publishes early with permanent storage. Otherwise the display owns the frame
// until shutdown. QEMU virt TCG provides coherent DMA to identity-mapped RAM.
pub fn publish(pixels: &[u8]) -> Result<bool, ()> {
    if word(FW_CFG_SIGNATURE) != *b"QEMU" {
        return Err(());
    }
    select(FW_CFG_FILE_DIR);
    let Some((key, len)) = find_file(byte, RAMFB_FILE) else {
        return Ok(false);
    };
    let config = ramfb_config(pixels.as_ptr() as u64, 800, 600, 3200);
    if pixels.len() != 600 * 3200
        || len as usize != config.len()
        || u32::from_le_bytes(word(FW_CFG_ID)) & FW_CFG_ID_DMA == 0
    {
        return Err(());
    }
    let mut req = Request {
        control: dma_write_control(key).to_be(),
        length: len.to_be(),
        address: (config.as_ptr() as u64).to_be(),
    };
    let addr = (&raw mut req) as u64;
    // SAFETY: QEMU completes this small DMA synchronously on the low-word
    // write. Request and config stay live until completion. Barriers order
    // frame and descriptor stores before MMIO and the status read after it.
    unsafe {
        asm!("dsb sy", options(nostack, preserves_flags));
        write_volatile((CFG + 16) as *mut u32, ((addr >> 32) as u32).to_be());
        write_volatile((CFG + 20) as *mut u32, (addr as u32).to_be());
        asm!("dsb sy", options(nostack, preserves_flags));
        if read_volatile(&raw const req.control) != 0 {
            return Err(());
        }
    }
    Ok(true)
}
