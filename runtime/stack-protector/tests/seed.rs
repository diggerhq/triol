#![no_std]

use core::arch::asm;
use tirol_commpage::entropy::Source;
use tirol_stack_protector::initialize;

struct Rndr;
impl Source for Rndr {
    fn next(&mut self) -> Option<u64> {
        let (value, valid): (u64, u64);
        // EL1 harness checks FEAT_RNG before allowing K10 to call us.
        unsafe {
            asm!("mrs {v}, s3_3_c2_c4_0", "cset {ok}, ne",
                 v = out(reg) value, ok = out(reg) valid);
        }
        (valid != 0).then_some(value)
    }
}

#[no_mangle]
pub extern "C" fn seed(slot: &mut u64, present: bool) -> bool {
    initialize(slot, &mut Rndr, present).is_ok()
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop()
    }
}
