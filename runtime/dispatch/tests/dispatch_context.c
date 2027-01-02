/* Context and finalizers: the finalizer gets the context after the last release. */
#include "testlib.h"

static dispatch_semaphore_t done;
static long finalized;
static void fin(void *ctxt) {
  finalized = (long)ctxt;
  dispatch_semaphore_signal(done);
}
static void nothing(void *ctxt) { (void)ctxt; }

int main(void) {
  done = dispatch_semaphore_create(0);
  dispatch_queue_t q = dispatch_queue_create("org.tirol.r02.ctx", 0);
  dispatch_set_context(q, (void *)0x5202);
  CHECK(dispatch_get_context(q) == (void *)0x5202);
  dispatch_set_finalizer_f(q, fin);
  dispatch_retain(q);
  dispatch_async_f(q, 0, nothing);
  dispatch_release(q);
  dispatch_sync_f(q, 0, nothing);
  CHECK(finalized == 0);
  dispatch_release(q);
  CHECK(dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER) == 0);
  CHECK(finalized == 0x5202);
  printf("queue finalizer ok\n");

  dispatch_group_t g = dispatch_group_create();
  dispatch_set_context(g, (void *)7);
  dispatch_set_finalizer_f(g, fin);
  dispatch_release(g);
  CHECK(dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER) == 0);
  CHECK(finalized == 7);
  printf("group finalizer ok\n");
  dispatch_release(done);
  PASS("dispatch_context");
}
