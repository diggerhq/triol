#include "../../tlv/guest/tlv.h"
/* C05 test harness kernel (test configuration only). Original code, Apache-2.0.
 *
 * Reads the launch descriptor written by `tstart`, builds AArch64 stage-1 tables with the
 * 16 KiB granule (identity blocks for itself and the UART, EL1-only; the task's pages
 * from the A06 page list, EL0 permissions), enables the MMU, optionally enables FP/SIMD
 * for EL0 through B08 (kernel/fpsimd), enters EL0 with the A07 frame B07 accepts and
 * serves the A02 BSD raw calls exit(1), write(4, 397), getpid(20). Every EL0 trap saves and
 * restores the task's FP/SIMD state with B08's routines (its `preserve` pattern); the
 * kernel itself is built with -mgeneral-regs-only. */
#include "tirol_fpsimd.h"

typedef unsigned long u64;
typedef unsigned int u32;
typedef unsigned char u8;

#define UART 0x09000000ul
#define DESC_PA 0x47ff0000ul
#define DESC_MAGIC 0x3048434e55414c54ul /* "TLAUNCH0" */
#define ENT 2048u
#ifdef C05_EXT2
#define NTAB 49u /* one extra L3 table for the virtio-mmio window */
#elif !defined(C05_SINGLE_CHILD)
#define NTAB 144u /* 128 image windows plus kernel, interpreter, store and stack */
#else
#define NTAB 48u
#endif
#define MAX_PAGES 1536u
#define LARGE_DESC_PA 0x47fc0000ul
#define LARGE_PAGES 8192u
/* Standalone only. No child catalog occupies 0x50000000 in this mode. */
#define EXTENDED_PAGES 9216u
_Static_assert(0x48000000ul + EXTENDED_PAGES * 16384ul <= 0x60000000ul,
               "extended frames must fit in identity-mapped RAM");
_Static_assert((16 + 3 * EXTENDED_PAGES) * sizeof(u64) <= 0x48000000ul - LARGE_DESC_PA,
               "large launch descriptor must fit before guest frames");
_Static_assert(0x48000000ul + LARGE_PAGES * 16384ul <= 0x50000000ul,
               "large frames must fit before the catalog");
_Static_assert((16 + 3 * MAX_PAGES) * sizeof(u64) <= 0x48000000ul - DESC_PA,
               "launch descriptor must fit before guest frames");

void power_off(void) __attribute__((noreturn));
void c05_enter_el0(const u64 *frame) __attribute__((noreturn));

static struct tirol_fp_state task_fp; /* zero: B08 FpState::INITIAL */
static u64 entry_frame[34] __attribute__((aligned(16)));

#ifdef C05_SINGLE_CHILD
static u64 roots[3][ENT] __attribute__((aligned(16384)));
static u64 banks[3][NTAB][ENT] __attribute__((aligned(16384)));
static u32 replaced;
#define l1 roots[replaced]
#define tabs banks[replaced]
#else
static u64 l1[ENT] __attribute__((aligned(16384)));
static u64 tabs[NTAB][ENT] __attribute__((aligned(16384)));
#endif
static u32 ntab;
static u64 el0_traps, el1_traps, writes;
static u64 exit_lo, exit_hi, pid;
/* One immutable, unprivileged guest account. No login audit session.
 * EL1 serializes launch, fork and exec. The allocator is never checkpointed. */
enum { GUEST_UID = 501, GUEST_GID = 20 };
static u32 pidversion, last_version;
void c05_task_audit(u32 *words) {
  words[0] = ~0u; /* AU_DEFAUDITID */
  words[1] = words[3] = GUEST_UID;
  words[2] = words[4] = GUEST_GID;
  words[5] = (u32)pid;
  words[6] = 0; /* AU_DEFAUDITSID */
  words[7] = pidversion;
}
static u32 signing_status;
static u64 dyld_info;
u64 c05_dyld_info(void) { return dyld_info; }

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
  puts_("C05 K PANIC ");
  puts_(why);
  puts_("\n");
  power_off();
}

#define SYSREG_W(r, v) __asm__ volatile("msr " #r ", %0" ::"r"((u64)(v)) : "memory")
#define SYSREG_R(r) ({ u64 _v; __asm__ volatile("mrs %0, " #r : "=r"(_v)); _v; })

/* Descriptor bits. */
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
#define ORIGINAL_RW (1ul << 55) /* software bit in a stage-1 page descriptor */
#define OA_MASK 0x0000ffffffffc000ul

static u64 *next_table(u64 *t, u32 i) {
  if (t[i] & VALID) {
    if ((t[i] & 3) != TABLE) die("user page inside a kernel block");
    return (u64 *)(t[i] & OA_MASK);
  }
  if (ntab >= NTAB) die("out of page tables");
  u64 *n = tabs[ntab++];
  t[i] = (u64)n | TABLE;
  return n;
}

static void map_user(u64 va, u64 pa, u64 perm) {
  if (va >> 47) die("user va above 2^47");
  u64 *l2 = next_table(l1, (u32)(va >> 36) & (ENT - 1));
  u64 *l3 = next_table(l2, (u32)(va >> 25) & (ENT - 1));
  u32 i = (u32)(va >> 14) & (ENT - 1);
  if (l3[i] & VALID) die("page mapped twice");
  u64 d = (pa & OA_MASK) | PAGE | AF | SH_INNER | ATTR_MEM | NG | PXN;
  switch (perm) {
    case 1: d |= AP_RO | UXN; break;          /* R   */
    case 3: d |= AP_RW | UXN | ORIGINAL_RW; break;          /* RW  */
    case 5: d |= AP_RO; break;                /* RX  */
    default: die("page permission outside R, RW, RX");
  }
  l3[i] = d;
}

/* Standalone component kernels also include this file without the K10 bridge. */
extern __attribute__((weak)) u32 c05_commpage(const u64 *regs, u8 *rw, u8 *ro, u64 *bases);
static u8 comm[2][16384] __attribute__((aligned(16384)));

static void map_commpage(void) {
  const u64 regs[] = {SYSREG_R(ID_AA64ISAR0_EL1), SYSREG_R(ID_AA64ISAR1_EL1),
                      SYSREG_R(ID_AA64PFR0_EL1), SYSREG_R(ID_AA64MMFR2_EL1),
                      SYSREG_R(ID_AA64MMFR0_EL1), SYSREG_R(CTR_EL0)};
  u64 bases[2];
  if (!c05_commpage) die("commpage unavailable");
  if (!c05_commpage(regs, comm[0], comm[1], bases)) die("invalid commpage facts");
  for (u32 i = 0; i < 2; i++) map_user(bases[i], (u64)comm[i], 1);
  /* K10 advertises the virtual counter to EL0. */
  SYSREG_W(CNTKCTL_EL1, SYSREG_R(CNTKCTL_EL1) | 2ul);
}

