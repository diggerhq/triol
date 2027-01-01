/* Tirol ImageIO (Q04): TIFF-structured tag blocks (EXIF, TIFF IFDs). Original code
 * written from the TIFF 6.0 and EXIF 2.32 public specifications. Every offset is
 * bounds-checked against the block; nothing is cast onto input bytes. */
#include "iio.h"
#include <stdio.h>
#include <string.h>

typedef struct { const uint8_t *p; size_t n; bool le; } tblk;
static uint16_t g16(const tblk *t, size_t o) { return t->le ? rd_le16(t->p + o) : rd_be16(t->p + o); }
static uint32_t g32(const tblk *t, size_t o) { return t->le ? rd_le32(t->p + o) : rd_be32(t->p + o); }

enum { T_BYTE = 1, T_ASCII = 2, T_SHORT = 3, T_LONG = 4, T_RATIONAL = 5, T_UNDEFINED = 7, T_SLONG = 9, T_SRATIONAL = 10 };
static size_t tsize(uint16_t type) {
  switch (type) {
  case T_BYTE: case T_ASCII: case T_UNDEFINED: case 6: return 1;
  case T_SHORT: case 8: return 2;
  case T_LONG: case T_SLONG: case 11: return 4;
  case T_RATIONAL: case T_SRATIONAL: case 12: return 8;
  default: return 0;
  }
}

/* Locate an entry's value bytes; false when out of bounds or of unknown type. */
static bool value_at(const tblk *t, size_t entry, uint16_t *type, uint32_t *count, size_t *off) {
  *type = g16(t, entry + 2);
  *count = g32(t, entry + 4);
  size_t sz = tsize(*type);
  if (!sz || *count > t->n / sz) return false;
  size_t total = sz * *count;
  *off = total <= 4 ? entry + 8 : g32(t, entry + 8);
  return fits(*off, total, t->n);
}
static bool num(const tblk *t, uint16_t type, size_t off, double *v) {
  switch (type) {
  case T_BYTE: *v = t->p[off]; return true;
  case T_SHORT: *v = g16(t, off); return true;
  case T_LONG: *v = g32(t, off); return true;
  case T_SLONG: *v = (int32_t)g32(t, off); return true;
  case T_RATIONAL: { uint32_t a = g32(t, off), b = g32(t, off + 4); if (!b) return false; *v = (double)a / b; return true; }
  case T_SRATIONAL: { int32_t a = (int32_t)g32(t, off), b = (int32_t)g32(t, off + 4); if (!b) return false; *v = (double)a / b; return true; }
  default: return false;
  }
}

/* Returns the IFD entry count or -1 when the directory does not fit. */
static long ifd_entries(const tblk *t, size_t ifd) {
  if (!fits(ifd, 2, t->n)) return -1;
  uint16_t k = g16(t, ifd);
  if (!fits(ifd + 2, (size_t)k * 12 + 4, t->n)) return -1;
  return k;
}

static void exif_ifd(const tblk *t, size_t ifd, CFMutableDictionaryRef d) {
  long k = ifd_entries(t, ifd);
  if (k < 0) return;
  for (long i = 0; i < k; i++) {
    size_t e = ifd + 2 + (size_t)i * 12;
    uint16_t tag = g16(t, e), type; uint32_t cnt; size_t off; double v;
    if (!value_at(t, e, &type, &cnt, &off)) continue;
#define x iio_sub(d, kCGImagePropertyExifDictionary)
    switch (tag) {
    case 0x9000: /* ExifVersion "0232" -> [2, 3, 2] as ImageIO publishes it */
      if (cnt == 4 && type == T_UNDEFINED) {
        CFMutableArrayRef a = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
        int parts[3] = {(t->p[off] - '0') * 10 + (t->p[off + 1] - '0'), t->p[off + 2] - '0', t->p[off + 3] - '0'};
        for (int j = 0; j < 3; j++) {
          if (j == 2 && parts[2] == 0) break;
          long long pv = parts[j]; CFNumberRef n = CFNumberCreate(NULL, kCFNumberSInt64Type, &pv);
          CFArrayAppendValue(a, n); CFRelease(n);
        }
        CFDictionarySetValue(x, kCGImagePropertyExifVersion, a); CFRelease(a);
      }
      break;
    case 0x9003: if (type == T_ASCII) iio_set_str(x, kCGImagePropertyExifDateTimeOriginal, (const char *)t->p + off, cnt); break;
    case 0xA001: if (num(t, type, off, &v)) iio_set_int(x, kCGImagePropertyExifColorSpace, (long long)v); break;
    case 0xA002: if (num(t, type, off, &v)) iio_set_int(x, kCGImagePropertyExifPixelXDimension, (long long)v); break;
    case 0xA003: if (num(t, type, off, &v)) iio_set_int(x, kCGImagePropertyExifPixelYDimension, (long long)v); break;
    default: break;
    }
#undef x
  }
}

