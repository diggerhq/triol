#ifndef _TIROL_REF_SYS_SELECT_H
#define _TIROL_REF_SYS_SELECT_H
#include <sys/types.h>
#define FD_SETSIZE 1024
typedef struct fd_set {
    __tirol_i32 fds_bits[(FD_SETSIZE + NFDBITS - 1) / NFDBITS];
} fd_set;
static inline void __tirol_fd_set(int fd, fd_set *p)
{
    p->fds_bits[(unsigned long)fd / NFDBITS] |=
        (__tirol_i32)(1U << ((unsigned long)fd % NFDBITS));
}
#define FD_SET(n, p) __tirol_fd_set((n), (p))
#define FD_ZERO(p) __builtin_memset((p), 0, sizeof(*(p)))
struct timeval { time_t tv_sec; __tirol_i32 tv_usec; };
#if defined(_DARWIN_UNLIMITED_SELECT)
int select(int, fd_set *, fd_set *, fd_set *, struct timeval *) __asm("_select$DARWIN_EXTSN");
#else
int select(int, fd_set *, fd_set *, fd_set *, struct timeval *);
#endif
#endif
