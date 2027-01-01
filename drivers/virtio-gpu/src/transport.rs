//! The two virtio transports the driver runs on.
//!
//! - [`MmioTransport`]: F09's virtio-mmio v2 window (`tirol_virtio::mmio`). QEMU's
//!   `virtio-gpu-device` uses it. It has no shared-memory regions, so no mappable host blobs.
//! - [`PciTransport`]: virtio 1.x over PCI (modern capabilities only). QEMU's
//!   `virtio-gpu-gl-pci` needs it for Venus: Venus requires `hostmem`, a PCI BAR.
use tirol_virtio::mmio::{self as m, Regs};

/// Device status bits (virtio 1.x 2.1).
pub const S_ACKNOWLEDGE: u8 = 1;
pub const S_DRIVER: u8 = 2;
pub const S_DRIVER_OK: u8 = 4;
pub const S_FEATURES_OK: u8 = 8;
pub const S_NEEDS_RESET: u8 = 64;
pub const S_FAILED: u8 = 128;

/// Transport errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportError {
    /// The queue does not exist or is smaller than the driver needs.
    Queue,
    /// A legacy or unknown register layout.
    Legacy,
}

/// What the GPU driver needs from a virtio transport.
pub trait Transport {
    /// virtio device id (16 for GPU).
    fn device_id(&mut self) -> u32;
    /// Write 0 to status and wait for the device to read back 0.
    fn reset(&mut self);
    fn status(&mut self) -> u8;
    fn set_status(&mut self, s: u8);
    fn device_features(&mut self) -> u64;
    fn set_driver_features(&mut self, f: u64);
    /// Maximum size of queue `q`, 0 if absent.
    fn queue_max(&mut self, q: u16) -> u16;
    /// Program and enable queue `q` with the given ring addresses (guest physical).
    fn setup_queue(
        &mut self,
        q: u16,
        size: u16,
        desc: u64,
        avail: u64,
        used: u64,
    ) -> Result<(), TransportError>;
    fn notify(&mut self, q: u16);
    /// 32-bit read of device-specific configuration at byte offset `off`.
    fn config32(&mut self, off: usize) -> u32;
    /// Shared memory region `id` (guest physical base, length), if the transport has one.
    fn shm(&self, id: u8) -> Option<(u64, u64)>;
}

/// F09's virtio-mmio v2 window.
pub struct MmioTransport<R: Regs> {
    regs: R,
}

impl<R: Regs> MmioTransport<R> {
    /// Checks magic and version 2 (modern). Legacy v1 windows are refused as in F09.
    pub fn new(mut regs: R) -> Result<Self, TransportError> {
        if regs.read(m::MAGIC) != m::MAGIC_VALUE || regs.read(m::VERSION) != 2 {
            return Err(TransportError::Legacy);
        }
        Ok(Self { regs })
    }
}

