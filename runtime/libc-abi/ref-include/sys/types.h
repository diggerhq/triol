#ifndef _TIROL_REF_SYS_TYPES_H
#define _TIROL_REF_SYS_TYPES_H
#include <_tirol_ref.h>
typedef __tirol_i32 dev_t;
typedef __tirol_u16 mode_t;
typedef __tirol_u16 nlink_t;
typedef __tirol_u64 ino_t;   /* arm64: 64-bit inode only */
typedef __tirol_u64 ino64_t;
typedef __tirol_u32 uid_t;
typedef __tirol_u32 gid_t;
typedef __tirol_i64 off_t;
typedef __tirol_i64 blkcnt_t;
typedef __tirol_i32 blksize_t;
typedef long time_t;
struct timespec { time_t tv_sec; long tv_nsec; };
#define NBBY 8
#define NFDBITS ((int)(sizeof(__tirol_i32) * NBBY))
#endif
