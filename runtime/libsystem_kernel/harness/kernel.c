/* L04 test harness, EL1 side (test configuration only). Apache-2.0, original code.
 * A deliberately small fake kernel for libsystem_kernel's two trap conventions (A02):
 *   BSD:  svc #0x80, x16 = n >= 0, carry + positive errno in x0 on failure;
 *   Mach: svc #0x80, x16 = -index, kern_return_t in x0, carry meaningless.
 * It is not Tirol's kernel. It returns scripted raw results, serves mach_reply_port,
 * task_self_trap, mod_refs and mach_msg_trap well enough to drive generated MIG clients,
 * and renders the library's unsupported traps (brk #0x4c04 / #0x4c05) as
 * "L04 K UNSUPPORTED" lines. Lines printed here never contain addresses, so both load
 * slides give the same transcript. */
#include "common.h"
#include "gen.h"

#define UART_DR ((volatile u32 *)0x09000000)
#define UART_FR ((volatile u32 *)0x09000018)
#define SPSR_C (1ul << 29)

void run_el0(u64 entry, u64 sp);
void el0_done(void);
void power_off(void);
extern char __el0_stack_top[];

static void putc_(char c) {
  while (*UART_FR & (1u << 5)) {
  }
  *UART_DR = (u32)c;
}
static void puts_(const char *s) { while (*s) putc_(*s++); }
static void puthex(u64 v) {
  char b[17];
  int i = 16;
  b[16] = 0;
  do { b[--i] = "0123456789abcdef"[v & 15]; v >>= 4; } while (v && i);
  puts_("0x");
  puts_(&b[i]);
}
static void putdec(u64 v) {
  char b[21];
  int i = 20;
  b[20] = 0;
  do { b[--i] = (char)('0' + v % 10); v /= 10; } while (v);
  puts_(&b[i]);
}
static void putsdec(i64 v) {
  if (v < 0) { putc_('-'); v = -v; }
  putdec((u64)v);
}

/* The compiler emits these for struct copies in both halves of the harness. */
void *memcpy(void *d, const void *s, u64 n) {
  u8 *a = d;
  const u8 *b = s;
  while (n--) *a++ = *b++;
  return d;
}
void *memset(void *d, int c, u64 n) {
  u8 *a = d;
  while (n--) *a++ = (u8)c;
  return d;
}

struct frame { u64 x[31]; u64 sp, elr, spsr, esr, far; };

static u64 launch;
static struct kstat st;
static struct script *pending;
static struct migscript *mig;
static u64 mig_kr_used;
static u32 next_reply = FAKE_REPLY_BASE;

static u32 g32(const u8 *p) { return p[0] | p[1] << 8 | p[2] << 16 | (u32)p[3] << 24; }
static void p32(u8 *p, u32 v) { p[0] = (u8)v; p[1] = (u8)(v >> 8); p[2] = (u8)(v >> 16); p[3] = (u8)(v >> 24); }

static void end_launch(const char *what, u64 v) {
  puts_("L04 K ");
  puts_(what);
  putc_(' ');
  putdec(launch);
  putc_(' ');
  puthex(v);
  putc_('\n');
  el0_done(); /* does not return here: run_el0 returns in kmain */
}

static void note(const char *what, u64 v) {
  puts_("L04 K ");
  puts_(what);
  putc_(' ');
  putsdec((i64)v);
  putc_('\n');
  st.mismatches++;
}

