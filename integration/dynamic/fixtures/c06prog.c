/* C06 fixture executable /bin/c06prog (original, Apache-2.0).
 *
 * argv[1] is the host challenge as 32 lower-case hex digits (the kernel puts it there).
 * main masks the 16 bytes with the key the library's initializer derives when it has run
 * exactly once, calls the imported `c06_unmask` in /usr/lib/libc06.dylib, and writes the
 * result to stdout through libSystem's `write`. The bytes equal the challenge only if the
 * bound call reached the library and its initializer ran once. Returns 37 when the library
 * reports one initializer run and saw this process's pid, else a status in 90..99.
 * Imports go through bound pointers, not stubs (see runtime/start/fixtures/prog.c). */
typedef long ssize_t;
typedef unsigned long size_t;
ssize_t write(int, const void *, size_t);
int getpid(void);
long c06_unmask(unsigned char *, size_t);
long c06_pid_seen(void);

static ssize_t (*volatile const p_write)(int, const void *, size_t) = write;
static int (*volatile const p_getpid)(void) = getpid;
static long (*volatile const p_unmask)(unsigned char *, size_t) = c06_unmask;
static long (*volatile const p_pid_seen)(void) = c06_pid_seen;

#define KEY_AFTER_ONE_INIT ((unsigned char)(0x5a + 0x4d))

static int hexval(char c) {
  if (c >= '0' && c <= '9') return c - '0';
  if (c >= 'a' && c <= 'f') return c - 'a' + 10;
  return -1;
}

#ifdef C06_CSOPS
#include "csops.h"
#endif
int main(int argc, char **argv) {
#ifdef C06_CSOPS
  if (!check_signing()) return 89;
#endif
  unsigned char buf[16];
  if (argc != 2) return 90;
  const char *h = argv[1];
  for (int i = 0; i < 16; i++) {
    int hi = hexval(h[2 * i]), lo = hi < 0 ? -1 : hexval(h[2 * i + 1]);
    if (lo < 0) return 91;
    buf[i] = (unsigned char)(hi << 4 | lo);
  }
  if (h[32] != 0) return 91;
  for (int i = 0; i < 16; i++) buf[i] ^= (unsigned char)(KEY_AFTER_ONE_INIT + 0x3b * i);
  long inits = p_unmask(buf, sizeof buf);
  if (p_write(1, buf, sizeof buf) != (ssize_t)sizeof buf) return 93;
  if (inits != 1) return 94;
  if (p_pid_seen() != p_getpid()) return 95;
  return 37;
}
