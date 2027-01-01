#include "oslog.h"
#include <assert.h>
#include <string.h>
#define FORMAT "n=%d %{private}s %{public}s %s %{private}d %%"
int main(void) {
  uint8_t b[64];
  __builtin_os_log_format(b, FORMAT, -42, (char *)1, "hello", (char *)1, 7);
  unsigned size = __builtin_os_log_format_buffer_size(FORMAT, -42, (char *)1,
                                                      "hello", (char *)1, 7);
  struct line l = {0};
  assert(tirol_decode(&l, FORMAT, b, size) == OK);
  assert(l.len == strlen("n=-42 <private> hello <private> <private> %"));
  assert(!memcmp(l.data, "n=-42 <private> hello <private> <private> %", l.len));
  l.len = 0;
  for (unsigned i = 0; i < size; i++)
    assert(tirol_decode(&l, FORMAT, b, i) == MALFORMED);
  b[8] = 0x22;
  assert(tirol_decode(&l, FORMAT, b, size) == MALFORMED && l.len == 0);
}
