#include "internal.h"

struct reader rd;

bool reader_open(const char *path) {
  rd.fd = __open_nocancel(path, 0 /* O_RDONLY */, 0);
  rd.start = rd.end = 0;
  rd.eof = rd.failed = false;
  return rd.fd >= 0;
}

char *reader_next(void) {
  for (;;) {
    unsigned n = 0;
    bool bad = false, any = false;
    for (;;) {
      if (rd.start == rd.end) {
        if (rd.eof)
          break;
        long got = __read_nocancel(rd.fd, rd.buf, sizeof rd.buf);
        if (got < 0 || got > (long)sizeof rd.buf)
          rd.failed = true;
        if (got <= 0 || rd.failed) {
          rd.eof = true;
          break;
        }
        rd.start = 0;
        rd.end = (unsigned)got;
      }
      char c = rd.buf[rd.start++];
      any = true;
      if (c == '\n')
        break;
      if (!c || n == sizeof rd.line - 1)
        bad = true;
      else
        rd.line[n++] = c;
    }
    if (!any || rd.failed)
      return NULL;
    if (bad)
      continue;
    rd.line[n] = 0;
    return rd.line;
  }
}

bool reader_close(void) {
  __close_nocancel(rd.fd);
  rd.fd = -1;
  return !rd.failed;
}

size_t str_len(const char *s) {
  size_t n = 0;
  while (s[n])
    n++;
  return n;
}
bool str_eq(const char *a, const char *b) {
  while (*a && *a == *b)
    a++, b++;
  return *a == *b;
}
static char lower(char c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
bool str_eq_nocase(const char *a, const char *b) {
  while (*a && lower(*a) == lower(*b))
    a++, b++;
  return lower(*a) == lower(*b);
}
void mem_copy(void *d, const void *s, size_t n) {
  volatile char *dp = d; // volatile: keep the compiler from emitting memcpy
  const char *sp = s;
  while (n--)
    *dp++ = *sp++;
}
void mem_zero(void *d, size_t n) {
  volatile char *dp = d;
  while (n--)
    *dp++ = 0;
}
bool str_copy(char *d, size_t cap, const char *s) {
  size_t n = str_len(s);
  if (n >= cap)
    return false;
  mem_copy(d, s, n + 1);
  return true;
}
bool parse_u32(const char *s, uint32_t *v) {
  uint64_t n = 0;
  if (!*s)
    return false;
  for (; *s; s++) {
    if (*s < '0' || *s > '9')
      return false;
    n = n * 10 + (unsigned)(*s - '0');
    if (n > 0xffffffffu)
      return false;
  }
  *v = (uint32_t)n;
  return true;
}
bool is_space(char c) { return c == ' ' || c == '\t' || c == '\r'; }
bool split(char *s, char sep, char **f, unsigned n) {
  unsigned i = 0;
  f[i++] = s;
  for (; *s; s++)
    if (*s == sep) {
      if (i == n)
        return false;
      *s = 0;
      f[i++] = s + 1;
    }
  return i == n;
}
unsigned tokens(char *s, char **out, unsigned max) {
  unsigned n = 0;
  for (;;) {
    while (is_space(*s))
      s++;
    if (!*s || *s == '#' || n == max)
      return n;
    out[n++] = s;
    while (*s && !is_space(*s) && *s != '#')
      s++;
    if (*s == '#') {
      *s = 0;
      return n;
    }
    if (*s)
      *s++ = 0;
  }
}

// Strict dotted quad as inet_pton: four decimal parts, no leading zeros.
bool parse_ipv4(const char *s, uint8_t out[4]) {
  for (unsigned part = 0; part < 4; part++) {
    unsigned v = 0, digits = 0;
    while (*s >= '0' && *s <= '9') {
      if (digits && v == 0)
        return false;
      v = v * 10 + (unsigned)(*s++ - '0');
      if (++digits > 3 || v > 255)
        return false;
    }
    if (!digits || (part < 3 ? *s++ != '.' : *s != 0))
      return false;
    out[part] = (uint8_t)v;
  }
  return true;
}

static int hex(char c) {
  if (c >= '0' && c <= '9')
    return c - '0';
  c = lower(c);
  return c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
}
// RFC 4291 text form with one optional "::" and an optional dotted-quad tail.
bool parse_ipv6(const char *s, uint8_t out[16]) {
  uint8_t w[16];
  int gap = -1;
  unsigned n = 0;
  if (s[0] == ':' && s[1] != ':')
    return false;
  if (s[0] == ':') {
    gap = 0;
    s += 2;
    if (!*s)
      goto done;
  }
  for (;;) {
    const char *start = s;
    unsigned v = 0, digits = 0;
    int d;
    while ((d = hex(*s)) >= 0) {
      v = v * 16 + (unsigned)d;
      if (++digits > 4)
        return false;
      s++;
    }
    if (*s == '.') {
      if (n > 12 || !parse_ipv4(start, w + n))
        return false;
      n += 4;
      break;
    }
    if (!digits || n > 14)
      return false;
    w[n++] = (uint8_t)(v >> 8);
    w[n++] = (uint8_t)v;
    if (!*s)
      break;
    if (*s++ != ':')
      return false;
    if (*s == ':') {
      if (gap >= 0)
        return false;
      gap = (int)n;
      if (!*++s)
        break;
    } else if (!*s)
      return false;
  }
done:
  if (gap < 0 ? n != 16 : n > 14)
    return false;
  mem_zero(out, 16);
  if (gap < 0)
    gap = (int)n;
  mem_copy(out, w, (size_t)gap);
  mem_copy(out + 16 - (n - (unsigned)gap), w + gap, n - (unsigned)gap);
  return true;
}
