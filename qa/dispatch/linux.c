// SPDX-License-Identifier: Apache-2.0
// Linux substitutes for R02's kernel boundary only.
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <sched.h>
#include "internal.h"

static pthread_workqueue_function2_t worker;
static atomic_int active;

int _pthread_workqueue_init(pthread_workqueue_function2_t fn, int offset, int flags) {
    worker = fn;
    return 0;
}

static void *serve(void *priority) {
    worker((uintptr_t)priority);
    atomic_fetch_sub(&active, 1);
    return NULL;
}

int _pthread_workqueue_addthreads(int count, pthread_priority_t priority) {
    for (int i = 0; i < count; ++i) {
        pthread_t thread;
        atomic_fetch_add(&active, 1);
        if (pthread_create(&thread, NULL, serve, (void *)priority)) abort();
        if (pthread_detach(thread)) abort();
    }
    return 0;
}

// With n workers held inside callbacks, drain all other requested workers.
void drain_except(int n) {
    while (atomic_load(&active) != n) sched_yield();
}

u64 *r02_tsd(void) {
    static _Thread_local u64 slots[64];
    return slots;
}

// A shared condition permits spurious wakes. R02 rechecks each predicate.
// Serialize the comparison with wake so no notification can be lost.
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t changed = PTHREAD_COND_INITIALIZER;

int r02_ulock_wait(u32 op, void *addr, u64 value) {
    pthread_mutex_lock(&lock);
    if (op != UL_COMPARE_AND_WAIT && op != UL_COMPARE_AND_WAIT64) abort();
    if ((op == UL_COMPARE_AND_WAIT ? LOAD((u32 *)addr) : LOAD((u64 *)addr)) == value)
        pthread_cond_wait(&changed, &lock);
    pthread_mutex_unlock(&lock);
    return 0;
}

void r02_ulock_wake(u32 op, void *addr, int all) {
    pthread_mutex_lock(&lock);
    pthread_cond_broadcast(&changed);
    pthread_mutex_unlock(&lock);
}

void r02_unsupported(u64 id) {
    fprintf(stderr, "UNSUPPORTED %lu\n", id);
    _Exit(77);
}

void r02_crash(u64 id) {
    fprintf(stderr, "CRASH %lu\n", id);
    _Exit(78);
}