bool iio_exif_props(const uint8_t *p, size_t n, size_t ifd_index, CFMutableDictionaryRef d) {
  if (n < 8) return false;
  tblk t = {p, n, false};
  if (p[0] == 'I' && p[1] == 'I') t.le = true;
  else if (!(p[0] == 'M' && p[1] == 'M')) return false;
  if (g16(&t, 2) != 42) return false;
  size_t ifd = g32(&t, 4);
  for (size_t i = 0; i < ifd_index; i++) { /* follow the chain, bounded */
    long k = ifd_entries(&t, ifd);
    if (k < 0) return false;
    ifd = g32(&t, ifd + 2 + (size_t)k * 12);
    if (!ifd) return false;
  }
  long k = ifd_entries(&t, ifd);
  if (k < 0) return false;
#define tiff iio_sub(d, kCGImagePropertyTIFFDictionary)
  for (long i = 0; i < k; i++) {
    size_t e = ifd + 2 + (size_t)i * 12;
    uint16_t tag = g16(&t, e), type; uint32_t cnt; size_t off; double v;
    if (!value_at(&t, e, &type, &cnt, &off)) continue;
    switch (tag) {
    case 0x0103: if (num(&t, type, off, &v)) iio_set_int(tiff, kCGImagePropertyTIFFCompression, (long long)v); break;
    case 0x0106: if (num(&t, type, off, &v)) iio_set_int(tiff, kCGImagePropertyTIFFPhotometricInterpretation, (long long)v); break;
    case 0x010F: if (type == T_ASCII) iio_set_str(tiff, kCGImagePropertyTIFFMake, (const char *)p + off, cnt); break;
    case 0x0110: if (type == T_ASCII) iio_set_str(tiff, kCGImagePropertyTIFFModel, (const char *)p + off, cnt); break;
    case 0x0112:
      if (num(&t, type, off, &v) && v >= 1 && v <= 8) {
        iio_set_int(tiff, kCGImagePropertyTIFFOrientation, (long long)v);
        iio_set_int(d, kCGImagePropertyOrientation, (long long)v);
      }
      break;
    case 0x011A: if (num(&t, type, off, &v)) iio_set_double(tiff, kCGImagePropertyTIFFXResolution, v); break;
    case 0x011B: if (num(&t, type, off, &v)) iio_set_double(tiff, kCGImagePropertyTIFFYResolution, v); break;
    case 0x0128: if (num(&t, type, off, &v)) iio_set_int(tiff, kCGImagePropertyTIFFResolutionUnit, (long long)v); break;
    case 0x0131: if (type == T_ASCII) iio_set_str(tiff, kCGImagePropertyTIFFSoftware, (const char *)p + off, cnt); break;
    case 0x0132: if (type == T_ASCII) iio_set_str(tiff, kCGImagePropertyTIFFDateTime, (const char *)p + off, cnt); break;
    case 0x8769: if (num(&t, type, off, &v)) exif_ifd(&t, (size_t)v, d); break;
    default: break;
    }
  }
#undef tiff
  return true;
}

