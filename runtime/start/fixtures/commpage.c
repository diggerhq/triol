/* Original EL0 probe for the C05 QEMU virt profile. */
typedef unsigned long u64;
extern int getpid(void);
static int (*volatile current_pid)(void) = getpid;
static u64 mach(long selector, u64 target, u64 name) {
  register u64 result __asm__("x0") = target;
  register u64 right __asm__("x1") = name;
  register long nr __asm__("x16") = selector;
  __asm__ volatile("svc #0x80" : "+r"(result) : "r"(right), "r"(nr) : "memory", "cc");
  return result;
}

static u64 entropy(void *addr, u64 size) {
  register u64 x0 __asm__("x0") = (u64)addr;
  register u64 x1 __asm__("x1") = size;
  register long nr __asm__("x16") = 500;
  u64 failed;
  __asm__ volatile("svc #0x80\n\tcset %1, cs" : "+r"(x0), "=r"(failed), "+r"(x1)
                   : "r"(nr) : "memory", "cc");
  return failed == (x0 != 0) ? x0 : ~0ul;
}

static int check_entropy(void) {
  unsigned char a[258] = {1}, b[256];
  a[257] = 2;
  if (entropy(0, 0) || entropy(a+1, 256) || entropy(b, 256)) return 93;
  if (a[0]!=1 || a[257]!=2 || entropy(a,257)!=22 || entropy((void *)0xfffffc000ul,1)!=14 ||
      entropy((void *)~0ul,2)!=14) return 94;
  unsigned diff = 0;
  for (unsigned i=0; i<256; i++) diff |= a[1+i]^b[i];
  return diff ? 37 : 95;
}

static int check_thread(int execute) {
  u64 base;
  __asm__ volatile("mrs %0, tpidrro_el0" : "=r"(base));
  if (!base) return 86;
  // Mirror the first store in pthread initialization, before reading slot 0.
  volatile u64 *self = (volatile u64 *)(base - 0xe0);
  self[0] = 0x1234;
  self[27] = 0x5678;
  if ((base & 0x3fff) != 0xe0 || self[0] != 0x1234 || self[27] != 0x5678) return 92;
  volatile u64 *slots = (volatile u64 *)base;
  if (slots[0] != (u64)self || !slots[3]) return 87;
  for (unsigned i = 1; i < 512; i++)
    if (i != 3 && slots[i]) return 88;
  if (execute) ((void (*)(void))base)();
  u64 thread = mach(-27, 0, 0), task = mach(-28, 0, 0);
  if (thread != slots[3] || !task || task == thread) return 89;
  if (mach(-18, task, thread) != 0) return 90;
  // Changing user memory cannot change the kernel's thread identity.
  slots[3] = task;
  slots[511] = 42;
  if (mach(-27, 0, 0) != thread || slots[511] != 42) return 91;
  slots[3] = thread;
  slots[511] = 0;
  return 37;
}

static int check_io(long nr, u64 fd, const char *buf, u64 len, u64 error) {
  register u64 x0 __asm__("x0") = fd;
  register u64 x1 __asm__("x1") = (u64)buf;
  register u64 x2 __asm__("x2") = len;
  register long x16 __asm__("x16") = nr;
  u64 carry;
  __asm__ volatile("svc #0x80\n\tcset %1, cs" : "+r"(x0), "=r"(carry), "+r"(x1)
                   : "r"(x2), "r"(x16) : "memory", "cc");
  return carry == !!error && x0 == (error ? error : len);
}

static int check_output(void) {
  const long calls[] = {4, 397};
  for (unsigned i = 0; i < 2; ++i) {
    long nr = calls[i];
    if (!check_io(nr, 1, "C05-out:", 8, 0) ||
        !check_io(nr, 2, "err\n", 4, 0) ||
        !check_io(nr, 1, 0, 0, 0) ||
        !check_io(nr, 3, "bad", 3, 9) ||
        !check_io(nr, 1, 0, 1, 14) ||
        !check_io(nr, 1, (const char *)~0ul, 2, 14) ||
        !check_io(nr, 2, "bad", 4097, 14)) return 96;
  }
  if (!check_io(399, 1, 0, 0, 0) || !check_io(6, 1, 0, 0, 9) ||
      !check_io(4, 1, "bad", 3, 9) || !check_io(397, 1, "bad", 3, 9) ||
      !check_io(397, 2, 0, 0, 0) || !check_io(6, 2, 0, 0, 0) ||
      !check_io(399, 2, 0, 0, 9) || !check_io(4, 2, 0, 0, 9) ||
      !check_io(399, ~0ul, 0, 0, 9)) return 97;
  return 37;
}

