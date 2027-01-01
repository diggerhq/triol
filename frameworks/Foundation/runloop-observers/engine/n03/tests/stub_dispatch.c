/* TEST STUB for R02: main dispatch queue as a mutex-guarded FIFO. Each drain runs
 * the blocks queued when it started (later ones wait for the next pass), the
 * way the main queue callback bounds its batch. */
#include "stub_dispatch.h"
#include "trl.h"
#include <pthread.h>
#include <stdlib.h>

typedef struct item { void (*fn)(void *); void *ctx; struct item *next; } item;
static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static item *head, *tail;

void sd_main_async(void (*fn)(void *), void *ctx) {
    item *i = malloc(sizeof *i);
    if (!i) abort();
    i->fn = fn; i->ctx = ctx; i->next = NULL;
    pthread_mutex_lock(&mu);
    if (tail) tail->next = i; else head = i;
    tail = i;
    pthread_mutex_unlock(&mu);
    trl_runloop_wakeup(trl_runloop_main());
}

size_t sd_main_drain(void) {
    pthread_mutex_lock(&mu);
    item *batch = head;
    head = tail = NULL;
    pthread_mutex_unlock(&mu);
    size_t n = 0;
    while (batch) {
        item *next = batch->next;
        batch->fn(batch->ctx);
        free(batch);
        batch = next;
        n++;
    }
    return n;
}

void sd_install(void) {
    trl_set_main_queue_drain(sd_main_drain);
    trl_set_main_queue_async(sd_main_async);
}
