#pragma once
#define O_RDONLY 0
#define O_WRONLY 1
#define O_RDWR 2
#define O_ACCMODE 3
#define O_NONBLOCK 4
#define O_NDELAY O_NONBLOCK
#define O_APPEND 8
#define O_SHLOCK 16
#define O_EXLOCK 32
#define O_ASYNC 64
#define O_FSYNC 128
#define O_SYNC O_FSYNC
#define O_NOFOLLOW 256
#define O_CREAT 512
#define O_TRUNC 1024
#define O_EXCL 2048
#define O_NOCTTY 0x20000
#define O_DIRECTORY 0x100000
#define O_SYMLINK 0x200000
#define O_CLOEXEC 0x1000000
#define F_DUPFD 0
#define F_GETFD 1
#define F_SETFD 2
#define F_GETFL 3
#define F_SETFL 4
#define F_GETOWN 5
#define F_SETOWN 6
#define F_GETLK 7
#define F_SETLK 8
#define F_SETLKW 9
#define F_GETPATH 50
#define F_FULLFSYNC 51
#define F_DUPFD_CLOEXEC 67
#define FD_CLOEXEC 1
#define F_RDLCK 1
#define F_UNLCK 2
#define F_WRLCK 3
#define AT_FDCWD -2
#define AT_SYMLINK_NOFOLLOW 32
#define AT_SYMLINK_FOLLOW 64
#define AT_REMOVEDIR 128
#ifndef __ASSEMBLER__
#include <sys/types.h>
#include <sys/_types/_seek_set.h>
struct flock {
    off_t l_start, l_len;
    pid_t l_pid;
    short l_type, l_whence;
};
__BEGIN_DECLS
int open(const char *, int, ...) __DARWIN_ALIAS_C(open);
int openat(int, const char *, int, ...) __DARWIN_ALIAS_C(openat);
int creat(const char *, mode_t);
int fcntl(int, int, ...) __DARWIN_ALIAS_C(fcntl);
__END_DECLS
#endif