struct ports;
extern struct ports C05_PORTS __attribute__((weak));
extern __attribute__((weak)) u32 c05_thread_init(struct ports *);
extern __attribute__((weak)) u32 c05_self_trap(struct ports *, long, u32, u32, u32, u32, u32 *);
extern __attribute__((weak)) u32 c05_entropy(u64, u64, u8 *);
extern struct files C05_FILES __attribute__((weak));
extern u32 c05_close(struct files *, int) __attribute__((weak));
extern u32 c05_output(struct files *, int) __attribute__((weak));
extern long c05_file(struct files *, const u64 *, const u8 *, u64) __attribute__((weak));
extern u32 c05_seed(struct files *) __attribute__((weak));
static int thread_ready;
static u32 on_alt_stack;
#define UC_SET_ALT_STACK 0x40000000u
#define UC_RESET_ALT_STACK 0x80000000u

static void install_initial_thread(u64 tsd) {
  if (!tsd) die("missing TSD address");
  if (!c05_thread_init || !c05_self_trap || !&C05_PORTS) die("thread ports unavailable");
  const u64 header = 0xe0;
  if (tsd <= header || (tsd & 0x3fff) != header || tsd >> 47) die("invalid TSD address");
  __asm__ volatile("at s1e0w, %0; isb" :: "r"(tsd) : "memory");
  if (SYSREG_R(PAR_EL1) & 1) die("TSD not user writable");
  volatile u64 *slots = (volatile u64 *)tsd;
  if (slots[0] != tsd - header || slots[3]) die("invalid initial TSD");
  u32 port = c05_thread_init(&C05_PORTS);
  if (!port) die("thread right allocation failed");
#ifdef C05_BOOTSTRAP
  extern u32 c05_registry_init(struct ports *);
  if (c05_registry_init(&C05_PORTS)) die("bootstrap declaration failed");
#endif
  slots[3] = port;
  if (c05_seed && c05_seed(&C05_FILES)) die("guest seed failed");
#ifdef C05_EXT2
  extern u32 c05_mount(struct files *);
  if (c05_mount(&C05_FILES)) die("ext2 mount failed");
  puts_("C05 K ext2 ready\n");
#endif
#ifdef C05_UNIX
  extern u32 c05_unix_init(struct files *, int);
  if (c05_unix_init(&C05_FILES, (int)pid)) die("unix init failed");
#endif
  thread_ready = 1;
  SYSREG_W(TPIDRRO_EL0, tsd);
  __asm__ volatile("isb" ::: "memory");
}

static void map_kernel(void) {
  u64 *l2 = next_table(l1, 0);
  /* 32 MiB blocks: UART region (device) and RAM 0x40000000..0x60000000 (normal). */
  l2[UART >> 25] = (UART & ~((1ul << 25) - 1)) | VALID | AF | ATTR_DEV | AP_EL1RW | UXN | PXN;
#ifdef C05_EXT2
  /* Reserve only the 32 QEMU virtio-mmio slots. map_user rejects
   * collisions with this leaf in both initial and exec address spaces. */
  u64 *io = next_table(l2, 0x0a000000ul >> 25);
  io[0] = 0x0a000000ul | PAGE | AF | ATTR_DEV | AP_EL1RW | UXN | PXN;
#endif
  for (u64 a = 0x40000000ul; a < 0x60000000ul; a += 1ul << 25)
    l2[a >> 25] = a | VALID | AF | SH_INNER | ATTR_MEM | AP_EL1RW | UXN;
}

#define VM_BASE 0x120000000ul
static u8 pool[ENT * 16384ul] __attribute__((aligned(16384)));
static u64 *arena_entries;
#define EXEC_PAGES (8u * ENT)
#ifdef C05_SINGLE_CHILD
/* Two exec banks with independent 256 MiB reservations. Invalid entries
 * with ORIGINAL_RW carry intended access until first use. Each physical
 * page is zeroed before publishing a valid translation. */
static u64 exec_pt[2][EXEC_PAGES] __attribute__((aligned(16384)));
static u8 resident[2][ENT];
#define ACTIVE_POOL (replaced == 2 ? (u8 *)0x4e000000ul : (u8 *)0x4c000000ul)
#define SPARSE_PAGES EXEC_PAGES
#define SPARSE (replaced != 0)
#define ACTIVE_USED resident[replaced-1]
#else
/* Large launches use the same demand paging as exec, backed by the
 * ordinary initial pool. No child checkpoint exists in this profile. */
#define SPARSE_PAGES (16u * ENT)
static u64 large_pt[SPARSE_PAGES] __attribute__((aligned(16384)));
static u8 large_used[ENT];
#define SPARSE (arena_entries == large_pt)
#define ACTIVE_USED large_used
#define ACTIVE_POOL pool
#endif
#define ARENA_COUNT (SPARSE ? SPARSE_PAGES : ENT)

static u64 *reservation(u64 va) {
  if (!SPARSE || va - VM_BASE >= SPARSE_PAGES * 16384ul) return 0;
  u64 *p = arena_entries + ((va - VM_BASE) >> 14);
  return *p & ORIGINAL_RW ? p : 0;
}

static int demand_page(u64 va, int writing) {
  u64 *p = reservation(va);
  if (!p || (*p & VALID) || !(*p & AP_RW) || (writing && (*p & (1ul << 7)))) return 0;
  u8 *used = ACTIVE_USED;
  for (u32 i = 0; i < ENT; ++i) {
    if (used[i]) continue;
    used[i] = 1;
    volatile u64 *page = (volatile u64 *)(ACTIVE_POOL + i*16384ul);
    for (u32 j = 0; j < 2048; ++j) page[j] = 0;
    *p |= (u64)page | PAGE | AF | SH_INNER | ATTR_MEM | NG | PXN | UXN;
    __asm__ volatile("dsb ishst; isb" ::: "memory");
    return 1;
  }
  return 0;
}

/* EL0 may read [va, va+len): checked with the MMU itself (AT S1E0R), page by page. */
static int user_readable(u64 va, u64 len) {
  if (len == 0) return 1;
  if (va + len < va) return 0;
  for (u64 p = va & ~0x3ffful; p < va + len; p += 0x4000) {
    demand_page(p, 0);
    __asm__ volatile("at s1e0r, %0; isb" ::"r"(p));
    if (SYSREG_R(PAR_EL1) & 1) return 0;
  }
  return 1;
}

extern __attribute__((weak)) u32 c05_rpc(struct ports *, u8 *, const u64 *, u64, const u64 *, u64, u64 *, u32 *, u32);

static int user_writable(u64 va, u64 len) {
  if (va >= (1ul << 47) || len > (1ul << 47) - va) return 0;
  for (u64 p = va & ~0x3ffful; p < va + len; p += 0x4000) {
    demand_page(p, 1);
    __asm__ volatile("at s1e0w, %0; isb" :: "r"(p) : "memory");
    if (SYSREG_R(PAR_EL1) & 1) return 0;
  }
  return 1;
}

