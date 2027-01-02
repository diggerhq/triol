/* Original synthetic arm64 task RPC client. Packed request in 32-bit words. */
typedef unsigned long u64;
typedef unsigned u32;
#define ARENA 0x120000000ul

static u64 mapping_address(const u32 *msg) {
  return ((u64)msg[10] << 32) | msg[9];
}
extern int getpid(void);
static int (*volatile current_pid)(void) = getpid;

static u64 trap(long selector, u64 a, u64 b, u64 c, u64 d, u64 e) {
  register u64 x0 __asm__("x0") = a;
  register u64 x1 __asm__("x1") = b;
  register u64 x2 __asm__("x2") = c;
  register u64 x3 __asm__("x3") = d;
  register u64 x4 __asm__("x4") = e;
  register u64 x5 __asm__("x5") = 0;
  register u64 x6 __asm__("x6") = 0;
  register long nr __asm__("x16") = selector;
  u64 failed;
  __asm__ volatile("svc #0x80\n\tcset %2, cs" : "+r"(x0), "+r"(x1), "=r"(failed) : "r"(x2), "r"(x3),
                   "r"(x4), "r"(x5), "r"(x6), "r"(nr) : "memory", "cc");
  if ((selector == 197 || selector == 73) && (x1 || failed != (x0 && x0 < ARENA)))
    return ~0ul;
  return x0;
}

static int timed_wait(u32 sem, u32 task) {
  u64 hz, before, after;
  if (trap(-38, task, 0, 0, 0, 0) != 4 || trap(-38, 0, 0, 0, 0, 0) != 4)
    return 220;
  if (trap(-33, sem, 0, 0, 0, 0) || trap(-38, sem, 0, 1000000000, 0, 0) != 18 ||
      trap(-38, sem, 2, 0, 0, 0) || trap(-38, sem, 0, 0, 0, 0) != 49)
    return 221;
  if (trap(-38, sem, 2, 0, 0, 0) != 46 || trap(-38, sem, 1, 1, 0, 0) != 46)
    return 222;
  __asm__ volatile("mrs %0, cntfrq_el0" : "=r"(hz));
  __asm__ volatile("isb\n\tmrs %0, cntvct_el0" : "=r"(before) :: "memory");
  if (trap(-38, sem, 0, 5000000, 0, 0) != 49)
    return 223;
  __asm__ volatile("isb\n\tmrs %0, cntvct_el0" : "=r"(after) :: "memory");
  if (!hz || after - before < (hz + 199) / 200)
    return 224;
  if (trap(-33, sem, 0, 0, 0, 0) || trap(-38, sem, 0, 0, 0, 0) ||
      trap(-36, sem, 0, 0, 0, 0) != 46)
    return 225;
  return 37;
}

static int services(u32 task, u32 reply) {
  u32 host = trap(-29, 0, 0, 0, 0, 0);
  u32 clock = 0;
  for (int i = 0; i < 4; i++) {
    u32 msg[14] = {0x1513, 36, host, reply, 0, 206, 0, 1, i == 0};
    if (i == 1)
      msg[2] = task;
    u64 ret = trap(-31, (u64)msg, 3, 36, 56, reply);
    if (i == 0) {
      if (ret || msg[1] != 36 || msg[8] != 46)
        return 102;
    } else if (i == 1) {
      if (ret != 0x10000003)
        return 103;
    } else {
      if (ret || !msg[7] || (clock && msg[7] != clock))
        return 104;
      clock = msg[7];
      const u32 expected[14] = {0x80001200, 48, 0,        reply, 0, 306, 1,
                                clock,      0,  17 << 16, 0,     1, 0,   8};
      for (int j = 0; j < 14; j++)
        if (msg[j] != expected[j])
          return 105;
    }
  }
  if (trap(-18, task, host, 0, 0, 0) || trap(-18, task, clock, 0, 0, 0))
    return 106;
  u64 previous = 0;
  for (int i = 0; i < 3; i++) {
    u32 msg[13] = {0x1513, 24, clock, reply, 0, 1000};
    if (i == 2 && trap(-18, task, clock, 0, 0, 0))
      return 107;
    u64 ret = trap(-31, (u64)msg, 3, 24, 52, reply);
    if (i == 2) {
      if (ret != 0x10000003)
        return 108;
    } else {
      u64 now = (u64)msg[9] * 1000000000 + msg[10];
      if (ret || msg[1] != 44 || msg[5] != 1100 || msg[8] || msg[10] >= 1000000000 ||
          now <= previous)
        return 109;
      previous = now;
    }
  }
  u32 sem[8];
  for (int i = -4; i <= 9; i++) {
    u32 msg[14] = {0x1513, 40, task, reply, 0, 3418, 0, 1, i == -3, i == -2 ? ~0u : i == 1};
    if (i == -4) {
      volatile u32 *edge = (void *)(ARENA + 0x10000 - 44);
      for (int j = 0; j < 10; j++)
        edge[j] = msg[j];
      if (trap(-31, (u64)edge, 3, 40, 56, reply) != 0x10004008)
        return 110;
      continue;
    }
    if (i == 9 && trap(-18, task, sem[0], 0, 0, 0))
      return 111;
    u64 ret = trap(-31, (u64)msg, 3, 40, i == -1 ? 55 : 56, reply);
    if (i == -1) {
      if (ret != 0x10004004)
        return 112;
    } else if (i < 0 || i == 8) {
      if (ret || msg[1] != 36 || msg[8] != (i == -3 ? 46 : i == -2 ? 4 : 6))
        return 113;
    } else {
      if (ret || msg[1] != 48 || msg[5] != 3518 || msg[6] != 1 || !msg[7] || msg[9] != (17 << 16) ||
          msg[11] != 1 || msg[13] != 8)
        return 114;
      if (i == 9) {
        if (trap(-38, sem[0], 0, 0, 0, 0) != 4)
          return 226;
        if (trap(-33, sem[0], 0, 0, 0, 0) != 4 || trap(-36, msg[7], 0, 0, 0, 0) != 46)
          return 115;
      } else
        sem[i] = msg[7];
    }
    if (i == 1 && (trap(-33, task, 0, 0, 0, 0) != 4 || trap(-36, sem[0], 0, 0, 0, 0) != 46 ||
                   trap(-36, sem[1], 0, 0, 0, 0) || trap(-36, sem[1], 0, 0, 0, 0) != 46 ||
                   trap(-33, sem[0], 0, 0, 0, 0) || trap(-36, sem[0], 0, 0, 0, 0) ||
                   trap(-33, sem[0], 0, 0, 0, 0)))
      return 116;
  }
  return timed_wait(sem[1], task);
}

