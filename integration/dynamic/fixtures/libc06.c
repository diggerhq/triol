/* C06 guest dylib /usr/lib/libc06.dylib (original, Apache-2.0).
 *
 * Its initializer counts itself and derives the key; `c06_unmask` undoes the executable's
 * mask with that key. With no initializer run the key is 0 and the bytes stay masked; run
 * twice, the key is wrong. getpid comes from libSystem through a bound pointer, so the
 * image has a real bind stream (A12 reads an empty classic bind stream as malformed) and
 * depends on libSystem. Build with -DC06_NO_INIT for the negative control without an
 * initializer. */
typedef unsigned long size_t;
int getpid(void);
/* `used`: the -DC06_NO_INIT build keeps the same bind even with no reader. */
__attribute__((used)) static int (*volatile const c06_getpid)(void) = getpid;

static long inits;
static unsigned char key;
static long pid_seen;

#ifndef C06_NO_INIT
__attribute__((constructor)) static void c06_init(void) {
  inits++;
  key = (unsigned char)(0x5a + 0x4d * inits);
  pid_seen = c06_getpid();
}
#endif

/* XOR `n` bytes with the key stream; returns how many times the initializer ran. */
long c06_unmask(unsigned char *b, size_t n) {
  for (size_t i = 0; i < n; i++) b[i] ^= (unsigned char)(key + 0x3b * i);
  return inits;
}

/* The pid the initializer saw through libSystem (0 if it never ran). */
long c06_pid_seen(void) { return pid_seen; }
