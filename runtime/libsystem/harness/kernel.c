/* C04 test harness, EL1 side (test configuration only). Apache-2.0.
 * A deliberately small fake kernel for the raw BSD convention: svc #0x80, x16 selector,
 * carry + positive errno on failure. It is not Tirol's kernel (that is kernel/bsd, B02).
 * It serves write(4), getpid(20) and exit(1) with independent checks, or returns a scripted
 * raw result, and it records every library trap on the PL011 as "C04 K ..." lines. */
#include "common.h"
#include "gen.h"

#define UART_DR ((volatile u32 *)0x09000000)
#define UART_FR ((volatile u32 *)0x09000018)
#define RAM_LO 0x40000000ul
#define RAM_HI 0x60000000ul /* 512 MiB */
#define PID 4242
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

static u64 launch;
static u64 nsvc;

struct frame { u64 x[31]; u64 sp, elr, spsr, esr, far; };

static void set_ok(struct frame *f, u64 v) { f->x[0] = v; f->x[1] = 0; f->spsr &= ~SPSR_C; }
static void set_err(struct frame *f, u64 e) { f->x[0] = e; f->x[1] = 0; f->spsr |= SPSR_C; }

static void end_launch(const char *what, u64 v) {
  puts_("C04 K ");
  puts_(what);
  putc_(' ');
  putdec(launch);
  putc_(' ');
  puthex(v);
  putc_('\n');
  el0_done(); /* does not return here: run_el0 returns in kmain */
}

static void real_call(struct frame *f) {
  u64 nr = f->x[16];
  if (nr == 20) {
    set_ok(f, PID);
  } else if (nr == 4) {
    i32 fd = (i32)f->x[0];
    u64 buf = f->x[1], len = f->x[2];
    if (len > 0x7fffffffu) { set_err(f, 22); return; }
    if (fd != 1 && fd != 2) { set_err(f, 9); return; }
    if (len == 0) { set_ok(f, 0); return; }
    if (buf < RAM_LO || buf >= RAM_HI || len > RAM_HI - buf) { set_err(f, 14); return; }
    puts_("C04 K OUT ");
    putdec(launch);
    putc_(' ');
    putdec((u64)fd);
    putc_(' ');
    for (u64 i = 0; i < len; i++) {
      u8 c = ((const u8 *)buf)[i];
      putc_("0123456789abcdef"[c >> 4]);
      putc_("0123456789abcdef"[c & 15]);
    }
    putc_('\n');
    set_ok(f, len);
  } else if (nr == 1) {
    end_launch("EXIT", (u64)(u32)f->x[0]);
  } else {
    puts_("C04 K UNSUPPORTED ");
    putdec(launch);
    puts_(" bsd_");
    putdec(nr);
    putc_('\n');
    set_err(f, 78);
  }
}

static struct script *pending;

static void lib_call(struct frame *f) {
  nsvc++;
  /* Every #0x80 trap must come from the guest library's text, never from the driver. */
  u64 svc_pc = f->elr - 4;
  if (svc_pc < LIB_TEXT_START || svc_pc >= LIB_TEXT_END) {
    puts_("C04 K BADPC ");
    puthex(svc_pc);
    putc_('\n');
  }
  if (f->sp & 15) {
    puts_("C04 K MISALIGNED_SP\n");
  }
  struct script *s = pending;
  if (s && s->armed) {
    pending = 0;
    s->armed = 0;
    int ok = f->x[16] == s->want_x16;
    if (s->check_args)
      ok = ok && f->x[0] == s->want_x0 && f->x[1] == s->want_x1 && f->x[2] == s->want_x2;
    if (!ok) {
      puts_("C04 K SCRIPT_MISMATCH x16=");
      puthex(f->x[16]);
      putc_('\n');
    }
    if (f->x[16] == 1 && !s->resume_after_exit) end_launch("EXIT", (u64)(u32)f->x[0]);
    if (s->carry) set_err(f, s->x0); else set_ok(f, s->x0);
    return;
  }
  real_call(f);
}

static void ctl_call(struct frame *f) {
  /* Control calls belong to the driver; the library under test may never make one. */
  if (f->elr - 4 >= LIB_TEXT_START && f->elr - 4 < LIB_TEXT_END) {
    puts_("C04 K CTL_FROM_LIB\n");
    f->x[0] = (u64)-1;
    return;
  }
  switch (f->x[16]) {
  case CTL_PRINT: {
    const char *p = (const char *)f->x[0];
    puts_("C04 T ");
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
  case CTL_NSVC:
    f->x[0] = nsvc;
    break;
  default:
    puts_("C04 K BADCTL\n");
    f->x[0] = (u64)-1;
  }
}

void handle_lower_sync(struct frame *f) {
  u64 ec = f->esr >> 26;
  u64 iss = f->esr & 0x1ffffff;
  if (ec == 0x15 && (iss & 0xffff) == 0x80) {
    lib_call(f);
  } else if (ec == 0x15 && (iss & 0xffff) == 0x7e) {
    ctl_call(f);
  } else if (ec == 0x3c) { /* BRK from EL0 */
    u64 pc = f->elr;
    puts_("C04 K BRK ");
    putdec(launch);
    putc_(' ');
    puthex(iss & 0xffff);
    puts_(pc >= LIB_TEXT_START && pc < LIB_TEXT_END ? " lib\n" : " other\n");
    el0_done();
  } else {
    puts_("C04 K FAULT ");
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
  puts_("C04 K PANIC vector=");
  putdec(n);
  puts_(" esr=");
  puthex(esr);
  puts_(" elr=");
  puthex(elr);
  putc_('\n');
  power_off();
}

void el0_main(void);
void el0_exit_alias(void);
void el0_exit_resumed(void);

static void start(void (*fn)(void)) {
  launch++;
  __asm__ volatile("msr TPIDRRO_EL0, xzr");
  puts_("C04 K START ");
  putdec(launch);
  putc_('\n');
  run_el0((u64)fn, (u64)__el0_stack_top);
}

void kmain(void) {
  puts_("C04 K BOOT\n");
  start(el0_main);
  start(el0_exit_alias);
  start(el0_exit_resumed);
  puts_("C04 K SVC ");
  putdec(nsvc);
  putc_('\n');
  puts_("C04 K END\n");
}