static u64 protect(u64 addr, u64 len, u64 perm) {
  register u64 x0 __asm__("x0") = addr;
  register u64 x1 __asm__("x1") = len;
  register u64 x2 __asm__("x2") = perm;
  register long nr __asm__("x16") = 74;
  u64 failed;
  __asm__ volatile("svc #0x80\n\tcset %1, cs"
                   : "+r"(x0), "=r"(failed), "+r"(x1)
                   : "r"(x2), "r"(nr)
                   : "memory", "cc");
  return !x1 && failed == (x0 != 0) ? x0 : ~0ul;
}

static int release(u32 task, u32 reply, u32 id, u64 addr, u64 size, u32 expected) {
  u32 msg[12] = {0x1513, 48, task, reply, 0, id, 0, 1,
                 (u32)addr, addr >> 32, (u32)size, size >> 32};
  return !trap(-31, (u64)msg, 3, 48, 44, reply) && msg[1] == 36 &&
         msg[5] == id + 100 && msg[8] == expected && !msg[9] && msg[10] == 8;
}

// CFGetProcessPortCount reads the count, then releases both non-null arrays.
static int space_info(u32 task, u32 reply, u32 set, u32 member) {
  for (unsigned i = 0; i < 3; ++i) {
    u32 msg[27] = {0x1513,i ? 24 : 28,task,reply,0,3223};
    u64 kr = trap(-31, (u64)msg, 3, msg[1], i == 1 ? 107 : 108, reply);
    if (!i) {
      if (kr || msg[1] != 36 || msg[5] != 3323 || msg[8] != (u32)-304) return 0;
      continue;
    }
    if (i == 1) {
      if (kr != 0x10004004) return 0;
      continue;
    }
    u32 want[27] = {0x80001200,100,0,reply,0,3323,2,(u32)ARENA,ARENA>>32,
                    0x01000101,33*28,0,0,0x01000101,0,0,1,255,33,0,0,0,0,33,0,0,8};
    if (kr) return 0;
    for (unsigned j = 0; j < 27; ++j) if (msg[j] != want[j]) return 0;
    volatile u32 *table = (volatile u32 *)ARENA;
    unsigned a = (set >> 8) * 7, b = (member >> 8) * 7;
    if (table[0] || table[a] != set || table[a+2] != (8u<<16) ||
        table[b] != member || table[b+2] != (3u<<16) || table[b+3] != 1) return 0;
    if (trap(-18, task, member, 0, 0, 0) || table[b+2] != (3u<<16) ||
        trap(-21, task, member, member, 20, 0)) return 0;
    if (!release(task, reply, 3802, ARENA, msg[23] * 28, 0)) return 0;
  }
  return 1;
}

// Model the CFRunLoop teardown order: snapshot, extract, free the array.
static int set_status(u32 task, u32 reply, u32 set, u32 member) {
  u32 other = trap(-26, 0, 0, 0, 0, 0);
  if (!other || trap(-22, task, member, set, 0, 0) ||
      trap(-22, task, other, set, 0, 0)) return 0;
  for (unsigned i = 0; i < 4; i++) {
    u32 req[16] = {0x1513,36,task,reply,0,3211,0,1,i ? set : member};
    u64 kr = trap(-31, (u64)req, 3, 36, i == 1 ? 63 : 64, reply);
    if (!i) {
      if (kr || req[1] != 36 || req[5] != 3311 || req[8] != 17) return 0;
      continue;
    }
    if (i == 1) {
      if (kr != 0x10004004) return 0;
      continue;
    }
    u32 n = i == 2 ? 2 : 0;
    u64 ptr = req[7] | ((u64)req[8] << 32);
    u32 want[16] = {0x80001200,56,0,reply,0,3311,1,(u32)ptr,ptr>>32,
                    0x01000101,n*4,0,1,n,0,8};
    if (kr || ptr != (n ? ARENA : 0)) return 0;
    for (unsigned j = 0; j < 16; ++j) if (req[j] != want[j]) return 0;
    volatile u32 *names = (volatile u32 *)ptr;
    if (n && (names[0] != member || names[1] != other || names[2])) return 0;
    for (unsigned j = 0; j < n; ++j)
      if (trap(-23, task, names[j], set, 0, 0)) return 0;
    if (!release(task, reply, 3802, ptr, n * 4, 0)) return 0;
  }
  return 1;
}

