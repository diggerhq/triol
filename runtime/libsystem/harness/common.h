/* C04 test harness shared definitions (test configuration only). Apache-2.0. */
#ifndef C04_COMMON_H
#define C04_COMMON_H
typedef unsigned long u64;
typedef long i64;
typedef unsigned int u32;
typedef int i32;
typedef unsigned char u8;

/* Control operations, svc #0x7e, x16 = op (driver -> fake kernel only). */
#define CTL_PRINT    1 /* x0 = ptr, x1 = len: one "C04 T ..." line */
#define CTL_SCRIPT   2 /* x0 = ptr to struct script; next library svc gets this raw result */
#define CTL_TPIDRRO  3 /* x0 = new TPIDRRO_EL0 value */
#define CTL_NSVC     4 /* returns the number of library svc #0x80 calls so far */

struct script {
  u64 armed;    /* kernel clears it when consumed */
  u64 want_x16; /* expected selector */
  u64 want_x0, want_x1, want_x2;
  u64 check_args; /* 1: compare x0..x2 as well */
  u64 carry;    /* raw result: PSTATE.C */
  u64 x0;       /* raw result: x0 */
  u64 resume_after_exit; /* for x16 = 1: resume the caller instead of ending it */
};
#endif
