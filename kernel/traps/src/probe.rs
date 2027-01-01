//! Raw EL0 probe and register sentinels, for the QEMU probe here and for B03.
//!
//! The probe is position independent and touches no memory except in the
//! `LOAD` entry, so it can run from any executable page (or, with the MMU off,
//! from RAM). Each word below is also assembled from mnemonics in `entry.S`
//! (`tirol_el0_probe`); `check.sh` compares the two encodings.

/// Probe entry points, byte offsets from the start of [`PROBE_WORDS`].
pub const ENTRY_ROUND_TRIP: usize = 0x00;
pub const ENTRY_EXIT: usize = 0x20;
pub const ENTRY_BRK: usize = 0x30;
pub const ENTRY_LOAD: usize = 0x38;

/// `svc` immediates the probe uses. 0x80 is the synthetic BSD trap (A02).
pub const SVC_CHECK_ENTRY: u16 = 0x10;
pub const SVC_CHECK_KEPT: u16 = 0x11;
pub const SVC_CHECK_RESULT: u16 = 0x12;
pub const SVC_NO_FAULT: u16 = 0x13;
pub const SVC_FAIL: u16 = 0x1f;
pub const SVC_BSD: u16 = 0x80;

/// Byte offset of the `udf #7` that ends the round trip with a user fault.
pub const UDF_OFFSET: u64 = 0x10;
pub const UDF_IMM: u16 = 7;
pub const BRK_IMM: u16 = 0x42;
/// The exit probe calls selector 1 (exit) with this status.
pub const EXIT_SELECTOR: u64 = 1;
pub const EXIT_STATUS: i32 = 37;

/// Value the supervisor writes to x0 at `SVC_CHECK_KEPT`, with carry set.
pub const RESULT_X0: u64 = 0x0000_0000_007e_5017;
/// SP_EL0 sentinel. The probe never dereferences it.
pub const SENTINEL_SP: u64 = 0x0000_7fff_5ff0_0000;

/// Sentinel for x`n`: distinct, nonzero, never a plausible address.
pub const fn sentinel(n: usize) -> u64 {
    0xa070_0000_0000_0000 | ((n as u64) << 40) | (0x5eed << 16) | n as u64
}

pub const fn sentinels() -> [u64; 31] {
    let mut x = [0; 31];
    let mut n = 0;
    while n < 31 {
        x[n] = sentinel(n);
        n += 1;
    }
    x
}

/// Little-endian A64 instruction words.
pub const PROBE_WORDS: [u32; 16] = [
    0xd400_0201, // 00 svc #0x10      entry registers must be the sentinels
    0xd400_0221, // 04 svc #0x11      unchanged after one round trip; sup sets x0, C
    0x5400_0083, // 08 b.cc 0x18      carry written by the supervisor must be visible
    0xd400_0241, // 0c svc #0x12      x0 == RESULT_X0, the rest unchanged
    0x0000_0007, // 10 udf #7         user fault, ends the run
    0x1400_0000, // 14 b .
    0xd400_03e1, // 18 svc #0x1f      carry lost
    0x1400_0000, // 1c b .
    0xd280_0030, // 20 mov x16, #1    exit selector
    0xd280_04a0, // 24 mov x0, #37
    0xd400_1001, // 28 svc #0x80
    0x1400_0000, // 2c b .
    0xd420_0840, // 30 brk #0x42
    0x1400_0000, // 34 b .
    0xf940_0001, // 38 ldr x1, [x0]   x0 chosen by the kernel (guard page, odd address)
    0xd400_0261, // 3c svc #0x13      the load did not fault
];

pub const fn svc_word(imm: u16) -> u32 {
    0xd400_0001 | (imm as u32) << 5
}