/* mach_msg_trap(msg, option, send_size, rcv_size, rcv_name, timeout, notify) */
static u64 msg_trap(struct frame *f) {
  u8 *m = (u8 *)f->x[0];
  u32 option = (u32)f->x[1], send = (u32)f->x[2], rcv = (u32)f->x[3], rcv_name = (u32)f->x[4];
  st.nmsg++;
  st.last_option = option;
  st.last_send = send;
  st.last_rcv_size = rcv;
  if (mig && mig_kr_used < mig->nkr) return mig->kr[mig_kr_used++];
  if (option & 1) {
    st.last_id = g32(m + 20);
    if (send != g32(m + 4) || (send & 3) || send < 24) note("BAD_SEND_SIZE", send);
    if (g32(m + 12) != rcv_name) note("BAD_REPLY_PORT", g32(m + 12));
    if (g32(m + 16) != 0) note("BAD_VOUCHER", g32(m + 16));
  }
  if (!(option & 2)) return 0;
  if (rcv_name < FAKE_REPLY_BASE || rcv_name >= next_reply) note("BAD_RCV_NAME", rcv_name);
  if (mig) {
    struct migscript *s = mig;
    mig = 0;
    s->armed = 0;
    if (option & 1) {
      if (send != s->want_len) note("MIG_LEN", send);
      for (u64 i = 0; i < s->want_len && i < send; i++)
        if (i / 4 != 3 && m[i] != s->want[i]) { note("MIG_BYTE", i); break; }
    }
    if (s->reply_len > rcv) note("MIG_REPLY_TOO_BIG", s->reply_len);
    for (u64 i = 0; i < s->reply_len; i++) m[i] = s->reply[i];
    return s->final_kr;
  }
  /* The sweep reply: a 36-byte mig_reply_error_t carrying SWEEP_RC. */
  if (rcv < 36) note("RCV_TOO_SMALL", rcv);
  u32 id = g32(m + 20);
  p32(m + 0, 18); /* MACH_MSG_TYPE_MOVE_SEND_ONCE as the remote disposition */
  p32(m + 4, 36);
  p32(m + 8, 0);
  p32(m + 12, rcv_name);
  p32(m + 16, 0);
  p32(m + 20, id + 100);
  p32(m + 24, 0);
  p32(m + 28, 1);
  p32(m + 32, SWEEP_RC);
  return 0;
}

static void mach_call(struct frame *f, i64 nr) {
  if (nr == NR_MACH_MSG) {
    f->x[0] = msg_trap(f);
  } else if (nr == NR_REPLY_PORT) {
    st.reply_ports++;
    f->x[0] = next_reply++;
  } else if (nr == NR_TASK_SELF) {
    f->x[0] = FAKE_TASK;
  } else if (nr == NR_MOD_REFS) {
    st.modrefs++;
    st.modref_task = f->x[0];
    st.modref_port = f->x[1];
    st.modref_right = f->x[2];
    st.modref_delta = f->x[3];
    f->x[0] = 0;
  } else {
    puts_("L04 K UNSUPPORTED ");
    putdec(launch);
    puts_(" mach_");
    putsdec(nr);
    putc_('\n');
    f->x[0] = 0x2e; /* MACH_SEND_INVALID_DEST-like: any non-zero value */
  }
  f->spsr |= SPSR_C; /* Mach traps do not define carry: leave it set to catch readers */
}

static void lib_call(struct frame *f) {
  st.nsvc++;
  u64 svc_pc = f->elr - 4;
  if (svc_pc < LIB_TEXT_START || svc_pc >= LIB_TEXT_END) note("BADPC", 0);
  if (f->sp & 15) note("MISALIGNED_SP", 0);
  struct script *s = pending;
  if (s && s->armed) {
    pending = 0;
    s->armed = 0;
    int ok = f->x[16] == s->want_x16;
    if (s->check_args)
      ok = ok && f->x[0] == s->want_x0 && f->x[1] == s->want_x1 && f->x[2] == s->want_x2;
    if (s->check_args == 6)
      ok = ok && f->x[3] == s->want_x3 && f->x[4] == s->want_x4 && (u32)f->x[5] == s->want_x5;
    if (!ok) note("SCRIPT_MISMATCH x16=", f->x[16]);
    if (f->x[16] == 1 && !s->resume_after_exit) end_launch("EXIT", (u64)(u32)f->x[0]);
    f->x[0] = s->x0;
    if (s->carry) f->spsr |= SPSR_C; else f->spsr &= ~SPSR_C;
    if ((i64)f->x[16] >= 0) f->x[1] = !s->carry ? s->result_x1 : 0;
    return;
  }
  i64 nr = (i64)f->x[16];
  if (nr < 0) { mach_call(f, nr); return; }
  if (nr == 1) end_launch("EXIT", (u64)(u32)f->x[0]);
  puts_("L04 K UNSUPPORTED ");
  putdec(launch);
  puts_(" bsd_");
  putdec((u64)nr);
  putc_('\n');
  f->x[0] = 78; /* ENOSYS */
  f->x[1] = 0;
  f->spsr |= SPSR_C;
}

