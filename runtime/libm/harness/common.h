/* L12 test harness shared definitions (test configuration only). Original, Apache-2.0.
 * Reuses C04's boot.S (runtime/libsystem/harness) unchanged, by path. */
#ifndef L12_COMMON_H
#define L12_COMMON_H
typedef unsigned long u64;
typedef long i64;
typedef unsigned int u32;
typedef int i32;
typedef unsigned char u8;

/* svc #0x7e from the driver, x16 = op */
#define CTL_PRINT 1 /* x0 = ptr, x1 = len: one "L12 T ..." line */
#define CTL_UNSUP 2 /* returns the number of brk #0x4c12 traps taken so far */
#define CTL_EXIT 3  /* back to kmain */

/* A vector record: the inputs, the oracle's result and flags (tools/oracle.py). */
struct rec { u64 a, b, c, want, aux, flags; };
#define R_SKIP 1u      /* result unspecified by C/Darwin: not graded */
#define R_SKIP_AUX 2u  /* aux output unspecified: not graded */
#define R_ZS_ANY 4u    /* either sign of zero is acceptable */

/* kind = res | arg | aux */
#define RES_D 1u    /* double in d0 */
#define RES_F 2u    /* float in s0 */
#define RES_I 3u    /* int in w0 */
#define RES_L 4u    /* long in x0 */
#define RES_DD 5u   /* doubles in d0 (want) and d1 (aux) */
#define RES_FF 6u   /* floats in s0 (want) and s1 (aux) */
#define RES_MASK 15u
#define ARG_X0_C 16u   /* x0 = c (an integer argument) */
#define ARG_X0_PTR 32u /* x0 = &aux output */
#define AUX_I 256u     /* *(int *)x0 == aux */
#define AUX_D 512u     /* *(double *)x0 == aux (bits, NaN == NaN) */
#define AUX_F 768u     /* *(float *)x0 == aux */
#define AUX_QUO 1024u  /* remquo: sign and low 3 bits of *(int *)x0 */
#define AUX_MASK (15u << 8)

struct fn { u64 addr; u32 kind; u32 pad; u64 data; u64 n; const char *name; };
#endif