/* ---- writer: big-endian TIFF block, IFD0 (+ Exif IFD). */
typedef struct { uint16_t tag, type; uint32_t count; iio_buf data; } went;
static void w_ascii(went *e, int *n, uint16_t tag, const char *s) {
  went *x = &e[(*n)++]; memset(x, 0, sizeof *x);
  x->tag = tag; x->type = T_ASCII; x->count = (uint32_t)strlen(s) + 1;
  iio_buf_put(&x->data, s, x->count);
}
static void w_short(went *e, int *n, uint16_t tag, uint16_t v) {
  went *x = &e[(*n)++]; memset(x, 0, sizeof *x);
  x->tag = tag; x->type = T_SHORT; x->count = 1; iio_buf_be16(&x->data, v);
}
static void w_rational(went *e, int *n, uint16_t tag, double v) {
  went *x = &e[(*n)++]; memset(x, 0, sizeof *x);
  x->tag = tag; x->type = T_RATIONAL; x->count = 1;
  iio_buf_be32(&x->data, (uint32_t)(v * 10000 + 0.5)); iio_buf_be32(&x->data, 10000);
}
static void w_long(went *e, int *n, uint16_t tag, uint32_t v) {
  went *x = &e[(*n)++]; memset(x, 0, sizeof *x);
  x->tag = tag; x->type = T_LONG; x->count = 1; iio_buf_be32(&x->data, v);
}
static void w_undef(went *e, int *n, uint16_t tag, const char *b, uint32_t len) {
  went *x = &e[(*n)++]; memset(x, 0, sizeof *x);
  x->tag = tag; x->type = T_UNDEFINED; x->count = len; iio_buf_put(&x->data, b, len);
}
/* Serialize one IFD at `base` (offset of the IFD in the block) into out. */
static void w_ifd(iio_buf *out, went *e, int n, uint32_t next) {
  uint32_t base = (uint32_t)out->n, extra = base + 2 + (uint32_t)n * 12 + 4;
  iio_buf_be16(out, (uint16_t)n);
  for (int i = 0; i < n; i++) {
    iio_buf_be16(out, e[i].tag); iio_buf_be16(out, e[i].type); iio_buf_be32(out, e[i].count);
    if (e[i].data.n <= 4) {
      uint8_t v[4] = {0}; memcpy(v, e[i].data.p, e[i].data.n); iio_buf_put(out, v, 4);
    } else {
      iio_buf_be32(out, extra); extra += (uint32_t)((e[i].data.n + 1) & ~(size_t)1);
    }
  }
  iio_buf_be32(out, next);
  for (int i = 0; i < n; i++)
    if (e[i].data.n > 4) { iio_buf_put(out, e[i].data.p, e[i].data.n); if (e[i].data.n & 1) iio_buf_u8(out, 0); }
  for (int i = 0; i < n; i++) iio_buf_free(&e[i].data);
}
static size_t ifd_size(went *e, int n) {
  size_t s = 2 + (size_t)n * 12 + 4;
  for (int i = 0; i < n; i++) if (e[i].data.n > 4) s += (e[i].data.n + 1) & ~(size_t)1;
  return s;
}

bool iio_exif_build(CFDictionaryRef props, iio_buf *out) {
  went ifd0[10], ex[4];
  int n0 = 0, nx = 0;
  char s[256];
  double v;
  CFDictionaryRef tiff = iio_get_dict(props, kCGImagePropertyTIFFDictionary);
  CFDictionaryRef exif = iio_get_dict(props, kCGImagePropertyExifDictionary);
  /* IFD0 tags must be in ascending order. */
  if (iio_get_str(tiff, kCGImagePropertyTIFFMake, s, sizeof s)) w_ascii(ifd0, &n0, 0x010F, s);
  if (iio_get_str(tiff, kCGImagePropertyTIFFModel, s, sizeof s)) w_ascii(ifd0, &n0, 0x0110, s);
  int o = iio_orientation(props);
  if (o) w_short(ifd0, &n0, 0x0112, (uint16_t)o);
  if (iio_get_double(tiff, kCGImagePropertyTIFFXResolution, &v) && v > 0) w_rational(ifd0, &n0, 0x011A, v);
  if (iio_get_double(tiff, kCGImagePropertyTIFFYResolution, &v) && v > 0) w_rational(ifd0, &n0, 0x011B, v);
  long long u;
  if (iio_get_int(tiff, kCGImagePropertyTIFFResolutionUnit, &u) && u >= 1 && u <= 3) w_short(ifd0, &n0, 0x0128, (uint16_t)u);
  if (iio_get_str(tiff, kCGImagePropertyTIFFSoftware, s, sizeof s)) w_ascii(ifd0, &n0, 0x0131, s);
  if (iio_get_str(tiff, kCGImagePropertyTIFFDateTime, s, sizeof s)) w_ascii(ifd0, &n0, 0x0132, s);
  if (iio_get_str(exif, kCGImagePropertyExifDateTimeOriginal, s, sizeof s)) {
    w_undef(ex, &nx, 0x9000, "0232", 4);
    w_ascii(ex, &nx, 0x9003, s);
  }
  if (!n0 && !nx) return false;
  if (nx) w_long(ifd0, &n0, 0x8769, 0); /* patched below; 0x8769 sorts after the others */
  iio_buf_put(out, "MM\0*", 4);
  iio_buf_be32(out, 8);
  if (nx) {
    size_t exif_off = 8 + ifd_size(ifd0, n0);
    went *ptr = &ifd0[n0 - 1];
    ptr->data.n = 0; iio_buf_be32(&ptr->data, (uint32_t)exif_off);
  }
  w_ifd(out, ifd0, n0, 0);
  if (nx) w_ifd(out, ex, nx, 0);
  return true;
}
