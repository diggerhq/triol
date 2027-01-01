/* dispatch_after needs a clock and timers (K04): R02 traps it as UNSUPPORTED. */
#include "testlib.h"

static void never(void *ctxt) { (void)ctxt; }

int main(void) {
  printf("before\n");
  dispatch_after_f(dispatch_time(DISPATCH_TIME_NOW, 0), dispatch_get_global_queue(0, 0), 0, never);
  printf("not reached\n");
  PASS("unsupported_after");
}