impl<R: Regs> Transport for MmioTransport<R> {
    fn device_id(&mut self) -> u32 {
        self.regs.read(m::DEVICE_ID)
    }
    fn reset(&mut self) {
        self.regs.write(m::STATUS, 0);
        for _ in 0..1_000_000 {
            if self.regs.read(m::STATUS) == 0 {
                break;
            }
        }
    }
    fn status(&mut self) -> u8 {
        self.regs.read(m::STATUS) as u8
    }
    fn set_status(&mut self, s: u8) {
        self.regs.write(m::STATUS, u32::from(s));
    }
    fn device_features(&mut self) -> u64 {
        self.regs.write(m::DEVICE_FEATURES_SEL, 0);
        let lo = self.regs.read(m::DEVICE_FEATURES);
        self.regs.write(m::DEVICE_FEATURES_SEL, 1);
        let hi = self.regs.read(m::DEVICE_FEATURES);
        u64::from(lo) | (u64::from(hi) << 32)
    }
    fn set_driver_features(&mut self, f: u64) {
        self.regs.write(m::DRIVER_FEATURES_SEL, 0);
        self.regs.write(m::DRIVER_FEATURES, f as u32);
        self.regs.write(m::DRIVER_FEATURES_SEL, 1);
        self.regs.write(m::DRIVER_FEATURES, (f >> 32) as u32);
    }
    fn queue_max(&mut self, q: u16) -> u16 {
        self.regs.write(m::QUEUE_SEL, u32::from(q));
        self.regs.read(m::QUEUE_NUM_MAX).min(0xffff) as u16
    }
    fn setup_queue(
        &mut self,
        q: u16,
        size: u16,
        desc: u64,
        avail: u64,
        used: u64,
    ) -> Result<(), TransportError> {
        self.regs.write(m::QUEUE_SEL, u32::from(q));
        if self.regs.read(m::QUEUE_READY) != 0 {
            return Err(TransportError::Queue);
        }
        let max = self.regs.read(m::QUEUE_NUM_MAX);
        if max < u32::from(size) {
            return Err(TransportError::Queue);
        }
        self.regs.write(m::QUEUE_NUM, u32::from(size));
        for (lo, hi, v) in [
            (m::QUEUE_DESC_LOW, m::QUEUE_DESC_HIGH, desc),
            (m::QUEUE_DRIVER_LOW, m::QUEUE_DRIVER_HIGH, avail),
            (m::QUEUE_DEVICE_LOW, m::QUEUE_DEVICE_HIGH, used),
        ] {
            self.regs.write(lo, v as u32);
            self.regs.write(hi, (v >> 32) as u32);
        }
        self.regs.write(m::QUEUE_READY, 1);
        Ok(())
    }
    fn notify(&mut self, q: u16) {
        barrier();
        self.regs.write(m::QUEUE_NOTIFY, u32::from(q));
    }
    fn config32(&mut self, off: usize) -> u32 {
        self.regs.read(m::CONFIG + off)
    }
    fn shm(&self, _id: u8) -> Option<(u64, u64)> {
        None
    }
}

/// Orders ring writes before the doorbell.
#[inline]
pub fn barrier() {
    #[cfg(all(target_arch = "aarch64", target_os = "none"))]
    // SAFETY: a full-system data synchronisation barrier has no memory-safety effect.
    unsafe {
        core::arch::asm!("dsb sy", options(nostack, preserves_flags))
    };
    core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
}

/// Sized volatile access to one PCI BAR region (common, notify, device config).
pub trait Io {
    fn r8(&mut self, addr: u64) -> u8;
    fn r16(&mut self, addr: u64) -> u16;
    fn r32(&mut self, addr: u64) -> u32;
    fn w8(&mut self, addr: u64, v: u8);
    fn w16(&mut self, addr: u64, v: u16);
    fn w32(&mut self, addr: u64, v: u32);
}

/// Physical MMIO with the MMU off (VA = PA).
pub struct PhysIo;

impl Io for PhysIo {
    fn r8(&mut self, a: u64) -> u8 {
        // SAFETY (all six): callers only pass addresses inside BARs this driver assigned and
        // enabled, naturally aligned for the width; device memory, exclusively owned.
        unsafe { core::ptr::read_volatile(a as usize as *const u8) }
    }
    fn r16(&mut self, a: u64) -> u16 {
        unsafe { core::ptr::read_volatile(a as usize as *const u16) }
    }
    fn r32(&mut self, a: u64) -> u32 {
        unsafe { core::ptr::read_volatile(a as usize as *const u32) }
    }
    fn w8(&mut self, a: u64, v: u8) {
        unsafe { core::ptr::write_volatile(a as usize as *mut u8, v) }
    }
    fn w16(&mut self, a: u64, v: u16) {
        unsafe { core::ptr::write_volatile(a as usize as *mut u16, v) }
    }
    fn w32(&mut self, a: u64, v: u32) {
        unsafe { core::ptr::write_volatile(a as usize as *mut u32, v) }
    }
}

/// Addresses of the modern virtio-pci structures, resolved by [`crate::pci`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PciLayout {
    pub device_id: u32,
    pub common: u64,
    pub notify: u64,
    pub notify_mult: u32,
    pub device: u64,
    /// Host-visible memory (shared memory region id 1, `VIRTIO_GPU_SHM_ID_HOST_VISIBLE`).
    pub hostmem: Option<(u64, u64)>,
}

