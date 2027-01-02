/* TEST STUB for N03 (frameworks/Foundation/runloop): perform on the main thread as a
 * FIFO the test drains. Not product code. Apache-2.0. */
#include "stub.h"

#include <pthread.h>
#include <stdlib.h>
#include <time.h>

typedef struct item { struct item *next; void (*fn)(void *); void *ctx; } item;
static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cv = PTHREAD_COND_INITIALIZER;
static item *head, **tail = &head;

static void perform(void (*fn)(void *), void *ctx) {
    item *it = malloc(sizeof *it);
    it->next = NULL;
    it->fn = fn;
    it->ctx = ctx;
    pthread_mutex_lock(&mu);
    *tail = it;
    tail = &it->next;
    pthread_cond_broadcast(&cv);
    pthread_mutex_unlock(&mu);
}

static const tfi_main_ops ops = {perform};
const tfi_main_ops *stub_main_ops(void) { return &ops; }

int stub_main_run(double seconds, bool (*until)(void *), void *arg) {
    struct timespec end;
    clock_gettime(CLOCK_REALTIME, &end);
    end.tv_sec += (time_t)seconds;
    end.tv_nsec += (long)((seconds - (double)(time_t)seconds) * 1e9);
    if (end.tv_nsec >= 1000000000L) { end.tv_sec++; end.tv_nsec -= 1000000000L; }
    int ran = 0;
    pthread_mutex_lock(&mu);
    for (;;) {
        if (until && until(arg)) break;
        if (!head) {
            if (pthread_cond_timedwait(&cv, &mu, &end) != 0 && !head) break;
            continue;
        }
        item *it = head;
        head = it->next;
        if (!head) tail = &head;
        pthread_mutex_unlock(&mu);
        it->fn(it->ctx);
        free(it);
        ran++;
        pthread_mutex_lock(&mu);
    }
    pthread_mutex_unlock(&mu);
    return ran;
}
