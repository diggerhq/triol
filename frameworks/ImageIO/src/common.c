/* Tirol ImageIO (Q04): buffers, bitmaps, property helpers, keys, T0 reporting. Original. */
#include "iio.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---- T0 UNSUPPORTED */
static TirolImageIOUnsupportedHook hook;
void TirolImageIOSetUnsupportedHook(TirolImageIOUnsupportedHook h) { hook = h; }
void iio_unsupported(const char *what) {
  if (hook) { hook(what); return; }
  const char *l = getenv("TIROL_LAUNCH");
  fprintf(stderr, "T0 UNSUPPORTED %s %s\n", l && *l ? l : "1", what);
}

/* ---- buffers */
void iio_buf_put(iio_buf *b, const void *d, size_t n) {
  if (b->oom || !n) return;
  if (n > SIZE_MAX - b->n) { b->oom = true; return; }
  if (b->n + n > b->cap) {
    size_t c = b->cap ? b->cap : 256;
    while (c < b->n + n) { if (c > SIZE_MAX / 2) { b->oom = true; return; } c *= 2; }
    uint8_t *q = realloc(b->p, c);
    if (!q) { b->oom = true; return; }
    b->p = q; b->cap = c;
  }
  memcpy(b->p + b->n, d, n); b->n += n;
}
void iio_buf_u8(iio_buf *b, uint8_t v) { iio_buf_put(b, &v, 1); }
void iio_buf_be16(iio_buf *b, uint16_t v) { uint8_t t[2] = {(uint8_t)(v >> 8), (uint8_t)v}; iio_buf_put(b, t, 2); }
void iio_buf_be32(iio_buf *b, uint32_t v) { uint8_t t[4] = {(uint8_t)(v >> 24), (uint8_t)(v >> 16), (uint8_t)(v >> 8), (uint8_t)v}; iio_buf_put(b, t, 4); }
void iio_buf_le16(iio_buf *b, uint16_t v) { uint8_t t[2] = {(uint8_t)v, (uint8_t)(v >> 8)}; iio_buf_put(b, t, 2); }
void iio_buf_le32(iio_buf *b, uint32_t v) { uint8_t t[4] = {(uint8_t)v, (uint8_t)(v >> 8), (uint8_t)(v >> 16), (uint8_t)(v >> 24)}; iio_buf_put(b, t, 4); }
void iio_buf_free(iio_buf *b) { free(b->p); memset(b, 0, sizeof *b); }

/* ---- bitmaps. Dimensions are capped so w*h*4 cannot overflow and a hostile header
 * cannot ask for more than 256 Mi pixels. */
#define IIO_MAX_PIXELS (1u << 28)
bool iio_bitmap_alloc(iio_bitmap *b, uint32_t w, uint32_t h, bool gray) {
  memset(b, 0, sizeof *b);
  if (!w || !h || (uint64_t)w * h > IIO_MAX_PIXELS) return false;
  b->px = calloc((size_t)w * h, gray ? 1 : 4);
  if (!b->px) return false;
  b->w = w; b->h = h; b->gray = gray;
  return true;
}
void iio_bitmap_free(iio_bitmap *b) { free(b->px); memset(b, 0, sizeof *b); }
bool iio_bitmap_to_rgba(iio_bitmap *b) {
  if (!b->gray) return true;
  size_t n = (size_t)b->w * b->h;
  uint8_t *q = malloc(n * 4);
  if (!q) return false;
  for (size_t i = 0; i < n; i++) { q[4 * i] = q[4 * i + 1] = q[4 * i + 2] = b->px[i]; q[4 * i + 3] = 255; }
  free(b->px); b->px = q; b->gray = false; b->alpha = false;
  return true;
}

