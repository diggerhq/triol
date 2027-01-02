// SPDX-License-Identifier: Apache-2.0
#import <dispatch/dispatch.h>
#include <unistd.h>
extern void _dispatch_main_queue_callback_4CF(void *);
#define MARK(s) write(2, s "\n", sizeof(s))
extern int queueProbe(dispatch_semaphore_t, void (*)(void));
static void drain(void) { _dispatch_main_queue_callback_4CF(NULL); }
int main(void) {
  MARK("start");
  dispatch_semaphore_t gate = dispatch_semaphore_create(0);
  if (!gate || !dispatch_semaphore_wait(gate, DISPATCH_TIME_NOW))
    return 1;
  if (dispatch_semaphore_signal(gate) ||
      dispatch_semaphore_wait(gate, DISPATCH_TIME_NOW))
    return 2;
  MARK("semaphore");
  dispatch_time_t now = dispatch_time(DISPATCH_TIME_NOW, 0);
  if (!now || dispatch_time(now, 1000000) <= now)
    return 3;
  MARK("time");
  __block int hits = 0;
  dispatch_async(dispatch_get_main_queue(), ^{
    hits++;
    dispatch_semaphore_signal(gate);
  });
  if (hits)
    return 4;
  MARK("enqueued");
  _dispatch_main_queue_callback_4CF(NULL);
  if (hits != 1 || dispatch_semaphore_wait(gate, DISPATCH_TIME_NOW))
    return 5;
  MARK("drained");
  int result = queueProbe(gate, drain);
  if (result != 37)
    return result;
  MARK("swift passed");
#ifdef TIMED
  dispatch_time_t deadline = dispatch_time(DISPATCH_TIME_NOW, 5000000);
  if (!dispatch_semaphore_wait(gate, deadline))
    return 21;
  if (dispatch_time(DISPATCH_TIME_NOW, 0) < deadline)
    return 22;
  MARK("timeout passed");
#endif
#ifdef FUTURE
  dispatch_time_t start = dispatch_time(DISPATCH_TIME_NOW, 0);
  dispatch_time_t due = dispatch_time(start, 10000000);
  dispatch_time_t limit = dispatch_time(start, 200000000);
  __block dispatch_time_t fired = 0;
  dispatch_after(due, dispatch_get_main_queue(), ^{
    fired = dispatch_time(DISPATCH_TIME_NOW, 0);
  });
  MARK("timer enqueued");
  while (!fired && dispatch_time(DISPATCH_TIME_NOW, 0) < limit)
    drain();
  if (!fired || fired < due)
    return 23;
  MARK("timer passed");
#endif
  dispatch_release(gate);
  return result;
}
