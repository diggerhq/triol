// Test only. Reuse C04-2's pre-eret guard seed and C05's mappings and exit path.
#define trap base_trap
#include "../../stack-protector/tests/entry.c"
#undef trap

void trap(u64 kind, u64 *f) {
    u64 esr = SYSREG_R(ESR_EL1);
    if (kind == 8 && !(f[32] & 15) && esr >> 26 == 0x15) {
        if ((esr & 0xffff) == 0xc043) {
            puts_("T0 UNSUPPORTED 1 svc_49219\n");
            power_off();
        }
        if ((esr & 0xffff) == 0x80 && f[16] == 4) {
            // General registers only, like the base handler. Preserve caller SIMD.
            u64 fd = f[0], buf = f[1], n = f[2];
            if ((fd != 1 && fd != 2) || n > 4096 || !user_readable(buf, n))
                die("bad write");
            el0_traps++;
            f[32] &= ~(1ul << 29);
            u64 mode = ((const u64 *)DESC_PA)[6] >> 8;
            if (mode == 2 && writes) {
                f[32] |= 1ul << 29;
                f[0] = 9;
                return;
            }
            if (mode == 3) n = 0;
            if ((mode == 1 || mode == 2) && n > 3) n = 3;
            puts_(fd == 1 ? "OUT " : "ERR ");
            for (u64 i = 0; i < n; ++i) {
                u8 b = ((const u8 *)buf)[i];
                putc_("0123456789abcdef"[b >> 4]);
                putc_("0123456789abcdef"[b & 15]);
            }
            puts_("\n");
            writes++;
            f[0] = n;
            return;
        }
    }
    base_trap(kind, f);
}
