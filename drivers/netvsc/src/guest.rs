//! Guest harness: runs at EL1 with the MMU off on one vCPU under QEMU virt (see README).
//!
//! 1. Probe: the SMCCC vendor-UID query over `hvc #0` (AZ05's `hv::detect`). Under QEMU
//!    there is no Hyper-V, so it must print `T0 UNSUPPORTED netvsc hyperv_absent` and stop
//!    there. On Hyper-V it would connect VMBus, open the network offer and run
//!    `stack::probe`; that needs AZ02 (Azure boot) and a page allocator, so it reports
//!    `T0 UNSUPPORTED netvsc connect_needs_az02`.
//! 2. Negative control on the target itself: a malformed RNDIS PACKET_MSG (data offset past
//!    the message) and a good one in a receive buffer in guest RAM. The bad one must be
//!    rejected with `bad_data_bounds`, the good one must still parse to its frame.
//!
//! STUB (AZ04): console is QEMU virt's PL011 at a fixed address, not the SPCR one.

use core::arch::{asm, global_asm};
use core::fmt::Write;
use core::ptr::{read_volatile, write_volatile};
use tirol_netvsc::rndis::{self, Host};
use tirol_netvsc::Region;
use tirol_vmbus::{hv, Platform};

global_asm!(include_str!("entry.S"));

const UART: usize = 0x0900_0000;
const PAGE: usize = 4096;

struct Uart;
impl Write for Uart {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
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

fn off() -> ! {
    // SAFETY: PSCI SYSTEM_OFF through the HVC conduit QEMU virt advertises at EL1.
    unsafe { asm!("hvc #0", in("x0") 0x8400_0008u64, options(nostack)) };
    loop {
        // SAFETY: nothing else to do; the host stops QEMU if PSCI did not.
        unsafe { asm!("wfi") };
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    let _ = writeln!(Uart, "T0 PANIC {}", info.message());
    off()
}

#[no_mangle]
extern "C" fn harness_exception(esr: u64, elr: u64, far: u64) -> ! {
    let _ = writeln!(
        Uart,
        "T0 PANIC exception esr={esr:#x} elr={elr:#x} far={far:#x}"
    );
    off()
}

/// The real hypercall path: SMCCC 1.2, x0..x7 in and out.
struct Hw;
impl Platform for Hw {
    fn hvc(&mut self, x: [u64; 8]) -> [u64; 8] {
        let mut r = x;
        // SAFETY: an SMCCC call; the hypervisor preserves x18 and up and the stack.
        unsafe {
            asm!("hvc #0",
                inout("x0") r[0], inout("x1") r[1], inout("x2") r[2], inout("x3") r[3],
                inout("x4") r[4], inout("x5") r[5], inout("x6") r[6], inout("x7") r[7],
                out("x8") _, out("x9") _, out("x10") _, out("x11") _, out("x12") _,
                out("x13") _, out("x14") _, out("x15") _, out("x16") _, out("x17") _,
                options(nostack));
        }
        r
    }
    fn alloc(&mut self, _pages: usize) -> Option<Region> {
        None
    }
}

#[repr(C, align(4096))]
struct Pages([u8; PAGE]);
static mut RECV: Pages = Pages([0; PAGE]);

fn put(r: &Region, off: usize, words: &[u32]) {
    for (i, w) in words.iter().enumerate() {
        r.write_u32(off + 4 * i, *w);
    }
}

/// The malformed-then-good control. Returns whether both outcomes are the expected ones.
fn rndis_case(u: &mut Uart) -> bool {
    // SAFETY: MMU off, identity addresses; RECV is 4 KiB aligned and used only here, once.
    let base = core::ptr::addr_of_mut!(RECV) as *mut u8;
    let r = unsafe { Region::new(base as u64, base, PAGE) };
    r.zero();
    let frame_len = 60u32;
    // Bad: data offset 4000 in a 104-byte message.
    put(&r, 0, &[rndis::PACKET_MSG, 44 + frame_len, 4000, frame_len]);
    // Good: data right after the 44-byte header.
    put(
        &r,
        2048,
        &[rndis::PACKET_MSG, 44 + frame_len, 36, frame_len],
    );
    r.write_bytes(2048 + 44, &[0xffu8; 6]);
    let bad = rndis::parse(&r, 0, 104);
    let good = rndis::parse(&r, 2048, 104);
    let _ = writeln!(
        u,
        "NETVSC rndis bad={}",
        match bad {
            Err(d) => d.code(),
            Ok(_) => "accepted",
        }
    );
    let _ = writeln!(u, "NETVSC rndis good={good:?}");
    matches!(bad, Err(rndis::Drop::BadDataBounds))
        && good
            == Ok(Host::Packet {
                off: 2048 + 44,
                len: 60,
            })
        && r.read_u8(2048 + 44) == 0xff
}

#[no_mangle]
extern "C" fn harness_main() -> ! {
    let mut u = Uart;
    let _ = writeln!(u, "NETVSC start az07");
    let mut p = Hw;
    match hv::detect(&mut p) {
        Ok(_) => {
            // STUB (AZ02): no Azure boot path yet; connecting needs a page allocator.
            let _ = writeln!(u, "NETVSC probe hyperv");
            let _ = writeln!(u, "T0 UNSUPPORTED netvsc connect_needs_az02");
        }
        Err((_, e)) => {
            let _ = writeln!(u, "NETVSC probe no-hyperv");
            let _ = writeln!(u, "T0 UNSUPPORTED netvsc {}", e.code());
        }
    }
    let ok = rndis_case(&mut u);
    let _ = writeln!(
        u,
        "NETVSC rndis-drop-then-receive {}",
        if ok { "pass" } else { "fail" }
    );
    let _ = writeln!(u, "NETVSC end");
    off()
}
