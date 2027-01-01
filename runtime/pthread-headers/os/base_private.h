// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <os/base.h>
#define OS_OVERLOADABLE __attribute__((overloadable))
#define OS_CONST __attribute__((const))
#define os_unlikely(x) __builtin_expect(!!(x),0)
#define OS_TRANSPARENT_UNION __attribute__((transparent_union))
#define OS_SWIFT_NAME(...)
#define SPI_AVAILABLE(...)
#define OS_INLINE static inline
#define __enum_decl(name,type,...) typedef type name; enum : type __VA_ARGS__
extern const unsigned __TSD_SEMAPHORE_CACHE;
#define _os_tsd_get_direct _pthread_getspecific_direct
#define _os_tsd_set_direct _pthread_setspecific_direct
#define OS_NONNULL1 OS_NONNULL(1)
#define OS_NONNULL2 OS_NONNULL(2)
#define OS_COLD __attribute__((cold))
#define OS_NOINLINE __attribute__((noinline))
#define os_prevent_tail_call_optimization() __asm__ volatile("" ::: "memory")
