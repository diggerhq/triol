/* R02 test helpers. Apache-2.0, original code. The tests are written to build
 * unchanged against the macOS SDK (clang -fblocks test.c) for the Mac reference run. */
#ifndef R02_TESTLIB_H
#define R02_TESTLIB_H
#ifdef __APPLE__
#include <stdio.h>
#include <stdlib.h>
#include <sched.h>
#else
/* Guest: tests/stubs/crt.c, Mach trap swtch_pri (-59); the R02 guest switches threads
 * on it half the time. */
int sched_yield(void);
int printf(const char *fmt, ...);
__attribute__((noreturn)) void exit(int code);
#endif
#include <dispatch/dispatch.h>

#define CHECK(c)                                          \
  do {                                                    \
    if (!(c)) {                                           \
      printf("FAIL line %d: %s\n", __LINE__, #c);         \
      exit(1);                                            \
    }                                                     \
  } while (0)
#define PASS(name)                \
  do {                            \
    printf("PASS %s\n", name);    \
    exit(0);                      \
  } while (0)
#define ALOAD(p) __atomic_load_n((p), __ATOMIC_SEQ_CST)
#define AADD(p, v) __atomic_add_fetch((p), (v), __ATOMIC_SEQ_CST)
#endif
