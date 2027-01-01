/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _SYS_MMAN_H_
#define _SYS_MMAN_H_
#include <_tirol/types.h>
#include <sys/types.h>
__TIROL_BEGIN
#define PROT_NONE 0x00
#define PROT_READ 0x01
#define PROT_WRITE 0x02
#define PROT_EXEC 0x04
#define MAP_SHARED 0x0001
#define MAP_PRIVATE 0x0002
#define MAP_FIXED 0x0010
#define MAP_ANON 0x1000
#define MAP_ANONYMOUS MAP_ANON
#define MAP_FAILED ((void *)-1)
void *mmap(void *, size_t, int, int, int, off_t);
int mprotect(void *, size_t, int);
int munmap(void *, size_t);
__TIROL_END
#endif
