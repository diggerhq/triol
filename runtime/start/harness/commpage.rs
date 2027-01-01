//! Standalone C05 EL1 bridge to the K10 page builder. The harness owns its
//! translation tables and needs only the allocation-free page format.
#![no_std]

#[path = "../../../kernel/commpage/src/caps.rs"]
pub mod caps;
#[path = "../../../kernel/commpage/src/layout.rs"]
pub mod layout;
#[path = "../../../kernel/commpage/src/page.rs"]
pub mod page;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

// Called once by kmain with disjoint, zeroed, aligned BSS frames and a
// six-word register snapshot. QEMU virt runs one CPU with 512 MiB of RAM.
#[no_mangle]
pub extern "C" fn c05_commpage(
    regs: &[u64; 6],
    rw: &mut [u8; layout::AREA],
    ro: &mut [u8; layout::AREA],
    bases: &mut [u64; 2],
) -> u32 {
    let [isar0, isar1, pfr0, mmfr2, mmfr0, ctr] = *regs;
    let facts = page::Facts {
        id: caps::IdRegs {
            isar0,
            isar1,
            pfr0,
            mmfr2,
        },
        mmfr0,
        ctr,
        ncpu: 1,
        memsize: 512 << 20,
    };
    let Ok(pages) = page::build(&facts, &page::TimeInit::default()) else {
        return 0;
    };
    *rw = pages.rw;
    *ro = pages.ro;
    *bases = [layout::RW_BASE, layout::RO_BASE];
    1
}
