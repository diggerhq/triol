/* Tirol ImageIO (Q04): BMP and the DIB images inside ICO. Our own decoder and
 * encoder, written from Microsoft's published BITMAPINFOHEADER/BITMAPV5HEADER
 * documentation. Original code. */
#include "iio.h"
#include <stdlib.h>
#include <string.h>

enum { BI_RGB = 0, BI_RLE8 = 1, BI_RLE4 = 2, BI_BITFIELDS = 3, BI_ALPHABITFIELDS = 6 };

typedef struct {
  iio_dib_info i;
  uint32_t hsize, comp, ncolors, masks[4];
  size_t pal_off, pal_entry; /* palette offset (from DIB start) and entry size */
  size_t image_size;         /* biSizeImage, 0 when not given */
} dib;

static bool parse(const uint8_t *p, size_t n, bool ico, dib *d) {
  memset(d, 0, sizeof *d);
  if (n < 12) return false;
  d->hsize = rd_le32(p);
  int32_t w, h;
  uint16_t planes, bpp;
  if (d->hsize == 12) {
    w = rd_le16(p + 4); h = (int16_t)rd_le16(p + 6); planes = rd_le16(p + 8); bpp = rd_le16(p + 10);
    d->pal_entry = 3;
  } else if (d->hsize >= 40 && d->hsize <= 124) {
    if (n < d->hsize) return false;
    w = (int32_t)rd_le32(p + 4); h = (int32_t)rd_le32(p + 8);
    planes = rd_le16(p + 12); bpp = rd_le16(p + 14);
    d->comp = rd_le32(p + 16); d->image_size = rd_le32(p + 20); d->ncolors = rd_le32(p + 32);
    d->pal_entry = 4;
    if (d->hsize >= 52) for (int k = 0; k < 3; k++) d->masks[k] = rd_le32(p + 40 + 4 * k);
    if (d->hsize >= 56) d->masks[3] = rd_le32(p + 52);
  } else {
    return false;
  }
  if (planes != 1 || w <= 0 || h == 0 || h == INT32_MIN) return false;
  d->i.w = (uint32_t)w;
  d->i.top_down = h < 0;
  uint32_t ah = (uint32_t)(h < 0 ? -h : h);
  if (ico) { if (d->i.top_down || ah & 1) return false; ah /= 2; }
  d->i.h = ah;
  if (!ah) return false;
  d->i.bpp = bpp;
  switch (bpp) {
  case 1: case 4: case 8: d->i.indexed = true; break;
  case 16: case 24: case 32: break;
  default: return false;
  }
  if (d->comp == BI_RLE8 && bpp != 8) return false;
  if (d->comp == BI_RLE4 && bpp != 4) return false;
  if ((d->comp == BI_RLE8 || d->comp == BI_RLE4) && d->i.top_down) return false;
  if (d->comp == BI_BITFIELDS || d->comp == BI_ALPHABITFIELDS) {
    if (bpp != 16 && bpp != 32) return false;
    if (d->hsize == 40) { /* masks follow the header */
      size_t nm = d->comp == BI_ALPHABITFIELDS ? 4 : 3;
      if (n < 40 + 4 * nm) return false;
      for (size_t k = 0; k < nm; k++) d->masks[k] = rd_le32(p + 40 + 4 * k);
      d->pal_off = 40 + 4 * nm;
    }
  } else if (d->comp != BI_RGB && d->comp != BI_RLE8 && d->comp != BI_RLE4) {
    return false; /* JPEG/PNG-in-BMP and Huffman 1D: not decoded */
  }
  if (!d->pal_off) d->pal_off = d->hsize;
  if (d->i.indexed) {
    uint32_t maxc = 1u << bpp;
    if (!d->ncolors || d->ncolors > maxc) d->ncolors = maxc;
  } else if (bpp == 16 && d->comp == BI_RGB) {
    d->masks[0] = 0x7c00; d->masks[1] = 0x03e0; d->masks[2] = 0x001f; d->masks[3] = 0;
  } else if (bpp == 32 && d->comp == BI_RGB) {
    d->masks[0] = 0xff0000; d->masks[1] = 0xff00; d->masks[2] = 0xff; d->masks[3] = 0;
  }
  if (!d->i.indexed) d->ncolors = 0; /* an optional palette of a true-colour DIB is ignored */
  d->i.alpha = !d->i.indexed && bpp != 24 && d->masks[3] != 0;
  if (ico && bpp == 32) d->i.alpha = true; /* ICO 32-bit DIBs carry alpha in the 4th byte */
  return true;
}

