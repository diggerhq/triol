/* SPDX-License-Identifier: Apache-2.0
 * X02 TEST CONFIGURATION: L05 stand-in Darwin header (arm64 macOS 11+).
 * Original; declares only what X02 compiles, with values from public Darwin
 * ABI facts listed in vectors/darwin-facts.json.  Not an Apple SDK header.
 */
#pragma once
#include <sys/types.h>
#define F_DUPFD 0
#define F_GETFD 1
#define F_SETFD 2
#define F_GETFL 3
#define F_SETFL 4
#define F_DUPFD_CLOEXEC 67
#define FD_CLOEXEC 1
#define O_RDONLY 0x0000
#define O_WRONLY 0x0001
#define O_RDWR 0x0002
#define O_NONBLOCK 0x0004
#define O_CREAT 0x0200
#define O_TRUNC 0x0400
#define O_EXCL 0x0800
#define O_CLOEXEC 0x01000000
int fcntl(int, int, ...);
int open(const char *, int, ...);
