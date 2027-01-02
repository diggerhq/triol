/* L04 test harness shared definitions (test configuration only). Apache-2.0.
 * Reuses C04's boot.S and link.ld (runtime/libsystem/harness) unchanged, by path. */
#ifndef L04_COMMON_H
#define L04_COMMON_H
typedef unsigned long u64;
typedef long i64;
typedef unsigned int u32;
typedef int i32;
typedef unsigned short u16;
typedef unsigned char u8;

/* Control operations, svc #0x7e, x16 = op (driver -> fake kernel only). */
#define CTL_PRINT 1   /* x0 = ptr, x1 = len: one "L04 T ..." line */
#define CTL_SCRIPT 2  /* x0 = struct script *: the next library trap gets this raw result */
#define CTL_TPIDRRO 3 /* x0 = new TPIDRRO_EL0 value */
#define CTL_MIG 4     /* x0 = struct migscript *: the next mach_msg_trap is served by it */
#define CTL_STAT 5    /* x0 = struct kstat *: copy of the kernel's counters */

struct script {
  u64 armed;     /* kernel clears it when consumed */
  u64 want_x16;  /* expected selector (sign-extended for Mach traps) */
  u64 want_x0, want_x1, want_x2;
  u64 want_x3, want_x4, want_x5;
  u64 check_args;
  u64 carry; /* raw result: PSTATE.C */
  u64 x0;    /* raw result: x0 */
  u64 result_x1; /* raw x1 on success */
  u64 resume_after_exit;
};

struct migscript {
  u64 armed;
  u64 nkr;              /* first nkr traps return kr[i] without touching the message */
  u32 kr[4];
  const u8 *want;       /* expected request bytes (msgh_local_port is not compared) */
  u64 want_len;
  const u8 *reply;      /* reply written over the message buffer */
  u64 reply_len;
  u64 final_kr;         /* trap result with the reply */
};

struct kstat {
  u64 nsvc, nmsg, last_id, last_option, last_send, last_rcv_size, mismatches;
  u64 reply_ports, modrefs, modref_task, modref_port, modref_right, modref_delta;
  u64 unsupported;
};

#define FAKE_TASK 0x203u
#define FAKE_PORT 0x103u
#define FAKE_REPLY_BASE 0x700u
#define SWEEP_RC 0x1234
#endif
