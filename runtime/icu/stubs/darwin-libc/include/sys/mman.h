/* Test-only stand-in (R04): Darwin <sys/mman.h> subset. Original, from public ABI facts. */
#ifndef TIROL_SHIM_SYS_MMAN_H
#define TIROL_SHIM_SYS_MMAN_H
#include <_tirol_types.h>
#define PROT_NONE 0x00
#define PROT_READ 0x01
#define PROT_WRITE 0x02
#define PROT_EXEC 0x04
#define MAP_SHARED 0x0001
#define MAP_PRIVATE 0x0002
#define MAP_FIXED 0x0010
#define MAP_ANON 0x1000
#define MAP_FAILED ((void *)-1)
#define POSIX_MADV_NORMAL 0
#define POSIX_MADV_RANDOM 1
#define POSIX_MADV_SEQUENTIAL 2
#define POSIX_MADV_WILLNEED 3
#define POSIX_MADV_DONTNEED 4
__TIROL_BEGIN
void *mmap(void *, size_t, int, int, int, off_t);
int munmap(void *, size_t);
int mprotect(void *, size_t, int);
int posix_madvise(void *, size_t, int);
int madvise(void *, size_t, int);
__TIROL_END
#endif