static int aligned_maps(u32 task, u32 reply) {
  // A partially occupied first MiB, a hint within the arena, an end-of-arena
  // retry, and a repeated hint must all preserve previous allocations.
  const u64 hints[] = {0x160000000ul, ARENA + 0x340000, ARENA + 0x1ffc000, 0x160000000ul};
  const u32 offsets[] = {0x100000, 0x400000, 0x200000, 0x300000};
  for (unsigned i = 0; i < 6; i++) {
    u64 hint = i < 4 ? hints[i] : 0;
    u32 msg[25] = {0x80001513, 100, task,     reply, 0,          4811,      1,
                   0,          0,   19 << 16, 0,     1,          (u32)hint, (u32)(hint >> 32),
                   0x100000,   0,   0xfffff,  0,     0x07000001, 0,         0,
                   0,          3,   7,        1};
    if (i == 4)
      msg[16] = msg[17] = ~0u;
    if (i == 5)
      msg[16] = 0x1ffffff;
    if (trap(-31, (u64)msg, 3, 100, 52, reply) || msg[5] != 4911)
      return 133;
    if (i >= 4) {
      if (msg[1] != 36 || msg[8] != (i == 4 ? 4 : 3))
        return 134;
      continue;
    }
    if (msg[1] != 44 || msg[8] || mapping_address(msg) != ARENA + offsets[i])
      return 135;
    volatile unsigned char *p = (void *)(ARENA + offsets[i]);
    if (p[0] || p[0xfffff])
      return 136;
    p[0] = i + 1;
    p[0xfffff] = i + 5;
  }
  for (unsigned i = 0; i < 4; i++) {
    volatile unsigned char *p = (void *)(ARENA + offsets[i]);
    if (p[0] != i + 1 || p[0xfffff] != i + 5)
      return 137;
  }
  // Fill all remaining aligned regions. The last request must fail without
  // disturbing the first page of the upper half or the final mapped byte.
  for (u32 i = 5; i <= 32; ++i) {
    u32 msg[25] = {0x80001513, 100, task, reply, 0, 4811, 1, 0, 0, 19 << 16,
                   0, 1, 0, 0, 0x100000, 0, 0xfffff, 0, 0x07000001, 0, 0, 0, 3, 7, 1};
    if (trap(-31, (u64)msg, 3, 100, 52, reply) || msg[5] != 4911)
      return 138;
    if (i == 32) {
      if (msg[1] != 36 || msg[8] != 3)
        return 139;
      break;
    }
    if (msg[1] != 44 || msg[8] || mapping_address(msg) != ARENA + i * 0x100000)
      return 140;
    volatile unsigned char *p = (void *)mapping_address(msg);
    if (p[0] || p[0xfffff])
      return 141;
    p[0] = i;
    p[0xfffff] = i + 1;
  }
  volatile unsigned char *base = (void *)ARENA;
  if (base[0x1000000] != 16 || base[0x1ffffff] != 32)
    return 142;
  // A rejected release cannot free the last page. An unaligned range
  // covering the final MiB must make exactly that region reusable.
  const u64 last = ARENA + 0x1f00000;
  if (!release(task, reply, 4801, ~0ul, 2, 4) ||
      !release(task, reply, 4801, last, 0x100001, 46) ||
      !release(task, reply, 4801, last, 0, 0) || base[0x1ffffff] != 32)
    return 143;
  volatile u32 *self = (void *)last;
  u32 request[12] = {0x1513, 48, task, reply, 0, 4801, 0, 1, (u32)last, last >> 32, 1, 0};
  for (unsigned i = 0; i < 12; i++)
    self[i] = request[i];
  if (trap(-31, last, 3, 48, 44, reply) || self[8] != 46 ||
      trap(-31, (u64)request, 3, 48, 43, reply) != 0x10004004 || self[8] != 46)
    return 147;
  if (protect(last, 1, 0) || !release(task, reply, 4801, last + 1, 0xffffe, 0) ||
      !release(task, reply, 4801, last, 0x100000, 0) || protect(last, 1, 3) != 12)
    return 144;
  u32 reuse[25] = {0x80001513, 100, task, reply, 0, 4811, 1, 0, 0, 19 << 16,
                   0, 1, 0, 0, 0x100000, 0, 0xfffff, 0, 0x07000001, 0, 0, 0, 3, 7, 1};
  if (trap(-31, (u64)reuse, 3, 100, 52, reply) || reuse[8] ||
      mapping_address(reuse) != last || base[0x1f00000] || base[0x1ffffff] ||
      base[0x1efffff] != 31)
    return 145;
  return 37;
}