#if defined(C05_SERIAL_STDIN) || defined(C05_DISPLAY_INPUT)
/* QEMU virt PL011. Check the byte destination before consuming input.
 * This harness runs one task with a fixed mapping throughout the trap. */
long c05_serial_read(u64 dst) {
  if (!user_writable(dst, 1)) return -14;
  volatile const u32 *fr = (volatile const u32 *)(UART + 0x18);
#ifdef C05_DISPLAY_INPUT
  if (*fr & (1u << 4)) return -35; /* RXFE: EAGAIN */
#else
  while (*fr & (1u << 4)) __asm__ volatile("yield"); /* RXFE */
#endif
  u32 data = *(volatile const u32 *)UART;
  if (data & 0xf00) return -5; /* receive error */
  *(volatile u8 *)dst = (u8)data;
  return 1;
}
#endif

#ifdef C05_CHILD_KQUEUE
u32 c05_event_writable(u64 addr, u64 size) { return user_writable(addr, size); }
#endif

u32 c05_copyout(u64 dst, const u8 *src, u64 size) {
  if (!user_writable(dst, size)) return 14;
  for (u64 i = 0; i < size; i++) ((volatile u8 *)dst)[i] = src[i];
  return 0;
}

/* PL031 counts Unix seconds. Anchor once per boot and interpolate with
 * the same virtual counter exposed to EL0. Initial precision is one second. */
static u64 wall_seconds, wall_ticks, hz;

static u64 ticks_now(void) {
  __asm__ volatile("isb" ::: "memory");
  return SYSREG_R(CNTVCT_EL0);
}

/* Mach -38 takes three 32-bit arguments. Use the same port lookup and
 * atomic permit consumption as -36. Only an empty semaphore needs a timer. */
static u32 semaphore_timedwait(u32 port, u32 sec, u32 nsec) {
  const u32 unsupported = 46, timed_out = 49;
  if (nsec >= 1000000000u) return 18; /* KERN_INVALID_VALUE */
  u32 unused = 0;
  u32 status = c05_self_trap(&C05_PORTS, -36, port, 0, 0, 0, &unused);
  if (status != unsupported) return status;
  if (!sec && !nsec) return timed_out;
#ifdef C05_WORKER
  /* A peer could signal. Never spin with that peer unable to run. */
  extern u32 c05_has_peer(const struct files *);
  if (c05_has_peer(&C05_FILES)) return unsupported;
#endif
  /* Bound synchronous EL1 work as in runloop.rs. With a 32-bit frequency
   * the product fits in u64. Round up so a partial tick never expires early. */
  if (sec > 1 || (sec && nsec)) return unsupported;
  if (!hz || hz > 0xfffffffful) return 5; /* KERN_FAILURE */
  const u64 duration = sec ? hz : (hz * nsec + 999999999ul) / 1000000000ul;
  const u64 start = ticks_now();
  while (ticks_now() - start < duration) __asm__ volatile("yield");
  return timed_out;
}

static u32 time_of_day(u64 tp, u64 tzp, u64 mtp) {
  const u64 now = ticks_now();
  if (!hz || hz > 0xfffffffful || now < wall_ticks) return 5;
  const u64 delta = now - wall_ticks;
  /* Darwin arm64 timeval has a signed 64-bit seconds field, a 32-bit
   * microsecond field and four zero pad bytes. The guest is little endian. */
  const u64 tv[2] = {(u32)(wall_seconds + delta / hz), (delta % hz) * 1000000 / hz};
  const u64 zone = 0;
  if ((tp && c05_copyout(tp, (const u8 *)tv, sizeof tv)) ||
      (tzp && c05_copyout(tzp, (const u8 *)&zone, sizeof zone)) ||
      (mtp && c05_copyout(mtp, (const u8 *)&now, sizeof now))) return 14;
  return 0;
}

#if defined(C05_UNIX) || defined(C05_SINGLE_CHILD)
u32 c05_copyin(u64 src, u8 *dst, u64 len) {
  if (src >= (1ul << 47) || len > (1ul << 47) - src || !user_readable(src, len)) return 14;
  for (u64 i = 0; i < len; ++i) dst[i] = ((volatile const u8 *)src)[i];
  return 0;
}

#endif
#ifdef C05_UNIX
void c05_console(const u8 *data, u64 len) {
  for (u64 i = 0; i < len; ++i) putc_(data[i]);
  writes++;
}
#endif

static long file_call(u64 nr, const u64 *f) {
  u64 args[] = {nr, f[0], f[1], f[2], f[3], f[4]};
  u8 path[1024] = {0};
  u64 len = 0;
#ifdef C05_SINGLE_CHILD
  if (nr == 4 || nr == 397) {
    if (f[2] > 0x7fffffff) return -22;
    len = f[2] < sizeof path ? f[2] : sizeof path;
    if (len && (f[1] >= (1ul << 47) || !user_readable(f[1], len))) return -14;
    for (u64 i = 0; i < len; ++i) path[i] = ((volatile const u8 *)f[1])[i];
    return c05_file(&C05_FILES, args, path, len);
  }
#endif
  if (nr == 461) {
    len = 24; /* Darwin attrlist */
    if (f[1] >= (1ul << 47) || !user_readable(f[1], len)) return -14;
    for (u64 i = 0; i < len; ++i) path[i] = ((volatile const u8 *)f[1])[i];
  } else if (
#ifdef C05_UNIX
             nr == 10 ||
#endif
             nr == 5 || nr == 398 || nr == 12 || nr == 33 || nr == 136 || nr == 338 || nr == 340 || nr == 470) {
    u64 addr = f[nr == 470];
    if (addr >= (1ul << 47)) return -14;
    for (; len < sizeof path; ++len) {
      if (!user_readable(addr + len, 1)) return -14;
      path[len] = *(volatile const u8 *)(addr + len);
      if (!path[len]) break;
    }
    if (len == sizeof path) return -63;
  }
  return c05_file(&C05_FILES, args, path, len);
}

/* Walk only existing user leaves. Never allocate tables on a failed request. */
static u64 *user_leaf(u64 va) {
  u64 *reserved = reservation(va);
  if (reserved) return reserved;
  u64 d = l1[va >> 36];
  if ((d & 3) != TABLE) return 0;
  d = ((u64 *)(d & OA_MASK))[(va >> 25) & (ENT - 1)];
  if ((d & 3) != TABLE) return 0;
  u64 *p = &((u64 *)(d & OA_MASK))[(va >> 14) & (ENT - 1)];
  return (*p & 3) == PAGE ? p : 0;
}

/* Replace a private launch page with zero-filled anonymous memory in place.
 * EL0 is stopped. Never change permissions, touch the arena or replace a
 * permanent mapping. Launch pages outside the arena cannot be deallocated. */
