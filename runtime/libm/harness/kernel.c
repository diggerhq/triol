/* L12 test harness, EL1 side (test configuration only). Original, Apache-2.0.
 * Maps memory, lets EL0 use FP/SIMD, runs the driver at EL0 and renders the library's
 * unsupported-entry traps (brk #0x4c12, x16 = index) as "L12 K UNSUPPORTED <index>",
 * standing in for Tirol's T0 UNSUPPORTED. It is not Tirol's kernel. Lines printed here
 * never contain addresses, so every load slide gives the same transcript. */
#include "common.h"
#include "gen.h"

#define UART_DR ((volatile u32 *)0x09000000)
#define UART_FR ((volatile u32 *)0x09000018)

void run_el0(u64 entry, u64 sp);
void el0_done(void);
void power_off(void);
void el0_main(void);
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
static u64 unsupported;

void handle_lower_sync(struct frame *f) {
  u64 ec = f->esr >> 26;
  u64 iss = f->esr & 0xffff;
  int in_lib = f->elr >= LIB_TEXT_START && f->elr < LIB_TEXT_END;
  if (ec == 0x15 && iss == 0x7e && !in_lib && f->x[16] == CTL_PRINT) {
    const char *p = (const char *)f->x[0];
    puts_("L12 T ");
    for (u64 i = 0; i < f->x[1]; i++) putc_(p[i]);
    putc_('\n');
    f->x[0] = 0;
  } else if (ec == 0x15 && iss == 0x7e && !in_lib && f->x[16] == CTL_UNSUP) {
    f->x[0] = unsupported;
  } else if (ec == 0x15 && iss == 0x7e && !in_lib && f->x[16] == CTL_EXIT) {
    el0_done();
  } else if (ec == 0x3c && in_lib && iss == 0x4c12) {
    unsupported++;
    puts_("L12 K UNSUPPORTED ");
    putdec(f->x[16]);
    putc_('\n');
    f->x[0] = 0;
    f->elr += 4;
  } else {
    puts_("L12 K FAULT esr=");
    puthex(f->esr);
    puts_(in_lib ? " in library" : " outside library");
    puts_(" far=");
    puthex(f->far);
    putc_('\n');
    el0_done();
  }
}

void bad_vector(u64 n, u64 esr, u64 elr) {
  puts_("L12 K PANIC vector=");
  putdec(n);
  puts_(" esr=");
  puthex(esr);
  putc_('\n');
  (void)elr;
  power_off();
}

/* Identity map, 4 KiB granule, T0SZ=32, walk from level 1 (as in L04's harness):
 *   0x00000000-0x3fffffff  Device, EL1 only, never executable (UART)
 *   0x40000000-0x401fffff  Normal, read-only at EL1 and EL0, executable (harness code)
 *   0x40200000-0x7fffffff  Normal, read-write at EL1 and EL0, EL0-executable (library at
 *                          the slide, vector data, stacks) */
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
  sctlr |= 1ul | (1ul << 2) | (1ul << 12);
  sctlr &= ~(1ul << 1);
  __asm__ volatile("msr SCTLR_EL1, %0\n isb" ::"r"(sctlr) : "memory");
}

void kmain(void) {
  puts_("L12 K BOOT\n");
  __asm__ volatile("msr CPACR_EL1, %0\n isb" ::"r"(3ul << 20)); /* FP/SIMD at EL0 and EL1 */
  __asm__ volatile("msr s3_3_c4_c4_0, xzr\n msr s3_3_c4_c4_1, xzr"); /* FPCR, FPSR: round to nearest, no traps, no FZ */
  mmu_on();
  run_el0((u64)el0_main, (u64)__el0_stack_top);
  puts_("L12 K UNSUPPORTED_TOTAL ");
  putdec(unsupported);
  putc_('\n');
  puts_("L12 K END\n");
}