static void ctl_call(struct frame *f) {
  if (f->elr - 4 >= LIB_TEXT_START && f->elr - 4 < LIB_TEXT_END) {
    note("CTL_FROM_LIB", 0);
    f->x[0] = (u64)-1;
    return;
  }
  switch (f->x[16]) {
  case CTL_PRINT: {
    const char *p = (const char *)f->x[0];
    puts_("L04 T ");
    for (u64 i = 0; i < f->x[1]; i++) putc_(p[i]);
    putc_('\n');
    f->x[0] = 0;
    break;
  }
  case CTL_SCRIPT:
    pending = (struct script *)f->x[0];
    f->x[0] = 0;
    break;
  case CTL_TPIDRRO:
    __asm__ volatile("msr TPIDRRO_EL0, %0" ::"r"(f->x[0]));
    f->x[0] = 0;
    break;
  case CTL_MIG:
    mig = (struct migscript *)f->x[0];
    mig_kr_used = 0;
    f->x[0] = 0;
    break;
  case CTL_STAT:
    *(struct kstat *)f->x[0] = st;
    f->x[0] = 0;
    break;
  default:
    note("BADCTL", f->x[16]);
    f->x[0] = (u64)-1;
  }
}

void handle_lower_sync(struct frame *f) {
  u64 ec = f->esr >> 26;
  u64 iss = f->esr & 0x1ffffff;
  u64 pc = f->elr;
  int in_lib = pc >= LIB_TEXT_START && pc < LIB_TEXT_END;
  if (ec == 0x15 && (iss & 0xffff) == 0x80) {
    lib_call(f);
  } else if (ec == 0x15 && (iss & 0xffff) == 0x7e) {
    ctl_call(f);
  } else if (ec == 0x3c && in_lib && ((iss & 0xffff) == 0x4c04 || (iss & 0xffff) == 0x4c05)) {
    /* Stand-in for the kernel's T0 UNSUPPORTED: report and resume after the brk. */
    st.unsupported++;
    puts_("L04 K UNSUPPORTED ");
    putdec(launch);
    puts_((iss & 0xffff) == 0x4c04 ? " bsd_" : " mig_");
    putdec(f->x[16]);
    putc_('\n');
    f->x[0] = (u64)-1;
    f->elr += 4;
  } else if (ec == 0x3c) {
    puts_("L04 K BRK ");
    putdec(launch);
    putc_(' ');
    puthex(iss & 0xffff);
    puts_(in_lib ? " lib\n" : " other\n");
    el0_done();
  } else {
    puts_("L04 K FAULT ");
    putdec(launch);
    puts_(" esr=");
    puthex(f->esr);
    puts_(" elr=");
    puthex(f->elr);
    puts_(" far=");
    puthex(f->far);
    putc_('\n');
    el0_done();
  }
}

void bad_vector(u64 n, u64 esr, u64 elr) {
  puts_("L04 K PANIC vector=");
  putdec(n);
  puts_(" esr=");
  puthex(esr);
  puts_(" elr=");
  puthex(elr);
  putc_('\n');
  power_off();
}

