#include "testlib.h"
int main(void) {
  dispatch_assert_queue(dispatch_queue_create("wrong", 0));
  CHECK(0);
}
