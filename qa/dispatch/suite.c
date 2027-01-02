// SPDX-License-Identifier: Apache-2.0
#include <dispatch/dispatch.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void drain_except(int n);
#define CHECK(expr) do { if (!(expr)) { fprintf(stderr, "FAIL %s\n", #expr); _Exit(1); } } while (0)

static atomic_int arrived, finished, written, after;
static atomic_bool gate, release_writer;
static int width;

static void barrier(dispatch_queue_t q) {
    for (int i = 0; i < width; i++)
        dispatch_async(q, ^{
            atomic_fetch_add(&arrived, 1);
            while (!gate) sched_yield();
            atomic_fetch_add(&finished, 1);
        });
    // Require actual overlap. No worker can finish until all have started.
    while (arrived != width) sched_yield();
    dispatch_barrier_async(q, ^{
        CHECK(finished == width);
        CHECK(!atomic_exchange(&written, 1));
        while (!release_writer) sched_yield();
    });
    dispatch_async(q, ^{
        CHECK(written == 1);
        atomic_fetch_add(&after, 1);
    });
    drain_except(width);
    CHECK(!written && !after);
    gate = true;
    while (!written) sched_yield();
    drain_except(1);
    CHECK(!after);
    release_writer = true;
    drain_except(0);
    CHECK(written == 1 && after == 1);
}

static atomic_int next, busy;
static void serial(dispatch_queue_t q, int n) {
    dispatch_suspend(q);
    dispatch_suspend(q);
    for (int i = 0; i < n; i++)
        dispatch_async(q, ^{
            CHECK(!atomic_exchange(&busy, 1));
            CHECK(next == i);
            sched_yield();
            next++;
            busy = 0;
        });
    drain_except(0);
    CHECK(next == 0);
    dispatch_resume(q);
    drain_except(0);
    CHECK(next == 0);
    dispatch_resume(q);
    drain_except(0);
    CHECK(next == n);
}

static atomic_int notified, completed;
static void groups(dispatch_queue_t q) {
    dispatch_group_t g = dispatch_group_create();
    dispatch_semaphore_t s = dispatch_semaphore_create(0);
    CHECK(dispatch_semaphore_wait(s, DISPATCH_TIME_NOW) != 0);
    dispatch_group_enter(g);
    dispatch_group_async(g, q, ^{
        CHECK(dispatch_semaphore_wait(s, DISPATCH_TIME_FOREVER) == 0);
        completed++;
    });
    dispatch_group_notify(g, q, ^{
        CHECK(completed == 1);
        notified++;
    });
    CHECK(dispatch_group_wait(g, DISPATCH_TIME_NOW) != 0);
    CHECK(!completed && !notified);
    dispatch_group_leave(g);
    CHECK(dispatch_group_wait(g, DISPATCH_TIME_NOW) != 0);
    dispatch_semaphore_signal(s);
    CHECK(dispatch_group_wait(g, DISPATCH_TIME_FOREVER) == 0);
    drain_except(0);
    CHECK(completed == 1 && notified == 1);
    CHECK(dispatch_group_wait(g, DISPATCH_TIME_NOW) == 0);
    CHECK(dispatch_semaphore_wait(s, DISPATCH_TIME_NOW) != 0);
    dispatch_release(s);
    dispatch_release(g);
}

static dispatch_once_t token;
static atomic_int callers, runs, published, returned;
static atomic_int seen[109];
static void bulk(dispatch_queue_t q, int n) {
    for (int i = 0; i < width; i++)
        dispatch_async(q, ^{
            callers++;
            dispatch_once(&token, ^{
                runs++;
                while (callers < width) sched_yield();
                published = 42;
            });
            CHECK(published == 42);
            returned++;
        });
    drain_except(0);
    CHECK(runs == 1 && returned == width);
    dispatch_apply(n, q, ^(size_t i) {
        CHECK(i < n);
        seen[i]++;
    });
    for (int i = 0; i < n; i++) CHECK(seen[i] == 1);
    drain_except(0);
}

static void hierarchy(dispatch_queue_t parent, dispatch_queue_t a, dispatch_queue_t b, int n) {
    dispatch_set_target_queue(a, parent);
    dispatch_set_target_queue(b, parent);
    dispatch_suspend(parent);
    for (int i = 0; i < n; i++)
        dispatch_async(i % 2 ? a : b, ^{
            CHECK(!atomic_exchange(&busy, 1));
            sched_yield();
            next++;
            busy = 0;
        });
    drain_except(0);
    CHECK(next == 0);
    dispatch_resume(parent);
    drain_except(0);
    CHECK(next == n);
}

int main(int argc, char **argv) {
    CHECK(argc == 3);
    unsigned seed = atoi(argv[2]);
    width = 2 + seed % 4;
    int n = 8 + (seed * 17) % 101;
    dispatch_queue_t q = dispatch_queue_create("wide", DISPATCH_QUEUE_CONCURRENT);
    dispatch_queue_t a = dispatch_queue_create("fifo", DISPATCH_QUEUE_SERIAL);
    if (!strcmp(argv[1], "target")) {
        dispatch_queue_t b = dispatch_queue_create("peer", DISPATCH_QUEUE_SERIAL);
        hierarchy(a, q, b, n);
        dispatch_release(b);
    } else if (!strcmp(argv[1], "timeout") || !strcmp(argv[1], "clock")) {
        dispatch_group_t g = dispatch_group_create();
        dispatch_group_enter(g);
        dispatch_time_t deadline = !strcmp(argv[1], "clock")
            ? dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_MSEC) : 1;
        CHECK(dispatch_group_wait(g, deadline) != 0);
        dispatch_group_leave(g);
        dispatch_release(g);
    } else {
        barrier(q);
        dispatch_set_target_queue(a, dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_LOW, 0));
        serial(a, n);
        groups(q);
        bulk(q, n);
    }
    dispatch_release(a);
    dispatch_release(q);
    return 0;
}
