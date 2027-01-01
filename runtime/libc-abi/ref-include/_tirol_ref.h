/* Tirol reference model of arm64 Darwin libc interface facts (L05-2).
 * Original, written from public interface facts for the SDK-free host
 * build of probe/probe.c. Test configuration only: not a libc, not an SDK,
 * and never shipped. L05 headers must pass the same checker on their own. */
#ifndef _TIROL_REF_H
#define _TIROL_REF_H
#if !defined(__aarch64__) || !defined(__APPLE__) || !defined(__LP64__)
#error "Tirol reference headers model arm64 Darwin (LP64) only"
#endif
typedef signed char __tirol_i8;
typedef unsigned char __tirol_u8;
typedef short __tirol_i16;
typedef unsigned short __tirol_u16;
typedef int __tirol_i32;
typedef unsigned int __tirol_u32;
typedef long long __tirol_i64;
typedef unsigned long long __tirol_u64;
typedef unsigned long size_t;
typedef long ssize_t;
#ifndef NULL
#define NULL ((void *)0)
#endif
#endif
