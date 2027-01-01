/* Test-only stand-in (R04): Darwin arm64 <sys/stat.h> (64-bit inode layout). Original. */
#ifndef TIROL_SHIM_SYS_STAT_H
#define TIROL_SHIM_SYS_STAT_H
#include <_tirol_types.h>
typedef int dev_t;
typedef unsigned short nlink_t;
typedef unsigned long long ino_t;
typedef long long blkcnt_t;
typedef int blksize_t;
struct stat {
  dev_t st_dev; mode_t st_mode; nlink_t st_nlink; ino_t st_ino;
  uid_t st_uid; gid_t st_gid; dev_t st_rdev;
  struct timespec st_atimespec, st_mtimespec, st_ctimespec, st_birthtimespec;
  off_t st_size; blkcnt_t st_blocks; blksize_t st_blksize;
  unsigned int st_flags, st_gen; int st_lspare; long long st_qspare[2];
};
#define S_IFMT 0170000
#define S_IFDIR 0040000
#define S_IFREG 0100000
#define S_ISDIR(m) (((m) & S_IFMT) == S_IFDIR)
#define S_ISREG(m) (((m) & S_IFMT) == S_IFREG)
__TIROL_BEGIN
int stat(const char *, struct stat *);
int fstat(int, struct stat *);
int lstat(const char *, struct stat *);
int mkdir(const char *, mode_t);
mode_t umask(mode_t);
__TIROL_END
#endif
