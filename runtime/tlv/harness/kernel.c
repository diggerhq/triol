/* L01 test harness, EL1 side (test configuration only). Apache-2.0.
 * A deliberately small preemptive test kernel standing in for K01 (pthread kernel support)
 * and B05 (task launcher), neither of which is merged. It gives each EL0 thread its own
 * stack, FP/SIMD state and TSD array (TPIDRRO_EL0; the initial thread gets 0, as C04
 * expects), switches threads round-robin on a virtual-timer interrupt and on yield, and
 * reports traps on the PL011 as "L01 K ..." lines. It is not Tirol's kernel. */
#include "common.h"
#include "../guest/tlv.h"

#define UART_DR ((volatile u32 *)0x09000000)
#define UART_FR ((volatile u32 *)0x09000018)
#define GICD 0x08000000ul
#define GICC 0x08010000ul
#define REG32(a) (*(volatile u32 *)(a))
#define TIMER_INTID 27 /* virtual timer PPI */
#ifndef SLICE
#define SLICE 3000 /* timer ticks per slice */
#endif
#define SPSR_EL0 0x340ul /* EL0t, D/A/F masked, IRQ enabled */

void run_el0(u64 entry, u64 sp);
void el0_done(void);
void power_off(void);
extern char __tlv_text_start[], __tlv_text_end[];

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

struct frame {
  u64 x[31];
  u64 sp, elr, spsr, esr, far;
  u64 q[64];
  u64 fpcr, fpsr;
};

enum { FREE, RUN, DONE };
struct thread {
  struct frame f;
  int state;
  u64 tsd;
};
static struct thread th[MAX_THREADS];
static u64 tsd_mem[MAX_THREADS][TSD_SLOTS] __attribute__((aligned(16)));
static u8 stacks[MAX_THREADS][16384] __attribute__((aligned(16)));
static int cur;
static u64 launch, ticks;

static void set_tpidrro(u64 v) { __asm__ volatile("msr TPIDRRO_EL0, %0" ::"r"(v)); }

static void copy_frame(struct frame *d, const struct frame *s) {
  const u64 *a = (const u64 *)s;
  u64 *b = (u64 *)d;
  for (u64 i = 0; i < sizeof *s / 8; i++) b[i] = a[i];
}

static void end_launch(const char *what, u64 v) {
  puts_("L01 K ");
  puts_(what);
  putc_(' ');
  putdec(launch);
  putc_(' ');
  puthex(v);
  putc_('\n');
  __asm__ volatile("msr CNTV_CTL_EL0, xzr");
  el0_done(); /* does not return here: run_el0 returns in kmain */
}

/* Save the interrupted thread, pick the next runnable one, load it into f. */
static void schedule(struct frame *f) {
  if (th[cur].state == RUN) copy_frame(&th[cur].f, f);
  for (int k = 1; k <= MAX_THREADS; k++) {
    int n = (cur + k) % MAX_THREADS;
    if (th[n].state == RUN) {
      cur = n;
      copy_frame(f, &th[n].f);
      set_tpidrro(th[n].tsd);
      return;
    }
  }
  end_launch("DEADLOCK", 0);
}

static void ctl_call(struct frame *f) {
  u64 op = f->x[16];
  if (f->elr - 4 >= (u64)__tlv_text_start && f->elr - 4 < (u64)__tlv_text_end) {
    puts_("L01 K CTL_FROM_LIB\n");
    end_launch("FAULT", f->elr);
  }
  switch (op) {
  case CTL_PRINT: {
    const char *p = (const char *)f->x[0];
    puts_("L01 T ");
    for (u64 i = 0; i < f->x[1]; i++) putc_(p[i]);
    putc_('\n');
    f->x[0] = 0;
    return;
  }
  case CTL_SPAWN: {
    int t = 1;
    while (t < MAX_THREADS && th[t].state != FREE) t++;
    if (t == MAX_THREADS) { f->x[0] = (u64)-1; return; }
    struct thread *n = &th[t];
    u64 *z = (u64 *)&n->f;
    for (u64 i = 0; i < sizeof n->f / 8; i++) z[i] = 0;
    i64 share = (i64)f->x[2];
    if (share >= 0 && share < MAX_THREADS && th[share].tsd) {
      n->tsd = th[share].tsd; /* negative control only: two threads, one TSD */
    } else {
      for (u64 i = 0; i < TSD_SLOTS; i++) tsd_mem[t][i] = 0;
      tsd_mem[t][0] = (u64)tsd_mem[t]; /* slot 0: self */
      n->tsd = (u64)tsd_mem[t];
    }
    n->f.x[0] = f->x[1];
    n->f.elr = f->x[0];
    n->f.sp = (u64)stacks[t] + sizeof stacks[t];
    n->f.spsr = SPSR_EL0;
    n->state = RUN;
    f->x[0] = (u64)t;
    return;
  }
  case CTL_THREAD_EXIT:
    if (cur == 0) end_launch("BADEXIT", 0);
    th[cur].state = DONE;
    schedule(f);
    return;
  case CTL_YIELD:
    f->x[0] = 0;
    schedule(f);
    return;
  case CTL_DONE:
    f->x[0] = f->x[0] < MAX_THREADS && th[f->x[0]].state == DONE;
    return;
  case CTL_TICKS:
    f->x[0] = ticks;
    return;
  case CTL_END:
    end_launch("END", f->x[0]);
    return;
  case CTL_TPIDRRO:
    f->x[0] = th[cur].tsd;
    return;
  default:
    puts_("L01 K BADCTL\n");
    f->x[0] = (u64)-1;
  }
}

