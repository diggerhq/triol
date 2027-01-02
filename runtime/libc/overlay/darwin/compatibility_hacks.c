/* SPDX-License-Identifier: Apache-2.0 */
/* Tirol original (L05): replaces a Libc file the I01 import excludes. */
/*
 * Symbols added to libSystem in macOS 10.12/10.13 are marked weak for
 * clients that target older releases, with the linker's
 * "$ld$weak$os<version>$_<symbol>" convention (the version is the last
 * release that lacked the symbol). arm64 starts at macOS 11 and never
 * needs them, but they are emitted on every macOS slice so the export
 * list matches upstream Libc.
 */
#include <TargetConditionals.h>

#if !TARGET_OS_IPHONE && !TARGET_OS_DRIVERKIT
#define TIROL_WEAK_BEFORE(os, sym) \
	__asm__(".section __TEXT,__const\n" \
	        ".globl $ld$weak$os" #os "$_" #sym "\n" \
	        "$ld$weak$os" #os "$_" #sym ": .byte 0\n" \
	        ".previous")

TIROL_WEAK_BEFORE(10.11, basename_r);
TIROL_WEAK_BEFORE(10.11, clock_getres);
TIROL_WEAK_BEFORE(10.11, clock_gettime);
TIROL_WEAK_BEFORE(10.11, clock_settime);
TIROL_WEAK_BEFORE(10.11, dirname_r);
TIROL_WEAK_BEFORE(10.11, getentropy);
TIROL_WEAK_BEFORE(10.11, mkostemp);
TIROL_WEAK_BEFORE(10.11, mkostemps);
TIROL_WEAK_BEFORE(10.11, timingsafe_bcmp);
TIROL_WEAK_BEFORE(10.12, utimensat);
#endif