/* Replay the observed startup requests with live task and reply names.
 * The preceding placement probes have populated [base, base+0x28000). */
static int allocation_sequence(u32 task, u32 reply) {
  const u64 base = ARENA;
  const u32 guards[] = {0x10000, 0x18000, 0x1c000, 0x24000, 0x28000, 0x30000};
  volatile unsigned char *p = (void *)base;
  u32 reserve[13] = {0x1513, 52, task, reply, 0, 4800, 0, 1, 0, 0, 0xc000, 0, 1};
  if (trap(-31, (u64)reserve, 3, 52, 52, reply) || reserve[8] ||
      mapping_address(reserve) != base + 0x28000)
    return 126;
  p[0x8000] = 41;
  for (u32 i = 0; i < 8; i++) {
    if (i < 6) {
      p[guards[i]] = 10 + i;
      if (protect(base + guards[i], 0x4000, 0))
        return 127;
    } else if (i == 6 && (protect(base + 0x8000, 0x90, 1) || p[0x8000] != 41))
      return 128;
    u32 id = i == 6 ? 4800 : 3801;
    u64 hint = i < 6 ? 0x1000001 : i == 6 ? 0x4000 : 0x220006270ul;
    u32 msg[13] = {0x1513, 52, task, reply, 0, id, 0, 1, (u32)hint, (u32)(hint >> 32),
                   0x4000, 0, i == 6 ? 0x1000001 : 1};
    if (trap(-31, (u64)msg, 3, 52, 52, reply) || msg[1] != 44 || msg[5] != id + 100 ||
        msg[8] || mapping_address(msg) != base + 0x34000 + i * 0x4000 || msg[12] != 8)
      return 129;
    if (p[mapping_address(msg) - base] || p[mapping_address(msg) - base + 0x3fff])
      return 130;
    p[mapping_address(msg) - base] = 1 + i;
  }
  if (protect(base + 0x8000, 0x90, 3))
    return 131;
  p[0x8000] = 42;
  for (u32 i = 0; i < 6; i++)
    if (protect(base + guards[i], 0x4000, 3) || p[guards[i]] != 10 + i)
      return 132;
  return aligned_maps(task, reply);
}

static int memory(u32 task, u32 reply, char mode) {
  const u64 base = ARENA;
  volatile unsigned char *p = (void *)base;
  if (protect(base + 1, 1, 1) != 22 || protect(base, ~0ul, 1) != 22 || protect(base, 0, 3) ||
      protect(base, 1, 5) != 45 || protect(base, 1, 7) != 45 ||
      protect(0xfffffc000ul, 1, 3) != 13 || protect((u64)memory & ~0x3ffful, 1, 3) != 13 ||
      protect(base, 0x10001, 1) != 12)
    return 117;
  p[0] = 31; // The hole at +0x10000 must have prevented any partial protection.
  if (protect(base, 1, 1) || p[0] != 31)
    return 118;
  if (mode == 'r')
    p[0] = 2;
  p[0x4000] = 17;
  if (protect(base, 0x4001, 0))
    return 119;
  if (mode == 'n')
    return p[0x4000];
  for (unsigned i = 0; i < 7; i++) {
    u32 id = i == 6 ? 4800 : 3801;
    u32 msg[13] = {0x1513, 52, task, reply, 0, id, 0, 1, (u32)base, base >> 32, 0x4001, 0, 0x01000001};
    if (i == 0)
      msg[12] = 0;
    if (i == 1)
      msg[12] = 0x800001;
    if (i == 2)
      msg[10] = msg[11] = ~0u;
    if (i == 3)
      msg[10] = 0;
    u64 ret = trap(-31, (u64)msg, 3, 52, i == 4 ? 51 : 52, reply);
    if (i == 4) {
      if (ret != 0x10004004)
        return 120;
      continue;
    }
    if (ret || msg[5] != id + 100 || msg[0] != 0x1200 || msg[3] != reply)
      return 121;
    if (i < 3) {
      if (msg[1] != 36 || msg[8] != (i == 0 ? 46 : 4))
        return 122;
      continue;
    }
    u64 addr = mapping_address(msg);
    if (msg[1] != 44 || msg[8] || msg[11] || msg[12] != 8 ||
        addr != (i == 3 ? 0 : base + (i == 5 ? 0x10000 : 0x18000)))
      return 123;
    if (addr) {
      volatile unsigned char *q = (void *)addr;
      if (q[0] || q[0x7fff])
        return 124;
      q[0x7fff] = 9;
    }
  }
  if (protect(base, 0x8000, 3) || p[0] != 31 || p[0x4000] != 17)
    return 125;
  p[0] = 42;
  return allocation_sequence(task, reply);
}

