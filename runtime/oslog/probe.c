// Same call site for a future authorized Mac capture and guest replay.
#include "oslog.h"
#define MESSAGE "items=%{public}d key=%{private}s"
int main(void) {
  os_log_t log = os_log_create("dev.tirol.l10", "probe");
  if (!log)
    return 1;
  uint8_t bytes[__builtin_os_log_format_buffer_size(MESSAGE, 42, "canary")];
  __builtin_os_log_format(bytes, MESSAGE, 42, "canary");
  const uint8_t types[] = {0, 1, 2, 16, 17};
  extern const char _mh_execute_header;
  static const char format[]
#ifdef __APPLE__
      __attribute__((section("__TEXT,__oslogstring,cstring_literals")))
#endif
      = MESSAGE;
  for (unsigned i = 0; i < sizeof types; i++)
    if (os_log_type_enabled(log, types[i]))
      _os_log_impl((void *)&_mh_execute_header, log, types[i], format, bytes,
                   sizeof bytes);
  return 0;
}
