/* L02 test harness kernel (test configuration only). Original code, Apache-2.0.
 * Adapted from C05's harness (runtime/start/harness/kernel.c).
 *
 * The host tool (tools/run.py) places the guest dyld's segments, the image store, the
 * handoff page and the stack; this kernel maps exactly those pages at EL0 and nothing
 * else. Every other image is mapped by dyld itself through the calls served here:
 *   exit(1), write(4), getpid(20), munmap(73), mprotect(74), mmap(197),
 *   abort_with_payload(521), and the harness-only call 0x7f01 (pool frames in use),
 * which the fixtures use to check that dlclose gives memory back.
 * mmap is the subset dyld uses: MAP_PRIVATE|MAP_FIXED|MAP_ANON, fd -1, offset 0, fresh
 * zeroed frames from a counted pool. W+X is refused. Mapping over a live page is refused
 * (Darwin would replace it; a correct dyld never asks, so the harness makes it an error).
 * FP/SIMD state is saved and restored around every trap with B08's routines. */
#include "tirol_fpsimd.h"

typedef unsigned long u64;
typedef unsigned int u32;
typedef unsigned char u8;

#define UART 0x09000000ul
#define DESC_PA 0x47f00000ul
#define DESC_MAGIC 0x3044434e55414c54ul /* "TLAUNCD0" */
#define ENT 2048u
#define NTAB 64u
#define MAX_PAGES 8192u
#define POOL_PA 0x50000000ul
#define POOL_FRAMES 8192u /* 128 MiB */
#define PG 0x4000ul

#define E_NOMEM 12
#define E_ACCES 13
#define E_FAULT 14
#define E_INVAL 22
#define E_NOSYS 78

void power_off(void) __attribute__((noreturn));
void l02_enter_el0(const u64 *frame) __attribute__((noreturn));

static struct tirol_fp_state task_fp;
static u64 entry_frame[34] __attribute__((aligned(16)));

static u64 l1[ENT] __attribute__((aligned(16384)));
static u64 tabs[NTAB][ENT] __attribute__((aligned(16384)));
static u32 ntab;
static u64 el0_traps, el1_traps, pid;
static u64 pool_used[POOL_FRAMES / 64];
static u64 frames_in_use, frames_peak, nmmap, nmprotect, nmunmap;

static void putc_(char c) {
  volatile u32 *dr = (volatile u32 *)UART;
  *dr = (u32)c;
}
static void puts_(const char *s) {
  while (*s) putc_(*s++);
}
static void puthex(u64 v) {
  char b[19];
  int i = 18;
  b[i] = 0;
  do {
    b[--i] = "0123456789abcdef"[v & 15];
    v >>= 4;
  } while (v);
  b[--i] = 'x';
  b[--i] = '0';
  puts_(b + i);
}
static void putdec(u64 v) {
  char b[21];
  int i = 20;
  b[i] = 0;
  do {
    b[--i] = (char)('0' + v % 10);
    v /= 10;
  } while (v);
  puts_(b + i);
}
static void die(const char *why) __attribute__((noreturn));
static void die(const char *why) {
  puts_("L02 K PANIC ");
  puts_(why);
  puts_("\n");
  power_off();
}

#define SYSREG_W(r, v) __asm__ volatile("msr " #r ", %0" ::"r"((u64)(v)) : "memory")
#define SYSREG_R(r) ({ u64 _v; __asm__ volatile("mrs %0, " #r : "=r"(_v)); _v; })

#define VALID 1ul
#define TABLE 3ul
#define PAGE 3ul
#define AF (1ul << 10)
#define SH_INNER (3ul << 8)
#define ATTR_DEV (0ul << 2)
#define ATTR_MEM (1ul << 2)
#define AP_EL1RW (0ul << 6)
#define AP_RW (1ul << 6)
#define AP_RO (3ul << 6)
#define NG (1ul << 11)
#define PXN (1ul << 53)
#define UXN (1ul << 54)
#define OA_MASK 0x0000ffffffffc000ul

static void tlb_sync(void) { __asm__ volatile("dsb ish; tlbi vmalle1; dsb ish; isb" ::: "memory"); }

