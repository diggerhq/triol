/* Semaphores: counting, try-wait with DISPATCH_TIME_NOW, producer/consumer across
 * workqueue threads, a semaphore used as a lock. */
#include "testlib.h"

#define N 200
static dispatch_semaphore_t items, lock;
static long produced, counter;

static void producer(void *ctxt) {
  (void)ctxt;
  for (int i = 0; i < N; i++) {
    AADD(&produced, 1);
    dispatch_semaphore_signal(items);
  }
}
static void locked_add(void *ctxt, size_t i) {
  (void)ctxt;
  (void)i;
  dispatch_semaphore_wait(lock, DISPATCH_TIME_FOREVER);
  long v = counter;
  counter = v + 1; /* not atomic: the semaphore is the lock */
  dispatch_semaphore_signal(lock);
}

int main(void) {
  dispatch_semaphore_t s = dispatch_semaphore_create(2);
  CHECK(dispatch_semaphore_wait(s, DISPATCH_TIME_NOW) == 0);
  CHECK(dispatch_semaphore_wait(s, DISPATCH_TIME_NOW) == 0);
  CHECK(dispatch_semaphore_wait(s, DISPATCH_TIME_NOW) != 0);
  dispatch_semaphore_signal(s);
  dispatch_semaphore_signal(s);
  printf("count 2 ok\n");

  items = dispatch_semaphore_create(0);
  dispatch_async_f(dispatch_get_global_queue(0, 0), 0, producer);
  for (int i = 0; i < N; i++) CHECK(dispatch_semaphore_wait(items, DISPATCH_TIME_FOREVER) == 0);
  CHECK(ALOAD(&produced) == N);
  CHECK(dispatch_semaphore_wait(items, DISPATCH_TIME_NOW) != 0);
  printf("producer/consumer %d ok\n", N);

  lock = dispatch_semaphore_create(1);
  dispatch_apply_f(500, dispatch_get_global_queue(0, 0), 0, locked_add);
  CHECK(counter == 500);
  printf("semaphore lock 500 ok\n");
  dispatch_release(s);
  dispatch_release(items);
  dispatch_release(lock);
  PASS("dispatch_sema");
}
