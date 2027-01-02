/* Trusted boot catalog produced by tools/execpack.py. Like the initial
 * launch, it is supplied by the test driver, never writable from EL0. */
extern u32 c05_exec(struct files *, struct ports *, u32);
/* Versioned boot layouts. Only a matching kernel may interpret the
 * frame offset. The parent checkpoint and both sparse pools stay put. */
#ifdef C05_PEER_CHILD
#define CATALOG_MAGIC "C05EXEC3"
#define CHILD_LIMIT 8192u
#define CHILD_HEADER 0x40000ul
#define CHILD_FIRST 0x4a000000ul
#define CHILD_SECOND 0x5c000000ul
#define CATALOG_END CHILD_SECOND
#define PRIVATE_LIMIT 2048u
_Static_assert(0x48000000ul + MAX_PAGES * 16384ul <= CHILD_FIRST, "parent overlap");
_Static_assert(CHILD_FIRST + PRIVATE_LIMIT * 16384ul <= 0x4c000000ul, "exec pool overlap");
_Static_assert(CHILD_SECOND + PRIVATE_LIMIT * 16384ul <= 0x5e000000ul, "private bank overflow");

/* The handoff is read-only for EL0 but gets a fresh sp from EL1. */
static int private_frame(const u64 *d, u64 i) {
  return d[18+3*i] == 3 || d[16+3*i] == d[3];
}
#elif defined(C05_LARGE_CHILD)
#define CATALOG_MAGIC "C05EXEC2"
#define CHILD_LIMIT 5120u
#define CHILD_HEADER 0x20000ul
#define CHILD_FIRST 0x56000000ul
#define CHILD_SECOND 0x5b000000ul
#define CATALOG_END CHILD_FIRST
_Static_assert(CHILD_FIRST + CHILD_LIMIT * 16384ul <= CHILD_SECOND, "exec bank overlap");
#else
#define CATALOG_MAGIC "C05EXEC1"
#define CHILD_LIMIT MAX_PAGES
#define CHILD_HEADER 0x10000ul
#define CHILD_FIRST 0x4a000000ul
#define CHILD_SECOND 0x5e800000ul
#define CATALOG_END CHILD_SECOND
_Static_assert(CHILD_FIRST + CHILD_LIMIT * 16384ul <= 0x4c000000ul, "exec pool overlap");
#endif
_Static_assert((16 + 3 * CHILD_LIMIT) * sizeof(u64) <= CHILD_HEADER, "child descriptor overflow");
#ifndef C05_PEER_CHILD
_Static_assert(CHILD_SECOND + CHILD_LIMIT * 16384ul <= 0x60000000ul, "exec outside RAM");
#endif

struct catalog {
  u8 magic[8];
  u64 count;
  struct { u64 offset, len; u8 path[1024]; } item[8];
};
static struct {
  u64 *arena;
  u32 tables, signing;
  u64 tsd;
} original;

static void clear_words(void *dst, u64 bytes) {
  volatile u64 *words = dst;
  for (u64 i = 0; i < bytes / 8; ++i) words[i] = 0;
}

static void switch_space(void) {
  __asm__ volatile("dsb ishst; msr ttbr0_el1, %0; isb; tlbi vmalle1; dsb ish; "
                   "ic iallu; dsb ish; isb" :: "r"((u64)l1) : "memory");
}

static void restore_space(void) {
  replaced = 0;
  ntab = original.tables;
  arena_entries = original.arena;
  signing_status = original.signing;
  SYSREG_W(TPIDRRO_EL0, original.tsd);
  switch_space();
}

/* Copy all user input before committing. No EL0 thread can race the
 * translation checks. Read unaligned pointer vectors byte by byte. */
static u32 string_in(u64 addr, u8 *buf, u64 cap, u64 *len, u32 too_long) {
  if (addr >= (1ul << 47)) return 14;
  for (u64 i = 0; i < cap; ++i) {
    if ((!i || !((addr+i) & 0x3fff)) && !user_readable(addr+i, 1)) return 14;
    buf[i] = *(volatile const u8 *)(addr+i);
    if (!buf[i]) { *len = i; return 0; }
  }
  return too_long;
}

static struct {
  u64 words[1+257+257+17], n, used;
  u8 strings[65536];
} args;

static u32 vector_in(u64 addr) {
  for (unsigned i = 0; i <= 256; i++, addr += 8) {
    if (addr > (1ul << 47)-8 || !user_readable(addr, 8)) return 14;
    u64 str = 0, len;
    for (unsigned j = 0; j < 8; ++j)
      str |= (u64)*(volatile const u8 *)(addr+j) << (8*j);
    if (!str) { args.words[args.n++] = 0; return 0; }
    if (i == 256) return 7;
    u32 err = string_in(str, args.strings+args.used, sizeof args.strings-args.used, &len, 7);
    if (err) return err;
    args.words[args.n++] = args.used + 1;
    args.used += len + 1;
  }
  return 7;
}

/* EL1-only lookup shared by execve and the shell's metadata probes.
 * The caller owns the checked path bytes for the duration of the call. */
static const struct catalog *const cat = (const struct catalog *)0x50000000ul;
long c05_catalog_id(const u8 *path, u64 len) {
  for (unsigned i = 0; i < 8; ++i)
    if (cat->magic[i] != CATALOG_MAGIC[i]) return -78;
  if (cat->count > 8 || len >= 1024) return -8;
  for (u64 i = 0; i < cat->count; ++i) {
    if (cat->item[i].len != len) continue;
    u64 j = 0;
    while (j < len && path[j] == cat->item[i].path[j]) ++j;
    if (j != len) continue;
    u64 off = cat->item[i].offset;
    if (off < 16384 || off > CATALOG_END - (u64)cat - CHILD_HEADER || (off & 0x3fff)) return -8;
    return i + 1;
  }
  return 0;
}