/* Returns the next-level table, or 0 when va falls in a kernel block or tables ran out. */
static u64 *next_table(u64 *t, u32 i, int create) {
  if (t[i] & VALID) {
    if ((t[i] & 3) != TABLE) return 0;
    return (u64 *)(t[i] & OA_MASK);
  }
  if (!create || ntab >= NTAB) return 0;
  u64 *n = tabs[ntab++];
  t[i] = (u64)n | TABLE;
  return n;
}
static u64 *pte(u64 va, int create) {
  if (va >> 47) return 0;
  u64 *l2 = next_table(l1, (u32)(va >> 36) & (ENT - 1), create);
  if (!l2) return 0;
  u64 *l3 = next_table(l2, (u32)(va >> 25) & (ENT - 1), create);
  if (!l3) return 0;
  return &l3[(va >> 14) & (ENT - 1)];
}
/* perm: 1 R, 3 RW, 5 RX. Returns 0 for any other value. */
static u64 perm_bits(u64 perm) {
  switch (perm) {
    case 1: return AP_RO | UXN;
    case 3: return AP_RW | UXN;
    case 5: return AP_RO;
    default: return 0;
  }
}
static u64 desc(u64 pa, u64 perm) { return (pa & OA_MASK) | PAGE | AF | SH_INNER | ATTR_MEM | NG | PXN | perm_bits(perm); }
static u64 perm_of(u64 d) {
  u64 p = 1;
  if ((d & (3ul << 6)) == AP_RW) p |= 2;
  if (!(d & UXN)) p |= 4;
  return p;
}

static void map_boot(u64 va, u64 pa, u64 perm) {
  u64 *e = pte(va, 1);
  if (!e) die("boot page outside the user range");
  if (*e & VALID) die("boot page mapped twice");
  if (!perm_bits(perm)) die("boot page permission outside R, RW, RX");
  *e = desc(pa, perm);
}

static void map_kernel(void) {
  u64 *l2 = next_table(l1, 0, 1);
  l2[UART >> 25] = (UART & ~((1ul << 25) - 1)) | VALID | AF | ATTR_DEV | AP_EL1RW | UXN | PXN;
  for (u64 a = 0x40000000ul; a < 0x60000000ul; a += 1ul << 25)
    l2[a >> 25] = a | VALID | AF | SH_INNER | ATTR_MEM | AP_EL1RW | UXN;
}

/* ---- frame pool ------------------------------------------------------------------ */
static u64 frame_alloc(void) {
  for (u32 w = 0; w < POOL_FRAMES / 64; w++) {
    if (pool_used[w] == ~0ul) continue;
    for (u32 b = 0; b < 64; b++)
      if (!(pool_used[w] >> b & 1)) {
        pool_used[w] |= 1ul << b;
        u64 pa = POOL_PA + (u64)(w * 64 + b) * PG;
        for (u64 *p = (u64 *)pa; p < (u64 *)(pa + PG); p++) *p = 0;
        if (++frames_in_use > frames_peak) frames_peak = frames_in_use;
        return pa;
      }
  }
  return 0;
}
static void frame_free(u64 pa) {
  if (pa < POOL_PA || pa >= POOL_PA + (u64)POOL_FRAMES * PG) return; /* boot page */
  u64 i = (pa - POOL_PA) / PG;
  if (!(pool_used[i / 64] >> (i % 64) & 1)) die("pool frame freed twice");
  pool_used[i / 64] &= ~(1ul << (i % 64));
  frames_in_use--;
}

/* ---- memory calls ------------------------------------------------------------------ */
#define PROT_R 1
#define PROT_W 2
#define PROT_X 4
#define MAP_PRIVATE 0x2
#define MAP_FIXED 0x10
#define MAP_ANON 0x1000

static int range_ok(u64 va, u64 len) {
  return len && !(va & (PG - 1)) && !(len & (PG - 1)) && va + len > va && !((va + len - 1) >> 47);
}

