/* The block entry points, with captured and __block variables. */
#include "testlib.h"

int main(void) {
  __block long total = 0;
  long add = 3;
  dispatch_queue_t q = dispatch_queue_create("org.tirol.r02.blocks", 0);
  for (int i = 0; i < 10; i++) dispatch_async(q, ^{ total += add + i; });
  dispatch_sync(q, ^{ total += 1000; });
  CHECK(total == 1000 + 30 + 45);
  printf("async/sync blocks ok\n");

  __block long sum = 0;
  dispatch_apply(100, dispatch_get_global_queue(0, 0), ^(size_t i) { AADD(&sum, (long)i); });
  CHECK(sum == 4950);
  printf("apply block ok\n");

  static dispatch_once_t once;
  __block int runs = 0;
  for (int i = 0; i < 5; i++) dispatch_once(&once, ^{ runs++; });
  CHECK(runs == 1);
  printf("once block ok\n");

  dispatch_group_t g = dispatch_group_create();
  dispatch_semaphore_t s = dispatch_semaphore_create(0);
  __block long hits = 0;
  for (int i = 0; i < 20; i++) dispatch_group_async(g, dispatch_get_global_queue(0, 0), ^{ AADD(&hits, 1); });
  dispatch_group_notify(g, q, ^{
    CHECK(ALOAD(&hits) == 20);
    dispatch_semaphore_signal(s);
  });
  dispatch_semaphore_wait(s, DISPATCH_TIME_FOREVER);
  printf("group blocks ok\n");

  dispatch_queue_t cq = dispatch_queue_create("org.tirol.r02.blocks.c", DISPATCH_QUEUE_CONCURRENT);
  __block long v = 0;
  dispatch_barrier_async(cq, ^{ v = 1; });
  dispatch_barrier_sync(cq, ^{ v *= 2; });
  CHECK(v == 2);
  printf("barrier blocks ok\n");
  dispatch_release(cq);
  dispatch_release(g);
  dispatch_release(s);
  dispatch_release(q);
  PASS("dispatch_blocks");
}
