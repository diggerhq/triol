#ifndef _TIROL_REF_SYS_STAT_H
#define _TIROL_REF_SYS_STAT_H
#include <sys/types.h>
struct stat {
    dev_t st_dev;
    mode_t st_mode;
    nlink_t st_nlink;
    ino_t st_ino;
    uid_t st_uid;
    gid_t st_gid;
    dev_t st_rdev;
    struct timespec st_atimespec;
    struct timespec st_mtimespec;
    struct timespec st_ctimespec;
    struct timespec st_birthtimespec;
    off_t st_size;
    blkcnt_t st_blocks;
    blksize_t st_blksize;
    __tirol_u32 st_flags;
    __tirol_u32 st_gen;
    __tirol_i32 st_lspare;
    __tirol_i64 st_qspare[2];
};
/* arm64 has only the 64-bit-inode layout; no stat64 type or $INODE64 names. */
int stat(const char *, struct stat *);
int fstat(int, struct stat *);
int lstat(const char *, struct stat *);
#endif
