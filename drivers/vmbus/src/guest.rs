//! Guest harness: runs at EL1 with the MMU off on one vCPU (see README, "Guest run").
//!
//! 1. Probe: the real SMCCC vendor-UID query over `hvc #0`. Under QEMU TCG (no Hyper-V) it
//!    must report `T0 UNSUPPORTED vmbus hyperv_absent` and never touch SynIC registers.
//!    On Hyper-V it would go on to `Vmbus::connect` (needs AZ02 to boot there).
//! 2. Ring: two rings in guest RAM, the negative control on the target itself: ring A's
//!    write index is corrupted, A is rejected, B still delivers its packet, A's read index
//!    is unchanged.
//!
//! STUB (AZ04): console is QEMU virt's PL011 at a fixed address, not the SPCR one.

use core::arch::{asm, global_asm};
use core::fmt::Write;
use core::ptr::{read_volatile, write_volatile};
use tirol_vmbus::abi::*;
use tirol_vmbus::ring::{RecvError, Ring, RingError};
use tirol_vmbus::{hv, Error, Platform, Region};

global_asm!(include_str!("entry.S"));

const UART: usize = 0x0900_0000;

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
struct Pages([u8; 4 * PAGE]);
static mut RINGS: Pages = Pages([0; 4 * PAGE]);

fn ring_case(u: &mut Uart) -> bool {
    // SAFETY: MMU off, identity addresses; RINGS is used only here, once.
    let base = core::ptr::addr_of_mut!(RINGS) as *mut u8;
    let all = unsafe { Region::new(base as u64, base, 4 * PAGE) };
    all.zero();
    let a = Ring::new(all.slice(0, 2 * PAGE));
    let b = Ring::new(all.slice(2 * PAGE, 2 * PAGE));
    let ok_a = a.send(PKT_DATA_INBAND, 0, 0xa, b"channel-a").is_ok();
    let ok_b = b.send(PKT_DATA_INBAND, 0, 0xb, b"channel-b").is_ok();
    let b_before = b.region().read_u32(RING_WRITE_INDEX);
    a.region().write_u32(RING_WRITE_INDEX, a.data_size() + 64);
    let mut buf = [0u8; 64];
    let ra = a.recv(&mut buf);
    let a_read = a.region().read_u32(RING_READ_INDEX);
    let rb = b.recv(&mut buf);
    let b_ok =
        matches!(rb, Ok(Some(p)) if p.trans_id == 0xb && p.len == 16 && &buf[..9] == b"channel-b");
    let a_rejected = ra
        == Err(RecvError::Ring(RingError::BadWriteIndex(
            a.data_size() + 64,
        )));
    let _ = writeln!(u, "VMBUS ring a={ra:?} a_read_index={a_read}");
    let _ = writeln!(u, "VMBUS ring b={rb:?} b_write_index={b_before}");
    ok_a && ok_b && a_rejected && a_read == 0 && b_ok
}

#[no_mangle]
extern "C" fn harness_main() -> ! {
    let mut u = Uart;
    let _ = writeln!(u, "VMBUS start az05");
    let mut p = Hw;
    match hv::detect(&mut p) {
        Ok(uid) => {
            let _ = writeln!(
                u,
                "VMBUS probe hyperv uid={:08x}-{:08x}-{:08x}-{:08x}",
                uid[0], uid[1], uid[2], uid[3]
            );
            // STUB (AZ02): no Azure boot path yet; connecting needs a page allocator.
            let _ = writeln!(u, "T0 UNSUPPORTED vmbus connect_needs_az02");
        }
        Err((uid, e)) => {
            let _ = writeln!(
                u,
                "VMBUS probe uid={:08x}-{:08x}-{:08x}-{:08x}",
                uid[0], uid[1], uid[2], uid[3]
            );
            let _ = writeln!(u, "T0 UNSUPPORTED vmbus {}", e.code());
            let _ = matches!(e, Error::NotHyperV);
        }
    }
    let ring = ring_case(&mut u);
    let _ = writeln!(
        u,
        "VMBUS ring-isolation {}",
        if ring { "pass" } else { "fail" }
    );
    let _ = writeln!(u, "VMBUS end");
    off()
}