static long file_call(long nr, u64 a, u64 b, u64 c, u64 d) {
  register u64 x0 __asm__("x0") = a;
  register u64 x1 __asm__("x1") = b;
  register u64 x2 __asm__("x2") = c;
  register u64 x3 __asm__("x3") = d;
  register long x16 __asm__("x16") = nr;
  __asm__ volatile("svc #0x80\n\tcneg %0, %0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x16) : "memory", "cc");
  return (long)x0;
}

static long bulk(long fd, const unsigned *attrs, void *buf, u64 size, u64 options) {
  register long x0 __asm__("x0") = fd;
  register u64 x1 __asm__("x1") = (u64)attrs;
  register u64 x2 __asm__("x2") = (u64)buf;
  register u64 x3 __asm__("x3") = size;
  register u64 x4 __asm__("x4") = options;
  register long nr __asm__("x16") = 461;
  __asm__ volatile("svc #0x80\n\tcneg %0, %0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x4), "r"(nr) : "memory", "cc");
  return x0;
}

static int check_bulk(const char *path, int regular) {
  long fd = file_call(398, (u64)path, 0x1100004, 0, 0);
  unsigned attrs[] = {5, 0x8200000b, 0, 0, 1, 0};
  unsigned buf[18];
  if (fd < 0 || bulk(fd, 0, buf, 64, 8) != -14 ||
      bulk(fd, attrs, buf, 1, 8) != -34 ||
      bulk(fd, attrs, 0, 64, 8) != -14) return 112;
  attrs[2] = 1;
  if (bulk(fd, attrs, buf, 64, 8) != -22) return 113;
  attrs[2] = 0;
  const char *name = regular ? "message" : "sample";
  unsigned len = regular ? 8 : 7, size = regular ? 64 : 56;
  buf[size/4] = 123;
  if (bulk(fd, attrs, buf, size, 8) != 1 || buf[0] != size ||
      buf[1] != attrs[1] || buf[2] || buf[3] || buf[4] != (unsigned)regular ||
      buf[5] || buf[6] != (regular ? 28u : 24u) || buf[7] != len ||
      buf[9] != (regular ? 1u : 2u) || !(buf[10] | buf[11]) ||
      (regular && buf[12] != 1) || buf[size/4] != 123) return 114;
  const char *actual = (const char *)&buf[6] + buf[6];
  for (unsigned i = 0; i < len; ++i) if (actual[i] != name[i]) return 115;
  if (bulk(fd, attrs, buf, size, 8) || file_call(6, fd, 0, 0, 0) ||
      bulk(fd, attrs, buf, size, 8) != -9) return 116;
  return 0;
}

static int check_directory(long fd) {
  u64 words[1024], base = 99;
  u64 buf = (u64)words, pos = (u64)&base;
  unsigned char *bytes = (void *)words;
  // Partial reads must return whole entries, leaving the next one pending.
  if (file_call(344, fd, buf, 23, pos) != -22 ||
      file_call(344, fd, 0, 8192, pos) != -14 ||
      file_call(344, fd, buf, 8192, 0) != -14 ||
      file_call(344, fd, buf, 24, pos) != 24 || base != 0 ||
      !words[0] || words[1] != 1 || bytes[16] != 24 || bytes[18] != 1 ||
      bytes[20] != 4 || bytes[21] != '.' || bytes[22]) return 106;
  words[1023] = 0;
  if (file_call(344, fd, buf, 8192, pos) != 56 || base != 1 ||
      words[1] != 2 || bytes[18] != 2 || bytes[22] != '.' ||
      !words[3] || words[4] != 3 || bytes[40] != 32 || bytes[42] != 7 ||
      bytes[44] != 8 || bytes[52] || words[1023] != (1ul << 32)) return 107;
  for (unsigned i = 0; i < 7; ++i)
    if (bytes[45+i] != "message"[i]) return 108;
  return file_call(344, fd, buf, 8192, pos) == 0 && base == 3 ? 0 : 109;
}

#include "child.h"
#include "registry.h"
#include "ax_lookup.h"
#ifdef TEST_CHILD_WORKER
#include "main_exit.h"
#include "mach_queue.h"
#include "construct.h"
#include "drain.h"
#endif

static int check_files(int seeded) {
  u64 path = (u64)"sample/message";
  u64 stat[18];
  char data[64];
  unsigned pending = 1;
  u64 terminal[10];
  terminal[0] = 123;
  if (file_call(54, 1, 0x4004667f, (u64)&pending, 0) || pending ||
      file_call(54, 1, 0x4004667f, 0, 0) != -14) return 111;
  for (unsigned stream = 0; stream < 3; ++stream) {
    if (file_call(54, stream, 0x40487413, (u64)terminal, 0) != -25 ||
        file_call(54, stream, 0x40087468, (u64)terminal, 0) != -25 ||
        terminal[0] != 123) return 117;
    if (file_call(339, stream, (u64)stat, 0, 0) ||
        ((stat[0] >> 32) & 0170000) != 0020000 ||
        (unsigned)stat[14] != 4096 || file_call(13, stream, 0, 0, 0) != -20)
      return 105;
  }
  if (file_call(339, 1, 0, 0, 0) != -14 ||
      file_call(399, 2, 0, 0, 0) || file_call(339, 2, (u64)stat, 0, 0) != -9 ||
      file_call(13, 2, 0, 0, 0) != -9 ||
      file_call(54, 2, 0x40487413, (u64)terminal, 0) != -9 ||
      file_call(5, 0, 0, 0, 0) != -14 ||
      file_call(5, (u64)"absent", 0, 0, 0) != -2 ||
      file_call(5, path, 1, 0, 0) != -78 ||
      file_call(338, (u64)".", (u64)stat, 0, 0) ||
      file_call(338, (u64)"/", 0, 0, 0) != -14) return 101;
  if (file_call(199, 1, 0, 1, 0) != -29 ||
      file_call(199, 2, 0, 1, 0) != -9) return 145;
  long fd = file_call(5, path, 0, 0, 0);
  if (!seeded) return fd == -2 ? 37 : 102;
  // Both positional reads leave the sequential cursor at zero.
  if (file_call(153, fd, (u64)data, 4, 5) != 4 ||
      data[0] != 'r' || data[1] != 'u' || data[2] != 'n' || data[3] != 'g' ||
      file_call(414, fd, (u64)data, 8, 14) != 1 || data[0] != '\n' ||
      file_call(153, fd, (u64)data, 1, 1ul << 33) != 0 ||
      file_call(414, fd, (u64)data, 1, -1) != -22 ||
      file_call(153, fd, 0, 1, 0) != -14 ||
      file_call(153, fd, 0, 0, 0) != 0 ||
      file_call(414, fd, (u64)data, 1ul << 32, 0) != -22 ||
      file_call(153, 0, (u64)data, 1, 0) != -29 ||
      file_call(414, -1, (u64)data, 1, 0) != -9 ||
      file_call(199, fd, 0, 1, 0) != 0) return 147;
  if (file_call(199, fd, 1ul << 33, 0, 0) != (1L << 33) ||
      file_call(199, fd, -1, 2, 0) != 14 ||
      file_call(199, fd, -15, 1, 0) != -22 ||
      file_call(199, fd, 0, 1, 0) != 14 ||
      file_call(3, fd, (u64)data, 1, 0) != 1 || data[0] != '\n' ||
      file_call(199, fd, 0, 0, 0)) return 146;
  u64 volume[272];
  volume[271] = 123;
  if (file_call(346, fd, (u64)volume, 0, 0) ||
      volume[0] != (4096ul << 32 | 4096) || volume[1] != 64 ||
      volume[2] != 63 || volume[3] != 63 || volume[4] != 96 || volume[5] != 93 ||
      (unsigned)volume[6] != 0x7469726f || volume[8] != (1ul << 32 | 0x5000) ||
      volume[9] != 0x73666c6f726974ul || volume[11] != '/' || volume[139] != 0x6d6172 ||
      volume[270] != 0 || volume[271] != 123 ||
      file_call(346, fd, 0, 0, 0) != -14 || file_call(346, -1, 0, 0, 0) != -9) return 148;
  if (fd != 2 || file_call(13, fd, 0, 0, 0) != -20 || file_call(339, fd, (u64)stat, 0, 0) ||
      file_call(54, fd, 0x40487413, (u64)terminal, 0) != -25 ||
      stat[12] != 15 || file_call(396, fd, 0, 3, 0) != -14 ||
      file_call(3, fd, (u64)data, 3, 0) != 3 ||
      file_call(396, fd, (u64)(data+3), 61, 0) != 12 ||
      file_call(3, fd, 0, 10, 0) != 0 ||
      file_call(397, 1, (u64)data, 15, 0) != 15 ||
      file_call(399, fd, 0, 0, 0) ||
      file_call(3, fd, (u64)data, 1, 0) != -9) return 103;
  int status = check_bulk(".", 0);
  if (!status) status = check_bulk("sample", 1);
  if (status) return status;
  long dir = file_call(398, (u64)"sample", 0x1100004, 0, 0);
  if (dir != 2) return 110;
  int result = check_directory(dir);
  if (result) return result;
  if (dir != 2 || file_call(470, dir, (u64)"message", (u64)stat, 32) ||
      stat[12] != 15 || file_call(13, dir, 0, 0, 0) ||
      file_call(6, dir, 0, 0, 0) || file_call(13, dir, 0, 0, 0) != -9 ||
      file_call(338, (u64)"message", (u64)stat, 0, 0) || stat[12] != 15 ||
      file_call(338, path, (u64)stat, 0, 0) != -2) return 104;
  if (file_call(60, 01077, 0, 0, 0) != 022 ||
      file_call(136, 0, 0777, 0, 0) != -14 ||
      file_call(136, (u64)"absent/new", 0777, 0, 0) != -2 ||
      file_call(136, (u64)"new", 0777, 0, 0) ||
      file_call(136, (u64)"/sample/new", 0777, 0, 0) != -17 ||
      file_call(338, (u64)"/sample/new", (u64)stat, 0, 0) ||
      ((stat[0] >> 32) & 0177777) != 0040700 ||
      file_call(60, 022, 0, 0, 0) != 077) return 147;
  return 37;
}

int main(int argc, char **argv) {
  volatile unsigned char *rw = (void *)0xfffffc000ul;
  volatile unsigned char *ro = (void *)0xfffff4000ul;
  if (*(volatile unsigned *)(rw + 0x100) != 0) return 81;
  const char signature[] = "commpage 64-bit";
  for (unsigned i = 0; i < sizeof signature; i++)
    if (rw[i] != signature[i]) return 82;
  if (rw[0x22] != 1 || rw[0x25] != 14 || ro[0x25] != 14 || ro[0x37] != 14 ||
      *(volatile u64 *)(rw + 0x38) != (512ul << 20) || rw[0x90] != 1) return 83;
  u64 counter;
  __asm__ volatile("mrs %0, cntvct_el0" : "=r"(counter));
  if (!counter || argc != 2 || current_pid() <= 0) return 84;
  if (argv[1][0] == 'D' || argv[1][0] == 'R') {
    int writing = argv[1][0] == 'D';
    long fd = file_call(5, (u64)"/disk/large", writing ? 0xa01 : 0, 0600, 0);
    char block[1024];
    if (fd < 3) return 188;
    for (int i = 0; i < 32; ++i) {
      if (writing)
        for (int j = 0; j < 1024; ++j) block[j] = 'A' + i;
      if (file_call(writing ? 4 : 3, fd, (u64)block, 1024, 0) != 1024) return 189;
      for (int j = 0; j < 1024; ++j) if (block[j] != 'A' + i) return 190;
    }
    if (file_call(writing ? 4 : 3, fd, (u64)block, 1, 0) != (writing ? -27 : 0) ||
        file_call(6, fd, 0, 0, 0)) return 191;
  }
  switch (argv[1][0]) {
    case 'D': {
      if (file_call(12, (u64)"/disk", 0, 0, 0)) return 180;
      long parent = current_pid();
      long child = file_call(2, 0, 0, 0, 0);
      if (child < 0) return 181;
      if (current_pid() != parent) {
        long fd = file_call(398, (u64)"new", 0xa01, 0600, 0);
        if (fd < 0 || file_call(90, fd, 1, 0, 0) != 1 ||
            file_call(4, 1, (u64)"persisted", 9, 0) != 9) return 182;
        return 8;
      }
      unsigned status;
      if (file_call(7, child, (u64)&status, 0, 0) != child || status != 8*256) return 183;
      long fd = file_call(5, (u64)"original", 0x401, 0, 0);
      return fd >= 0 && file_call(397, fd, (u64)"ok", 2, 0) == 2 ? 37 : 184;
    }
    case 'R': {
      char bytes[10];
      long fd = file_call(5, (u64)"/disk/new", 0, 0, 0);
      if (fd < 0 || file_call(3, fd, (u64)bytes, 10, 0) != 9) return 185;
      for (int i = 0; i < 9; ++i) if (bytes[i] != "persisted"[i]) return 186;
      fd = file_call(5, (u64)"/disk/original", 0, 0, 0);
      return fd >= 0 && file_call(3, fd, (u64)bytes, 10, 0) == 2 &&
             bytes[0] == 'o' && bytes[1] == 'k' ? 37 : 187;
    }
    case 'h': return sysctl_probe();
    case 'b': return child_probe();
    case 'v': return exec_probe();
    case 'S':
#ifdef TEST_CHILD_WORKER
      if (register_worker() != -78 || setup((u64)offsets, 24) != -78) return 112;
#endif
      return stream_probe();
#ifdef TEST_CHILD_WORKER
    case 'P': {
      int rc = lookup_probe();
      return rc == 37 ? main_exit_probe() : rc;
    }
    case '~': return retire_main(2);
    case 'm': return retire_main(3);
    case '^': return retire_main(4);
    case '{': return retire_main(5);
    case '}': return retire_main(6);
    case '!': return retire_main(7);
#else
    case 'P': return lookup_probe();
#endif
#ifdef TEST_CHILD_WORKER
    case '@': return retire_main(8);
    case '%': return construct_probe();
    case '#': return queue_peer();
    case '=':
      readiness_only = argv[1][1] == 'H' ? 2 : 1;
#ifdef TEST_PENDING
      trace_startup = readiness_only == 2;
#endif
      return retire_main(8);
    case '+': return drain_server(argv[1][1] == 'G');
    case '&': return drain_client(0, 0);
    case 'H': return drain_client(0, 1);
    case 'G': return drain_client(1, 0);
    case 'V': return drain_client(1, 1);
    case 'T': return kqueue_probe();
    case 'U': return queue_exec_probe();
    case 'I': case 'K': {
      int err = worker_round(0);
      if (err) return err;
      int result = argv[1][0] == 'I' ? lookup_listener() : lookup_client();
      err = worker_round(1);
      if (!err) err = thread_after_return();
      return err ? err : result;
    }
#else
    case 'I': return lookup_listener();
    case 'K': return lookup_client();
#endif
    case 'B': case 'X': case 'A': return registry_probe(argv[1][0]);
    case 'L': case 'Y': case 'J': return service_child(argv[1][0]);
    case 'W': case 'Q': case 'N': case 'E':
#ifdef TEST_CHILD_WORKER
    {
      int status = stream_stage(argv[1][0]);
      if (!runs) return status;
      int err = worker_round(1);
      return err ? err : status;
    }
#else
      return stream_stage(argv[1][0]);
#endif
    case 'a': {
      u64 stack[4] = {~0ul, ~0ul, ~0ul, 0x12345678};
      u64 dst = (u64)stack;
      if (file_call(53, 0, dst, 0, 0) || stack[0] || stack[1] || stack[2] != 4) return 128;
      if (file_call(184, ~0ul, 0x40000000, ~0ul, 0) ||
          file_call(53, 0, dst, 0, 0) || stack[2] != 5) return 129;
      if (file_call(184, 0, 30, 0, 0) != -78 ||
          file_call(184, 0, 0xc0000000, 0, 0) != -78 ||
          file_call(53, dst, 0, 0, 0) != -78 ||
          file_call(53, 0, (u64)ro, 0, 0) != -14 ||
          file_call(53, 0, dst, 0, 0) || stack[2] != 5) return 130;
      if (file_call(184, 0, 0x80000000, 0, 0) ||
          file_call(184, 0, 0x80000000, 0, 0) ||
          file_call(53, 0, dst, 0, 0) || stack[2] != 4 ||
          stack[3] != 0x12345678) return 131;
      return 37;
    }
    case 'g': {
      long leader = current_pid();
      if (audit_version() != 1) return 228;
      if (file_call(81, ~0ul, 1, 2, 3) != leader ||
          file_call(82, 0, 0, 0, 0) != -78 ||
          file_call(81, 0, 0, 0, 0) != leader) return 127;
      return 37;
    }
    case 's': {
      unsigned out[2] = {0, 0x12345678};
      u64 dst = (u64)out, self = current_pid();
      long result = file_call(169, 0, 0, dst, 4);
      if (result == -78 && !out[0]) return 126;
      if (result || out[0] != 0x22020201) return 123;
      out[0] = 0;
      if (file_call(169, self, 0, dst, 8) || out[0] != 0x22020201 ||
          out[1] != 0x12345678) return 124;
      out[0] = 0;
      if (file_call(169, self + 1, 0, dst, 4) != -3 ||
          file_call(169, self, 0, dst, 3) != -22 ||
          file_call(169, 0, 0, (u64)ro, 4) != -14 ||
          file_call(169, self, 1, dst, 4) != -78 || out[0]) return 125;
      return 37;
    }
    case 'c': {
      u64 tv[2] = {0, ~0ul}, zone = ~0ul, ticks = 0, after;
      if (file_call(116, (u64)tv, (u64)&zone, (u64)&ticks, 0)) return 114;
      __asm__ volatile("isb\n\tmrs %0, cntvct_el0" : "=r"(after));
      if (!ticks) return 121;
      if (ticks < counter) return 115;
      if (ticks > after) return 122;
      if (zone || tv[1] >= 1000000) return 118;
      if (tv[0] < 1704067200ul) return 119;
      if (tv[0] > 1704067210ul) return 120;
      if (file_call(116, 0, 0, 0, 0) || file_call(116, 0, 0, (u64)&after, 0) ||
          after < ticks) return 116;
      if (file_call(116, (u64)ro, 0, 0, 0) != -14 ||
          file_call(116, 0, (u64)ro, 0, 0) != -14 ||
          file_call(116, 0, 0, (u64)ro, 0) != -14) return 117;
      return 37;
    }
    case 'i': {
      unsigned char data[2] = {0, 0x5a};
      if (file_call(3, 0, 0, 0, 0) || file_call(396, 0, (u64)ro, 1, 0) != -14)
        return 110;
      if (file_call(3, 0, (u64)data, 2, 0) != 1 || data[0] != 'a' || data[1] != 0x5a)
        return 111;
      if (file_call(396, 0, (u64)data, 1, 0) != 1 || data[0] != '\n')
        return 112;
      if (file_call(6, 0, 0, 0, 0) || file_call(3, 0, (u64)data, 1, 0) != -9)
        return 113;
      return 37;
    }
    case 'w': rw[0x100] = 1; break;
    case 'r': ro[0x25] = 1; break;
    case 'x': ((void (*)(void))rw)(); break;
    case 'y': ((void (*)(void))ro)(); break;
    case 't': return check_thread(0);
    case 'z': return check_thread(1);
    case 'f': return check_files(1);
    case 'n': return check_files(0);
    case 'o': return check_output();
    case 'p': return 37;
    case 'e': return check_entropy();
  }
  return 85;
}