static u64 sys_munmap(u64 va, u64 len) {
  if (!range_ok(va, len)) return E_INVAL;
  nmunmap++;
  for (u64 p = va; p < va + len; p += PG) {
    u64 *e = pte(p, 0);
    if (!e || !(*e & VALID)) continue;
    u64 pa = *e & OA_MASK;
    *e = 0;
    frame_free(pa);
  }
  tlb_sync();
  return 0;
}

static u64 sys_mmap(u64 *f) {
  u64 va = f[0], len = f[1], prot = f[2], flags = f[3];
  long fd = (long)f[4];
  if (flags != (MAP_PRIVATE | MAP_FIXED | MAP_ANON) || fd != -1 || f[5] != 0) return E_INVAL;
  if (!range_ok(va, len)) return E_INVAL;
  if ((prot & (PROT_W | PROT_X)) == (PROT_W | PROT_X)) return E_ACCES;
  if (!perm_bits(prot)) return E_INVAL;
  nmmap++;
  for (u64 p = va; p < va + len; p += PG) {
    u64 *e = pte(p, 1);
    if (!e || (*e & VALID)) {
      if (p > va) sys_munmap(va, p - va);
      return E_NOMEM;
    }
    u64 pa = frame_alloc();
    if (!pa) {
      if (p > va) sys_munmap(va, p - va);
      return E_NOMEM;
    }
    *e = desc(pa, prot);
  }
  tlb_sync();
  f[0] = va;
  return 0;
}

static u64 sys_mprotect(u64 va, u64 len, u64 prot) {
  if (!range_ok(va, len)) return E_INVAL;
  if ((prot & (PROT_W | PROT_X)) == (PROT_W | PROT_X)) return E_ACCES;
  if (!perm_bits(prot)) return E_INVAL;
  for (u64 p = va; p < va + len; p += PG) {
    u64 *e = pte(p, 0);
    if (!e || !(*e & VALID)) return E_NOMEM;
  }
  nmprotect++;
  for (u64 p = va; p < va + len; p += PG) {
    u64 *e = pte(p, 0);
    *e = desc(*e & OA_MASK, prot);
  }
  tlb_sync();
  /* Code written through a data mapping becomes executable: clean to PoU and drop the
   * instruction cache (QEMU TCG tolerates skipping this; hardware does not). */
  if (prot & PROT_X) __asm__ volatile("dsb ish; ic iallu; dsb ish; isb" ::: "memory");
  return 0;
}

/* EL0 may read [va, va+len): checked with the MMU itself (AT S1E0R), page by page. */
static int user_readable(u64 va, u64 len) {
  if (len == 0) return 1;
  if (va + len < va) return 0;
  for (u64 p = va & ~(PG - 1); p < va + len; p += PG) {
    __asm__ volatile("at s1e0r, %0; isb" ::"r"(p));
    if (SYSREG_R(PAR_EL1) & 1) return 0;
  }
  return 1;
}

static void fini(const char *what) __attribute__((noreturn));
static void fini(const char *what) {
  puts_("L02 K STATS mmap=");
  putdec(nmmap);
  puts_(" mprotect=");
  putdec(nmprotect);
  puts_(" munmap=");
  putdec(nmunmap);
  puts_(" frames_in_use=");
  putdec(frames_in_use);
  puts_(" frames_peak=");
  putdec(frames_peak);
  puts_(" el1_traps=");
  putdec(el1_traps);
  puts_(" ");
  puts_(what);
  puts_("\n");
  power_off();
}

static void put_user_str(u64 p, u64 len) {
  if (len > 512 || !user_readable(p, len)) {
    puts_("<unreadable>");
    return;
  }
  for (u64 i = 0; i < len; i++) {
    char c = ((const char *)p)[i];
    putc_(c == '\n' ? '|' : c);
  }
}