/* Identity map with 4 KiB granule, T0SZ=32 (4 GiB), walk from level 1:
 *   0x00000000-0x3fffffff  1 GiB block, Device-nGnRnE, EL1 only, never executable (UART)
 *   0x40000000-0x401fffff  2 MiB block, Normal WB, read-only at EL1 and EL0, executable
 *   0x40200000-0x7fffffff  2 MiB blocks, Normal WB, read-write at EL1 and EL0, EL0-executable
 * With the MMU off every data access is Device memory, where the library's unaligned
 * (Darwin-legal) SIMD stores would fault. */
static u64 l1[512] __attribute__((aligned(4096)));
static u64 l2[512] __attribute__((aligned(4096)));
#define D_BLOCK 1ul
#define D_TABLE 3ul
#define D_AF (1ul << 10)
#define D_SH_INNER (3ul << 8)
#define D_ATTR(i) ((u64)(i) << 2)
#define D_AP_RW_ALL (1ul << 6)
#define D_AP_RO_ALL (3ul << 6)
#define D_PXN (1ul << 53)
#define D_UXN (1ul << 54)

static void mmu_on(void) {
  l1[0] = 0x00000000ul | D_BLOCK | D_AF | D_ATTR(0) | D_PXN | D_UXN;
  l1[1] = (u64)l2 | D_TABLE;
  l2[0] = 0x40000000ul | D_BLOCK | D_AF | D_SH_INNER | D_ATTR(1) | D_AP_RO_ALL;
  for (u64 i = 1; i < 512; i++)
    l2[i] = (0x40000000ul + (i << 21)) | D_BLOCK | D_AF | D_SH_INNER | D_ATTR(1) | D_AP_RW_ALL | D_PXN;
  u64 mair = 0x00ul | (0xfful << 8);
  u64 tcr = 32ul | (1ul << 8) | (1ul << 10) | (3ul << 12) | (1ul << 23) | (2ul << 30);
  u64 sctlr;
  __asm__ volatile("dsb ish\n msr MAIR_EL1, %0\n msr TCR_EL1, %1\n msr TTBR0_EL1, %2\n isb\n"
                   "tlbi vmalle1\n dsb ish\n isb" ::"r"(mair), "r"(tcr), "r"((u64)l1) : "memory");
  __asm__ volatile("mrs %0, SCTLR_EL1" : "=r"(sctlr));
  sctlr |= 1ul | (1ul << 2) | (1ul << 12); /* M, C, I */
  sctlr &= ~(1ul << 1);                    /* A: no alignment checks (Darwin assumes none) */
  __asm__ volatile("msr SCTLR_EL1, %0\n isb" ::"r"(sctlr) : "memory");
}

void el0_main(void);
void el0_exit(void);
void el0_exit_resumed(void);
void el0_live_voucher(void);
void el0_bad_voucher(void);
void el0_changed_state(void);

static void start(void (*fn)(void)) {
  launch++;
  pending = 0;
  mig = 0;
  __asm__ volatile("msr TPIDRRO_EL0, xzr");
  puts_("L04 K START ");
  putdec(launch);
  putc_('\n');
  run_el0((u64)fn, (u64)__el0_stack_top);
}

void kmain(void) {
  puts_("L04 K BOOT\n");
  /* The library may use SIMD registers (clang -O2 for arm64 Darwin does): let EL0 use them. */
  __asm__ volatile("msr CPACR_EL1, %0\n isb" ::"r"(3ul << 20));
  mmu_on();
  start(el0_main);
  start(el0_exit);
  start(el0_exit_resumed);
  start(el0_live_voucher);
  start(el0_bad_voucher);
  start(el0_changed_state);
  puts_("L04 K SVC ");
  putdec(st.nsvc);
  puts_(" MSG ");
  putdec(st.nmsg);
  puts_(" NOTES ");
  putdec(st.mismatches);
  putc_('\n');
  puts_("L04 K END\n");
}
