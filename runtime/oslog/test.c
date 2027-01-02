#include "oslog.h"
#include <assert.h>
#include <string.h>
#define FORMAT "n=%d %{private}s %{public}s %s %{private}d %%"
const char _mh_execute_header = 0;
int run_probe(void);
static const char *expected;
static int capture(const char *line, size_t len) {
  assert(expected && strlen(expected) == len && !memcmp(line, expected, len));
  expected = NULL;
  return 0;
}
static int fail(const char *line, size_t len) {
  (void)line;
  (void)len;
  return -1;
}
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
  assert(run_probe() == 0);
  os_log_t h = os_log_create("sub", "cat");
  assert(h && !os_log_create("evil|name", "bad"));
  assert(!os_log_create(NULL, "cat") && !os_log_create("sub", NULL));
  for (unsigned i = 0; i < 100; ++i)
    assert(os_log_create("sub", "cat") == h);
  assert(os_log_create("sub", "category") != h);
  assert(os_log_create("subs", "cat") != h);
  assert(!os_log_type_enabled(&_os_log_disabled, 0));
  tirol_set_logd(capture);
  _os_log_impl(NULL, h, 0, FORMAT, b, size);
  b[8] = 0x21;
  for (unsigned i = 0; i < 2; i++) {
    b[i] ^= 1;
    assert(tirol_emit(h, 0, FORMAT, b, size) == MALFORMED);
    b[i] ^= 1;
  }
  b[3] = 8;
  assert(tirol_emit(h, 0, FORMAT, b, size) == MALFORMED);
  b[3] = 4;
  assert(tirol_emit(h, 0, FORMAT, b, size + 1) == MALFORMED);
  assert(tirol_emit(h, 0, "%f", b, size) == UNSUPPORTED);
  assert(tirol_emit(h, 3, FORMAT, b, size) == UNSUPPORTED);
  scope_t outer, inner;
  os_activity_scope_enter(
      _os_activity_create(NULL, "load", &_os_activity_none, 0), &outer);
  uint64_t id = os_signpost_id_generate(h);
  assert(id == 1 && os_signpost_id_generate(h) != id);
  expected = "v=0|begin|sub|cat|load|1|disk|\n";
  _os_signpost_emit_with_name_impl(NULL, h, 1, id, "disk", NULL, NULL, 0);
  assert(!expected);
  os_activity_scope_enter(
      _os_activity_create(NULL, "read", &_os_activity_current, 0), &inner);
  expected =
      "v=0|info|sub|cat|read|n=-42 <private> hello <private> <private> %\n";
  _os_log_impl(NULL, h, 1, FORMAT, b, size);
  assert(!expected);
  os_activity_scope_leave(&inner);
  expected = "v=0|end|sub|cat|load|1|disk|\n";
  _os_signpost_emit_with_name_impl(NULL, h, 2, id, "disk", NULL, NULL, 0);
  assert(!expected);
  os_activity_scope_leave(&outer);
  const uint8_t empty[] = {0, 0};
  expected = "v=0|event|sub|cat|none|1|disk|a b\n";
  _os_signpost_emit_with_name_impl(NULL, h, 0, id, "disk", "a\nb", empty, 2);
  assert(!expected);
  char longstr[1025];
  memset(longstr, 'x', 1024);
  longstr[1024] = 0;
  assert(tirol_emit(h, 0, longstr, empty, 2) == LIMIT);
  __builtin_os_log_format(b, "%lld %X %zu", -9223372036854775807LL - 1, 0xbad,
                          (size_t)17);
  expected = "v=0|fault|sub|cat|none|-9223372036854775808 BAD 17\n";
  assert(tirol_emit(h, 17, "%lld %X %zu", b, 28) == OK && !expected);
  tirol_set_logd(fail);
  assert(tirol_emit(h, 0, "", empty, 2) == IO_ERROR);
}
