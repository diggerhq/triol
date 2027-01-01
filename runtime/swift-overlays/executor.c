// SPDX-License-Identifier: Apache-2.0
#include "executor.h"
#include <dispatch/dispatch.h>

static void run_global(void *job) {
    swift_job_run(job, (SerialExecutorRef){0});
}

static void run_main(void *job) {
    swift_job_run(job, swift_task_getMainExecutor());
}

static _Noreturn void unsupported(void) {
#if defined(__APPLE__) && defined(__arm64__)
    // B02 decodes an unsupported SVC immediate before inspecting x16.
    __asm__ volatile("svc #0x4c16" ::: "memory");
#endif
    __builtin_trap();
}

SWIFT void swift_task_enqueueGlobal(Job *job) {
    dispatch_queue_t q = dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_DEFAULT, 0);
    if (!q) unsupported();
    dispatch_async_f(q, job, run_global);
}

SWIFT void swift_task_enqueueMainExecutor(Job *job) {
    dispatch_async_f(dispatch_get_main_queue(), job, run_main);
}

SWIFT void swift_task_enqueueGlobalWithDelay(unsigned long long delay, Job *job) {
    (void)delay;
    (void)job;
    unsupported();
}

SWIFT void swift_task_enqueueGlobalWithDeadline(long long sec, long long ns,
                                               long long tolerance, long long tolerance_ns,
                                               int clock, Job *job) {
    (void)sec;
    (void)ns;
    (void)tolerance;
    (void)tolerance_ns;
    (void)clock;
    (void)job;
    unsupported();
}

enum { SUSPENDED = 1, RESUMED = 2 };

void tirol_handoff_init(Handoff *h, Job *job, _Bool on_main) {
    h->job = job;
    h->on_main = on_main;
    atomic_init(&h->arrivals, 0);
}

static void arrive(Handoff *h, unsigned event) {
    // The second arrival acquires the first side's writes (including the
    // result on early resume). Only that caller can publish the job.
    unsigned previous = atomic_fetch_or_explicit(&h->arrivals, event, memory_order_acq_rel);
    if (previous & event) __builtin_trap();
    if (!previous) return;
    if (h->on_main) swift_task_enqueueMainExecutor(h->job);
    else swift_task_enqueueGlobal(h->job);
}

void tirol_suspend(Handoff *h) { arrive(h, SUSPENDED); }
void tirol_resume(Handoff *h) { arrive(h, RESUMED); }
