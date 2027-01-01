// Objective-C gives %@ its real argument type without linking a runtime.
#include "../oslog.h"
#include <stdio.h>

_Static_assert(sizeof(void *) == 8 && __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__,
               "L10 vectors require little-endian 64-bit pointers");

static void record(const char *format, uint8_t *bytes, size_t size) {
#ifdef DROP_PRIVATE
  // Leave the summary intact so only the private string descriptor differs.
  if (size >= 4 && bytes[2] == 0x21)
    bytes[2] &= ~1u;
#endif
  printf("%s\t%zu\t", format, size);
  for (size_t i = 0; i < size; ++i)
    printf("%02x", bytes[i]);
  putchar('\n');
}

#define VECTOR(fmt, ...)                                                       \
  do {                                                                         \
    uint8_t b[__builtin_os_log_format_buffer_size(fmt, __VA_ARGS__)] = {0};    \
    __builtin_os_log_format(b, fmt, __VA_ARGS__);                              \
    record(fmt, b, sizeof b);                                                  \
  } while (0)

int main(void) {
  // These synthetic pointer values are only packed, never dereferenced.
  VECTOR("%{public}s", (char *)0x1234);
  VECTOR("%{private}s", (char *)0x1234);
  VECTOR("%{public}s %{private}s", (char *)0x1234, (char *)0x5678);
  VECTOR("%f", 1.5f);
  VECTOR("%lf", -2.25);
  VECTOR("%@", (id)0x123456789abcdef0);
  VECTOR("%{bool}d", 1);
  VECTOR("%{errno}d", 2);
  VECTOR("%*d", -5, 42);
  VECTOR("%8.2f", 1.5);
  VECTOR("%*.*f", 7, 2, 1.5);
  VECTOR("%{public}.*s", 2, (char *)0x1234);
  VECTOR("%{private}.*s", 4, (char *)0x5678);
  VECTOR("%{private}.3s", (char *)0x1234);

  // Only pass real strings and a supported format to the CLI sink.
#define MESSAGE "visible=%{public}s hidden=%{private}s"
  char value[] = "orchid";
  uint8_t b[__builtin_os_log_format_buffer_size(MESSAGE, value, value)];
  __builtin_os_log_format(b, MESSAGE, value, value);
  os_log_t log = os_log_create("dev.tirol.l10", "format");
  return !log || tirol_emit(log, 0, MESSAGE, b, sizeof b) != OK;
}
