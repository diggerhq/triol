#include "testlib.h"
int main(void) {
  dispatch_source_t s = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, 0);
  dispatch_source_set_timer(s, DISPATCH_TIME_NOW, DISPATCH_TIME_FOREVER, 0);
  dispatch_activate(s);
  CHECK(0);
}
