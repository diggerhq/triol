// SPDX-License-Identifier: Apache-2.0
#pragma once
#ifndef __ASSEMBLER__
// Keep the predecessor's non-sync types and retire only its opaque placeholders.
#define pthread_mutex_t tirol_base_mutex
#define pthread_cond_t tirol_base_cond
#define pthread_rwlock_t tirol_base_rwlock
#define pthread_mutexattr_t tirol_base_mutexattr
#define pthread_condattr_t tirol_base_condattr
#define pthread_rwlockattr_t tirol_base_rwlockattr
#include <sys/_pthread/_pthread_types.h>
#undef pthread_mutex_t
#undef pthread_cond_t
#undef pthread_rwlock_t
#undef pthread_mutexattr_t
#undef pthread_condattr_t
#undef pthread_rwlockattr_t

#include <os/lock.h>
typedef struct { unsigned uval; } tirol_ulock;
typedef struct {
    long sig;
    union { os_unfair_lock lock; tirol_ulock ulock; };
    union {
        unsigned value;
        struct {
            unsigned type:2, protocol:2, pshared:2, policy:3, misalign:1,
                     ulock:1, reserved:2, mutex:1, spare:2, lock_count:16;
        } options;
    } mtxopts;
    unsigned count; // L06 recursion slot. The release uses options.lock_count.
    short prioceiling, priority;
    struct { unsigned m_tid[2], m_seq[2], m_mis[1]; } psynch;
    unsigned _reserved[4], _pad;
} pthread_mutex_t;

typedef struct {
    struct { unsigned val, _pad; } sig;
    unsigned c_seq[3];
    os_unfair_lock lock;
    pthread_mutex_t *busy;
    unsigned pshared:2, misalign:1;
    unsigned unused;
    long reserved;
} pthread_cond_t;

typedef struct {
    long sig;
    os_unfair_lock lock;
    unsigned pshared:2, misalign:1;
    unsigned rw_seq[4], rw_mis[3], rw_flags;
    unsigned rw_tid[3], _reserved[34], _pad;
} pthread_rwlock_t;

typedef struct {
    long sig;
    unsigned type;
    unsigned protocol:2, pshared:2, opt:3;
    short prioceiling;
} pthread_mutexattr_t;
typedef struct { long sig; int pshared; } pthread_condattr_t;
typedef struct { long sig; int pshared; } pthread_rwlockattr_t;
#define SYNC_OFFSET(t, f, n) _Static_assert(__builtin_offsetof(t, f) == n, #t "." #f)
SYNC_OFFSET(pthread_mutex_t, sig, 0);
SYNC_OFFSET(pthread_mutex_t, lock, 8);
SYNC_OFFSET(pthread_mutex_t, ulock.uval, 8);
SYNC_OFFSET(pthread_mutex_t, mtxopts, 12);
SYNC_OFFSET(pthread_mutex_t, count, 16);
SYNC_OFFSET(pthread_mutex_t, psynch.m_tid, 24);
SYNC_OFFSET(pthread_mutex_t, psynch.m_seq, 32);
SYNC_OFFSET(pthread_mutexattr_t, type, 8);
SYNC_OFFSET(pthread_cond_t, sig.val, 0);
SYNC_OFFSET(pthread_cond_t, c_seq, 8);
SYNC_OFFSET(pthread_cond_t, lock, 20);
SYNC_OFFSET(pthread_cond_t, busy, 24);
SYNC_OFFSET(pthread_rwlock_t, sig, 0);
SYNC_OFFSET(pthread_rwlock_t, rw_seq, 16);
SYNC_OFFSET(pthread_rwlock_t, rw_tid, 48);
#undef SYNC_OFFSET
_Static_assert(sizeof(pthread_cond_t) == 48, "pthread_cond_t");
_Static_assert(sizeof(pthread_mutex_t) == 64, "pthread_mutex_t");
_Static_assert(sizeof(pthread_rwlock_t) == 200, "pthread_rwlock_t");

#include "support.h"
#include <kern/kern_trace.h>
#endif
