/* The main queue: items submitted before and during dispatch_main run on the main
 * thread, serially and in order; the last one exits the process. */
#include "testlib.h"

static int order[30], n;
static void *main_tsd;

static void *tsd(void) {
  void *v;
  __asm__ volatile("mrs %0, tpidrro_el0" : "=r"(v));
  return v;
}
static void on_main(void *ctxt) {
  CHECK(tsd() == main_tsd);
  order[n++] = (int)(long)ctxt;
}
static void finish(void *ctxt) {
  (void)ctxt;
  CHECK(tsd() == main_tsd);
  CHECK(n == 30);
  for (int i = 0; i < 10; i++) CHECK(order[i] == i);
  int from_worker = 0;
  for (int i = 10; i < 30; i++) from_worker += order[i] >= 100;
  CHECK(from_worker == 20);
  printf("30 items on the main thread ok\n");
  PASS("dispatch_main");
}
static void from_worker(void *ctxt) {
  long base = (long)ctxt;
  for (long i = 0; i < 10; i++) dispatch_async_f(dispatch_get_main_queue(), (void *)(base + i), on_main);
}
static dispatch_group_t g;
static void then_finish(void *ctxt) {
  (void)ctxt;
  dispatch_group_notify_f(g, dispatch_get_main_queue(), 0, finish);
}

int main(void) {
  main_tsd = tsd();
  for (long i = 0; i < 10; i++) dispatch_async_f(dispatch_get_main_queue(), (void *)i, on_main);
  g = dispatch_group_create();
  dispatch_group_async_f(g, dispatch_get_global_queue(0, 0), (void *)100, from_worker);
  dispatch_group_async_f(g, dispatch_get_global_queue(0, 0), (void *)200, from_worker);
  dispatch_async_f(dispatch_get_main_queue(), 0, then_finish);
  dispatch_main();
}