static int fork_arena(u32 task, u32 reply) {
  u32 first[13] = {0x1513, 52, task, reply, 0, 4800, 0, 1, 0, 0, 0x4000, 0, 1};
  if (trap(-31, (u64)first, 3, 52, 52, reply) || first[8] ||
      mapping_address(first) != ARENA) return 144;
  volatile unsigned char *data = (void *)ARENA;
  data[0] = 73;
  if (protect(ARENA, 0x4000, 0)) return 145;
  long parent = current_pid();
  u64 child = trap(2, 0, 0, 0, 0, 0);
  if (current_pid() != parent) {
    // Fork creates a new IPC space. Reject the parent's cached names
    // before acquiring a fresh self right and a private reply port.
    u32 stale[13] = {0x1513, 52, task, reply, 0, 4800, 0, 1, 0, 0, 0x4000, 0, 1};
    if (trap(-31, (u64)stale, 3, 52, 52, reply) != 0x10000003) return 237;
    task = trap(-28, 0, 0, 0, 0, 0);
    reply = trap(-26, 0, 0, 0, 0, 0);
    if (!task || !reply) return 238;
  }
  u32 second[13] = {0x1513, 52, task, reply, 0, 4800, 0, 1, 0, 0, 0x4000, 0, 1};
  if (trap(-31, (u64)second, 3, 52, 52, reply) || second[8] ||
      mapping_address(second) != ARENA + 0x4000 || data[0x4000]) return 146;
  if (protect(ARENA, 0x4000, 3) || data[0] != 73) return 147;
  if (current_pid() != parent) {
    data[0] = 81;
    data[0x4000] = 82;
    if (trap(-18, task, task, 0, 0, 0)) return 148;
    return 9;
  }
  u32 status = 0;
  return trap(7, child, (u64)&status, 0, 0, 0) == child && status == (9 << 8) ? 37 : 149;
}

// Reserve a small allocation before a 128 MiB aligned region. Touch only
// its endpoints, then release and reuse the high page with zero fill.
static int sparse(u32 task, u32 reply, char mode) {
  u32 small[13] = {0x1513, 52, task, reply, 0, 4800, 0, 1, 0, 0, 0x4000, 0, 1};
  if (trap(-31, (u64)small, 3, 52, 52, reply) || small[8] ||
      mapping_address(small) != ARENA) return 201;
  // A private 320x200 BGRA surface shares the arena with Mach allocations.
  const u64 bytes = 320 * 200 * 4;
  if (trap(197, 0, 0, 3, 0x1002, -1) != 22 ||
      trap(197, 0, bytes, 7, 0x1002, -1) != 45 ||
      trap(197, 0, bytes, 3, 0x1001, -1) != 45 ||
      trap(197, 0, bytes, 3, 0x1002, 3) != 45 ||
      trap(197, 0, bytes, 3, 0x41002, 0x35000001) != 45 ||
      trap(197, 0, ~0ul, 3, 0x1002, -1) != 12) return 208;
  for (int pass = 0; pass < 2; ++pass) {
    u64 addr = trap(197, 0, bytes, 3, pass ? 0x41002 : 0x1002, -1);
    if (addr != ARENA + 0x4000) return 209;
    volatile unsigned char *buf = (void *)addr;
    if (buf[0] || buf[bytes - 1]) return 210;
    buf[0] = 31;
    buf[bytes - 1] = 32;
    if (trap(73, addr + 1, bytes, 0, 0, 0) != 22 ||
        trap(73, addr, ~0ul, 0, 0, 0) != 22 ||
        buf[0] != 31 || buf[bytes - 1] != 32 ||
        trap(73, addr, bytes, 0, 0, 0)) return 211;
  }
  for (int i = 0; i < 2; ++i) {
    u32 msg[25] = {0x80001513, 100, task, reply, 0, 4811, 1, 0, 0, 19 << 16,
                   0, 1, 0, 0, 0x8000000, 0, 0x7ffffff, 0, 0x07000001, 0, 0, 0, 3, 7, 1};
    if (trap(-31, (u64)msg, 3, 100, 52, reply) || msg[5] != 4911) return 202;
    if (mode == 's') return msg[1] == 36 && msg[8] == 3 ? 37 : 203;
    if (msg[1] != 44 || msg[8] || mapping_address(msg) != ARENA + 0x8000000) return 204;
    volatile unsigned char *p = (void *)mapping_address(msg);
    if (mode == 'z') {
      for (u32 j = 0; j <= 2048; ++j) p[j * 16384] = 1;
      return 205;
    }
    if (protect((u64)p, 1, 5) != 45 || p[0] || p[0x7ffffff]) return 206;
    p[0] = 42;
    p[0x7ffffff] = 43;
    // The low allocation fragments the first 128 MiB. Keep the aligned
    // Mach reservation alive alongside a tagged 128 MiB mapping.
    u64 length = 0x8000000;
    u64 addr = trap(197, 0, length, 3, 0x41002, i ? 0x81000000 : 0x35000000);
    if (addr != ARENA + 2 * length) return 217;
    volatile unsigned char *tagged = (void *)addr;
    if (tagged[0] || tagged[length - 1]) return 218;
    tagged[0] = 7;
    tagged[length - 1] = 8;
    // Three 32 MiB spans fit below the aligned mapping. The remaining
    // four must fit above both live mappings, through the final byte.
    const u64 chunk = 0x2000000;
    for (u64 j = 0; j < 7; ++j) {
      u64 start = trap(197, 0, chunk, 3, 0x41002, 0x35000000);
      u64 expected = j < 3 ? ARENA + 0x4000 + j * chunk : addr + length + (j - 3) * chunk;
      if (start != expected) return 238;
      volatile unsigned char *q = (void *)start;
      if (q[0] || q[chunk - 1]) return 239;
      q[0] = 11;
      q[chunk - 1] = 12;
    }
    if (trap(197, 0, chunk, 3, 0x41002, 0x35000000) != 12 ||
        *(volatile unsigned char *)(ARENA + 4 * length - 1) != 12 ||
        trap(73, ARENA + 0x4000, 3 * chunk, 0, 0, 0) ||
        trap(73, addr + length, length, 0, 0, 0) ||
        tagged[0] != 7 || tagged[length - 1] != 8 ||
        trap(73, addr, length, 0, 0, 0) || p[0x7ffffff] != 43) return 219;
    if (p[0] != 42 || !release(task, reply, 4801, (u64)p, 0x8000000, 0)) return 207;
  }
  return 37;
}

