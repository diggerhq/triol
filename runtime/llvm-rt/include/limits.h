/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_LIMITS_H
#define _TIROL_LIMITS_H
#include_next <limits.h>
#include <sys/syslimits.h>
#define SSIZE_MAX LONG_MAX
#define MB_LEN_MAX_DARWIN 6
#define _POSIX_PATH_MAX 256
#define IOV_MAX 1024
#define PTHREAD_KEYS_MAX 512
#define PTHREAD_STACK_MIN 16384
#define PTHREAD_DESTRUCTOR_ITERATIONS 4
#define PAGE_SIZE 16384
#endif
