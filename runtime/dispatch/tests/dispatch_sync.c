/* dispatch_sync: runs inline, waits behind earlier async items, nests across queues,
 * and sees queue-specific data. */
#include "testlib.h"

static int key_a, key_b;
static long counter;
static void slow_add(void *ctxt) {
  (void)ctxt;
  for (int i = 0; i < 1000; i++) AADD(&counter, 1);
}
static void *seen_a, *seen_b, *seen_inner_a;
static dispatch_queue_t qa, qb;
static void inner(void *ctxt) {
  (void)ctxt;
  seen_b = dispatch_get_specific(&key_b);
  seen_inner_a = dispatch_get_specific(&key_a);
}
static void outer(void *ctxt) {
  (void)ctxt;
  seen_a = dispatch_get_specific(&key_a);
  dispatch_sync_f(qb, 0, inner);
}

int main(void) {
  qa = dispatch_queue_create("org.tirol.r02.a", 0);
  qb = dispatch_queue_create("org.tirol.r02.b", 0);
  for (int i = 0; i < 20; i++) dispatch_async_f(qa, 0, slow_add);
  dispatch_sync_f(qa, 0, slow_add);
  CHECK(counter == 21000);
  printf("sync after 20 async ok\n");

  dispatch_queue_set_specific(qa, &key_a, (void *)0xa, 0);
  dispatch_queue_set_specific(qb, &key_b, (void *)0xb, 0);
  CHECK(dispatch_queue_get_specific(qa, &key_a) == (void *)0xa);
  CHECK(dispatch_get_specific(&key_a) == 0);
  dispatch_sync_f(qa, 0, outer);
  CHECK(seen_a == (void *)0xa);
  CHECK(seen_b == (void *)0xb);
  CHECK(seen_inner_a == 0);
  printf("nested sync + specifics ok\n");

  dispatch_queue_t cq = dispatch_queue_create("org.tirol.r02.c", DISPATCH_QUEUE_CONCURRENT);
  for (int i = 0; i < 10; i++) dispatch_sync_f(cq, 0, slow_add);
  CHECK(counter == 31000);
  printf("sync on concurrent ok\n");
  dispatch_release(qa);
  dispatch_release(qb);
  dispatch_release(cq);
  PASS("dispatch_sync");
}
