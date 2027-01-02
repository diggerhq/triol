// SPDX-License-Identifier: Apache-2.0
#include "../executor.h"
#include <dispatch/dispatch.h>
#include <assert.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>

struct dispatch_queue_s { int tag; };
struct dispatch_queue_s _dispatch_main_q;
static struct dispatch_queue_s global;
struct Job { int result, suspended; };
static Job job;
static Handoff h;
static dispatch_queue_t queued;
static void (*callback)(void *);
static unsigned runs;
static atomic_uint submissions;

dispatch_queue_t dispatch_get_global_queue(intptr_t priority, uintptr_t flags) {
    assert(priority == 0 && flags == 0);
    return &global;
}

void dispatch_async_f(dispatch_queue_t queue, void *context, void (*work)(void *)) {
    assert(atomic_fetch_add(&submissions, 1) == 0);
    assert(context == &job && job.result == 42 && job.suspended);
    queued = queue;
    callback = work;
}

SWIFT SerialExecutorRef swift_task_getMainExecutor(void) {
    return (SerialExecutorRef){&_dispatch_main_q, 12};
}

SWIFT void swift_job_run(Job *context, SerialExecutorRef executor) {
    assert(context == &job);
    if (queued == &global) {
        assert(!executor.identity && !executor.implementation);
    } else {
        assert(executor.identity == &_dispatch_main_q && executor.implementation == 12);
    }
    ++runs;
}

static void *resume(void *unused) {
    job.result = 42;
    tirol_resume(&h);
    return unused;
}

static void suspend_job(void) {
    job.suspended = 1;
    tirol_suspend(&h);
}

int main(int argc, char **argv) {
    assert(argc == 2);
    const char *mode = argv[1];
    int race = !strcmp(mode, "race");
    int early = !strcmp(mode, "early");
    for (int i = 0; i < (race ? 1000 : 2); ++i) {
        job = (Job){0};
        submissions = runs = 0;
        queued = NULL;
        callback = NULL;
        tirol_handoff_init(&h, &job, i % 2);
        if (!strcmp(mode, "delay")) swift_task_enqueueGlobalWithDelay(1, &job);
        if (!strcmp(mode, "deadline")) swift_task_enqueueGlobalWithDeadline(1,0,0,0,0,&job);
        if (race) {
            pthread_t peer;
            assert(!pthread_create(&peer, NULL, resume, NULL));
            suspend_job();
            assert(!pthread_join(peer, NULL));
        } else if (early || !strcmp(mode, "double-early")) {
            resume(NULL);
            assert(!submissions);
            if (!early) tirol_resume(&h);
            suspend_job();
        } else {
            suspend_job();
            assert(!submissions);
            if (!strcmp(mode, "double-suspend")) tirol_suspend(&h);
            resume(NULL);
            if (!strcmp(mode, "double-resume")) tirol_resume(&h);
        }
        assert(submissions == 1 && runs == 0 && callback);
        assert(queued == (i % 2 ? &_dispatch_main_q : &global));
        callback(&job);
        assert(runs == 1);
    }
    puts("ok");
}