#define PERMANENT (1ul << 56)
u32 c05_replace_page(u64 va, u64 reply) {
  if (va >= (1ul << 47) || (va & 0x3fff)) return 4;
  if (va - VM_BASE < ARENA_COUNT * 16384ul) return 46;
  if (reply < va + 16384 && reply + 52 > va) return 4;
  u64 *p = user_leaf(va);
  if (!p) return 1;
  if ((*p & (PERMANENT | ORIGINAL_RW | UXN | AP_RO)) != (ORIGINAL_RW | UXN | AP_RW))
    return 2;
  for (u64 i = 0; i < 16384; ++i) ((volatile u8 *)va)[i] = 0;
  *p |= PERMANENT;
  return 0;
}

/* Restrict one private launch page. A maximum is an upper bound,
 * so never make a currently inaccessible page readable. */
#define MAX_READ (1ul << 57)
u32 c05_max_read(u64 va, u64 reply) {
  if (va >= (1ul << 47) || (va & 0x3fff)) return 4;
  if (va - VM_BASE < ARENA_COUNT * 16384ul) return 46;
  if (reply < va + 16384 && reply + 44 > va) return 4;
  u64 *p = user_leaf(va);
  if (!p) return 1;
  u64 required = ORIGINAL_RW | UXN;
  if ((*p & required) != required) return 2;
  *p |= MAX_READ;
  if ((*p & AP_RO) == AP_RW) *p |= AP_RO;
  __asm__ volatile("dsb ishst; tlbi vmalle1; dsb ish; isb" ::: "memory");
  return 0;
}

/* Only change access bits on originally writable, non-executable pages.
 * EL1-only leaves retain ownership when EL0 requests PROT_NONE. */
static u32 protect_user(u64 addr, u64 len, u32 prot) {
  if (addr & 0x3fff) return 22;
  if (!len) return 0;
  if (len > ~0ul - 0x3fff) return 22;
  len = (len + 0x3fff) & ~0x3ffful;
  if (addr > ~0ul - len) return 22;
  if (addr + len > (1ul << 47)) return 12;
  if (prot & ~3u) return 45; /* ENOTSUP, including execute */
  for (u64 va = addr; va < addr + len; va += 0x4000) {
    u64 *p = user_leaf(va);
    if (!p) return 12; /* ENOMEM */
    if ((prot & 2) && (*p & MAX_READ)) return 13;
    if ((*p & (ORIGINAL_RW | UXN)) != (ORIGINAL_RW | UXN)) return 13;
  }
  u64 access = prot & 2 ? AP_RW : prot & 1 ? AP_RO : AP_EL1RW;
  for (u64 va = addr; va < addr + len; va += 0x4000) {
    u64 *p = user_leaf(va);
    *p = (*p & ~AP_RO) | access;
  }
  __asm__ volatile("dsb ishst; tlbi vmalle1; dsb ish; isb" ::: "memory");
  return 0;
}

/* Callers check alignment, bounds and placement before changing any entry. */
static void update_arena(u64 offset, u64 length, int release) {
  for (u64 off = offset; off < offset + length; off += 0x4000) {
    u64 *p = arena_entries + (off >> 14);
    if (SPARSE) {
      if (release && (*p & VALID))
        ACTIVE_USED[((*p & OA_MASK) - (u64)ACTIVE_POOL) >> 14] = 0;
      *p = release ? 0 : ORIGINAL_RW | AP_RW | UXN;
      continue;
    }
    if (release) *p = 0;
    else map_user(VM_BASE + off, (u64)&pool[off], 3);
  }
  __asm__ volatile("dsb ishst; tlbi vmalle1; dsb ish; isb" ::: "memory");
  if (release && !SPARSE)
    for (u64 off = offset; off < offset + length; ++off)
      ((volatile u8 *)pool)[off] = 0;
}

/* L04 Darwin selectors 197 and 73. Share Mach VM's placement and page
 * ownership, including sparse reservations without resident frames. */
static u32 anonymous_memory(u64 *f, int release) {
  u64 capacity = ARENA_COUNT * 16384ul;
  u64 length = f[1];
  if (!length) return 22;
  if (release) {
    u64 offset = f[0] - VM_BASE;
    if ((offset & 0x3fff) || offset >= capacity || length > capacity - offset)
      return 22;
    update_arena(offset, (length + 0x3fff) & ~0x3ffful, 1);
    f[0] = 0;
    return 0;
  }
  /* As in F02, anonymous fd carries an optional top-byte VM tag.
   * It identifies no file and does not change page permissions. */
  u32 fd = (u32)f[4];
  if (f[0] || (u32)f[2] != 3 || ((u32)f[3] & ~0x40000u) != 0x1002 ||
      (fd != ~0u && (fd & 0x00ffffffu)) || f[5]) return 45;
  if (length > capacity) return 12;
  u64 pages = (length + 0x3fff) >> 14;
  u64 free_pages = 0;
  for (u64 i = 0; i < ARENA_COUNT; ++i) {
    free_pages = arena_entries[i] ? 0 : free_pages + 1;
    if (free_pages == pages) {
      u64 offset = (i + 1 - pages) << 14;
      update_arena(offset, pages << 14, 0);
      f[0] = VM_BASE + offset;
      return 0;
    }
  }
  return 12;
}

static u32 task_rpc(const u64 *f) {
  u8 msg[112] = {0};
  u64 out[5] = {0};
  u32 names[33 * 7] = {0}; /* reserved index + 32 IPC slots */
  u64 addr = f[0];
  u32 send = (u32)f[2], recv = (u32)f[3];
  if (!c05_rpc || (u32)f[1] != 3) return 0x10000010; /* invalid header */
  if (send > sizeof msg) return 0x1000000e;
  if (addr >= (1ul << 47) || !user_readable(addr, send)) return 0x10000002;
  if (!user_writable(addr, recv < 44 ? recv : 44)) return 0x10004008;
  volatile u8 *user = (volatile u8 *)addr;
  for (u32 i = 0; i < send; ++i) msg[i] = user[i];
  /* Check the complete reply before borrowing the arena for dispatch. */
  u32 writable = recv >= 56 && user_writable(addr, 56) ? 56 :
                 recv >= 52 && user_writable(addr, 52) ? 52 : 0;
  u32 status = c05_rpc(&C05_PORTS, msg, f, VM_BASE, arena_entries, ARENA_COUNT, out, names, writable);
  if (status) return status;
  u64 capacity = ARENA_COUNT * 16384ul;
  if (out[4] > sizeof names / sizeof names[0] || (out[4] && (out[1] != 0x4000 || out[3])) ||
      out[0] > recv || out[0] > 108 || out[2] > capacity ||
      out[1] > capacity - out[2] || ((out[1] | out[2]) & 0x3fff))
    die("invalid RPC result");
  if (!user_writable(addr, out[0])) return 0x10004008;
  if (out[1]) update_arena(out[2], out[1], out[3]);
  if (out[4]) {
    /* One fresh page. Populate it before publishing the descriptor to EL0. */
    u64 dst = VM_BASE + out[2];
    if (SPARSE && !demand_page(dst, 1)) {
      arena_entries[out[2] >> 14] = 0;
      return 0x1000500c; /* MACH_RCV_BODY_ERROR | MACH_MSG_VM_SPACE */
    }
    volatile u32 *members = (volatile u32 *)dst;
    for (u32 i = 0; i < out[4]; ++i) members[i] = names[i];
  }
  for (u32 i = 0; i < out[0]; ++i) user[i] = msg[i];
  return 0;
}

