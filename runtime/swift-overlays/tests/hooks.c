// SPDX-License-Identifier: Apache-2.0
// Exercise the slice with real host jobs. Keep our definitions hidden so
// calls within the host runtime still reach its hook dispatchers.
#include "../executor.h"
#include <assert.h>

typedef SWIFT void (*Enqueue)(Job *);
typedef SWIFT void (*Hook)(Job *, Enqueue);
extern Hook swift_task_enqueueGlobal_hook;
static atomic_uint global_count;

static SWIFT void global(Job *job, Enqueue original) {
    (void)original;
    ++global_count;
    swift_task_enqueueGlobal(job);
}

__attribute__((constructor)) static void install(void) {
    swift_task_enqueueGlobal_hook = global;
}

SWIFT void checkGlobalRoute(void) {
    assert(global_count);
}