// virtio_pci_common_cfg offsets.
const C_DFSELECT: u64 = 0x00;
const C_DF: u64 = 0x04;
const C_GFSELECT: u64 = 0x08;
const C_GF: u64 = 0x0c;
const C_STATUS: u64 = 0x14;
const C_Q_SELECT: u64 = 0x16;
const C_Q_SIZE: u64 = 0x18;
const C_Q_ENABLE: u64 = 0x1c;
const C_Q_NOFF: u64 = 0x1e;
const C_Q_DESC: u64 = 0x20;
const C_Q_DRIVER: u64 = 0x28;
const C_Q_DEVICE: u64 = 0x30;

/// virtio 1.x over PCI.
pub struct PciTransport<I: Io> {
    io: I,
    l: PciLayout,
}

impl<I: Io> PciTransport<I> {
    pub fn new(io: I, l: PciLayout) -> Self {
        Self { io, l }
    }
    fn w64(&mut self, a: u64, v: u64) {
        self.io.w32(a, v as u32);
        self.io.w32(a + 4, (v >> 32) as u32);
    }
}

impl<I: Io> Transport for PciTransport<I> {
    fn device_id(&mut self) -> u32 {
        self.l.device_id
    }
    fn reset(&mut self) {
        self.io.w8(self.l.common + C_STATUS, 0);
        for _ in 0..1_000_000 {
            if self.io.r8(self.l.common + C_STATUS) == 0 {
                break;
            }
        }
    }
    fn status(&mut self) -> u8 {
        self.io.r8(self.l.common + C_STATUS)
    }
    fn set_status(&mut self, s: u8) {
        self.io.w8(self.l.common + C_STATUS, s);
    }
    fn device_features(&mut self) -> u64 {
        let c = self.l.common;
        self.io.w32(c + C_DFSELECT, 0);
        let lo = self.io.r32(c + C_DF);
        self.io.w32(c + C_DFSELECT, 1);
        let hi = self.io.r32(c + C_DF);
        u64::from(lo) | (u64::from(hi) << 32)
    }
    fn set_driver_features(&mut self, f: u64) {
        let c = self.l.common;
        self.io.w32(c + C_GFSELECT, 0);
        self.io.w32(c + C_GF, f as u32);
        self.io.w32(c + C_GFSELECT, 1);
        self.io.w32(c + C_GF, (f >> 32) as u32);
    }
    fn queue_max(&mut self, q: u16) -> u16 {
        self.io.w16(self.l.common + C_Q_SELECT, q);
        self.io.r16(self.l.common + C_Q_SIZE)
    }
    fn setup_queue(
        &mut self,
        q: u16,
        size: u16,
        desc: u64,
        avail: u64,
        used: u64,
    ) -> Result<(), TransportError> {
        let c = self.l.common;
        self.io.w16(c + C_Q_SELECT, q);
        let max = self.io.r16(c + C_Q_SIZE);
        if max < size || self.io.r16(c + C_Q_ENABLE) != 0 {
            return Err(TransportError::Queue);
        }
        self.io.w16(c + C_Q_SIZE, size);
        self.w64(c + C_Q_DESC, desc);
        self.w64(c + C_Q_DRIVER, avail);
        self.w64(c + C_Q_DEVICE, used);
        self.io.w16(c + C_Q_ENABLE, 1);
        Ok(())
    }
    fn notify(&mut self, q: u16) {
        let c = self.l.common;
        self.io.w16(c + C_Q_SELECT, q);
        let off = u64::from(self.io.r16(c + C_Q_NOFF)) * u64::from(self.l.notify_mult);
        barrier();
        self.io.w16(self.l.notify + off, q);
    }
    fn config32(&mut self, off: usize) -> u32 {
        self.io.r32(self.l.device + off as u64)
    }
    fn shm(&self, id: u8) -> Option<(u64, u64)> {
        if id == 1 {
            self.l.hostmem
        } else {
            None
        }
    }
}
