#include "internal.h"
extern long write(int, const void *, size_t);
struct log_handle {
  char subsystem[128], category[128];
};
struct activity {
  char name[128];
  os_activity_t parent;
};
struct log_handle _os_log_default = {"default", "default"}, _os_log_disabled;
struct activity _os_activity_none = {"none", NULL}, _os_activity_current;
static struct log_handle logs[64];
static struct activity activities[64];
static unsigned log_count, activity_count;
static uint64_t sequence;
static log_sink sink;

// Single-threaded CLI profile. Scope storage belongs to the caller until leave.
static os_activity_t current = &_os_activity_none;
static scope_t *top;
static _Noreturn void unsupported(void) {
#if defined(__arm64__) && defined(__APPLE__)
  __asm__ volatile("mov x16, #10\n brk #0x4c05" ::: "x16", "memory");
#endif
  __builtin_trap();
}
static bool label(char dest[128], const char *src) {
  if (!src)
    return false;
  for (unsigned i = 0; i < 128; i++) {
    char c = src[i];
    if (c && ((unsigned char)c < 32 || c == '|' || c == 127))
      return false;
    dest[i] = c;
    if (!c)
      return true;
  }
  return false;
}
// Stored labels are immutable and always terminated within 128 bytes.
static bool same_label(const char *stored, const char *input) {
  while (*stored && *stored == *input) {
    ++stored;
    ++input;
  }
  return *stored == *input;
}
os_log_t os_log_create(const char *subsystem, const char *category) {
  if (!subsystem || !category)
    return NULL;
  for (unsigned i = 0; i < log_count; ++i)
    if (same_label(logs[i].subsystem, subsystem) &&
        same_label(logs[i].category, category))
      return &logs[i];
  if (log_count == 64)
    return NULL;
  os_log_t h = &logs[log_count];
  if (!label(h->subsystem, subsystem) || !label(h->category, category))
    return NULL;
  log_count++;
  return h;
}
static const char *level(uint8_t type) {
  switch (type) {
  case 0:
    return "default";
  case 1:
    return "info";
  case 2:
    return "debug";
  case 16:
    return "error";
  case 17:
    return "fault";
  default:
    return NULL;
  }
}
bool os_log_type_enabled(os_log_t h, uint8_t type) {
  return h && h != &_os_log_disabled && level(type);
}
void tirol_set_logd(log_sink fn) { sink = fn; }
static enum result deliver(struct line *l) {
  for (size_t i = 0; i < l->len; i++)
    if (l->data[i] == '\r' || l->data[i] == '\n')
      l->data[i] = ' ';
  if (!append_char(l, '\n'))
    return LIMIT;
  if (sink)
    return sink(l->data, l->len) == 0 ? OK : IO_ERROR;
  size_t n = 0;
  while (n < l->len) {
    long written = write(2, l->data + n, l->len - n);
    if (written <= 0)
      return IO_ERROR;
    n += (size_t)written;
  }
  return OK;
}
static enum result emit(os_log_t h, const char *kind, uint64_t id,
                        const char *name, const char *fmt, const uint8_t *buf,
                        uint32_t len) {
  if (!h || h == &_os_log_disabled || !kind)
    return UNSUPPORTED;
  struct line l;
  l.len = 0;
  const char *fields[] = {"v=0", kind, h->subsystem, h->category,
                          current->name};
  for (unsigned i = 0; i < 5; i++)
    if (!append_string(&l, fields[i]) || !append_char(&l, '|'))
      return LIMIT;
  if (name) {
    char checked[128];
    if (!label(checked, name))
      return MALFORMED;
    if (!append_number(&l, id, 10, false) || !append_char(&l, '|') ||
        !append_string(&l, checked) || !append_char(&l, '|'))
      return LIMIT;
  }
  enum result r = tirol_decode(&l, fmt, buf, len);
  return r == OK ? deliver(&l) : r;
}
enum result tirol_emit(os_log_t h, uint8_t type, const char *fmt,
                       const uint8_t *buf, uint32_t len) {
  return emit(h, level(type), 0, NULL, fmt, buf, len);
}
void _os_log_impl(void *dso, os_log_t h, uint8_t t, const char *fmt,
                  const uint8_t *b, uint32_t n) {
  (void)dso;
  if (h != &_os_log_disabled && tirol_emit(h, t, fmt, b, n) == UNSUPPORTED)
    unsupported();
}
bool os_signpost_enabled(os_log_t h) { return os_log_type_enabled(h, 0); }
uint64_t os_signpost_id_generate(os_log_t h) {
  return os_signpost_enabled(h) ? ++sequence : 0;
}
void _os_signpost_emit_with_name_impl(void *dso, os_log_t h, uint8_t type,
                                      uint64_t id, const char *name,
                                      const char *fmt, const uint8_t *b,
                                      uint32_t n) {
  (void)dso;
  if (!os_signpost_enabled(h) || !id || id == UINT64_MAX)
    return;
  const char *kind = type == 0   ? "event"
                     : type == 1 ? "begin"
                     : type == 2 ? "end"
                                 : NULL;
  static const uint8_t empty[2] = {0};
  if (!fmt && !b && !n) {
    fmt = "";
    b = empty;
    n = 2;
  }
  if (!name || emit(h, kind, id, name, fmt, b, n) == UNSUPPORTED)
    unsupported();
}
os_activity_t _os_activity_create(void *dso, const char *name,
                                  os_activity_t parent, uint32_t flags) {
  (void)dso;
  if (flags)
    unsupported();
  if (activity_count == 64)
    return NULL;
  os_activity_t a = &activities[activity_count];
  if (!label(a->name, name))
    return NULL;
  a->parent = parent == &_os_activity_current ? current : parent;
  activity_count++;
  return a;
}
void os_activity_scope_enter(os_activity_t a, scope_t *s) {
  if (!s || !a)
    unsupported();
  s->opaque[0] = (uintptr_t)current;
  s->opaque[1] = (uintptr_t)top;
  top = s;
  if (a != &_os_activity_current)
    current = a;
}
void os_activity_scope_leave(scope_t *s) {
  if (!s || top != s)
    unsupported();
  current = (os_activity_t)s->opaque[0];
  top = (scope_t *)s->opaque[1];
}

// Keep unsupported variadic and block APIs distinguishable from disabled logs.
_Noreturn void os_log_with_type(os_log_t h, uint8_t t, const char *fmt, ...) {
  (void)h;
  (void)t;
  (void)fmt;
  unsupported();
}
_Noreturn void os_activity_apply(os_activity_t a, void *block) {
  (void)a;
  (void)block;
  unsupported();
}
