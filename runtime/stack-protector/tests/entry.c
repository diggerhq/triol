// Test-only C05 extension. The host checks the symbol and mapping first.
// No EL0 code can run or race this store before the final eret.
#include "../../start/harness/kernel.c"
extern _Bool seed(u64 *, _Bool);
extern void __real_c05_enter_el0(const u64 *) __attribute__((noreturn));

void __wrap_c05_enter_el0(const u64 *frame) {
    const u64 *d = (const u64 *)DESC_PA;
    u64 *slot = (u64 *)d[14];
    if (!seed(slot, (SYSREG_R(ID_AA64ISAR0_EL1) >> 60) && !d[15])) {
        puts_("T0 UNSUPPORTED k10 entropy_source\n");
        power_off();
    }
    // Compare a short sample across disposable test boots, never print a full guard.
    puts_("SEEDED ");
    puthex(*slot & 0xffffffff);
    puts_("\n");
    __real_c05_enter_el0(frame);
}
