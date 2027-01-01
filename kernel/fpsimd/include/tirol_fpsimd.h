/* Tirol B08 FP/SIMD API for C callers (test kernels such as C05's harness).
 * Assemble kernel/fpsimd/src/fpsimd.S with clang and link it. Original, Apache-2.0. */
#ifndef TIROL_FPSIMD_H
#define TIROL_FPSIMD_H
/* No libc headers: usable from -ffreestanding -nostdinc kernels. */

/* V0..V31 then FPCR, FPSR: 528 bytes, same layout as Rust tirol_fpsimd::FpState. */
struct tirol_fp_state {
  __uint128_t v[32];
  __UINT64_TYPE__ fpcr;
  __UINT64_TYPE__ fpsr;
} __attribute__((aligned(16)));

_Static_assert(sizeof(struct tirol_fp_state) == 528, "tirol_fp_state size");
_Static_assert(__builtin_offsetof(struct tirol_fp_state, fpcr) == 512, "fpcr offset");

#define TIROL_FPEN_TRAP_ALL 0u /* EL0 and EL1 FP/SIMD trap */
#define TIROL_FPEN_EL1_ONLY 1u /* EL0 traps (ESR EC 0x07), EL1 does not */
#define TIROL_FPEN_NONE 3u     /* nothing traps */

/* All EL1 only. save/restore need FPEN != 0 (the caller runs at EL1). */
void tirol_fpsimd_enable_el0(void); /* FPEN = 0b11, then ISB */
void tirol_fpsimd_set_fpen(__UINT64_TYPE__ fpen);
__UINT64_TYPE__ tirol_fpsimd_get_fpen(void);
void tirol_fpsimd_save(struct tirol_fp_state *dst);
void tirol_fpsimd_restore(const struct tirol_fp_state *src);

#endif
