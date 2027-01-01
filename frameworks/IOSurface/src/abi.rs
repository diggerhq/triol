//! Interface values. IOReturn codes and IOSurface lock options are public interface facts
//! (PROVENANCE.json); pixel formats are the public four-character codes. Selector numbers
//! and property keys are Tirol's own v0 wire choice, not Apple's private user-client ABI.

/// `kern_return_t` / `IOReturn`.
pub type IoReturn = u32;

/// `sys_iokit | sub_iokit_common`: `err_system(0x38)`.
const IOKIT_COMMON: u32 = 0xE000_0000;
const fn iokit(code: u32) -> IoReturn {
    IOKIT_COMMON | code
}

pub const K_IO_RETURN_SUCCESS: IoReturn = 0;
pub const K_IO_RETURN_NO_MEMORY: IoReturn = iokit(0x2BD);
pub const K_IO_RETURN_NO_RESOURCES: IoReturn = iokit(0x2BE);
pub const K_IO_RETURN_BAD_ARGUMENT: IoReturn = iokit(0x2C2);
pub const K_IO_RETURN_UNSUPPORTED: IoReturn = iokit(0x2C7);
pub const K_IO_RETURN_VM_ERROR: IoReturn = iokit(0x2C8);
pub const K_IO_RETURN_INTERNAL_ERROR: IoReturn = iokit(0x2C9);
pub const K_IO_RETURN_NOT_PERMITTED: IoReturn = iokit(0x2E2);
pub const K_IO_RETURN_NOT_FOUND: IoReturn = iokit(0x2F0);

/// `IOSurfaceLockOptions`.
pub const K_IOSURFACE_LOCK_READ_ONLY: u32 = 0x1;
pub const K_IOSURFACE_LOCK_AVOID_SYNC: u32 = 0x2;
pub const LOCK_OPTIONS: u32 = K_IOSURFACE_LOCK_READ_ONLY | K_IOSURFACE_LOCK_AVOID_SYNC;

/// `Spec::flags` bit: the surface can be found by id from any task (`kIOSurfaceIsGlobal`).
pub const CREATE_GLOBAL: u32 = 0x1;

/// Four-character code, big-endian as written: `fourcc(b"BGRA") == 0x42475241`.
pub const fn fourcc(c: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*c)
}

/// `kCVPixelFormatType_32BGRA`: CAMetalLayer / MTLPixelFormatBGRA8Unorm.
pub const PF_BGRA: u32 = fourcc(b"BGRA");
/// `kCVPixelFormatType_32RGBA`.
pub const PF_RGBA: u32 = fourcc(b"RGBA");
/// `kCVPixelFormatType_ARGB2101010LEPacked`: MTLPixelFormatBGR10A2Unorm.
pub const PF_L10R: u32 = fourcc(b"l10r");
/// `kCVPixelFormatType_64RGBAHalf`: MTLPixelFormatRGBA16Float (EDR layers).
pub const PF_RGHA: u32 = fourcc(b"RGhA");
/// `kCVPixelFormatType_128RGBAFloat`: MTLPixelFormatRGBA32Float.
pub const PF_RGFA: u32 = fourcc(b"RGfA");
/// `kCVPixelFormatType_OneComponent8`: MTLPixelFormatR8Unorm.
pub const PF_L008: u32 = fourcc(b"L008");
/// `kCVPixelFormatType_OneComponent16`.
pub const PF_L016: u32 = fourcc(b"L016");
/// `kCVPixelFormatType_TwoComponent8`: MTLPixelFormatRG8Unorm.
pub const PF_2C08: u32 = fourcc(b"2C08");
/// `kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange`.
pub const PF_420V: u32 = fourcc(b"420v");
/// `kCVPixelFormatType_420YpCbCr8BiPlanarFullRange`.
pub const PF_420F: u32 = fourcc(b"420f");
/// `kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange`.
pub const PF_X420: u32 = fourcc(b"x420");

/// `vm_region` user tag of surface mappings (`VM_MEMORY_IOSURFACE`).
pub const VM_MEMORY_IOSURFACE: u8 = tirol_machvm::abi::VM_MEMORY_IOSURFACE;

// ---- Tirol v0 user-client selectors (scalar in, scalar out) ----

/// `(width, height, pixel_format, bytes_per_row, flags, alloc_size)` → `(id, addr, alloc_size, bytes_per_row)`.
pub const SEL_CREATE: u32 = 0;
/// `(id)` → `()`. Drops one use; the last use unmaps.
pub const SEL_RELEASE: u32 = 1;
/// `(id, options)` → `(seed)`.
pub const SEL_LOCK: u32 = 2;
/// `(id, options)` → `(seed)`.
pub const SEL_UNLOCK: u32 = 3;
/// `(id)` → `(addr, alloc_size)`.
pub const SEL_LOOKUP: u32 = 4;
/// `(id)` → `(port name)`.
pub const SEL_CREATE_PORT: u32 = 5;
/// `(port name)` → `(id, addr, alloc_size)`.
pub const SEL_LOOKUP_PORT: u32 = 6;
/// `(id, key)` → `(value)`.
pub const SEL_GET: u32 = 7;
/// `(id, offset, src_addr, len)` → `()`. Copies caller bytes into the surface.
pub const SEL_WRITE: u32 = 8;
/// `(id, offset, dst_addr, len)` → `()`. Copies surface bytes to the caller.
pub const SEL_READ: u32 = 9;
/// Not implemented: purgeability (`IOSurfaceSetPurgeable`).
pub const SEL_SET_PURGEABLE: u32 = 10;
/// Not implemented: attached values (`IOSurfaceSetValue`).
pub const SEL_SET_VALUE: u32 = 11;
/// Not implemented: attached values (`IOSurfaceCopyValue`).
pub const SEL_COPY_VALUE: u32 = 12;

// ---- property keys for SEL_GET: key | plane << 8 ----

pub const KEY_WIDTH: u32 = 0;
pub const KEY_HEIGHT: u32 = 1;
pub const KEY_PIXEL_FORMAT: u32 = 2;
pub const KEY_BYTES_PER_ELEMENT: u32 = 3;
pub const KEY_BYTES_PER_ROW: u32 = 4;
pub const KEY_ALLOC_SIZE: u32 = 5;
pub const KEY_PLANE_COUNT: u32 = 6;
pub const KEY_SEED: u32 = 7;
pub const KEY_ELEMENT_WIDTH: u32 = 8;
pub const KEY_ELEMENT_HEIGHT: u32 = 9;
pub const KEY_PLANE_OFFSET: u32 = 10;
pub const KEY_PLANE_SIZE: u32 = 11;
/// Shift of the plane index in a key.
pub const KEY_PLANE_SHIFT: u32 = 8;