static void serve(u64 kind, u64 *f) {
  u64 esr = SYSREG_R(ESR_EL1), ec = esr >> 26, elr = f[31], spsr = f[32];
  if (kind != 8 || (spsr & 0xf) != 0) {
    el1_traps++;
    puts_("L02 K PANIC trap kind=");
    putdec(kind);
    puts_(" ec=");
    puthex(ec);
    puts_(" elr=");
    puthex(elr);
    fini("panic");
  }
  el0_traps++;
  if (ec == 0x15 && (esr & 0xffff) == 0x80) {
    u64 nr = f[16], err = 0;
    switch (nr) {
      case 1:
        puts_("L02 K EXIT status=");
        putdec(f[0] & 0xff);
        puts_("\n");
        fini("done");
      case 4: {
        u64 fd = f[0], buf = f[1], len = f[2];
        if (fd != 1 && fd != 2) {
          err = 9; /* EBADF */
          break;
        }
        if (len > 65536 || !user_readable(buf, len)) {
          err = E_FAULT;
          break;
        }
        for (u64 i = 0; i < len; i++) putc_(((const char *)buf)[i]);
        f[0] = len;
        break;
      }
      case 20: f[0] = pid; break;
      case 73:
        err = sys_munmap(f[0], f[1]);
        if (!err) f[0] = 0;
        break;
      case 74:
        err = sys_mprotect(f[0], f[1], f[2]);
        if (!err) f[0] = 0;
        break;
      case 197: err = sys_mmap(f); break;
      case 521:
        /* abort_with_payload(namespace, code, payload, payload_size, reason, flags) */
        puts_("L02 K ABORT ns=");
        putdec(f[0]);
        puts_(" code=");
        puthex(f[1]);
        puts_(" payload=");
        put_user_str(f[2], f[3]);
        puts_("\nL02 K EXIT signal=6\n");
        fini("abort");
      case 0x7f01: f[0] = frames_in_use; break; /* harness-only */
      default: err = E_NOSYS;
    }
    if (err) {
      f[0] = err;
      f[32] |= 1ul << 29;
    } else {
      f[32] &= ~(1ul << 29);
    }
    return;
  }
  puts_("L02 K FAULT ec=");
  puthex(ec);
  puts_(" iss=");
  puthex(esr & 0x1ffffff);
  puts_(" elr=");
  puthex(elr);
  if (ec == 0x24 || ec == 0x20) {
    puts_(" far=");
    puthex(SYSREG_R(FAR_EL1));
  }
  if (ec == 0x3c) puts_(" brk");
  puts_("\n");
  fini("fault");
}

void trap(u64 kind, u64 *f) {
  tirol_fpsimd_save(&task_fp);
  serve(kind, f);
  tirol_fpsimd_restore(&task_fp);
}

/* Launch descriptor at DESC_PA, u64 words:
 *   0 magic, 1 pc, 2 sp, 3 x0, 4 spsr, 5 n, 6 flags, 7 pid, 8..15 reserved,
 *   16.. n triples (va, pa, perm). */
void kmain(void) {
  const u64 *d = (const u64 *)DESC_PA;
  puts_("L02 K BOOT\n");
  if (d[0] != DESC_MAGIC) die("bad launch descriptor");
  u64 pc = d[1], sp = d[2], x0 = d[3], spsr = d[4], n = d[5];
  pid = d[7];
  if (n > MAX_PAGES) die("too many pages");
  map_kernel();
  for (u64 i = 0; i < n; i++) map_boot(d[16 + 3 * i], d[17 + 3 * i], d[18 + 3 * i]);

  SYSREG_W(MAIR_EL1, 0xff00ul);
  u64 tcr = 17ul | (1ul << 8) | (1ul << 10) | (3ul << 12) | (2ul << 14) | (17ul << 16) |
            (1ul << 23) | (1ul << 30) | (2ul << 32);
  SYSREG_W(TCR_EL1, tcr);
  SYSREG_W(TTBR0_EL1, (u64)l1);
  tlb_sync();
  u64 sctlr = 0x30d00800ul | 1ul | (1ul << 2) | (1ul << 12) | (1ul << 3) | (1ul << 4);
  SYSREG_W(SCTLR_EL1, sctlr);
  __asm__ volatile("isb");
  tirol_fpsimd_enable_el0();
  tirol_fpsimd_restore(&task_fp);
  puts_("L02 K ENTER boot_pages=");
  putdec(n);
  puts_("\n");
  entry_frame[0] = x0;
  entry_frame[31] = sp;
  entry_frame[32] = pc;
  entry_frame[33] = spsr;
  l02_enter_el0(entry_frame);
}
