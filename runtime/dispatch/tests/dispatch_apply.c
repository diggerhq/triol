/* dispatch_apply on global, concurrent and serial queues, and nested. */
#include "testlib.h"

static long sum, hits[256];

static void add(void *ctxt, size_t i) {
  (void)ctxt;
  AADD(&sum, (long)i);
  AADD(&hits[i], 1);
}
static void inner(void *ctxt, size_t i) {
  (void)i;
  AADD((long *)ctxt, 1);
}
static long nested;
static void outer(void *ctxt, size_t i) {
  (void)ctxt;
  (void)i;
  dispatch_apply_f(8, dispatch_get_global_queue(0, 0), &nested, inner);
}

int main(void) {
  dispatch_apply_f(256, dispatch_get_global_queue(0, 0), 0, add);
  CHECK(sum == 255 * 256 / 2);
  for (int i = 0; i < 256; i++) CHECK(hits[i] == 1);
  printf("global 256 ok\n");

  sum = 0;
  dispatch_queue_t cq = dispatch_queue_create("org.tirol.r02.apply.c", DISPATCH_QUEUE_CONCURRENT);
  dispatch_apply_f(100, cq, 0, add);
  CHECK(sum == 99 * 100 / 2);
  printf("concurrent 100 ok\n");

  sum = 0;
  dispatch_queue_t sq = dispatch_queue_create("org.tirol.r02.apply.s", 0);
  dispatch_apply_f(50, sq, 0, add);
  CHECK(sum == 49 * 50 / 2);
  printf("serial 50 ok\n");

  dispatch_apply_f(8, DISPATCH_APPLY_AUTO, 0, outer);
  CHECK(nested == 64);
  printf("nested 8x8 ok\n");
  dispatch_release(cq);
  dispatch_release(sq);
  PASS("dispatch_apply");
}
