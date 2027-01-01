/* SPDX-License-Identifier: Apache-2.0
 * X02 TEST CONFIGURATION: L05 stand-in Darwin header (arm64 macOS 11+).
 * Original; declares only what X02 compiles, with values from public Darwin
 * ABI facts listed in vectors/darwin-facts.json.  Not an Apple SDK header.
 */
#pragma once
extern int *__error(void);
#define errno (*__error())
#define EPERM 1
#define ENOENT 2
#define EINTR 4
#define E2BIG 7
#define EBADF 9
#define ENOMEM 12
#define EFAULT 14
#define EEXIST 17
#define EINVAL 22
#define ENOSPC 28
#define EPIPE 32
#define ERANGE 34
#define EAGAIN 35
#define ENAMETOOLONG 63
#define EWOULDBLOCK EAGAIN
#define ENOSYS 78
#define EOVERFLOW 84
#define EPROTO 100