/* EXIF orientation applied to stored pixels: the result is what a viewer shows. */
bool iio_bitmap_orient(iio_bitmap *b, int o) {
  if (o <= 1 || o > 8) return true;
  size_t bpp = b->gray ? 1 : 4;
  bool swap = o >= 5;
  uint32_t W = swap ? b->h : b->w, H = swap ? b->w : b->h;
  uint8_t *q = malloc((size_t)W * H * bpp);
  if (!q) return false;
  for (uint32_t y = 0; y < H; y++)
    for (uint32_t x = 0; x < W; x++) {
      uint32_t sx, sy; /* source pixel for destination (x, y) */
      switch (o) {
      case 2: sx = b->w - 1 - x; sy = y; break;
      case 3: sx = b->w - 1 - x; sy = b->h - 1 - y; break;
      case 4: sx = x; sy = b->h - 1 - y; break;
      case 5: sx = y; sy = x; break;
      case 6: sx = y; sy = b->h - 1 - x; break;
      case 7: sx = b->w - 1 - y; sy = b->h - 1 - x; break;
      default: sx = b->w - 1 - y; sy = x; break; /* 8 */
      }
      memcpy(q + ((size_t)y * W + x) * bpp, b->px + ((size_t)sy * b->w + sx) * bpp, bpp);
    }
  free(b->px); b->px = q; b->w = W; b->h = H;
  return true;
}

/* Area-average downscale so the longer side is at most max_side (never upscales).
 * Alpha-weighted for RGBA so transparent pixels do not bleed colour. */
bool iio_bitmap_downscale(iio_bitmap *b, uint32_t max_side) {
  uint32_t longer = b->w > b->h ? b->w : b->h;
  if (!max_side || longer <= max_side) return true;
  uint32_t W = (uint32_t)(((uint64_t)b->w * max_side + longer / 2) / longer);
  uint32_t H = (uint32_t)(((uint64_t)b->h * max_side + longer / 2) / longer);
  if (!W) W = 1;
  if (!H) H = 1;
  size_t bpp = b->gray ? 1 : 4;
  uint8_t *q = malloc((size_t)W * H * bpp);
  if (!q) return false;
  for (uint32_t y = 0; y < H; y++) {
    uint32_t y0 = (uint32_t)((uint64_t)y * b->h / H), y1 = (uint32_t)((uint64_t)(y + 1) * b->h / H);
    for (uint32_t x = 0; x < W; x++) {
      uint32_t x0 = (uint32_t)((uint64_t)x * b->w / W), x1 = (uint32_t)((uint64_t)(x + 1) * b->w / W);
      uint64_t acc[4] = {0}, cnt = 0, wsum = 0;
      for (uint32_t sy = y0; sy < y1; sy++)
        for (uint32_t sx = x0; sx < x1; sx++) {
          const uint8_t *s = b->px + ((size_t)sy * b->w + sx) * bpp;
          cnt++;
          if (b->gray) { acc[0] += s[0]; continue; }
          acc[0] += (uint64_t)s[0] * s[3]; acc[1] += (uint64_t)s[1] * s[3]; acc[2] += (uint64_t)s[2] * s[3];
          acc[3] += s[3]; wsum += s[3];
        }
      uint8_t *d = q + ((size_t)y * W + x) * bpp;
      if (b->gray) { d[0] = (uint8_t)((acc[0] + cnt / 2) / cnt); continue; }
      for (int c = 0; c < 3; c++) d[c] = wsum ? (uint8_t)((acc[c] + wsum / 2) / wsum) : 0;
      d[3] = (uint8_t)((acc[3] + cnt / 2) / cnt);
    }
  }
  free(b->px); b->px = q; b->w = W; b->h = H;
  return true;
}