static void fini(const char *what) __attribute__((noreturn));
static void fini(const char *what) {
  puts_(" el0_traps=");
  putdec(el0_traps);
  puts_(" el1_traps=");
  putdec(el1_traps);
  puts_(" ");
  puts_(what);
  puts_("\n");
  power_off();
}

#ifdef C05_SINGLE_CHILD
#include "child.h"
#endif

extern __attribute__((weak)) u32 c05_sysctl(const int *, const u64 *, u64, u64, u64);
static u32 sysctl_call(const u64 *f) {
  int mib[12] = {0};
  u32 count = (u32)f[1];
  if (count < 2 || count > 12) return 22;
  u64 len = 0;
  if (f[0] >= (1ul << 47) || !user_readable(f[0], count*4)) return 14;
  for (u32 i = 0; i < count*4; ++i)
    ((u8 *)mib)[i] = ((const volatile u8 *)f[0])[i];
  if (f[3]) {
    if (f[3] >= (1ul << 47) || !user_readable(f[3], 8)) return 14;
    for (u32 i = 0; i < 8; ++i)
      ((u8 *)&len)[i] = ((const volatile u8 *)f[3])[i];
  }
  return c05_sysctl(mib, f, len, SYSREG_R(CTR_EL0), hz);
}

static void serve_inner(u64 kind, u64 *f) {
  u64 esr = SYSREG_R(ESR_EL1), ec = esr >> 26, elr = f[31], spsr = f[32];
  if (kind != 8 || (spsr & 0xf) != 0) {
    el1_traps++;
    puts_("C05 K PANIC trap kind=");
    putdec(kind);
    puts_(" ec=");
    puthex(ec);
    puts_(" elr=");
    puthex(elr);
    fini("panic");
  }
  el0_traps++;
  /* Lower EL data abort, valid FAR, translation fault at L3 only. */
  if (ec == 0x24 && (esr & 0x43f) == 7 &&
      demand_page(SYSREG_R(FAR_EL1), esr & 64)) return;
  if (ec == 0x3c && (esr & 0xffff) == TLV_BRK_STOP && f[16] == TLV_STOP_UNBOUND) {
    puts_("T0 UNSUPPORTED 1 tlv_unregistered_image\n");
    power_off();
  }
  if (ec == 0x15 && (esr & 0xffff) == 0x80) {
    u64 nr = f[16];
#ifdef C05_UNIX
    if (thread_ready && nr == (u64)-3) {
      f[0] = ticks_now();
      return;
    }
    if (thread_ready && nr == (u64)-89) {
      extern u32 c05_timebase(u64, u32 *);
      u32 ratio[2];
      u32 status = c05_timebase(hz, ratio);
      if (!status && c05_copyout(f[0], (const u8 *)ratio, sizeof ratio))
        status = 1; /* KERN_INVALID_ADDRESS */
      f[0] = status;
      return;
    }
#endif
#if defined(C05_UNIX) || defined(C05_SINGLE_CHILD)
    if (thread_ready && (nr == (u64)-24 || nr == (u64)-25 ||
                         (nr >= (u64)-95 && nr <= (u64)-91))) {
      extern u32 c05_runloop(struct ports *, long, const u64 *, const u32 *, u32 *, u64 *);
      u32 opts[6] = {0}, name = 0;
      if ((nr == (u64)-24 && (c05_copyin(f[1], (u8 *)opts, sizeof opts) ||
                              !user_writable(f[3], sizeof name))) ||
          (nr == (u64)-94 && f[1] && !user_writable(f[1], sizeof(u64)))) {
        f[0] = 1; /* KERN_INVALID_ADDRESS */
        return;
      }
      u64 cancelled = 0;
      u32 status = c05_runloop(&C05_PORTS, (long)nr, f, opts, &name, &cancelled);
      if (!status && nr == (u64)-24)
        c05_copyout(f[3], (const u8 *)&name, sizeof name);
      if (!status && nr == (u64)-94 && f[1]) {
        c05_copyout(f[1], (const u8 *)&cancelled, sizeof cancelled);
      }
      f[0] = status;
      return;
    }
#endif
#ifdef C05_SINGLE_CHILD
    if (thread_ready && nr == (u64)-44) {
      extern u32 c05_task_name(struct ports *, u32, int, u32 *);
      u32 name = 0;
      if (f[2] >= (1ul << 47) || !user_writable(f[2], sizeof name)) {
        f[0] = 1; /* KERN_INVALID_ADDRESS */
        return;
      }
      f[0] = c05_task_name(&C05_PORTS, (u32)f[0], (int)f[1], &name);
      c05_copyout(f[2], (const u8 *)&name, sizeof name);
      return;
    }
#endif
    if (thread_ready && nr == (u64)-31) {
#ifdef C05_BOOTSTRAP
      if (((u32)f[1] == 3 && (u32)f[2] == 168) ||
          ((u32)f[1] == 0x03000003 && (u32)f[2] == 188)) {
        extern u32 c05_registry_call(struct ports *, const u64 *, u8 *, u32 *);
        u8 buf[188];
        u32 cap = (u32)f[2] == 168 ? 72 : 92;
        if (c05_copyin(f[0], buf, (u32)f[2])) f[0] = 0x10000002;
        else if ((u32)f[3] < cap) f[0] = 0x10004004;
        else if (!user_writable(f[0], cap)) f[0] = 0x10004008;
        else {
          u32 n = 0;
          u32 kr = c05_registry_call(&C05_PORTS, f, buf, &n);
          f[0] = kr ? kr : c05_copyout(f[0], buf, n);
        }
        return;
      }
#endif
#ifdef C05_UNIX
      if ((u32)f[1] != 3) {
        extern u32 c05_receive(struct ports *, const u64 *, u64);
        f[0] = c05_receive(&C05_PORTS, f, hz);
        return;
      }
#endif
#ifdef C05_SINGLE_CHILD
      if ((u32)f[1] != 3) {
        extern u32 c05_delivery(struct ports *, const u64 *, u64 *);
        u64 timer = 0;
        u32 kr = c05_delivery(&C05_PORTS, f, &timer);
        int wait = (u32)f[1] == 0x07000806;
        u32 ms = wait ? 0 : (u32)f[5];
        if (kr == 0x10004003 && (wait || ms)) {
          if (yield_receive(f, ms, timer)) return;
        }
        receive_deadline = 0;
        if (kr == 0x10000004 && ms) { /* MACH_SEND_TIMED_OUT */
          // The child scheduler cannot park a Mach sender yet. Never
          // report timeout while preventing another process from draining.
          if (suspended.parent_pid || parked.id || !hz || hz > 0xfffffffful)
            kr = 0x10000010; /* unsupported send options */
          else {
            const u64 duration = (hz * ms + 999) / 1000;
            const u64 start = ticks_now();
            while (ticks_now() - start < duration) __asm__ volatile("yield");
          }
        }
        f[0] = kr;
        return;
      }
#endif
      f[0] = task_rpc(f);
      return;
    }
    if (thread_ready && nr == (u64)-38) {
      f[0] = semaphore_timedwait((u32)f[0], (u32)f[1], (u32)f[2]);
      return;
    }
    int port_output = nr == (u64)-16;
#ifdef C05_SINGLE_CHILD
    if (thread_ready && nr == (u64)-77) {
      extern u32 c05_request_notification(struct ports *, const u64 *, u32 *);
      u32 previous = 0;
      if (!user_writable(f[6], 4)) { f[0] = 1; return; }
      u32 kr = c05_request_notification(&C05_PORTS, f, &previous);
      f[0] = kr ? kr : c05_copyout(f[6], (const u8 *)&previous, 4);
      return;
    }
    port_output |= nr == (u64)-76;
    if (thread_ready && nr == (u64)-19) {
      u32 unused;
      f[0] = c05_self_trap(&C05_PORTS, -19, f[0], f[1], f[2], f[3], &unused);
      return;
    }
#endif
    if (thread_ready && (port_output || nr == (u64)-21 || nr == (u64)-22 || nr == (u64)-23 ||
                         nr == (u64)-26 || nr == (u64)-27 || nr == (u64)-28 ||
                         nr == (u64)-29 || nr == (u64)-18 || nr == (u64)-33 || nr == (u64)-36)) {
      u32 name = 0;
      if (port_output && (f[2] >= (1ul << 47) || !user_writable(f[2], sizeof name))) {
        f[0] = 1; /* KERN_INVALID_ADDRESS */
        return;
      }
      f[0] = c05_self_trap(&C05_PORTS, (long)nr, (u32)f[0], (u32)f[1], (u32)f[2], (u32)f[3], &name);
      if (port_output && !f[0]) {
        volatile u8 *dst = (volatile u8 *)f[2];
        for (unsigned i = 0; i < sizeof name; ++i) dst[i] = (u8)(name >> (8 * i));
      }
      return;
    }
    f[32] &= ~(1ul << 29); /* carry clear: success */
    if (thread_ready && c05_sysctl && nr == 202) {
      f[0] = sysctl_call(f);
      if (f[0]) f[32] |= 1ul << 29;
      return;
    }
#ifdef C05_SINGLE_CHILD
#ifdef C05_CHILD_KQUEUE
    if (thread_ready && (nr == 362 || nr == 374)) {
      extern long c05_kqueue(struct files *);
      extern long c05_kevent_qos(struct files *, struct ports *, const u64 *);
      long result = nr == 362 ? c05_kqueue(&C05_FILES) : c05_kevent_qos(&C05_FILES, &C05_PORTS, f);
      if (result == __LONG_MAX__) return; /* pending, retain all original arguments */
      if (result < 0) f[32] |= 1ul << 29;
      f[0] = result < 0 ? -result : result;
      return;
    }
#endif
    if (thread_ready && child_call(nr, f)) return;
#ifdef C05_CHILD_WORKER
    if (thread_ready && replaced && (nr == 366 || nr == 368)) {
      extern u32 c05_child_registration(struct files *, u64, const u64 *, long *);
      long value;
      if (c05_child_registration(&C05_FILES, nr, f, &value)) {
        if (value < 0) f[32] |= 1ul << 29;
        f[0] = value < 0 ? -value : value;
        return;
      }
    }
#endif
#endif
    if (thread_ready && signing_status && nr == 169 && (u32)f[1] == 0) {
      /* CS_OPS_STATUS for the only task in this snapshot. */
      u32 target = (u32)f[0];
      if (target && target != pid) f[0] = 3; /* ESRCH */
      else if (f[3] < sizeof signing_status) f[0] = 22; /* EINVAL */
      else f[0] = c05_copyout(f[2], (const u8 *)&signing_status, sizeof signing_status);
      f[1] = 0;
      if (f[0]) f[32] |= 1ul << 29;
      return;
    }
    /* longjmp updates the sole thread's on-stack bit without a signal frame.
     * Other sigreturn styles must still fail until context restore is wired. */
    if (thread_ready && nr == 184 &&
        ((u32)f[1] == UC_SET_ALT_STACK || (u32)f[1] == UC_RESET_ALT_STACK)) {
      on_alt_stack = (u32)f[1] == UC_SET_ALT_STACK;
      f[0] = f[1] = 0;
      return;
    }
    if (thread_ready && nr == 53 && !f[0]) {
      /* Query only. No alternate stack is installed (SS_DISABLE). */
      const u64 stack[3] = {0, 0, 4u | on_alt_stack};
      f[0] = f[1] ? c05_copyout(f[1], (const u8 *)stack, sizeof stack) : 0;
      f[1] = 0;
      if (f[0]) f[32] |= 1ul << 29;
      return;
    }
    if (thread_ready && nr == 116) {
      f[0] = time_of_day(f[0], f[1], f[2]);
      f[1] = 0;
      if (f[0]) f[32] |= 1ul << 29;
      return;
    }
    if (thread_ready && arena_entries && (nr == 197 || nr == 73)) {
      u32 err = anonymous_memory(f, nr == 73);
      if (err) {
        f[0] = err;
        f[32] |= 1ul << 29;
      }
      f[1] = 0;
      return;
    }
    if (thread_ready && nr == 74) {
      f[0] = protect_user(f[0], f[1], (u32)f[2]);
      f[1] = 0;
      if (f[0]) f[32] |= 1ul << 29;
      return;
    }
    if (thread_ready && nr == 500 && c05_entropy) {
      u8 data[256] = {0};
      u64 addr = f[0], len = f[1];
      u32 err = c05_entropy(SYSREG_R(ID_AA64ISAR0_EL1), len, data);
      if (!err && len && !user_writable(addr, len)) err = 14; /* EFAULT */
      if (!err) {
        for (u64 i = 0; i < len; ++i) ((volatile u8 *)addr)[i] = data[i];
      } else {
        f[32] |= 1ul << 29;
      }
      f[0] = err;
      f[1] = 0;
      return;
    }
    if (nr == 1) {
#ifdef C05_EXT2
      if (thread_ready) {
        extern u32 c05_save(struct files *, u32);
        if (c05_save(&C05_FILES, *(volatile const u32 *)0x09010000ul))
          die("ext2 save failed");
        puts_("C05 K ext2 saved\n");
      }
#endif
#ifdef C05_DISPLAY
      extern void c05_readback(struct files *);
      if (thread_ready) c05_readback(&C05_FILES);
#endif
      puts_("C05 K EXIT status=");
      putdec(f[0] & 0xff);
      puts_(" via=");
      puts_(elr - 4 >= exit_lo && elr - 4 < exit_hi ? "libSystem" : "other");
      puts_(" pc=");
      puthex(elr - 4);
      fini("done");
    }
#ifdef C05_UNIX
    if (thread_ready) {
      extern int c05_unix(struct files *, u64, const u64 *, long *);
      long value;
      if (c05_unix(&C05_FILES, nr, f, &value)) {
        if (value < 0) f[32] |= 1ul << 29;
        f[0] = value < 0 ? -value : value;
        return;
      }
    }
#endif
    if (thread_ready && c05_file && &C05_FILES &&
        (nr == 3 || nr == 396 || nr == 5 || nr == 398 || nr == 13 ||
#ifdef C05_UNIX
         nr == 10 ||
#endif
#ifdef C05_SINGLE_CHILD
         nr == 12 || nr == 41 || nr == 42 || nr == 90 || nr == 92 || nr == 406 ||
         ((nr == 4 || nr == 397) && !c05_output(&C05_FILES, (int)f[0])) ||
#endif
         nr == 33 || nr == 60 || nr == 136 || nr == 153 || nr == 414 || nr == 199 ||
         nr == 338 || nr == 54 || nr == 339 || nr == 340 || nr == 344 || nr == 346 || nr == 461 || nr == 470)) {
      long n = file_call(nr, f);
#ifdef C05_SINGLE_CHILD
      if (n == -35 && yield_pipe(nr, f)) return;
      if (nr == 42 && n >= 0) {
        f[1] = (u64)n >> 32;
        n = (u32)n;
      }
#endif
      if (n < 0) f[32] |= 1ul << 29;
      f[0] = n < 0 ? -n : n;
      return;
    }
    if (thread_ready && (nr == 6 || nr == 399) && c05_close && &C05_FILES) {
      f[0] = c05_close(&C05_FILES, (int)f[0]);
      if (f[0]) f[32] |= 1ul << 29;
      return;
    }
    if (nr == 4 || nr == 397) {
      u64 fd = f[0], buf = f[1], len = f[2];
      int live =
#ifdef C05_SINGLE_CHILD
                 thread_ready ? c05_output(&C05_FILES, (int)fd) :
#endif
                 (fd == 1 || fd == 2) &&
                 (!thread_ready || (c05_output && &C05_FILES && c05_output(&C05_FILES, (int)fd)));
      if (!live || len > 4096 || !user_readable(buf, len)) {
        f[0] = live ? 14 : 9; /* EBADF or EFAULT */
        f[32] |= 1ul << 29;
        return;
      }
      for (u64 i = 0; i < len; i++) putc_(((const char *)buf)[i]);
      writes++;
      f[0] = len;
      return;
    }
    if (thread_ready && (nr == 24 || nr == 25 || nr == 43 || nr == 47)) {
      f[0] = nr == 24 || nr == 25 ? GUEST_UID : GUEST_GID;
      f[1] = 0;
      return;
    }
    /* The lone initial task leads its own immutable process group. */
    if (nr == 20 || (thread_ready && nr == 81)) {
      f[0] = pid;
      return;
    }
    f[0] = 78; /* ENOSYS */
    f[32] |= 1ul << 29;
    return;
  }
  puts_("C05 K FAULT ec=");
  puthex(ec);
  puts_(" iss=");
  puthex(esr & 0x1ffffff);
  puts_(" elr=");
  puthex(elr);
  if (ec == 0x24 || ec == 0x20) {
    puts_(" far=");
    puthex(SYSREG_R(FAR_EL1));
  }
  fini("fault");
}