static size_t stride_of(uint32_t w, int bpp) { return (((size_t)w * bpp + 31) / 32) * 4; }

iio_rc iio_dib_info_mem(const uint8_t *p, size_t n, bool ico, iio_dib_info *info) {
  dib d;
  if (!parse(p, n, ico, &d)) return n < 124 ? IIO_NEED_MORE : IIO_INVALID;
  *info = d.i;
  return IIO_OK;
}

static int shift_of(uint32_t m) { int s = 0; if (!m) return 0; while (!(m & 1)) { m >>= 1; s++; } return s; }
static uint8_t scale(uint32_t v, uint32_t mask) {
  if (!mask) return 0;
  int s = shift_of(mask);
  uint32_t m = mask >> s, x = (v & mask) >> s;
  return (uint8_t)((x * 255 + m / 2) / m);
}

/* Bytes needed for the pixel data (RLE: the declared size, if any). */
static bool pixels_size(const dib *d, bool ico, size_t *need) {
  if (d->comp == BI_RLE8 || d->comp == BI_RLE4) { *need = d->image_size; return true; }
  size_t st = stride_of(d->i.w, d->i.bpp);
  if (d->i.h && st > SIZE_MAX / d->i.h) return false;
  *need = st * d->i.h;
  if (ico) {
    size_t ms = stride_of(d->i.w, 1);
    if (ms > (SIZE_MAX - *need) / d->i.h) return false;
    *need += ms * d->i.h;
  }
  return true;
}

static void rle(const uint8_t *p, size_t n, const dib *d, uint8_t *idx, bool *bad) {
  uint32_t x = 0, y = 0, w = d->i.w, h = d->i.h; /* y counts bottom-up rows */
  size_t o = 0;
  bool four = d->comp == BI_RLE4;
  while (o + 1 < n && y < h) {
    uint8_t a = p[o], b = p[o + 1];
    o += 2;
    if (a) {
      for (uint32_t k = 0; k < a && x < w; k++, x++)
        idx[(size_t)y * w + x] = four ? ((k & 1) ? (b & 15) : (b >> 4)) : b;
    } else if (b == 0) { x = 0; y++; }
    else if (b == 1) return;
    else if (b == 2) { if (o + 1 >= n) { *bad = true; return; } x += p[o]; y += p[o + 1]; o += 2; }
    else {
      size_t bytes = four ? (b + 1u) / 2 : b;
      if (!fits(o, bytes, n)) { *bad = true; return; }
      for (uint32_t k = 0; k < b && x < w; k++, x++)
        idx[(size_t)y * w + x] = four ? ((k & 1) ? (p[o + k / 2] & 15) : (p[o + k / 2] >> 4)) : p[o + k];
      o += (bytes + 1) & ~(size_t)1;
    }
  }
}

