// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <kern/synch_internal.h>
#include <os/atomic_private.h>
#define CHAR_BIT __CHAR_BIT__
#define USHRT_MAX (__SHRT_MAX__ * 2U + 1U)
#define NSEC_PER_SEC 1000000000ULL
#define OS_USED __attribute__((used))
struct __darwin_pthread_handler_rec {
    void (*__routine)(void *);
    void *__arg;
    struct __darwin_pthread_handler_rec *__next;
};
#define __cleanup_stack cleanup_stack
#define os_atomic_store(p,v,o) __atomic_store_n(p,v,memory_order_##o)
#define os_atomic_load_wide(p,o) os_atomic_load((__typeof_unqual__(*(p)) *)(p),o)
#define os_atomic_store_wide os_atomic_store
#define os_atomic_add(p,v,o) __atomic_add_fetch(p,v,memory_order_##o)
#define os_atomic_thread_fence(o) __atomic_thread_fence(memory_order_##o)
#define os_atomic_cmpxchgv(p,old,v,out,o) __extension__ ({ \
    __typeof__(*(out)) observed = (old); \
    _Bool ok = __atomic_compare_exchange_n((__typeof__(out))(p), &observed, \
        (v), 0, memory_order_##o, __ATOMIC_RELAXED); \
    *(out) = observed; \
    ok; \
})
// Compound literals in the retry body can contain commas.
#undef os_atomic_rmw_loop
#define os_atomic_rmw_loop(p,old,v,o,...) do { \
    (old) = os_atomic_load(p,relaxed); \
    do __VA_ARGS__ while (!os_atomic_cmpxchgv(p,old,v,&(old),o)); \
} while (0)
#define os_atomic_rmw_loop_give_up(action) action

extern const unsigned ECVCLEARED, ECVPREPOST, ULF_WAIT_ADAPTIVE_SPIN,
    ULF_WAKE_ALLOW_NON_OWNER, ULF_WAKE_THREAD, _PTHREAD_COND_ATTR_SIG,
    _PTHREAD_DEFAULT_PRIOCEILING, _PTHREAD_DEFAULT_PROTOCOL, _PTHREAD_DEFAULT_PSHARED,
    _PTHREAD_MUTEX_ATTR_SIG, _PTHREAD_MUTEX_POLICY_LAST, _PTHREAD_MUTEX_SIG,
    _PTHREAD_MUTEX_ULOCK_OWNER_MASK, _PTHREAD_MUTEX_ULOCK_UNLOCKED_VALUE,
    _PTHREAD_MUTEX_ULOCK_WAITERS_BIT, _PTHREAD_NO_SIG, _PTHREAD_REG_DEFAULT_POLICY_MASK,
    _PTHREAD_REG_DEFAULT_USE_ADAPTIVE_SPIN, _PTHREAD_REG_DEFAULT_USE_ULOCK,
    _PTHREAD_RWLOCK_ATTR_SIG;
extern const tirol_ulock _PTHREAD_MUTEX_ULOCK_UNLOCKED;
extern const _Bool _os_xbs_chrooted;

// Distinct compile-only selectors for switches and file-scope initializers.
enum {
    _PTHREAD_COND_SIG_init = 0x3cb0b1bb,
    _PTHREAD_COND_SIG_pristine = 1, _PTHREAD_COND_SIG_psynch, _PTHREAD_COND_SIG_ulock,
    _PTHREAD_MTX_OPT_POLICY_FAIRSHARE = 1, _PTHREAD_MTX_OPT_POLICY_FIRSTFIT = 3,
    _PTHREAD_MTX_OPT_POLICY_DEFAULT = 1, _PTHREAD_MTX_OPT_ULOCK_DEFAULT = 0,
    _PTHREAD_MTX_OPT_ADAPTIVE_DEFAULT = 0
};
