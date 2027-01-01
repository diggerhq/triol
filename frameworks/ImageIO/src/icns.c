/* Tirol ImageIO (Q04): ICNS (Apple icon family) reader. Own code from the publicly
 * documented element layout: PNG elements, 24-bit RLE elements (is32/il32/ih32/it32)
 * with 8-bit masks, and ARGB elements (ic04/ic05). JPEG 2000 elements are reported as
 * T0 UNSUPPORTED. Original code. */
#include "iio.h"
#include <stdlib.h>
#include <string.h>

static int sniff(const uint8_t *p, size_t n) {
  size_t k = n < 4 ? n : 4;
  if (memcmp(p, "icns", k)) return 0;
  return n < 4 ? -1 : 1;
}

typedef enum { K_PNG_OR_JP2, K_RLE24, K_ARGB } kind;
typedef struct { char type[5]; uint32_t side; kind k; const char *mask; } elem_kind;
static const elem_kind KINDS[] = {
    {"icp4", 16, K_PNG_OR_JP2, NULL}, {"icp5", 32, K_PNG_OR_JP2, NULL}, {"icp6", 64, K_PNG_OR_JP2, NULL},
    {"ic07", 128, K_PNG_OR_JP2, NULL}, {"ic08", 256, K_PNG_OR_JP2, NULL}, {"ic09", 512, K_PNG_OR_JP2, NULL},
    {"ic10", 1024, K_PNG_OR_JP2, NULL}, {"ic11", 32, K_PNG_OR_JP2, NULL}, {"ic12", 64, K_PNG_OR_JP2, NULL},
    {"ic13", 256, K_PNG_OR_JP2, NULL}, {"ic14", 512, K_PNG_OR_JP2, NULL},
    {"ic04", 16, K_ARGB, NULL}, {"ic05", 32, K_ARGB, NULL},
    {"is32", 16, K_RLE24, "s8mk"}, {"il32", 32, K_RLE24, "l8mk"}, {"ih32", 48, K_RLE24, "h8mk"}, {"it32", 128, K_RLE24, "t8mk"},
};

typedef struct { size_t off, len; const elem_kind *k; } icns_elem;
typedef struct { icns_elem *e; size_t n, cap; } icns_priv;
static void priv_free(void *v) { icns_priv *p = v; if (p) { free(p->e); free(p); } }

static iio_rc scan(iio_in in, iio_scan *s) {
  if (in.n < 8) return IIO_NEED_MORE;
  if (sniff(in.p, in.n) != 1) return IIO_INVALID;
  size_t total = rd_be32(in.p + 4);
  if (total < 8) return IIO_INVALID;
  icns_priv *ip = calloc(1, sizeof *ip);
  if (!ip) return IIO_NOMEM;
  s->priv = ip; s->free_priv = priv_free;
  size_t o = 8;
  bool gap = false;
  while (o < total) {
    if (!fits(o, 8, in.n)) { gap = true; break; }
    size_t len = rd_be32(in.p + o + 4);
    if (len < 8 || !fits(o, len, total)) return IIO_INVALID;
    const elem_kind *k = NULL;
    for (size_t j = 0; j < sizeof KINDS / sizeof *KINDS; j++)
      if (!memcmp(in.p + o, KINDS[j].type, 4)) k = &KINDS[j];
    if (k) {
      if (ip->n == ip->cap) {
        size_t c = ip->cap ? ip->cap * 2 : 8;
        icns_elem *ne = realloc(ip->e, c * sizeof *ne);
        if (!ne) return IIO_NOMEM;
        ip->e = ne; ip->cap = c;
      }
      ip->e[ip->n++] = (icns_elem){o + 8, len - 8, k};
      s->count = ip->n;
    }
    if (!fits(o, len, in.n)) { gap = true; break; }
    if (k) s->complete = ip->n;
    o += len;
  }
  /* Masks come after their images: an RLE image is complete only once its mask is. */
  if (gap) {
    for (size_t i = 0; i < s->complete; i++)
      if (ip->e[i].k->mask) { s->complete = i; break; }
  } else {
    s->end = true;
  }
  return IIO_OK;
}

