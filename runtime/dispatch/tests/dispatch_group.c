/* Groups: async, wait, enter/leave, notify, wait on an empty group. */
#include "testlib.h"

static long count;
static dispatch_semaphore_t done;
static long notified_count;

static void bump(void *ctxt) {
  (void)ctxt;
  AADD(&count, 1);
}
static void notified(void *ctxt) {
  notified_count = ALOAD((long *)ctxt);
  dispatch_semaphore_signal(done);
}
static void leave_later(void *ctxt) {
  AADD(&count, 1);
  dispatch_group_leave((dispatch_group_t)ctxt);
}

int main(void) {
  dispatch_group_t g = dispatch_group_create();
  done = dispatch_semaphore_create(0);
  CHECK(dispatch_group_wait(g, DISPATCH_TIME_NOW) == 0);
  dispatch_queue_t gq = dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_DEFAULT, 0);
  for (int i = 0; i < 100; i++) dispatch_group_async_f(g, gq, 0, bump);
  CHECK(dispatch_group_wait(g, DISPATCH_TIME_FOREVER) == 0);
  CHECK(ALOAD(&count) == 100);
  printf("async 100 ok\n");

  for (int i = 0; i < 10; i++) {
    dispatch_group_enter(g);
    dispatch_async_f(gq, g, leave_later);
  }
  dispatch_queue_t sq = dispatch_queue_create("org.tirol.r02.notify", 0);
  dispatch_group_notify_f(g, sq, &count, notified);
  CHECK(dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER) == 0);
  CHECK(notified_count == 110);
  CHECK(dispatch_group_wait(g, DISPATCH_TIME_NOW) == 0);
  printf("enter/leave 10 + notify ok\n");

  /* Notify on an already empty group runs right away. */
  dispatch_group_notify_f(g, sq, &count, notified);
  CHECK(dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER) == 0);
  printf("notify on empty group ok\n");

  /* A group still entered reports a timeout to a NOW wait. */
  dispatch_group_enter(g);
  CHECK(dispatch_group_wait(g, DISPATCH_TIME_NOW) != 0);
  dispatch_group_leave(g);
  CHECK(dispatch_group_wait(g, DISPATCH_TIME_NOW) == 0);
  printf("wait NOW ok\n");
  dispatch_release(sq);
  dispatch_release(g);
  dispatch_release(done);
  PASS("dispatch_group");
}
