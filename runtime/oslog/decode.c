#include "internal.h"
_Static_assert(sizeof(uintptr_t) == 8, "LP64 only");

bool append_char(struct line *out, char c) {
  if (out->len >= sizeof out->data)
    return false;
  out->data[out->len++] = c;
  return true;
}
bool append_string(struct line *out, const char *s) {
  while (*s)
    if (!append_char(out, *s++))
      return false;
  return true;
}
bool append_number(struct line *out, uint64_t n, unsigned base, bool upper) {
  char digits[20];
  unsigned count = 0;
  do {
    digits[count++] =
        (upper ? "0123456789ABCDEF" : "0123456789abcdef")[n % base];
    n /= base;
  } while (n);
  while (count)
    if (!append_char(out, digits[--count]))
      return false;
  return true;
}

static bool consume(const char **p, const char *match) {
  const char *s = *p;
  while (*match)
    if (*match++ != *s++)
      return false;
  *p = s;
  return true;
}

// Validate the whole layout before following any public string pointer.
// Caller owns stable, readable format, payload and referenced public strings.
static enum result walk(struct line *out, const char *f, const uint8_t *b,
                        uint32_t size) {
  unsigned count = 0, flags = 0, pos = 2;
  while (*f) {
    char c = *f++;
    if (c != '%' || consume(&f, "%")) {
      if (out && !append_char(out, c))
        return LIMIT;
      continue;
    }
    unsigned privacy = consume(&f, "{private}")  ? 1
                       : consume(&f, "{public}") ? 2
                                                 : 0;
    bool wide = consume(&f, "ll") || consume(&f, "l") || consume(&f, "z");
    c = *f++;
    bool str = c == 's' && !wide;
    bool sign = c == 'd' || c == 'i';
    bool hex = c == 'x' || c == 'X';
    if (!str && !sign && !hex && c != 'u')
      return UNSUPPORTED;
    unsigned width = wide || str ? 8 : 4;
    unsigned desc = (str ? 0x20 : 0) | privacy;
    if (size - pos < 2 + width || b[pos] != desc || b[pos + 1] != width)
      return MALFORMED;
    flags |= (str ? 2 : 0) | (privacy & 1);
    ++count;
    pos += 2;
    const uint8_t *value = b + pos;
    pos += width;
    if (!out)
      continue;
    if (privacy == 1 || (str && privacy != 2)) {
      if (!append_string(out, "<private>"))
        return LIMIT;
      continue;
    }
    uint64_t n = 0;
    for (unsigned i = 0; i < width; i++)
      n |= (uint64_t)value[i] << (8 * i);
    if (str) {
      if (!append_string(out, n ? (const char *)(uintptr_t)n : "(null)"))
        return LIMIT;
    } else {
      if (sign && (n >> (8 * width - 1))) {
        if (!append_char(out, '-'))
          return LIMIT;
        n = width == 4 ? (uint32_t)(0 - n) : 0 - n;
      }
      if (!append_number(out, n, hex ? 16 : 10, c == 'X'))
        return LIMIT;
    }
  }
  return pos == size && flags == b[0] && count == b[1] ? OK : MALFORMED;
}
enum result tirol_decode(struct line *out, const char *f, const uint8_t *b,
                         uint32_t size) {
  if (!f || !b || size < 2)
    return MALFORMED;
  if (size > 2552)
    return LIMIT;
  unsigned i = 0;
  while (i < 1024 && f[i])
    i++;
  if (i == 1024)
    return LIMIT;
  enum result r = walk(NULL, f, b, size);
  if (r != OK)
    return r;
  size_t start = out->len;
  r = walk(out, f, b, size);
  if (r != OK)
    out->len = start;
  return r;
}