static u32 replace_child(u64 *f) {
  if (replaced) return 78;
  u8 path[1024];
  u64 len;
  u32 err = string_in(f[0], path, sizeof path, &len, 63);
  if (err) return err;
  long id = c05_catalog_id(path, len);
  if (id <= 0) return id ? -id : 2;
  const u64 *d = (const u64 *)((const u8 *)cat + cat->item[id-1].offset);
  if (d[0] != DESC_MAGIC || d[6] != 6 || d[4] || !d[15] || !d[5] || d[5] > CHILD_LIMIT ||
      (u64)d + CHILD_HEADER + d[5]*16384 > CATALOG_END) return 8;
  for (u64 i = 0; i < d[5]; ++i)
    if (d[16+3*i] - VM_BASE < EXEC_PAGES * 16384ul) return 8;
#ifdef C05_PEER_CHILD
  /* Count before c05_exec commits. The thread port write must target
   * a private writable TSD page, never the pristine catalog. */
  u32 limit = PRIVATE_LIMIT;
#ifdef C05_PARENT_EXEC
  int parent = !suspended.parent_pid;
  if (parent && id != 2) return 8; /* never assume the service role */
  if (parent) limit = MAX_PAGES;
#endif
  u32 private_pages = 0;
  int has_tsd = 0, has_handoff = 0;
  for (u64 i = 0; i < d[5]; ++i) {
    u64 va = d[16+3*i], perm = d[18+3*i];
    if (private_frame(d, i)) ++private_pages;
    if (va == d[3] && perm == 1) has_handoff = 1;
    if (d[14] - va <= 16384 - 32 && perm == 3) has_tsd = 1;
  }
  if (private_pages > limit || !has_tsd || !has_handoff) return 8;
#endif
  args.n = 1;
  args.used = 0;
  err = vector_in(f[1]);
  if (err) return err;
  if (args.n == 2) return 22;
  args.words[0] = args.n - 2;
  err = vector_in(f[2]);
  if (err) return err;

  /* Commit. Each exec bank has identical EL1 mappings and a separate
   * arena. Only immutable frames can be shared across launches. */
  if (last_version == ~0u) return 35; /* EAGAIN before replacement */
  u32 port;
#ifdef C05_PARENT_EXEC
  extern u32 c05_parent_exec(struct files *, struct ports *);
  if (parent) port = c05_parent_exec(&C05_FILES, &C05_PORTS);
  else
#endif
    port = c05_exec(&C05_FILES, &C05_PORTS, (u32)id);
  if (!port) return 35;
  pidversion = ++last_version;
#ifdef C05_PARENT_EXEC
  if (parent) {
    parent_image = d;
    exit_lo = d[7];
    exit_hi = d[8];
    clear_words(parent_pt, sizeof parent_pt);
    clear_words(parent_used, sizeof parent_used);
  } else
#endif
  {
    original.arena = arena_entries;
    original.tables = ntab;
    original.signing = signing_status;
    original.tsd = SYSREG_R(TPIDRRO_EL0);
    replaced = parked.id ? 2 : 1;
  }
  ntab = 0;
  clear_words(l1, sizeof l1);
  clear_words(tabs, sizeof tabs);
  map_kernel();
  map_commpage();
  u64 *l2 = next_table(l1, VM_BASE >> 36);
#ifdef C05_PARENT_EXEC
  if (parent) {
    arena_entries = parent_pt;
  } else
#endif
  {
    clear_words(resident[replaced-1], ENT);
    arena_entries = exec_pt[replaced-1];
    clear_words(arena_entries, sizeof exec_pt[0]);
  }
  for (u32 i = 0; i < EXEC_PAGES / ENT; ++i)
    l2[((VM_BASE >> 25) & (ENT-1)) + i] = (u64)(arena_entries + i*ENT) | TABLE;
  u64 *handoff = 0;
  u64 next_pa = replaced == 2 ? CHILD_SECOND : CHILD_FIRST;
#ifdef C05_PARENT_EXEC
  if (parent) next_pa = 0x48000000ul;
#endif
  for (u64 i = 0; i < d[5]; ++i) {
    u64 va = d[16+3*i], pa = (u64)d + CHILD_HEADER + i*16384;
#ifdef C05_PEER_CHILD
    if (private_frame(d, i))
#endif
    {
      copy_words((void *)next_pa, (const void *)pa, 16384);
      pa = next_pa;
      next_pa += 16384;
    }
    map_user(va, pa, d[18+3*i]);
    if (va == d[3]) handoff = (u64 *)pa;
  }
  switch_space();
  /* Preserve the launch-specific Apple strings in the original block. */
  const u64 *old = (const u64 *)d[2];
  const u64 *apple = old + old[0] + 2;
  while (*apple++) {}
  u64 strings = d[2] - args.used;
  for (u64 i = 1; i < args.n; ++i)
    if (args.words[i]) args.words[i] += strings - 1;
  do { args.words[args.n++] = *apple; } while (*apple++);
  u64 sp = (strings - args.n*8) & ~15ul;
  copy_words((void *)sp, args.words, args.n*8);
  for (u64 i = 0; i < args.used; ++i) ((volatile u8 *)strings)[i] = args.strings[i];
  handoff[9] = sp;
  signing_status = (u32)d[15];
  ((volatile u64 *)d[14])[3] = port;
  SYSREG_W(TPIDRRO_EL0, d[14]);
  SYSREG_W(TPIDR_EL0, 0);
  on_alt_stack = 0;
  clear_words(&task_fp, sizeof task_fp);
  clear_words(f, 34*8);
  f[0] = d[3];
  f[31] = d[1];
  f[33] = sp;
  return 0;
}