iio_rc iio_dib_decode_mem(const uint8_t *p, size_t n, size_t pixel_off, bool ico, iio_bitmap *out) {
  memset(out, 0, sizeof *out);
  dib d;
  if (!parse(p, n, ico, &d)) return IIO_INVALID;
  if (d.i.indexed && !fits(d.pal_off, d.ncolors * d.pal_entry, n)) return IIO_NEED_MORE;
  if (!pixel_off) pixel_off = d.pal_off + d.ncolors * d.pal_entry;
  size_t need;
  if (!pixels_size(&d, ico, &need)) return IIO_INVALID;
  if (!fits(pixel_off, need, n)) return IIO_NEED_MORE;
  if (!iio_bitmap_alloc(out, d.i.w, d.i.h, false)) return IIO_NOMEM;
  const uint8_t *px = p + pixel_off;
  uint8_t pal[256][4];
  for (uint32_t k = 0; k < d.ncolors && k < 256; k++) {
    const uint8_t *e = p + d.pal_off + k * d.pal_entry;
    pal[k][0] = e[2]; pal[k][1] = e[1]; pal[k][2] = e[0]; pal[k][3] = 255;
  }
  uint32_t w = d.i.w, h = d.i.h;
  if (d.comp == BI_RLE8 || d.comp == BI_RLE4) {
    uint8_t *idx = calloc((size_t)w, h);
    if (!idx) { iio_bitmap_free(out); return IIO_NOMEM; }
    bool bad = false;
    rle(px, n - pixel_off, &d, idx, &bad);
    if (bad) { free(idx); iio_bitmap_free(out); return IIO_INVALID; }
    for (uint32_t y = 0; y < h; y++)
      for (uint32_t x = 0; x < w; x++) {
        uint8_t v = idx[(size_t)y * w + x];
        uint8_t *q = out->px + ((size_t)(h - 1 - y) * w + x) * 4;
        if (v < d.ncolors) memcpy(q, pal[v], 4); else { q[0] = q[1] = q[2] = 0; q[3] = 255; }
      }
    free(idx);
    return IIO_OK;
  }
  size_t st = stride_of(w, d.i.bpp);
  bool any_alpha = false;
  for (uint32_t r = 0; r < h; r++) {
    const uint8_t *row = px + (size_t)r * st;
    uint32_t y = d.i.top_down ? r : h - 1 - r;
    uint8_t *q = out->px + (size_t)y * w * 4;
    for (uint32_t x = 0; x < w; x++, q += 4) {
      switch (d.i.bpp) {
      case 1: case 4: case 8: {
        unsigned bits = (unsigned)d.i.bpp, per = 8 / bits;
        unsigned v = (row[x / per] >> (8 - bits * (x % per + 1))) & ((1u << bits) - 1);
        if (v < d.ncolors) memcpy(q, pal[v], 4); else { q[0] = q[1] = q[2] = 0; q[3] = 255; }
        break;
      }
      case 24: q[0] = row[3 * x + 2]; q[1] = row[3 * x + 1]; q[2] = row[3 * x]; q[3] = 255; break;
      case 16: case 32: {
        uint32_t v = d.i.bpp == 16 ? rd_le16(row + 2 * x) : rd_le32(row + 4 * x);
        q[0] = scale(v, d.masks[0]); q[1] = scale(v, d.masks[1]); q[2] = scale(v, d.masks[2]);
        if (ico && d.i.bpp == 32) q[3] = row[4 * x + 3];
        else q[3] = d.masks[3] ? scale(v, d.masks[3]) : 255;
        break;
      }
      }
      if (q[3] != 255) any_alpha = true;
    }
  }
  if (ico) {
    /* ICO: a 32-bit image whose alpha bytes are all zero uses the AND mask instead. */
    bool use_mask = d.i.bpp != 32 || !any_alpha;
    if (use_mask) {
      if (d.i.bpp == 32) for (size_t k = 0; k < (size_t)w * h; k++) out->px[4 * k + 3] = 255;
      const uint8_t *mask = px + st * h;
      size_t ms = stride_of(w, 1);
      for (uint32_t r = 0; r < h; r++)
        for (uint32_t x = 0; x < w; x++)
          if (mask[(size_t)r * ms + x / 8] & (0x80 >> (x % 8))) out->px[((size_t)(h - 1 - r) * w + x) * 4 + 3] = 0;
    }
    out->alpha = true;
  } else {
    out->alpha = d.i.alpha;
  }
  return IIO_OK;
}

/* ---- BMP file */
static int sniff(const uint8_t *p, size_t n) {
  if (p[0] != 'B' || (n >= 2 && p[1] != 'M')) return 0;
  return n < 2 ? -1 : 1;
}

static iio_rc scan(iio_in in, iio_scan *s) {
  if (in.n < 14 + 12) return IIO_NEED_MORE;
  if (sniff(in.p, in.n) != 1) return IIO_INVALID;
  uint32_t off = rd_le32(in.p + 10);
  dib d;
  const uint8_t *p = in.p + 14;
  size_t n = in.n - 14;
  if (!parse(p, n, false, &d)) {
    uint32_t hs = rd_le32(p);
    if (hs >= 12 && hs <= 124 && n < hs + 16) return IIO_NEED_MORE;
    return IIO_INVALID;
  }
  if (off < 14 + d.hsize) return IIO_INVALID;
  s->count = 1;
  size_t need;
  if (!pixels_size(&d, false, &need)) return IIO_INVALID;
  if (!need) need = rd_le32(in.p + 2) > off ? rd_le32(in.p + 2) - off : 0; /* RLE without biSizeImage */
  if (fits(off, need, in.n) && fits(14 + d.pal_off, (size_t)d.ncolors * d.pal_entry, in.n)) { s->complete = 1; s->end = true; }
  return IIO_OK;
}

