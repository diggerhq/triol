//! IOKit interface facts, each with its source. Facts only; no code or comment text
//! copied (A11 decision 2). Files from the public apple-oss-distributions/xnu tag
//! `xnu-12377.121.6` (the A02 pin); hashes in `PROVENANCE.json`.
//!
//! - Routine numbers: `osfmk/device/device.defs`, subsystem `iokit` 2800, counted with
//!   the `__LP64__` user configuration (the kernel-server configuration gives the same
//!   numbers; `tools/count_routines.py` recounts them).
//! - `host_get_io_main` 205: `osfmk/mach/mach_host.defs` (subsystem 200).
//! - `host_self_trap` is Mach trap 29: `osfmk/kern/syscall_sw.c`.
//! - IOReturn codes: `iokit/IOKit/IOReturn.h` (`iokit_common_err(x)` = 0xe0000000 | x).
//! - Binary serialization: `libkern/libkern/OSSerializeBinary.h` and
//!   `libkern/c++/OSSerializeBinary.cpp`.
//! - Registry keys: `iokit/IOKit/IOKitKeys.h`.
//! - Argument layout: MIG rules applied to the routine declarations (4-byte packing,
//!   NDR record before the first plain argument, `c_string` as offset + count + bytes,
//!   variable arrays as count + bytes rounded to 4, complex replies carry only their
//!   descriptors before the NDR). Not yet checked against a Mac-built client.

pub use tirol_mig::wire::{
    BITS_COMPLEX, COPY_SEND, DESC_PORT, HEADER_SIZE, MAKE_SEND_ONCE, MIG_BAD_ARGUMENTS, MIG_BAD_ID,
    NDR, PORT_SEND, PORT_SEND_ONCE, REPLY_ID_DELTA, TRAILER_SIZE,
};

/// 64-bit out-of-line descriptor type (message.h `MACH_MSG_OOL_DESCRIPTOR`).
pub const DESC_OOL: u8 = 1;
pub const PORT_DESC_SIZE: usize = 12;
/// `mach_msg_ool_descriptor64_t`: address u64, deallocate, copy, pad, type, size u32.
pub const OOL_DESC_SIZE: usize = 16;
pub const NDR_SIZE: usize = 8;

// ---- message.h ----
pub const MACH_SEND_INVALID_DEST: u32 = 0x1000_0003;
pub const MACH_SEND_INVALID_VOUCHER: u32 = 0x1000_0005;
pub const MACH_SEND_MSG_TOO_SMALL: u32 = 0x1000_0008;
pub const MACH_SEND_INVALID_REPLY: u32 = 0x1000_0009;
pub const MACH_SEND_NO_BUFFER: u32 = 0x1000_000d;
pub const MACH_SEND_INVALID_HEADER: u32 = 0x1000_0010;
pub const MACH_RCV_TOO_LARGE: u32 = 0x1000_4004;
/// `MACH_MSG_TYPE_MOVE_SEND`, the other disposition a client may name its target with.
pub const MOVE_SEND: u8 = 17;
/// `KERN_INVALID_NAME` (osfmk/mach/kern_return.h).
pub const KERN_INVALID_NAME: i32 = 15;
/// `kIORegistryIterateRecursively` (iokit/IOKit/IORegistryEntry.h).
pub const ITERATE_RECURSIVELY: u32 = 1;
/// The pseudo-property listing all keys (IOKitKeys.h `kIORegistryEntryPropertyKeysKey`).
pub const KEY_PROPERTY_KEYS: &[u8] = b"IORegistryEntryPropertyKeys";

// ---- Mach traps and the host subsystem ----
pub const HOST_SELF_TRAP: i64 = -29;
pub const HOST_GET_IO_MAIN: i32 = 205;

