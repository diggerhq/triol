/* Tirol ImageIO (Q04): PNG over libpng. The chunk walk (structure, status, properties)
 * is our own, from the PNG specification; pixels come from libpng. Original code. */
#include "iio.h"
#include <png.h>
#include <setjmp.h>
#include <stdlib.h>
#include <string.h>
#include <zlib.h>

static const uint8_t SIG[8] = {0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n'};

static int sniff(const uint8_t *p, size_t n) {
  size_t k = n < 8 ? n : 8;
  if (memcmp(p, SIG, k)) return 0;
  return n < 8 ? -1 : 1;
}

typedef struct {
  uint32_t w, h;
  uint8_t depth, ctype, interlace;
  bool trns, have_gama, have_srgb, have_phys;
  uint32_t gama, ppm_x, ppm_y;
  uint8_t srgb, phys_unit;
  size_t exif_off, exif_len;
} png_priv;

/* Walk chunks. Status: IHDR present -> 1 image known; IEND reached -> complete. */
static iio_rc walk(iio_in in, png_priv *pp, bool *end) {
  const uint8_t *p = in.p;
  size_t n = in.n, o = 8;
  bool ihdr = false;
  *end = false;
  memset(pp, 0, sizeof *pp);
  if (n < 8) return IIO_NEED_MORE;
  if (memcmp(p, SIG, 8)) return IIO_INVALID;
  for (;;) {
    if (!fits(o, 8, n)) return ihdr ? IIO_OK : IIO_NEED_MORE;
    uint32_t len = rd_be32(p + o);
    const uint8_t *type = p + o + 4;
    if (len > 0x7fffffffu) return IIO_INVALID;
    for (int i = 0; i < 4; i++)
      if (!((type[i] >= 'A' && type[i] <= 'Z') || (type[i] >= 'a' && type[i] <= 'z'))) return IIO_INVALID;
    if (!ihdr && memcmp(type, "IHDR", 4)) return IIO_INVALID;
    bool whole = fits(o + 8, (size_t)len + 4, n);
    const uint8_t *d = p + o + 8;
    /* libpng's rule: a CRC error in a critical chunk is fatal, in an ancillary one the chunk is dropped. */
    if (whole && crc32(0, type, 4 + len) != rd_be32(d + len)) {
      if (type[0] <= 'Z') return IIO_INVALID;
      o += 12 + (size_t)len;
      continue;
    }
    if (!memcmp(type, "IHDR", 4)) {
      if (ihdr || len != 13) return IIO_INVALID;
      if (!whole) return IIO_NEED_MORE;
      pp->w = rd_be32(d); pp->h = rd_be32(d + 4);
      pp->depth = d[8]; pp->ctype = d[9]; pp->interlace = d[12];
      if (!pp->w || !pp->h || pp->w > 0x7fffffffu || pp->h > 0x7fffffffu) return IIO_INVALID;
      static const uint8_t ok_depths[7][6] = {{1, 2, 4, 8, 16}, {0}, {8, 16}, {1, 2, 4, 8}, {8, 16}, {0}, {8, 16}};
      if (pp->ctype > 6 || !memchr(ok_depths[pp->ctype], pp->depth, 5) || !pp->depth || pp->interlace > 1 || d[10] || d[11])
        return IIO_INVALID;
      ihdr = true;
    } else if (!whole) {
      return IIO_OK; /* header known, rest still to come */
    } else if (!memcmp(type, "IEND", 4)) {
      *end = true;
      return IIO_OK;
    } else if (!memcmp(type, "tRNS", 4)) {
      pp->trns = true;
    } else if (!memcmp(type, "gAMA", 4) && len == 4) {
      pp->have_gama = true; pp->gama = rd_be32(d);
    } else if (!memcmp(type, "sRGB", 4) && len == 1) {
      pp->have_srgb = true; pp->srgb = d[0];
    } else if (!memcmp(type, "pHYs", 4) && len == 9) {
      pp->have_phys = true; pp->ppm_x = rd_be32(d); pp->ppm_y = rd_be32(d + 4); pp->phys_unit = d[8];
    } else if (!memcmp(type, "eXIf", 4)) {
      pp->exif_off = o + 8; pp->exif_len = len;
    }
    o += 12 + (size_t)len;
  }
}

static void priv_free(void *p) { free(p); }

static iio_rc scan(iio_in in, iio_scan *s) {
  png_priv *pp = calloc(1, sizeof *pp);
  if (!pp) return IIO_NOMEM;
  bool end;
  iio_rc rc = walk(in, pp, &end);
  if (rc != IIO_OK) { free(pp); return rc; }
  s->count = 1;
  s->complete = end ? 1 : 0;
  s->end = end;
  s->priv = pp; s->free_priv = priv_free;
  return IIO_OK;
}

static iio_rc frame_props(iio_in in, const iio_scan *s, size_t i, CFMutableDictionaryRef d) {
  (void)i;
  const png_priv *pp = s->priv;
  bool gray = pp->ctype == 0 || pp->ctype == 4;
  bool alpha = pp->ctype == 4 || pp->ctype == 6 || pp->trns;
  iio_set_basic(d, pp->w, pp->h, pp->depth, gray, alpha, pp->ctype == 3);
  CFMutableDictionaryRef png = iio_sub(d, kCGImagePropertyPNGDictionary);
  iio_set_int(png, kCGImagePropertyPNGInterlaceType, pp->interlace);
  if (pp->have_gama) iio_set_double(png, kCGImagePropertyPNGGamma, pp->gama / 100000.0);
  if (pp->have_srgb) iio_set_int(png, kCGImagePropertyPNGsRGBIntent, pp->srgb);
  if (pp->have_phys && pp->phys_unit == 1) {
    iio_set_int(png, kCGImagePropertyPNGXPixelsPerMeter, pp->ppm_x);
    iio_set_int(png, kCGImagePropertyPNGYPixelsPerMeter, pp->ppm_y);
    iio_set_int(d, kCGImagePropertyDPIWidth, (long long)(pp->ppm_x * 0.0254 + 0.5));
    iio_set_int(d, kCGImagePropertyDPIHeight, (long long)(pp->ppm_y * 0.0254 + 0.5));
  }
  if (pp->exif_len) iio_exif_props(in.p + pp->exif_off, pp->exif_len, 0, d);
  return IIO_OK;
}

/* ---- libpng decode from memory */
typedef struct { const uint8_t *p; size_t n, o; bool short_read; } memsrc;
static void mem_read(png_structp png, png_bytep out, size_t k) {
  memsrc *m = png_get_io_ptr(png);
  if (k > m->n - m->o) { m->short_read = true; png_error(png, "truncated"); }
  memcpy(out, m->p + m->o, k); m->o += k;
}
static void quiet_warning(png_structp png, png_const_charp msg) { (void)png; (void)msg; }
static void quiet_error(png_structp png, png_const_charp msg) { (void)msg; png_longjmp(png, 1); }

iio_rc iio_png_decode_mem(const uint8_t *p, size_t n, iio_bitmap *out) {
  memset(out, 0, sizeof *out);
  memsrc m = {p, n, 0, false};
  png_structp png = png_create_read_struct(PNG_LIBPNG_VER_STRING, NULL, quiet_error, quiet_warning);
  if (!png) return IIO_NOMEM;
  png_infop info = png_create_info_struct(png);
  volatile iio_rc rc = IIO_INVALID;
  png_bytep *volatile rows = NULL;
  if (!info) { png_destroy_read_struct(&png, NULL, NULL); return IIO_NOMEM; }
  if (setjmp(png_jmpbuf(png))) {
    if (m.short_read) rc = IIO_NEED_MORE;
    goto fail;
  }
  png_set_read_fn(png, &m, mem_read);
  png_set_user_limits(png, 1u << 16, 1u << 16);
  png_read_info(png, info);
  png_uint_32 w = png_get_image_width(png, info), h = png_get_image_height(png, info);
  int ct = png_get_color_type(png, info), depth = png_get_bit_depth(png, info);
  bool trns = png_get_valid(png, info, PNG_INFO_tRNS);
  bool gray_out = (ct == PNG_COLOR_TYPE_GRAY) && !trns;
  if (depth == 16) png_set_strip_16(png);
  if (ct == PNG_COLOR_TYPE_PALETTE) png_set_palette_to_rgb(png);
  if (ct == PNG_COLOR_TYPE_GRAY && depth < 8) png_set_expand_gray_1_2_4_to_8(png);
  if (trns) png_set_tRNS_to_alpha(png);
  if (!gray_out && (ct == PNG_COLOR_TYPE_GRAY || ct == PNG_COLOR_TYPE_GRAY_ALPHA)) png_set_gray_to_rgb(png);
  if (!gray_out) png_set_filler(png, 0xff, PNG_FILLER_AFTER);
  png_set_interlace_handling(png);
  png_read_update_info(png, info);
  if (!iio_bitmap_alloc(out, w, h, gray_out)) { rc = IIO_NOMEM; goto fail; }
  if (png_get_rowbytes(png, info) != (size_t)w * (gray_out ? 1 : 4)) goto fail;
  rows = malloc(sizeof *rows * h);
  if (!rows) { rc = IIO_NOMEM; goto fail; }
  for (png_uint_32 y = 0; y < h; y++) rows[y] = out->px + (size_t)y * w * (gray_out ? 1 : 4);
  png_read_image(png, rows);
  png_read_end(png, NULL);
  out->alpha = ct == PNG_COLOR_TYPE_GRAY_ALPHA || ct == PNG_COLOR_TYPE_RGB_ALPHA || trns;
  free(rows);
  png_destroy_read_struct(&png, &info, NULL);
  return IIO_OK;
fail:
  free(rows);
  iio_bitmap_free(out);
  png_destroy_read_struct(&png, &info, NULL);
  return rc;
}

iio_rc iio_png_info_mem(const uint8_t *p, size_t n, uint32_t *w, uint32_t *h, int *depth, bool *alpha, bool *gray, bool *indexed) {
  png_priv pp;
  bool end;
  iio_in in = {p, n, true};
  iio_rc rc = walk(in, &pp, &end);
  if (rc != IIO_OK) return rc;
  *w = pp.w; *h = pp.h; *depth = pp.depth;
  *gray = pp.ctype == 0 || pp.ctype == 4;
  *alpha = pp.ctype == 4 || pp.ctype == 6 || pp.trns;
  *indexed = pp.ctype == 3;
  return end ? IIO_OK : IIO_NEED_MORE;
}

static iio_rc decode(iio_in in, const iio_scan *s, size_t i, iio_bitmap *out) {
  (void)s; (void)i;
  return iio_png_decode_mem(in.p, in.n, out);
}

/* ---- encode */
static void mem_write(png_structp png, png_bytep d, size_t k) {
  iio_buf *b = png_get_io_ptr(png);
  iio_buf_put(b, d, k);
  if (b->oom) png_error(png, "oom");
}
static void mem_flush(png_structp png) { (void)png; }

iio_rc iio_png_encode_bitmap(const iio_bitmap *bm, CFDictionaryRef props, iio_buf *out) {
  png_structp png = png_create_write_struct(PNG_LIBPNG_VER_STRING, NULL, quiet_error, quiet_warning);
  if (!png) return IIO_NOMEM;
  png_infop info = png_create_info_struct(png);
  png_bytep *volatile rows = NULL;
  iio_buf exif = {0};
  if (!info) { png_destroy_write_struct(&png, NULL); return IIO_NOMEM; }
  if (setjmp(png_jmpbuf(png))) {
    free(rows); iio_buf_free(&exif);
    png_destroy_write_struct(&png, &info);
    return IIO_NOMEM;
  }
  png_set_write_fn(png, out, mem_write, mem_flush);
  int ct = bm->gray ? PNG_COLOR_TYPE_GRAY : bm->alpha ? PNG_COLOR_TYPE_RGB_ALPHA : PNG_COLOR_TYPE_RGB;
  png_set_IHDR(png, info, bm->w, bm->h, 8, ct, PNG_INTERLACE_NONE, PNG_COMPRESSION_TYPE_DEFAULT, PNG_FILTER_TYPE_DEFAULT);
  double dx, dy;
  if (iio_get_double(props, kCGImagePropertyDPIWidth, &dx) && iio_get_double(props, kCGImagePropertyDPIHeight, &dy) && dx > 0 && dy > 0)
    png_set_pHYs(png, info, (png_uint_32)(dx / 0.0254 + 0.5), (png_uint_32)(dy / 0.0254 + 0.5), PNG_RESOLUTION_METER);
  if (iio_exif_build(props, &exif) && !exif.oom) png_set_eXIf_1(png, info, (png_uint_32)exif.n, exif.p);
  png_write_info(png, info);
  if (!bm->gray && !bm->alpha) png_set_filler(png, 0, PNG_FILLER_AFTER); /* drop the unused alpha byte */
  rows = malloc(sizeof *rows * bm->h);
  if (!rows) png_error(png, "oom");
  size_t stride = (size_t)bm->w * (bm->gray ? 1 : 4);
  for (uint32_t y = 0; y < bm->h; y++) rows[y] = bm->px + y * stride;
  png_write_image(png, rows);
  png_write_end(png, info);
  free(rows); iio_buf_free(&exif);
  png_destroy_write_struct(&png, &info);
  return out->oom ? IIO_NOMEM : IIO_OK;
}

static iio_rc encode(iio_enc *e) {
  if (e->count != 1) return IIO_UNSUPPORTED; /* APNG writing is a child ticket */
  return iio_png_encode_bitmap(&e->frames[0].bm, e->frames[0].props, &e->out);
}

const iio_codec iio_png = {"public.png", "png", sniff, scan, NULL, frame_props, decode, encode};
