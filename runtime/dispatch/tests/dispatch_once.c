/* dispatch_once_f from many threads at once: the function runs exactly once and every
 * caller returns after it finished. */
#include "testlib.h"

static dispatch_once_t pred;
static long runs, done_flag, late;

static void init(void *ctxt) {
  (void)ctxt;
  AADD(&runs, 1);
  for (volatile int i = 0; i < 20000; i++) {
  }
  __atomic_store_n(&done_flag, 1, __ATOMIC_SEQ_CST);
}
static void caller(void *ctxt, size_t i) {
  (void)ctxt;
  (void)i;
  dispatch_once_f(&pred, 0, init);
  if (!ALOAD(&done_flag)) AADD(&late, 1);
}

int main(void) {
  dispatch_apply_f(64, dispatch_get_global_queue(0, 0), 0, caller);
  CHECK(runs == 1);
  CHECK(late == 0);
  printf("once from 64 iterations ok\n");
  PASS("dispatch_once");
}
