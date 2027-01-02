/* An unbalanced dispatch_group_leave is a client bug: libdispatch crashes the process
 * (Darwin: "BUG IN CLIENT OF LIBDISPATCH: Unbalanced call to dispatch_group_leave()"). */
#include "testlib.h"

int main(void) {
  dispatch_group_t g = dispatch_group_create();
  dispatch_group_enter(g);
  dispatch_group_leave(g);
  printf("balanced ok\n");
  dispatch_group_leave(g);
  printf("not reached\n");
  PASS("crash_group_leave");
}