/* ---- properties */
void iio_set_int(CFMutableDictionaryRef d, CFStringRef k, long long v) {
  CFNumberRef n = CFNumberCreate(NULL, kCFNumberSInt64Type, &v); CFDictionarySetValue(d, k, n); CFRelease(n);
}
void iio_set_double(CFMutableDictionaryRef d, CFStringRef k, double v) {
  CFNumberRef n = CFNumberCreate(NULL, kCFNumberDoubleType, &v); CFDictionarySetValue(d, k, n); CFRelease(n);
}
void iio_set_bool(CFMutableDictionaryRef d, CFStringRef k, bool v) {
  CFDictionarySetValue(d, k, v ? kCFBooleanTrue : kCFBooleanFalse);
}
void iio_set_str(CFMutableDictionaryRef d, CFStringRef k, const char *s, size_t n) {
  while (n && (s[n - 1] == 0 || s[n - 1] == ' ')) n--; /* EXIF ASCII is NUL-terminated, often padded */
  for (size_t i = 0; i < n; i++) if (!s[i]) { n = i; break; }
  CFStringRef v = CFStringCreateWithBytes(NULL, (const UInt8 *)s, (CFIndex)n, kCFStringEncodingUTF8, 0);
  if (v) { CFDictionarySetValue(d, k, v); CFRelease(v); }
}
CFMutableDictionaryRef iio_sub(CFMutableDictionaryRef d, CFStringRef k) {
  CFMutableDictionaryRef s = (CFMutableDictionaryRef)CFDictionaryGetValue(d, k);
  if (s) return s;
  s = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  CFDictionarySetValue(d, k, s); CFRelease(s);
  return s;
}
void iio_set_basic(CFMutableDictionaryRef d, uint32_t w, uint32_t h, int depth, bool gray, bool alpha, bool indexed) {
  iio_set_int(d, kCGImagePropertyPixelWidth, w);
  iio_set_int(d, kCGImagePropertyPixelHeight, h);
  iio_set_int(d, kCGImagePropertyDepth, depth);
  CFDictionarySetValue(d, kCGImagePropertyColorModel, gray ? kCGImagePropertyColorModelGray : kCGImagePropertyColorModelRGB);
  if (alpha) iio_set_bool(d, kCGImagePropertyHasAlpha, true);
  if (indexed) iio_set_bool(d, kCGImagePropertyIsIndexed, true);
}
static CFTypeRef get(CFDictionaryRef d, CFStringRef k) { return d ? CFDictionaryGetValue(d, k) : NULL; }
bool iio_get_int(CFDictionaryRef d, CFStringRef k, long long *v) {
  CFTypeRef o = get(d, k);
  if (!o) return false;
  if (CFGetTypeID(o) == CFBooleanGetTypeID()) { *v = CFBooleanGetValue(o); return true; }
  if (CFGetTypeID(o) != CFNumberGetTypeID()) return false;
  int64_t x; CFNumberGetValue(o, kCFNumberSInt64Type, &x); *v = x; return true;
}
bool iio_get_double(CFDictionaryRef d, CFStringRef k, double *v) {
  CFTypeRef o = get(d, k);
  if (!o || CFGetTypeID(o) != CFNumberGetTypeID()) return false;
  return CFNumberGetValue(o, kCFNumberDoubleType, v);
}
bool iio_get_bool(CFDictionaryRef d, CFStringRef k, bool *v) {
  CFTypeRef o = get(d, k);
  if (!o) return false;
  if (CFGetTypeID(o) == CFBooleanGetTypeID()) { *v = CFBooleanGetValue(o); return true; }
  if (CFGetTypeID(o) == CFNumberGetTypeID()) { int64_t x; CFNumberGetValue(o, kCFNumberSInt64Type, &x); *v = x != 0; return true; }
  return false;
}
bool iio_get_str(CFDictionaryRef d, CFStringRef k, char *buf, size_t size) {
  CFTypeRef o = get(d, k);
  if (!o || CFGetTypeID(o) != CFStringGetTypeID()) return false;
  return CFStringGetCString(o, buf, (CFIndex)size, kCFStringEncodingUTF8);
}
CFDictionaryRef iio_get_dict(CFDictionaryRef d, CFStringRef k) {
  CFTypeRef o = get(d, k);
  return o && CFGetTypeID(o) == CFDictionaryGetTypeID() ? o : NULL;
}
int iio_orientation(CFDictionaryRef props) {
  long long o;
  if (!iio_get_int(props, kCGImagePropertyOrientation, &o)) {
    if (!iio_get_int(iio_get_dict(props, kCGImagePropertyTIFFDictionary), kCGImagePropertyTIFFOrientation, &o)) return 0;
  }
  return o >= 1 && o <= 8 ? (int)o : 0;
}

/* HEIC/HEIF is deferred (patent-encumbered HEVC): recognised only so it traps as T0. */
bool iio_is_heif_uti(const char *uti) {
  return !strcmp(uti, "public.heic") || !strcmp(uti, "public.heif") || !strcmp(uti, "public.heics");
}
bool iio_looks_heif(const uint8_t *p, size_t n) {
  static const char *brands[] = {"heic", "heix", "hevc", "hevx", "heim", "heis", "mif1", "msf1"};
  if (n < 12 || memcmp(p + 4, "ftyp", 4)) return false;
  for (size_t i = 0; i < sizeof brands / sizeof *brands; i++)
    if (!memcmp(p + 8, brands[i], 4)) return true;
  return false;
}
