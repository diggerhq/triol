#pragma once
#define FD_SETSIZE 1024
#define NFDBITS 32
typedef int fd_mask;
typedef struct fd_set { fd_mask fds_bits[FD_SETSIZE / NFDBITS]; } fd_set;
#define FD_ZERO(s) __builtin_memset((s),0,sizeof(fd_set))
#define FD_COPY(s,d) __builtin_memcpy((d),(s),sizeof(fd_set))
static inline void FD_SET(int n, fd_set *s) { s->fds_bits[n/32] |= 1u << (n%32); }
static inline void FD_CLR(int n, fd_set *s) { s->fds_bits[n/32] &= ~(1u << (n%32)); }
static inline int FD_ISSET(int n, const fd_set *s) { return (s->fds_bits[n/32] >> (n%32)) & 1; }
