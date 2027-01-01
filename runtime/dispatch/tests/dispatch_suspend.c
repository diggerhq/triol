/* Suspend and resume: nothing runs on a suspended queue; everything runs in order after
 * resume. */
#include "testlib.h"

static int ran[50], n;
static void item(void *ctxt) { ran[n++] = (int)(long)ctxt; }
static void nothing(void *ctxt) { (void)ctxt; }
static void spin(void *ctxt, size_t i) {
  (void)ctxt;
  (void)i;
}

int main(void) {
  dispatch_queue_t q = dispatch_queue_create("org.tirol.r02.suspend", 0);
  dispatch_suspend(q);
  dispatch_suspend(q);
  for (long i = 0; i < 50; i++) dispatch_async_f(q, (void *)i, item);
  /* Give the workqueue every chance to run something: a full apply round. */
  dispatch_apply_f(16, dispatch_get_global_queue(0, 0), 0, spin);
  CHECK(n == 0);
  dispatch_resume(q);
  dispatch_apply_f(16, dispatch_get_global_queue(0, 0), 0, spin);
  CHECK(n == 0); /* still suspended once */
  printf("suspended twice: nothing ran\n");
  dispatch_resume(q);
  dispatch_sync_f(q, 0, nothing);
  CHECK(n == 50);
  for (int i = 0; i < 50; i++) CHECK(ran[i] == i);
  printf("resumed: 50 ran in order\n");
  dispatch_release(q);
  PASS("dispatch_suspend");
}
