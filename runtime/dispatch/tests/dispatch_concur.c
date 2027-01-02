/* Concurrency: NITEMS items on a concurrent queue must all be running at once (each
 * waits at a rendezvous until every item has arrived). Needs NITEMS workqueue threads;
 * with a pool capped at one thread it deadlocks (the R02 negative control). */
#include "testlib.h"

#define NITEMS 3
static long arrived;
static dispatch_semaphore_t go;

static void item(void *ctxt) {
  (void)ctxt;
  if (AADD(&arrived, 1) == NITEMS)
    for (int i = 0; i < NITEMS; i++) dispatch_semaphore_signal(go);
  dispatch_semaphore_wait(go, DISPATCH_TIME_FOREVER);
}

int main(void) {
  go = dispatch_semaphore_create(0);
  dispatch_queue_t q = dispatch_queue_create("org.tirol.r02.concurrent", DISPATCH_QUEUE_CONCURRENT);
  dispatch_group_t g = dispatch_group_create();
  for (int round = 0; round < 3; round++) {
    arrived = 0;
    for (int i = 0; i < NITEMS; i++) dispatch_group_async_f(g, q, 0, item);
    CHECK(dispatch_group_wait(g, DISPATCH_TIME_FOREVER) == 0);
    CHECK(ALOAD(&arrived) == NITEMS);
    printf("round %d: %d items ran together\n", round, NITEMS);
  }
  dispatch_release(g);
  dispatch_release(q);
  dispatch_release(go);
  PASS("dispatch_concur");
}
