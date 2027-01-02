// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>

#include <os/lock.h>
#include <pthread/pthread_impl.h>
typedef os_unfair_lock _pthread_lock;
struct pthread_s {
    uintptr_t sig;
    struct __darwin_pthread_handler_rec *cleanup_stack;
    _pthread_lock lock;
    struct { struct pthread_s *next, **prev; } tl_plist;
    uint16_t max_tsd_key, introspection;
    uint16_t cancel_state;
    bool canceled, wqthread;
    int cancel_error;
    uint32_t tl_exit_gate;
    void *tl_exit_value;
    struct pthread_join_context_s *tl_join_ctx;
    bool tl_has_custom_stack, tl_joinable, tl_joiner_cleans_up;
    char reserved[97];
    void *stackaddr, *stackbottom;
    char stack_reserved[24];
    uint64_t thread_id;
    void *tsd[768];
    char tail[1824];
};
_Static_assert(offsetof(struct pthread_s, sig) == 0, "pthread_s.sig");
_Static_assert(offsetof(struct pthread_s, cleanup_stack) == 8, "pthread_s.cleanup_stack");
_Static_assert(offsetof(struct pthread_s, tsd) == 224, "pthread_s.tsd");
_Static_assert(sizeof(struct pthread_s) == 8192, "pthread_s size");
#define __SWIFT_UNAVAILABLE_MSG(...)
#define _os_tsd_get_base() __tirol_tsd()
#define _PTHREAD_TSD_SLOT_MACH_THREAD_SELF 3
#define _PTHREAD_TSD_SLOT_MACH_THREAD_SELF_TYPE unsigned int
#define _PTHREAD_TSD_SLOT_ERRNO 1
#define _PTHREAD_TSD_SLOT_PTHREAD_SELF 0

struct __pthread_list { struct pthread_s *first, **last; };
#define TAILQ_FOREACH(it,head,link) for ((it)=(head)->first; (it); (it)=(it)->link.next)
extern const long _PTHREAD_MUTEX_SIG_fast, _PTHREAD_MUTEX_SIG_MASK, _PTHREAD_MUTEX_SIG_CMP;
extern const long _PTHREAD_MUTEX_SIG_init_MASK, _PTHREAD_MUTEX_SIG_init_CMP;
extern const long _PTHREAD_RWLOCK_SIG;
struct pthread_atfork_entry {
    void (*prepare)(void), (*parent)(void), (*child)(void);
};
enum { PTHREAD_ATFORK_INLINE_MAX = 8, PTHREAD_ATFORK_MAX = 256 };
typedef struct pthread_globals_s {
    _pthread_lock pthread_atfork_lock, psaved_self_global_lock;
    struct pthread_s *psaved_self;
    unsigned atfork_count;
    struct pthread_atfork_entry *atfork, atfork_storage[PTHREAD_ATFORK_INLINE_MAX];
} *pthread_globals_t;
#include <sys/errno.h>
#define _PTHREAD_RWLOCK_SIG_init 0x2da8b3b4
#define __TSD_RESERVED_MAX 9
#define _INTERNAL_POSIX_THREAD_KEYS_MAX 256
#define _INTERNAL_POSIX_THREAD_KEYS_END 768
#define PTHREAD_DESTRUCTOR_ITERATIONS 4
typedef enum { PTHREAD_CONFORM_UNIX03_NOCANCEL, PTHREAD_CONFORM_UNIX03_CANCELABLE } pthread_conformance_t;
typedef struct pthread_join_context_s {
    struct pthread_s *waiter;
    void **value_ptr;
    unsigned kport, custom_stack_sema;
    bool detached;
} pthread_join_context_s, *pthread_join_context_t;
#define _PTHREAD_CANCEL_STATE_MASK 1
#define _PTHREAD_CANCEL_TYPE_MASK 2
#define _PTHREAD_CANCEL_EXITING 4
#define _PTHREAD_CANCEL_PENDING 8

_Static_assert(offsetof(struct pthread_s, stackaddr) == 176, "pthread_s.stackaddr");
_Static_assert(offsetof(struct pthread_s, stackbottom) == 184, "pthread_s.stackbottom");
_Static_assert(offsetof(struct pthread_s, thread_id) == 216, "pthread_s.thread_id");