static iio_rc frame_props(iio_in in, const iio_scan *s, size_t i, CFMutableDictionaryRef d) {
  (void)s; (void)i;
  dib b;
  if (!parse(in.p + 14, in.n - 14, false, &b)) return IIO_INVALID;
  iio_set_basic(d, b.i.w, b.i.h, 8, false, b.i.alpha, b.i.indexed);
  if (b.hsize >= 40) {
    int32_t xp = (int32_t)rd_le32(in.p + 14 + 24), yp = (int32_t)rd_le32(in.p + 14 + 28);
    if (xp > 0 && yp > 0) {
      iio_set_int(d, kCGImagePropertyDPIWidth, (long long)(xp * 0.0254 + 0.5));
      iio_set_int(d, kCGImagePropertyDPIHeight, (long long)(yp * 0.0254 + 0.5));
    }
  }
  return IIO_OK;
}

static iio_rc decode(iio_in in, const iio_scan *s, size_t i, iio_bitmap *out) {
  (void)s; (void)i;
  uint32_t off = rd_le32(in.p + 10);
  iio_rc rc = iio_dib_decode_mem(in.p + 14, in.n - 14, off - 14, false, out);
  return rc == IIO_NEED_MORE ? IIO_INVALID : rc;
}

/* Writes 24-bit BI_RGB, or a 32-bit BITMAPV5 with an alpha mask when the image has
 * alpha. Rows bottom-up. */
static iio_rc encode(iio_enc *e) {
  if (e->count != 1) return IIO_UNSUPPORTED;
  const iio_bitmap *bm = &e->frames[0].bm;
  bool a = bm->alpha && !bm->gray;
  uint32_t hs = a ? 124 : 40, bpp = a ? 32 : 24;
  size_t st = stride_of(bm->w, (int)bpp);
  uint64_t size = 14 + (uint64_t)hs + (uint64_t)st * bm->h;
  if (size > UINT32_MAX || bm->w > INT32_MAX || bm->h > INT32_MAX) return IIO_INVALID;
  double dx = 72, dy = 72;
  iio_get_double(e->frames[0].props, kCGImagePropertyDPIWidth, &dx);
  iio_get_double(e->frames[0].props, kCGImagePropertyDPIHeight, &dy);
  iio_buf *o = &e->out;
  iio_buf_put(o, "BM", 2); iio_buf_le32(o, (uint32_t)size); iio_buf_le32(o, 0); iio_buf_le32(o, 14 + hs);
  iio_buf_le32(o, hs); iio_buf_le32(o, bm->w); iio_buf_le32(o, bm->h);
  iio_buf_le16(o, 1); iio_buf_le16(o, (uint16_t)bpp);
  iio_buf_le32(o, a ? BI_BITFIELDS : BI_RGB); iio_buf_le32(o, (uint32_t)(st * bm->h));
  iio_buf_le32(o, (uint32_t)(dx / 0.0254 + 0.5)); iio_buf_le32(o, (uint32_t)(dy / 0.0254 + 0.5));
  iio_buf_le32(o, 0); iio_buf_le32(o, 0);
  if (a) {
    iio_buf_le32(o, 0x00ff0000); iio_buf_le32(o, 0x0000ff00); iio_buf_le32(o, 0x000000ff); iio_buf_le32(o, 0xff000000);
    iio_buf_put(o, "BGRs", 4); /* LCS_sRGB, stored little-endian as 'sRGB' */
    uint8_t zero[124 - 60] = {0};
    iio_buf_put(o, zero, sizeof zero);
  }
  uint8_t *row = calloc(1, st);
  if (!row) return IIO_NOMEM;
  for (uint32_t r = 0; r < bm->h; r++) {
    uint32_t y = bm->h - 1 - r;
    for (uint32_t x = 0; x < bm->w; x++) {
      uint8_t c[4];
      if (bm->gray) { c[0] = c[1] = c[2] = bm->px[(size_t)y * bm->w + x]; c[3] = 255; }
      else memcpy(c, bm->px + ((size_t)y * bm->w + x) * 4, 4);
      uint8_t *q = row + x * (bpp / 8);
      q[0] = c[2]; q[1] = c[1]; q[2] = c[0];
      if (a) q[3] = c[3];
    }
    iio_buf_put(o, row, st);
  }
  free(row);
  return o->oom ? IIO_NOMEM : IIO_OK;
}

const iio_codec iio_bmp = {"com.microsoft.bmp", "bmp", sniff, scan, NULL, frame_props, decode, encode};