static const uint8_t PNGSIG[8] = {0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n'};
static bool is_png(const uint8_t *p, size_t n) { return n >= 8 && !memcmp(p, PNGSIG, 8); }

static iio_rc frame_props(iio_in in, const iio_scan *s, size_t i, CFMutableDictionaryRef d) {
  const icns_elem *e = &((icns_priv *)s->priv)->e[i];
  uint32_t w = e->k->side, h = e->k->side;
  if (e->k->k == K_PNG_OR_JP2 && fits(e->off, e->len, in.n) && is_png(in.p + e->off, e->len)) {
    int depth; bool alpha, gray, indexed;
    if (iio_png_info_mem(in.p + e->off, e->len, &w, &h, &depth, &alpha, &gray, &indexed) == IIO_INVALID) return IIO_INVALID;
  }
  iio_set_basic(d, w, h, 8, false, true, false);
  return IIO_OK;
}

/* PackBits variant used by ICNS: n<0x80 -> n+1 literals; else n-125 repeats. */
static bool unrle(const uint8_t *p, size_t n, size_t *o, uint8_t *dst, size_t count, size_t step) {
  size_t k = 0;
  while (k < count) {
    if (*o >= n) return false;
    uint8_t c = p[(*o)++];
    if (c < 0x80) {
      size_t run = (size_t)c + 1;
      if (!fits(*o, run, n) || run > count - k) return false;
      for (size_t j = 0; j < run; j++) dst[(k++) * step] = p[(*o)++];
    } else {
      size_t run = (size_t)c - 125;
      if (*o >= n || run > count - k) return false;
      uint8_t v = p[(*o)++];
      for (size_t j = 0; j < run; j++) dst[(k++) * step] = v;
    }
  }
  return true;
}

static iio_rc decode(iio_in in, const iio_scan *s, size_t i, iio_bitmap *out) {
  const icns_priv *ip = s->priv;
  const icns_elem *e = &ip->e[i];
  const uint8_t *p = in.p + e->off;
  size_t n = e->len;
  memset(out, 0, sizeof *out);
  if (e->k->k == K_PNG_OR_JP2) {
    if (is_png(p, n)) { iio_rc rc = iio_png_decode_mem(p, n, out); return rc == IIO_NEED_MORE ? IIO_INVALID : rc; }
    if (n >= 4 && !memcmp(p, "ARGB", 4)) goto argb;
    iio_unsupported("imageio_icns_jpeg2000");
    return IIO_UNSUPPORTED;
  }
  if (e->k->k == K_ARGB) {
    if (n < 4 || memcmp(p, "ARGB", 4)) { iio_unsupported("imageio_icns_jpeg2000"); return IIO_UNSUPPORTED; }
  argb:;
    uint32_t side = e->k->side;
    if (!iio_bitmap_alloc(out, side, side, false)) return IIO_NOMEM;
    size_t o = 4, px = (size_t)side * side;
    static const int chan[4] = {3, 0, 1, 2}; /* stored A, R, G, B planes */
    for (int c = 0; c < 4; c++)
      if (!unrle(p, n, &o, out->px + chan[c], px, 4)) { iio_bitmap_free(out); return IIO_INVALID; }
    out->alpha = true;
    return IIO_OK;
  }
  /* 24-bit RLE: R, G, B planes, each PackBits-coded (or raw when the size says so). */
  uint32_t side = e->k->side;
  size_t px = (size_t)side * side;
  if (!iio_bitmap_alloc(out, side, side, false)) return IIO_NOMEM;
  size_t o = !memcmp(e->k->type, "it32", 4) ? 4 : 0;
  if (n - o == px * 4 || n - o == px * 3) { /* uncompressed */
    size_t bpp = (n - o) / px;
    for (size_t k = 0; k < px; k++) {
      const uint8_t *q = p + o + k * bpp + (bpp == 4 ? 1 : 0);
      out->px[4 * k] = q[0]; out->px[4 * k + 1] = q[1]; out->px[4 * k + 2] = q[2];
    }
  } else {
    for (int c = 0; c < 3; c++)
      if (!unrle(p, n, &o, out->px + c, px, 4)) { iio_bitmap_free(out); return IIO_INVALID; }
  }
  for (size_t k = 0; k < px; k++) out->px[4 * k + 3] = 255;
  /* Mask element: any element of the mask type in the file. */
  const uint8_t *m = NULL;
  size_t o2 = 8, total = rd_be32(in.p + 4);
  while (fits(o2, 8, in.n) && o2 < total) {
    size_t len = rd_be32(in.p + o2 + 4);
    if (len < 8 || !fits(o2, len, in.n)) break;
    if (!memcmp(in.p + o2, e->k->mask, 4) && len - 8 == px) { m = in.p + o2 + 8; break; }
    o2 += len;
  }
  if (m) for (size_t k = 0; k < px; k++) out->px[4 * k + 3] = m[k];
  out->alpha = true;
  return IIO_OK;
}

const iio_codec iio_icns = {"com.apple.icns", "icns", sniff, scan, NULL, frame_props, decode, NULL};
