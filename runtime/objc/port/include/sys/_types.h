/* Tirol R01 (original): Darwin arm64 LP64 scalar types (public ABI facts). */
#ifndef _TIROL_SYS__TYPES_H
#define _TIROL_SYS__TYPES_H
#include <_tirol_cdefs.h>
typedef long __darwin_ssize_t;
typedef unsigned long __darwin_size_t;
typedef long long __darwin_off_t;
typedef int __darwin_pid_t;
typedef unsigned int __darwin_uid_t, __darwin_gid_t;
typedef unsigned short __darwin_mode_t;
typedef unsigned int __darwin_mach_port_t;
typedef __builtin_va_list __darwin_va_list;
#endif
