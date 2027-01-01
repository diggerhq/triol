#include "testlib.h"
struct timespec { long tv_sec, tv_nsec; };
static dispatch_queue_t queue;
static dispatch_source_t timer;
static dispatch_semaphore_t done;
static int runs;

static void fire(void *source) {
  dispatch_assert_queue(queue);
  CHECK(source == timer);
  runs++;
  dispatch_release(timer);
  dispatch_semaphore_signal(done);
}

static void schedule(dispatch_time_t start) {
  timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, queue);
  dispatch_source_set_timer(timer, start, DISPATCH_TIME_FOREVER, 10);
  dispatch_set_context(timer, timer);
  dispatch_source_set_event_handler_f(timer, fire);
  dispatch_activate(timer);
  CHECK(!dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER));
}

int main(void) {
  done = dispatch_semaphore_create(0);
  queue = dispatch_queue_create("timer", 0);
  struct timespec ts = {1, 500};
  CHECK(dispatch_walltime(&ts, -100) == -1000000400ull);
  CHECK(dispatch_walltime(0, 500) == dispatch_walltime(&ts, 0));
  schedule(dispatch_walltime(&ts, 0));
  CHECK(dispatch_walltime(0, 0) == -1000000500ull);
  schedule(24); /* 1 us at 24 MHz */
  CHECK(dispatch_walltime(0, 0) == -1000001000ull);
  schedule((1ull << 63) | 48);
  CHECK(dispatch_walltime(0, 0) == -1000002000ull);
  schedule(DISPATCH_TIME_NOW);
  CHECK(runs == 4);
  dispatch_release(queue);
  dispatch_release(done);
  PASS("dispatch_timer");
}
