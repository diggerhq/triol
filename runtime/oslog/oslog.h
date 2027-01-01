#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
typedef struct log_handle *os_log_t;
typedef struct activity *os_activity_t;
typedef struct {
  uintptr_t opaque[2];
} scope_t;
extern struct log_handle _os_log_default, _os_log_disabled;
extern struct activity _os_activity_current, _os_activity_none;
os_log_t os_log_create(const char *, const char *);
bool os_log_type_enabled(os_log_t, uint8_t);
void _os_log_impl(void *, os_log_t, uint8_t, const char *, const uint8_t *,
                  uint32_t);
bool os_signpost_enabled(os_log_t);
uint64_t os_signpost_id_generate(os_log_t);
void _os_signpost_emit_with_name_impl(void *, os_log_t, uint8_t, uint64_t,
                                      const char *, const char *,
                                      const uint8_t *, uint32_t);
os_activity_t _os_activity_create(void *, const char *, os_activity_t,
                                  uint32_t);
void os_activity_scope_enter(os_activity_t, scope_t *);
void os_activity_scope_leave(scope_t *);

enum result { OK, MALFORMED, LIMIT, UNSUPPORTED, IO_ERROR };
struct line {
  char data[1024];
  size_t len;
};
enum result tirol_decode(struct line *, const char *, const uint8_t *,
                         uint32_t);
typedef int (*log_sink)(const char *, size_t);
void tirol_set_logd(log_sink);
enum result tirol_emit(os_log_t, uint8_t, const char *, const uint8_t *,
                       uint32_t);
