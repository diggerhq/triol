/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_SYS_STATVFS_H
#define _TIROL_SYS_STATVFS_H
#include <_tirol/types.h>
#include <sys/types.h>
struct statvfs {
  unsigned long f_bsize; unsigned long f_frsize; fsblkcnt_t f_blocks; fsblkcnt_t f_bfree;
  fsblkcnt_t f_bavail; fsfilcnt_t f_files; fsfilcnt_t f_ffree; fsfilcnt_t f_favail;
  unsigned long f_fsid; unsigned long f_flag; unsigned long f_namemax;
};
#define ST_RDONLY 0x00000001
#define ST_NOSUID 0x00000002
__TIROL_BEGIN
int fstatvfs(int, struct statvfs *);
int statvfs(const char *__restrict, struct statvfs *__restrict);
__TIROL_END
#endif