// ---- iokit subsystem 2800 (device.defs) ----
pub const IO_OBJECT_GET_CLASS: i32 = 2800;
pub const IO_OBJECT_CONFORMS_TO: i32 = 2801;
pub const IO_ITERATOR_NEXT: i32 = 2802;
pub const IO_ITERATOR_RESET: i32 = 2803;
pub const IO_REGISTRY_ENTRY_GET_NAME: i32 = 2810;
pub const IO_REGISTRY_ENTRY_GET_PROPERTY_BYTES: i32 = 2812;
pub const IO_REGISTRY_ENTRY_GET_CHILD_ITERATOR: i32 = 2813;
pub const IO_REGISTRY_ENTRY_GET_PARENT_ITERATOR: i32 = 2814;
pub const IO_SERVICE_CLOSE: i32 = 2816;
pub const IO_REGISTRY_GET_ROOT_ENTRY: i32 = 2827;
pub const IO_ITERATOR_IS_VALID: i32 = 2834;
pub const IO_SERVICE_OPEN_EXTENDED: i32 = 2862;
pub const IO_CONNECT_METHOD: i32 = 2865;
pub const IO_REGISTRY_ENTRY_GET_REGISTRY_ENTRY_ID: i32 = 2871;
pub const IO_SERVICE_GET_MATCHING_SERVICE_BIN: i32 = 2880;
pub const IO_SERVICE_GET_MATCHING_SERVICES_BIN: i32 = 2881;
pub const IO_REGISTRY_ENTRY_GET_PROPERTY_BIN_BUF: i32 = 2889;
/// First and last routine ids of the subsystem (2800 + 91 slots).
pub const IOKIT_FIRST: i32 = 2800;
pub const IOKIT_LAST: i32 = 2890;

// ---- IOReturn.h ----
pub const KIO_RETURN_SUCCESS: i32 = 0;
const fn common(x: u32) -> i32 {
    (0xe000_0000u32 | x) as i32
}
pub const KIO_RETURN_NO_MEMORY: i32 = common(0x2bd);
pub const KIO_RETURN_NO_RESOURCES: i32 = common(0x2be);
pub const KIO_RETURN_IPC_ERROR: i32 = common(0x2bf);
pub const KIO_RETURN_NO_DEVICE: i32 = common(0x2c0);
pub const KIO_RETURN_NOT_PRIVILEGED: i32 = common(0x2c1);
pub const KIO_RETURN_BAD_ARGUMENT: i32 = common(0x2c2);
pub const KIO_RETURN_UNSUPPORTED: i32 = common(0x2c7);
pub const KIO_RETURN_VM_ERROR: i32 = common(0x2c8);
pub const KIO_RETURN_NOT_OPEN: i32 = common(0x2cd);
pub const KIO_RETURN_NOT_FOUND: i32 = common(0x2f0);

// ---- OSSerializeBinary.h ----
pub const OSS_DICTIONARY: u32 = 0x0100_0000;
pub const OSS_ARRAY: u32 = 0x0200_0000;
pub const OSS_SET: u32 = 0x0300_0000;
pub const OSS_NUMBER: u32 = 0x0400_0000;
pub const OSS_SYMBOL: u32 = 0x0800_0000;
pub const OSS_STRING: u32 = 0x0900_0000;
pub const OSS_DATA: u32 = 0x0a00_0000;
pub const OSS_BOOLEAN: u32 = 0x0b00_0000;
pub const OSS_OBJECT: u32 = 0x0c00_0000;
pub const OSS_TYPE_MASK: u32 = 0x7f00_0000;
pub const OSS_DATA_MASK: u32 = 0x00ff_ffff;
pub const OSS_END: u32 = 0x8000_0000;
/// `kOSSerializeBinarySignature` "\323\0\0" with its terminator: four bytes.
pub const OSS_SIGNATURE: [u8; 4] = [0xd3, 0, 0, 0];
pub const OSS_INDEXED_SIGNATURE: u8 = 0xd4;

// ---- device.defs types ----
/// `io_name_t` = `c_string[*:128]`.
pub const NAME_MAX: usize = 128;
/// `io_struct_inband_t` = `array[*:4096] of char`.
pub const INBAND_MAX: usize = 4096;
/// `io_scalar_inband64_t` = `array[*:16] of uint64_t`.
pub const SCALAR_MAX: usize = 16;

// ---- IOKitKeys.h ----
pub const KEY_PROVIDER_CLASS: &[u8] = b"IOProviderClass";
pub const KEY_NAME_MATCH: &[u8] = b"IONameMatch";
pub const KEY_PROPERTY_MATCH: &[u8] = b"IOPropertyMatch";
pub const KEY_REGISTRY_ENTRY_ID: &[u8] = b"IORegistryEntryID";
pub const PLANE_SERVICE: &[u8] = b"IOService";