#ifdef C05_WORKER
int c05_stack_valid(u64 sp) {
  return sp >= 16 && !(sp & 15) && user_writable(sp - 16, 16);
}
int c05_release_stack(u64 addr, u64 size) {
  u64 args[2] = {addr, size};
  return arena_entries ? anonymous_memory(args, 1) : 22;
}
u64 c05_workq_stack(u64 size, u64 guard) {
  u64 args[6] = {0, size, 3, 0x1002, ~0u, 0};
  if (!arena_entries || anonymous_memory(args, 0)) return 0;
  /* K01 includes sub-page alignment padding below the usable stack. */
  if (protect_user(args[0], guard & ~0x3ffful, 0)) {
    c05_release_stack(args[0], size);
    return 0;
  }
  return args[0];
}
#ifdef C05_CHILD_WORKER
/* The signed launch stack is outside the anonymous arena. Only retire
 * whole private pages above its guard and below the current SP page.
 * The bank still owns the backing frames until the next exec. */
int c05_child_main_stack(u64 addr, u64 size, u64 sp, int commit) {
  if (!replaced || !suspended.parent_pid) return 0;
  if (!addr && !size) return 1;
  if (addr < 16384 || !size || ((addr | size) & 0x3fff) ||
      sp >= (1ul << 47) || addr >= sp || size != (sp & ~0x3ffful) - addr ||
      addr - VM_BASE < ARENA_COUNT * 16384ul || user_leaf(addr - 16384)) return 0;
  for (u64 va = addr; va < addr + size; va += 16384) {
    u64 *p = user_leaf(va);
    if (!p || (*p & (PERMANENT | ORIGINAL_RW | UXN)) != (ORIGINAL_RW | UXN)) return 0;
  }
  if (commit) {
    for (u64 va = addr; va < addr + size; va += 16384) *user_leaf(va) = 0;
    __asm__ volatile("dsb ishst; tlbi vmalle1; dsb ish; isb" ::: "memory");
  }
  return 1;
}
#endif
extern u32 c05_reschedule(struct files *, struct ports *, u64 *, struct tirol_fp_state *, u64 *, u32);
#endif

