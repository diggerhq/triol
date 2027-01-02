/* Barriers on a concurrent queue: a barrier runs alone, after everything before it and
 * before everything after it. The guest switches threads only at a call, so readers
 * and writers yield inside their windows: a barrier that starts while readers run, or
 * a reader that starts during a barrier, is then observed (tools/run.py
 * --mutant no-barrier-wait must fail this test). */
#include "testlib.h"

#define YIELDS 4
static long running, max_running, in_barrier, violations, phase_errors;
static long phase;

static void reader(void *ctxt) {
  long want = (long)ctxt;
  long r = AADD(&running, 1);
  long m = ALOAD(&max_running);
  while (r > m && !__atomic_compare_exchange_n(&max_running, &m, r, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)) {
  }
  for (int i = 0; i < YIELDS; i++) {
    if (ALOAD(&in_barrier)) AADD(&violations, 1);
    if (ALOAD(&phase) != want) AADD(&phase_errors, 1);
    sched_yield();
  }
  if (ALOAD(&in_barrier)) AADD(&violations, 1);
  if (ALOAD(&phase) != want) AADD(&phase_errors, 1);
  AADD(&running, -1);
}
static void writer(void *ctxt) {
  (void)ctxt;
  AADD(&in_barrier, 1);
  for (int i = 0; i < YIELDS; i++) {
    if (ALOAD(&running) != 0) AADD(&violations, 1);
    sched_yield();
  }
  if (ALOAD(&running) != 0) AADD(&violations, 1);
  AADD(&phase, 1);
  AADD(&in_barrier, -1);
}

int main(void) {
  dispatch_queue_t q = dispatch_queue_create("org.tirol.r02.barrier", DISPATCH_QUEUE_CONCURRENT);
  for (long p = 0; p < 10; p++) {
    for (int i = 0; i < 20; i++) dispatch_async_f(q, (void *)p, reader);
    dispatch_barrier_async_f(q, 0, writer);
  }
  dispatch_barrier_sync_f(q, 0, writer);
  CHECK(violations == 0);
  CHECK(phase_errors == 0);
  CHECK(phase == 11);
  CHECK(max_running > 1);
  printf("10 phases x 20 readers, barriers exclusive ok\n");
  dispatch_release(q);
  PASS("dispatch_barrier");
}