void handle_lower_sync(struct frame *f) {
  u64 ec = f->esr >> 26;
  u64 iss = f->esr & 0x1ffffff;
  if (ec == 0x15 && (iss & 0xffff) == 0x7e) {
    ctl_call(f);
  } else if (ec == 0x3c) { /* BRK from EL0 */
    static const char *const stop_what[TLV_STOP_COUNT] = {
        0, "tlv_unregistered_image", "tlv_arena_full", "tlv_bad_key", "tlv_atexit_rounds"};
    u64 pc = f->elr, imm = iss & 0xffff, why = f->x[16];
    int lib = pc >= (u64)__tlv_text_start && pc < (u64)__tlv_text_end;
    if (lib && imm == TLV_BRK_STOP && why && why < TLV_STOP_COUNT) {
      /* Stand-in for the kernel's T0 UNSUPPORTED record (contracts v0 addendum). */
      puts_("T0 UNSUPPORTED ");
      putdec(launch);
      putc_(' ');
      puts_(stop_what[why]);
      putc_('\n');
      end_launch("STOP", why);
    } else {
      puts_("L01 K BRK ");
      putdec(launch);
      putc_(' ');
      puthex(imm);
      puts_(lib ? " lib\n" : " other\n");
      end_launch("TRAP", imm);
    }
  } else {
    puts_("L01 K FAULT ");
    putdec(launch);
    puts_(" esr=");
    puthex(f->esr);
    puts_(" elr=");
    puthex(f->elr);
    puts_(" far=");
    puthex(f->far);
    putc_('\n');
    end_launch("FAULT", f->esr);
  }
}

static void timer_arm(void) {
  __asm__ volatile("msr CNTV_TVAL_EL0, %0" ::"r"((u64)SLICE));
  __asm__ volatile("msr CNTV_CTL_EL0, %0" ::"r"(1ul));
}

void handle_lower_irq(struct frame *f) {
  u32 iar = REG32(GICC + 0x0c);
  u32 id = iar & 0x3ff;
  if (id == 1023) return;
  if (id == TIMER_INTID) {
    ticks++;
    timer_arm();
    schedule(f);
  }
  REG32(GICC + 0x10) = iar;
}

void bad_vector(u64 n, u64 esr, u64 elr) {
  puts_("L01 K PANIC vector=");
  putdec(n);
  puts_(" esr=");
  puthex(esr);
  puts_(" elr=");
  puthex(elr);
  putc_('\n');
  power_off();
}

static void gic_init(void) {
  REG32(GICD + 0x000) = 1;
  REG32(GICD + 0x100) = 1u << TIMER_INTID;
  *(volatile u8 *)(GICD + 0x400 + TIMER_INTID) = 0x80;
  REG32(GICC + 0x004) = 0xff;
  REG32(GICC + 0x000) = 1;
}

void el0_main(u64 launch_no);

static void start(void) {
  launch++;
  for (int i = 0; i < MAX_THREADS; i++) th[i].state = FREE;
  cur = 0;
  th[0].state = RUN;
  th[0].tsd = 0; /* initial thread: TPIDRRO_EL0 = 0 (C04 convention) */
  set_tpidrro(0);
  puts_("L01 K START ");
  putdec(launch);
  putc_('\n');
  timer_arm();
  run_el0((u64)el0_main, launch);
}

void kmain(void) {
  puts_("L01 K BOOT\n");
  gic_init();
  for (int i = 0; i < 5; i++) start();
  puts_("L01 K PREEMPTED ");
  puts_(ticks ? "yes" : "no");
  putc_('\n');
  puts_("L01 K END\n");
}
