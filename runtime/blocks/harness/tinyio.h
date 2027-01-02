/* What the portable tests use from libc in the guest (harness/crt.c). */
#ifndef L09_TINYIO_H
#define L09_TINYIO_H
typedef __SIZE_TYPE__ size_t;
int printf(const char *fmt, ...);
void *malloc(size_t n);
void free(void *p);
void *memset(void *d, int c, size_t n);
void *memcpy(void *d, const void *s, size_t n);
int strcmp(const char *a, const char *b);
__attribute__((noreturn)) void exit(int status);
__attribute__((noreturn)) void abort(void);
long harness_live_allocations(void);
#endif
