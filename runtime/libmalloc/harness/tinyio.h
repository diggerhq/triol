/* What the portable tests use from libc in the guest (harness/crt.c). */
#ifndef L07_TINYIO_H
#define L07_TINYIO_H
int printf(const char *fmt, ...);
void *memset(void *d, int c, size_t n);
void *memcpy(void *d, const void *s, size_t n);
int memcmp(const void *a, const void *b, size_t n);
int strcmp(const char *a, const char *b);
__attribute__((noreturn)) void exit(int status);
__attribute__((noreturn)) void abort(void);
extern unsigned mach_task_self_;
#define mach_task_self() ((task_t)mach_task_self_)
#endif
