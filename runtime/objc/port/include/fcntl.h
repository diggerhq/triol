/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_FCNTL_H
#define _TIROL_FCNTL_H
#include <sys/types.h>
__BEGIN_DECLS
#define O_RDONLY 0x0000
#define O_WRONLY 0x0001
#define O_RDWR 0x0002
#define O_APPEND 0x0008
#define O_CREAT 0x0200
#define O_TRUNC 0x0400
#define O_EXCL 0x0800
#define O_NOFOLLOW 0x0100
#define O_CLOEXEC 0x01000000
#define F_GETFD 1
#define F_SETFD 2
#define F_GETFL 3
#define F_SETFL 4
#define FD_CLOEXEC 1
int open(const char *, int, ...);
int fcntl(int, int, ...);
__END_DECLS
#endif
