/* Tirol R01 (original) */
#ifndef _TIROL_SYS_TYPES_H
#define _TIROL_SYS_TYPES_H
#include <sys/_types.h>
#include <stdint.h>
#include <stddef.h>
typedef long ssize_t;
typedef long long off_t;
typedef int pid_t;
typedef unsigned int uid_t, gid_t;
typedef unsigned short mode_t;
typedef int dev_t;
typedef unsigned long long ino_t;
typedef unsigned short nlink_t;
typedef long long blkcnt_t;
typedef int blksize_t;
typedef long time_t;
typedef int suseconds_t;
typedef long clock_t_;
typedef unsigned char u_char;
typedef unsigned short u_short;
typedef unsigned int u_int;
typedef unsigned long u_long;
typedef unsigned char u_int8_t;
typedef unsigned short u_int16_t;
typedef unsigned int u_int32_t;
typedef unsigned long long u_int64_t;
typedef char *caddr_t;
typedef int32_t key_t;
typedef uint32_t useconds_t;
typedef long register_t;
typedef unsigned long clock_t;
#endif