static volatile unsigned char region[3 * 16384] __attribute__((aligned(16384)));

static int permanent_map(u32 task, u32 reply) {
  volatile unsigned char *p = region + 16384;
  p[-1] = 9;
  p[16384] = 11;
  for (unsigned i = 0; i < 16384; ++i) p[i] = 7;
  for (unsigned i = 0; i < 10; ++i) {
    u64 va = (u64)p;
    u32 msg[25] = {0x80001513,100,task,reply,0,4811,1,0,0,19<<16,
                   0,1,0,0,0x4000,0,0x3fff,0,0x4080,0,0,0,3,3,1};
    if (i == 0) va++;
    if (i == 1) va = (u64)permanent_map & ~0x3ffful;
    if (i == 2) va = ARENA;
    if (i == 3) msg[23] = 7;
    if (i == 4) msg[18] = 0x4000;
    if (i == 5) va = (u64)msg & ~0x3ffful;
    if (i == 6) msg[16] = 0x7fff;
    msg[12] = (u32)va;
    msg[13] = (u32)(va >> 32);
    u64 ret = trap(-31, (u64)msg, 3, 100, i == 7 ? 51 : 52, reply);
    if (i == 7) {
      if (ret != 0x10004004) return 211;
    } else if (ret || msg[5] != 4911) return 212;
    else if (i == 8) {
      if (msg[1] != 44 || msg[8] || mapping_address(msg) != va) return 213;
      for (unsigned j = 0; j < 16384; ++j) if (p[j]) return 214;
      p[0] = 33;
    } else {
      u32 expected = i == 0 || i == 5 ? 4 : i == 1 || i == 9 ? 2 : 46;
      if (msg[1] != 36 || msg[8] != expected) return 215;
    }
    if (p[-1] != 9 || p[16384] != 11 || p[0] != (i < 8 ? 7 : 33)) return 216;
  }
  for (int i = 0; i < 8; ++i) {
    u64 va = (u64)p;
    if (i == 0) va++;
    if (i == 1) va = (u64)permanent_map & ~0x3ffful;
    u32 id = i == 7 ? 4802 : 3803;
    u32 msg[14] = {0x1513,56,task,reply,0,id,0,1,(u32)va,va>>32,0x4000,0,1,1};
    if (i == 2) msg[10] *= 2;
    if (i == 3) msg[13] = 3;
    if (i == 4) msg[12] = 0;
    u64 ret = trap(-31, (u64)msg, 3, 56, i == 5 ? 43 : 44, reply);
    if (i == 5) {
      if (ret != 0x10004004) return 230;
    } else {
      u32 code = i == 0 ? 4 : i == 1 ? 2 : i < 5 ? 46 : 0;
      if (ret || msg[5] != id + 100 || msg[1] != 36 || msg[8] != code) return 231;
    }
    if (i < 6) p[0] = 33;
  }
  if (trap(74, (u64)p, 16384, 3, 0, 0) != 13 ||
      trap(74, (u64)p, 16384, 0, 0, 0) ||
      trap(74, (u64)p, 16384, 2, 0, 0) != 13 ||
      trap(74, (u64)p, 16384, 1, 0, 0)) return 232;
  p[-1] = 19;
  p[16384] = 21;
  if (p[-1] != 19 || p[16384] != 21 || p[0] != 33) return 233;
  // Freeze the neighboring original data page without replacing or zeroing it.
  u64 original = (u64)region;
  u32 freeze[14] = {0x1513,56,task,reply,0,3803,0,1,(u32)original,original>>32,0x4000,0,1,1};
  if (trap(-31, (u64)freeze, 3, 56, 44, reply) || freeze[5] != 3903 ||
      freeze[1] != 36 || freeze[8]) return 235;
  if (trap(74, original, 16384, 3, 0, 0) != 13 || p[-1] != 19) return 236;
  u32 replace[25] = {0x80001513,100,task,reply,0,4811,1,0,0,19<<16,
                     0,1,(u32)original,original>>32,0x4000,0,0x3fff,0,0x4080,0,0,0,3,3,1};
  if (trap(-31, (u64)replace, 3, 100, 52, reply) || replace[8] != 2 || p[-1] != 19)
    return 237;
  return 37;
}

