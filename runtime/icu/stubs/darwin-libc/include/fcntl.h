/* Test-only stand-in (R04): Darwin <fcntl.h> subset. Original, from public ABI facts. */
#ifndef TIROL_SHIM_FCNTL_H
#define TIROL_SHIM_FCNTL_H
#include <_tirol_types.h>
#define O_RDONLY 0x0000
#define O_WRONLY 0x0001
#define O_RDWR 0x0002
#define O_NONBLOCK 0x0004
#define O_APPEND 0x0008
#define O_CREAT 0x0200
#define O_TRUNC 0x0400
#define O_EXCL 0x0800
#define O_CLOEXEC 0x01000000
#define F_GETFD 1
#define F_SETFD 2
#define FD_CLOEXEC 1
__TIROL_BEGIN
int open(const char *, int, ...);
int fcntl(int, int, ...);
__TIROL_END
#endif