static void serve(u64 kind, u64 *f) {
#ifdef C05_CHILD_KQUEUE
  /* Capture before exit/exec can switch frames. F01 owns all aliases. */
  u64 nr = f[16];
#endif
  serve_inner(kind, f);
#ifdef C05_CHILD_KQUEUE
  if (thread_ready && (nr == 1 || nr == 6 || nr == 399 || nr == 59 || nr == 90)) {
    extern void c05_reap_kqueues(struct files *);
    c05_reap_kqueues(&C05_FILES);
  }
#endif
}

void trap(u64 kind, u64 *f) {
  tirol_fpsimd_save(&task_fp);
#ifdef C05_WORKER
  u64 esr = SYSREG_R(ESR_EL1);
  if (thread_ready &&
#ifdef C05_CHILD_WORKER
      replaced &&
#endif
      kind == 8 && !(f[32] & 15) && (esr >> 26) == 0x15 && (esr & 0xffff) == 0x80) {
#ifdef C05_CHILD_WORKER
    u32 before = pidversion;
#endif
    u32 dispatch = f[16] == 301 || f[16] == 302 || f[16] == 303 || f[16] == 305 ||
        f[16] == 360 || f[16] == 361 || f[16] == 372 || f[16] == (u64)-90 ||
        f[16] == 367 || (f[16] == 368 && (f[0] == 0x20 || f[0] == 4));
#ifdef C05_CHILD_WORKER
    dispatch |= f[16] == 329 || f[16] == 410;
#endif
    if (dispatch)
      el0_traps++;
    else
      serve(kind, f);
#ifdef C05_CHILD_WORKER
    // Exit, park or exchange may already have installed a different frame.
    if (pidversion != before) {
      tirol_fpsimd_restore(&task_fp);
      return;
    }
#endif
    u64 tls[] = { SYSREG_R(TPIDRRO_EL0), SYSREG_R(TPIDR_EL0) };
    u32 outcome = c05_reschedule(&C05_FILES, &C05_PORTS, f, &task_fp, tls, dispatch);
#ifdef C05_CHILD_WORKER
    if (outcome == 1) {
      // Rust released its borrows. Restore the waiting task through the
      // normal child teardown path, never the last pthread's TLS.
      finish_child(f, 0);
#ifdef C05_CHILD_KQUEUE
      extern void c05_reap_kqueues(struct files *);
      c05_reap_kqueues(&C05_FILES);
#endif
      extern void c05_flush_notifications(struct ports *);
      c05_flush_notifications(&C05_PORTS);
      tirol_fpsimd_restore(&task_fp);
      return;
    }
#endif
    SYSREG_W(TPIDRRO_EL0, tls[0]);
    SYSREG_W(TPIDR_EL0, tls[1]);
    __asm__ volatile("isb" ::: "memory");
#ifdef C05_CHILD_WORKER
    if (outcome == 2 || outcome == 3) yield_deferred(f, outcome == 3);
#endif
  } else
#endif
    serve(kind, f);
#ifdef C05_SINGLE_CHILD
  extern void c05_flush_notifications(struct ports *);
  if (thread_ready) c05_flush_notifications(&C05_PORTS);
#endif
  tirol_fpsimd_restore(&task_fp);
}

