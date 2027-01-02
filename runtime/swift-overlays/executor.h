// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <stdint.h>
#include <stdatomic.h>

#define SWIFT __attribute__((swiftcall))
typedef struct Job Job;
typedef struct {
    void *identity;
    uintptr_t implementation;
} SerialExecutorRef;

// Supplied by the rest of libswift_Concurrency.
SWIFT void swift_job_run(Job *, SerialExecutorRef);
SWIFT SerialExecutorRef swift_task_getMainExecutor(void);

SWIFT void swift_task_enqueueGlobal(Job *);
SWIFT void swift_task_enqueueMainExecutor(Job *);
SWIFT void swift_task_enqueueGlobalWithDelay(unsigned long long, Job *);
SWIFT void swift_task_enqueueGlobalWithDeadline(long long, long long, long long,
                                               long long, int, Job *);

// Private one-shot rendezvous. Initialize before publishing to either side.
// Keep storage alive through all callers. The job belongs to dispatch once
// both sides arrive. No caller may access it after handing it off.
typedef struct {
    Job *job;
    _Bool on_main;
    atomic_uint arrivals;
} Handoff;

void tirol_handoff_init(Handoff *, Job *, _Bool on_main);
void tirol_suspend(Handoff *);
void tirol_resume(Handoff *);