int main(int argc, char **argv) {
  if (argc != 2 || current_pid() <= 0) return 80;
  u32 task = trap(-28, 0, 0, 0, 0, 0);
  u32 reply = trap(-26, 0, 0, 0, 0, 0);
  if (!reply || !task || reply == task) return 81;
  if (argv[1][0] == 'f' || argv[1][0] == 'g') {
    int status = permanent_map(task, reply);
    if (status != 37) return status;
    region[argv[1][0] == 'f' ? 16384 : 0] = 99; /* must fault */
    return 234;
  }
  if (argv[1][0] == 'm') return permanent_map(task, reply);
  if (argv[1][0] == 's' || argv[1][0] == 'w' || argv[1][0] == 'z')
    return sparse(task, reply, argv[1][0]);
  if (argv[1][0] == 'b') return fork_arena(task, reply);
  // A short reply buffer or a malformed request must leave the right live.
  u32 victim = trap(-26, 0, 0, 0, 0, 0);
  if (!victim || victim == reply) return 150;
  for (unsigned i = 0; i < 5; i++) {
    u32 req[11] = {0x1513,36,task,reply,0,3205,0,1,i == 0 ? reply : victim};
    if (i == 1) req[7] = 0;
    u64 kr = trap(-31, (u64)req, 3, 36, i == 2 ? 43 : 44, reply);
    if (i == 0 || i == 2) {
      if (kr != (i == 0 ? 0x10000009 : 0x10004004)) return 151;
    } else {
      u32 code = i == 1 ? (u32)-304 : i == 4 ? 15 : 0;
      u32 expected[11] = {0x1200,36,0,reply,0,3305,0,1,code,0,8};
      if (kr) return 152;
      for (unsigned j = 0; j < 11; j++) if (req[j] != expected[j]) return 153 + i;
    }
  }
  u32 set = 0, member = 0;
  for (unsigned i = 0; i < 40; ++i)
    if (trap(-16, task, 3, 0, 0, 0) != 1) return 160;
  if (trap(-16, task, 3, (u64)&set, 0, 0) || !set ||
      trap(-16, task, 1, (u64)&member, 0, 0) || !member) return 161;
  if (trap(-22, task, member, set, 0, 0)) return 162;
  // An invalid NDR or too-small reply must not remove the member.
  for (unsigned i = 0; i < 6; ++i) {
    u32 id = i == 4 ? 3226 : 3227;
    u32 msg[11] = {0x1513,40,task,reply,0,id,0,i != 0,member,set};
    u64 kr = trap(-31, (u64)msg, 3, 40, i == 1 ? 43 : 44, reply);
    if (i == 1) {
      if (kr != 0x10004004) return 163;
      continue;
    }
    u32 code = i == 0 ? (u32)-304 : i == 3 ? 12 : 0;
    u32 expected[11] = {0x1200,36,0,reply,0,id+100,0,1,code,0,8};
    if (kr) return 164;
    for (unsigned j = 0; j < 11; ++j) if (msg[j] != expected[j]) return 165 + i;
  }
  if (trap(-23, task, member, set, 0, 0) != 12) return 171;
  if (!set_status(task, reply, set, member)) return 172;
  // MAKE_SEND must use the caller's own receive name and exact disposition.
  if (trap(-21, task, set, set, 20, 0) != 17 ||
      trap(-21, task, member, set, 20, 0) != 46 ||
      trap(-21, task, member, member, 19, 0) != 46 ||
      trap(-18, task, member, 0, 0, 0) != 17 ||
      trap(-21, task, member, member, 20, 0)) return 184;
  if (!space_info(task, reply, set, member)) return 186;
  // CFRunLoop uses MACH_PORT_LIMITS_INFO with a one-word limit of one.
  const u32 codes[] = {0, 17, 18, 5, (u32)-304, 46, (u32)-304, 0, 0};
  for (unsigned i = 0; i < sizeof codes / sizeof codes[0]; ++i) {
    u32 len = i == 3 ? 44 : i == 7 ? 112 : 48;
    u32 req[28] = {0x1513,len,task,reply,0,3218,0,i != 6,i == 1 ? set : member,
                   i == 5 ? 99 : 1, i == 3 ? 0 : i == 4 ? 2 : i == 7 ? 17 : 1,
                   i == 2 ? 1025 : 1};
    u64 kr = trap(-31, (u64)req, 3, len, i == 0 ? 43 : 44, reply);
    if (!i) {
      if (kr != 0x10004004) return 173;
      continue;
    }
    u32 expected[11] = {0x1200,36,0,reply,0,3318,0,1,codes[i],0,8};
    if (kr) return 174;
    for (unsigned j = 0; j < 11; ++j) if (req[j] != expected[j]) return 175 + i;
  }
  if (trap(-18, task, member, 0, 0, 0) ||
      trap(-18, task, member, 0, 0, 0) != 17) return 185;
  u32 bootstrap[14] = {0x1513,36,task,reply,0,3409,0,1,4};
  if (trap(-31, (u64)bootstrap, 3, 36, 55, reply) != 0x10004004) return 91;
  if (trap(-31, (u64)bootstrap, 3, 36, 56, reply)) return 92;
  const u32 expected[14] = {0x80001200,48,0,reply,0,3509,1,0,0,17<<16,0,1,0,8};
  for (unsigned j = 0; j < 14; j++) if (bootstrap[j] != expected[j]) return 93;
  u32 special[14] = {0x1513,36,task,reply,0,3409,0,1,99};
  if (trap(-31, (u64)special, 3, 36, 56, reply) || special[1] != 36 ||
      special[5] != 3509 || special[8] != 46) return 89;
  if (trap(-31, 0, 3, 100, 52, reply) != 0x10000002 ||
      trap(-31, 0xfffffc000ul, 3, 100, 52, reply) != 0x10004008) return 90;
  u32 host = trap(-29, 0, 0, 0, 0, 0);
  if (!host || host == task || host == reply || trap(-29, 0, 0, 0, 0, 0) != host ||
      trap(-18, task, host, 0, 0, 0)) return 95;
  for (unsigned i = 0; i < 6; ++i) {
    u32 info[80] = {0x1513,40,host,reply,0,200,0,1,5,8};
    if (i == 0) info[2] = task;
    if (i == 1) info[9] = 7;
    if (i == 2) info[8] = 99;
    if (i == 5 && trap(-18, task, host, 0, 0, 0)) return 96;
    u64 ret = trap(-31, (u64)info, 3, 40, i == 3 ? 79 : 320, reply);
    if (i == 0 || i == 5) {
      if (ret != 0x10000003) return 97;
    } else if (i < 3) {
      if (ret || info[1] != 36 || info[5] != 300 || info[8] != (i == 1 ? 5 : 46)) return 98;
    } else if (i == 3) {
      if (ret != 0x10004004) return 99;
    } else {
      const u32 expected_info[20] = {0x1200,72,0,reply,0,300,0,1,0,8,
                                     80,80,64,31,0,0,0,79,0,8};
      if (ret) return 100;
      for (unsigned j = 0; j < 20; j++) if (info[j] != expected_info[j]) return 101;
    }
  }
  volatile unsigned char *first = 0;
  for (unsigned i = 0; i < 9; ++i) {
    u32 msg[25] = {0x80001513,100,task,reply,0,4811,1,0,0,19<<16,
                   0,1,0,0,0x8000,0,0,0,0x49000001,0,0,0,3,7,1};
    if (i == 0) msg[2] = reply;
    if (i == 1) msg[3] = task;
    if (i == 3) msg[22] = 7;
    if (i == 4) msg[14] = 0x2000001;
    if (i == 5) msg[11] = 0;
    if (i == 6) {
      msg[12] = 0x4000;
      // The same address is only a hint with VM_FLAGS_ANYWHERE.
      u32 fixed[25];
      for (unsigned j = 0; j < 25; ++j) fixed[j] = msg[j];
      fixed[18] &= ~1u;
      if (trap(-31, (u64)fixed, 3, 100, 52, reply) || fixed[1] != 36 ||
          fixed[5] != 4911 || fixed[8] != 46) return 94;
    }
    if (i == 7) { msg[12] = (u32)ARENA + 0x20001; msg[13] = ARENA >> 32; }
    if (i == 8) { msg[12] = (u32)ARENA + 0x1ffc000; msg[13] = ARENA >> 32; }
    u64 ret = trap(-31, (u64)msg, 3, 100, i == 2 ? 51 : 52, msg[3]);
    if (i < 3) {
      if (ret != (i == 0 ? 0x10000003 : i == 1 ? 0x10000009 : 0x10004004)) return 82;
      continue;
    }
    if (ret || msg[0] != 0x1200 || msg[2] || msg[3] != reply || msg[5] != 4911 ||
        msg[6] || msg[7] != 1) return 83;
    if (i < 6) {
      if (msg[1] != 36 || msg[8] != (i == 3 ? 46u : i == 4 ? 3u : (u32)-304)) return 84;
      continue;
    }
    if (msg[1] != 44 || msg[8] || msg[11] || msg[12] != 8) return 85;
    u64 addr = mapping_address(msg);
    if (addr != ARENA + (i == 6 ? 0 : i == 7 ? 0x20000ul : 0x8000ul)) return 86;
    volatile unsigned char *p = (void *)addr;
    for (unsigned j = 0; j < 0x8000; ++j) if (p[j]) return 87;
    p[0] = i;
    p[0x7fff] = i + 1;
    if (!first) first = p;
    if (p[0] != i || p[0x7fff] != i+1 || first[0] != 6 || first[0x7fff] != 7) return 88;
  }
  if (argv[1][0] == 'd' || argv[1][0] == 'v') {
    if (argv[1][0] == 'v') {
      if (!release(task, reply, 3802, ARENA - 0x4000, 0x8000, 46) ||
          first[0] != 6 || !release(task, reply, 3802, ARENA, 0x4000, 0) ||
          first[0x7fff] != 7)
        return 148;
    } else if (!release(task, reply, 4801, ARENA + 1, 1, 0))
      return 146;
    return first[0];
  }
  if (argv[1][0] == 'x') ((void (*)(void))first)();
  if (argv[1][0] == 'u') return first[0x10000];
  int status = services(task, reply);
  return status == 37 ? memory(task, reply, argv[1][0]) : status;
}