void kmain(void) {
  const u64 *d = (const u64 *)DESC_PA;
  puts_("C05 K BOOT\n");
  /* Only one descriptor is loaded. The large array may span DESC_PA. */
  const u64 *large = (const u64 *)LARGE_DESC_PA;
  u64 limit = MAX_PAGES;
  if (large[0] == DESC_MAGIC) {
#ifdef C05_SINGLE_CHILD
    die("large launch overlaps child memory");
#else
    if (large[13] == EXTENDED_PAGES * 16384ul) limit = EXTENDED_PAGES;
    else if (large[13] == LARGE_PAGES * 16384ul) limit = LARGE_PAGES;
    else die("bad large launch");
    if ((large[6] & 6) != 6 || !large[15] || large[12] != 0x48000000ul) die("bad large launch");
    d = large;
#endif
  }
  if (d[0] != DESC_MAGIC) die("bad launch descriptor");
  u64 pc = d[1], sp = d[2], x0 = d[3], spsr = d[4], n = d[5], flags = d[6];
  exit_lo = d[7];
  exit_hi = d[8];
  pid = d[11];
  if (!pid || pid > 0x7ffffffful) die("bad launch pid");
  pidversion = ++last_version;
  if (n > limit) die("too many pages");
  map_kernel();
  if (flags & 2) map_commpage();
  for (u64 i = 0; i < n; i++) map_user(d[16 + 3 * i], d[17 + 3 * i], d[18 + 3 * i]);

#ifndef C05_SINGLE_CHILD
  if (d == large) {
    u64 *l2 = next_table(l1, VM_BASE >> 36);
    for (u32 i = 0; i < SPARSE_PAGES / ENT; ++i) {
      u32 slot = ((VM_BASE >> 25) & (ENT - 1)) + i;
      if (l2[slot] & VALID) die("VM arena overlap");
      l2[slot] = (u64)(large_pt + i * ENT) | TABLE;
    }
    arena_entries = large_pt;
  } else
#endif
  if (flags & 4) {
    u64 *l2 = next_table(l1, VM_BASE >> 36);
    u64 *l3 = next_table(l2, (VM_BASE >> 25) & (ENT - 1));
    arena_entries = l3;
    for (u32 i = 0; i < sizeof pool / 16384; i++)
      if (l3[i] & VALID) die("VM arena overlap");
  }
  SYSREG_W(MAIR_EL1, 0xff00ul); /* attr0 device nGnRnE, attr1 normal WB */
  u64 tcr = 17ul | (1ul << 8) | (1ul << 10) | (3ul << 12) | (2ul << 14) /* TG0 16K */
            | (17ul << 16) | (1ul << 23) /* EPD1 */ | (1ul << 30) /* TG1 16K */ | (2ul << 32);
  SYSREG_W(TCR_EL1, tcr);
  SYSREG_W(TTBR0_EL1, (u64)l1);
  __asm__ volatile("dsb ish; tlbi vmalle1; dsb ish; isb" ::: "memory");
  u64 sctlr = 0x30d00800ul | 1ul /* M */ | (1ul << 2) /* C */ | (1ul << 12) /* I */ |
              (1ul << 3) /* SA */ | (1ul << 4) /* SA0 */;
  SYSREG_W(SCTLR_EL1, sctlr);
  __asm__ volatile("isb");
  if (flags & 4) {
    install_initial_thread(d[14]);
#ifndef C05_SINGLE_CHILD
    /* Snapshot only standalone launch metadata. Never reuse it after exec. */
    if (x0 < (1ul << 47) && !(x0 & 0x3fff) && user_readable(x0, 16384)) {
      const volatile u32 *header = (const volatile u32 *)x0;
      if (header[0] == 0x30485354 && header[2] >= 128 && header[2] <= 16384 - 8 &&
          (header[3] & 4)) {
        u64 info = *(const volatile u64 *)(x0 + 16384 - 8);
        if (info && !(info & 7) && user_writable(info, 328)) dyld_info = info;
      }
    }
#endif
    if (d[15] > 0xfffffffful) die("invalid signing status");
    signing_status = (u32)d[15];
    hz = SYSREG_R(CNTFRQ_EL0);
    wall_seconds = *(volatile const u32 *)0x09010000ul;
    wall_ticks = ticks_now();
  }
  /* B08: FP/SIMD for EL0 (FPEN = 0b11), or EL1 only for the negative control; then the
   * task starts from the initial FP state (B08 start_task). */
  if (flags & 1)
    tirol_fpsimd_set_fpen(TIROL_FPEN_EL1_ONLY);
  else
    tirol_fpsimd_enable_el0();
  tirol_fpsimd_restore(&task_fp);
  puts_("C05 K ENTER pages=");
  putdec(n);
  puts_(flags & 1 ? " fp=off\n" : " fp=on\n");
  entry_frame[0] = x0; /* x1..x30 zero */
  entry_frame[31] = sp;
  entry_frame[32] = pc;
  entry_frame[33] = spsr;
  c05_enter_el0(entry_frame);
}
