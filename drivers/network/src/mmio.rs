//! virtio-mmio register window (virtio 1.x "Virtio Over MMIO", version 2 layout).

pub const MAGIC: usize = 0x000;
pub const VERSION: usize = 0x004;
pub const DEVICE_ID: usize = 0x008;
pub const DEVICE_FEATURES: usize = 0x010;
pub const DEVICE_FEATURES_SEL: usize = 0x014;
pub const DRIVER_FEATURES: usize = 0x020;
pub const DRIVER_FEATURES_SEL: usize = 0x024;
pub const QUEUE_SEL: usize = 0x030;
pub const QUEUE_NUM_MAX: usize = 0x034;
pub const QUEUE_NUM: usize = 0x038;
pub const QUEUE_READY: usize = 0x044;
pub const QUEUE_NOTIFY: usize = 0x050;
pub const INTERRUPT_STATUS: usize = 0x060;
pub const INTERRUPT_ACK: usize = 0x064;
pub const STATUS: usize = 0x070;
pub const QUEUE_DESC_LOW: usize = 0x080;
pub const QUEUE_DESC_HIGH: usize = 0x084;
pub const QUEUE_DRIVER_LOW: usize = 0x090;
pub const QUEUE_DRIVER_HIGH: usize = 0x094;
pub const QUEUE_DEVICE_LOW: usize = 0x0a0;
pub const QUEUE_DEVICE_HIGH: usize = 0x0a4;
pub const CONFIG_GENERATION: usize = 0x0fc;
pub const CONFIG: usize = 0x100;

/// "virt" in little-endian ASCII.
pub const MAGIC_VALUE: u32 = 0x7472_6976;
pub const DEVICE_NET: u32 = 1;

pub const S_ACKNOWLEDGE: u32 = 1;
pub const S_DRIVER: u32 = 2;
pub const S_DRIVER_OK: u32 = 4;
pub const S_FEATURES_OK: u32 = 8;
pub const S_NEEDS_RESET: u32 = 64;
pub const S_FAILED: u32 = 128;

/// Register access. Offsets are bytes from the window base.
pub trait Regs {
    fn read(&mut self, off: usize) -> u32;
    fn write(&mut self, off: usize, value: u32);
    /// One byte of device configuration space (offset from the window base).
    fn read8(&mut self, off: usize) -> u8;
}

/// A real virtio-mmio window.
pub struct Mmio {
    base: usize,
}

impl Mmio {
    /// # Safety
    /// `base` must be a mapped virtio-mmio window of at least 0x200 bytes, accessed as device
    /// memory, owned by nobody else for the life of the returned value.
    pub const unsafe fn new(base: usize) -> Self {
        Self { base }
    }
}

impl Regs for Mmio {
    fn read(&mut self, off: usize) -> u32 {
        debug_assert!(off < 0x200 && off % 4 == 0);
        // SAFETY: `new`'s contract: an exclusively owned, mapped, 4-byte aligned register.
        unsafe { core::ptr::read_volatile((self.base + off) as *const u32) }
    }
    fn write(&mut self, off: usize, value: u32) {
        debug_assert!(off < 0x200 && off % 4 == 0);
        // SAFETY: as for `read`.
        unsafe { core::ptr::write_volatile((self.base + off) as *mut u32, value) }
    }
    fn read8(&mut self, off: usize) -> u8 {
        debug_assert!((CONFIG..0x200).contains(&off));
        // SAFETY: as for `read`; configuration space allows byte access.
        unsafe { core::ptr::read_volatile((self.base + off) as *const u8) }
    }
}
