/* Tirol ImageIO (Q04): JPEG over libjpeg-turbo. The marker walk (structure, status,
 * properties) is our own, from ITU T.81 / JFIF 1.02 / EXIF 2.32; pixels come from
 * libjpeg. Original code. */
#include "iio.h"
#include <setjmp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <jpeglib.h>
#include <jerror.h>

static int sniff(const uint8_t *p, size_t n) {
  static const uint8_t m[3] = {0xff, 0xd8, 0xff};
  size_t k = n < 3 ? n : 3;
  if (memcmp(p, m, k)) return 0;
  return n < 3 ? -1 : 1;
}

typedef struct {
  uint32_t w, h;
  int comps, precision;
  bool progressive, jfif, adobe;
  uint8_t jfif_major, jfif_minor, density_unit, adobe_transform;
  uint16_t xd, yd;
  size_t exif_off, exif_len;
} jpeg_priv;

static bool is_sof(uint8_t m) { return m >= 0xc0 && m <= 0xcf && m != 0xc4 && m != 0xc8 && m != 0xcc; }

/* Walk markers; past SOS skip entropy-coded data (FF00 stuffing, RSTn) to the next
 * marker. count = 1 once SOF is seen, complete once EOI is. */
static iio_rc walk(iio_in in, jpeg_priv *jp, bool *end) {
  const uint8_t *p = in.p;
  size_t n = in.n, o = 2;
  bool sof = false;
  *end = false;
  memset(jp, 0, sizeof *jp);
  if (n < 3) return IIO_NEED_MORE;
  if (p[0] != 0xff || p[1] != 0xd8) return IIO_INVALID;
  for (;;) {
    if (!fits(o, 2, n)) return sof ? IIO_OK : IIO_NEED_MORE;
    if (p[o] != 0xff) return IIO_INVALID;
    uint8_t m = p[o + 1];
    if (m == 0xff) { o++; continue; } /* fill byte */
    if (m == 0xd9) { if (!sof) return IIO_INVALID; *end = true; return IIO_OK; }
    if (m == 0xd8 || m == 0x00 || (m >= 0xd0 && m <= 0xd7) || m == 0x01) return IIO_INVALID;
    if (!fits(o, 4, n)) return sof ? IIO_OK : IIO_NEED_MORE;
    size_t len = rd_be16(p + o + 2);
    if (len < 2) return IIO_INVALID;
    if (!fits(o + 2, len, n)) return sof ? IIO_OK : IIO_NEED_MORE;
    const uint8_t *d = p + o + 4;
    size_t dl = len - 2;
    if (is_sof(m)) {
      if (sof) return IIO_INVALID;
      if (dl < 6) return IIO_INVALID;
      jp->precision = d[0];
      jp->h = rd_be16(d + 1); jp->w = rd_be16(d + 3); jp->comps = d[5];
      if (!jp->w || !jp->comps || dl < 6 + 3u * jp->comps) return IIO_INVALID;
      if (!jp->h) return IIO_UNSUPPORTED; /* DNL-defined height */
      jp->progressive = m == 0xc2 || m == 0xc6 || m == 0xca || m == 0xce;
      sof = true;
    } else if (m == 0xe0 && dl >= 14 && !memcmp(d, "JFIF\0", 5)) {
      jp->jfif = true; jp->jfif_major = d[5]; jp->jfif_minor = d[6];
      jp->density_unit = d[7]; jp->xd = rd_be16(d + 8); jp->yd = rd_be16(d + 10);
    } else if (m == 0xe1 && dl >= 6 && !memcmp(d, "Exif\0\0", 6) && !jp->exif_len) {
      jp->exif_off = (size_t)(d - p) + 6; jp->exif_len = dl - 6;
    } else if (m == 0xee && dl >= 12 && !memcmp(d, "Adobe", 5)) {
      jp->adobe = true; jp->adobe_transform = d[11];
    }
    o += 2 + len;
    if (m == 0xda) { /* SOS: skip entropy-coded data */
      if (!sof) return IIO_INVALID;
      for (;;) {
        if (!fits(o, 2, n)) return IIO_OK;
        if (p[o] == 0xff && p[o + 1] != 0x00 && !(p[o + 1] >= 0xd0 && p[o + 1] <= 0xd7) && p[o + 1] != 0xff) break;
        o++;
      }
    }
  }
}

static void priv_free(void *p) { free(p); }
static iio_rc scan(iio_in in, iio_scan *s) {
  jpeg_priv *jp = calloc(1, sizeof *jp);
  if (!jp) return IIO_NOMEM;
  bool end;
  iio_rc rc = walk(in, jp, &end);
  if (rc == IIO_UNSUPPORTED) iio_unsupported("imageio_jpeg_dnl");
  if (rc != IIO_OK) { free(jp); return rc == IIO_UNSUPPORTED ? IIO_INVALID : rc; }
  s->count = 1; s->complete = end; s->end = end;
  s->priv = jp; s->free_priv = priv_free;
  return IIO_OK;
}

static iio_rc frame_props(iio_in in, const iio_scan *s, size_t i, CFMutableDictionaryRef d) {
  (void)i;
  const jpeg_priv *jp = s->priv;
  iio_set_basic(d, jp->w, jp->h, jp->precision, jp->comps == 1, false, false);
  if (jp->comps == 4) CFDictionarySetValue(d, kCGImagePropertyColorModel, kCGImagePropertyColorModelCMYK);
  if (jp->jfif) {
    CFMutableDictionaryRef j = iio_sub(d, kCGImagePropertyJFIFDictionary);
    CFMutableArrayRef v = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
    long long parts[3] = {jp->jfif_major, jp->jfif_minor / 10 % 10, jp->jfif_minor % 10};
    for (int k = 0; k < 3; k++) { CFNumberRef x = CFNumberCreate(NULL, kCFNumberSInt64Type, &parts[k]); CFArrayAppendValue(v, x); CFRelease(x); }
    CFDictionarySetValue(j, kCGImagePropertyJFIFVersion, v); CFRelease(v);
    iio_set_int(j, kCGImagePropertyJFIFXDensity, jp->xd);
    iio_set_int(j, kCGImagePropertyJFIFYDensity, jp->yd);
    iio_set_int(j, kCGImagePropertyJFIFDensityUnit, jp->density_unit);
    iio_set_bool(j, kCGImagePropertyJFIFIsProgressive, jp->progressive);
    if (jp->density_unit == 1) { iio_set_int(d, kCGImagePropertyDPIWidth, jp->xd); iio_set_int(d, kCGImagePropertyDPIHeight, jp->yd); }
    else if (jp->density_unit == 2) { iio_set_int(d, kCGImagePropertyDPIWidth, (long long)(jp->xd * 2.54 + 0.5)); iio_set_int(d, kCGImagePropertyDPIHeight, (long long)(jp->yd * 2.54 + 0.5)); }
  }
  if (jp->exif_len) iio_exif_props(in.p + jp->exif_off, jp->exif_len, 0, d);
  return IIO_OK;
}

/* ---- libjpeg plumbing */
typedef struct { struct jpeg_error_mgr pub; jmp_buf jb; bool hit_eof; } jerr;
static void on_error(j_common_ptr c) { longjmp(((jerr *)c->err)->jb, 1); }
static void on_message(j_common_ptr c, int level) {
  jerr *e = (jerr *)c->err;
  /* A warning (level -1) that the data ended early would make libjpeg pad the image
   * with gray; Tirol refuses such partial images. */
  if (level == -1 && c->err->msg_code == JWRN_JPEG_EOF) e->hit_eof = true;
}

static iio_rc decode(iio_in in, const iio_scan *s, size_t i, iio_bitmap *out) {
  (void)i;
  const jpeg_priv *jp = s->priv;
  memset(out, 0, sizeof *out);
  if (jp->comps != 1 && jp->comps != 3) { iio_unsupported("imageio_jpeg_cmyk"); return IIO_UNSUPPORTED; }
  if (jp->precision != 8) { iio_unsupported("imageio_jpeg_12bit"); return IIO_UNSUPPORTED; }
  struct jpeg_decompress_struct c;
  jerr e;
  memset(&e, 0, sizeof e);
  c.err = jpeg_std_error(&e.pub);
  e.pub.error_exit = on_error;
  e.pub.emit_message = on_message;
  volatile iio_rc rc = IIO_INVALID;
  if (setjmp(e.jb)) goto fail;
  jpeg_create_decompress(&c);
  jpeg_mem_src(&c, in.p, (unsigned long)in.n);
  if (jpeg_read_header(&c, TRUE) != JPEG_HEADER_OK) goto fail;
  bool gray = c.num_components == 1;
  c.out_color_space = gray ? JCS_GRAYSCALE : JCS_EXT_RGBA;
  jpeg_start_decompress(&c);
  if (c.output_width != jp->w || c.output_height != jp->h) goto fail;
  if (!iio_bitmap_alloc(out, c.output_width, c.output_height, gray)) { rc = IIO_NOMEM; goto fail; }
  size_t stride = (size_t)out->w * (gray ? 1 : 4);
  while (c.output_scanline < c.output_height) {
    JSAMPROW row = out->px + stride * c.output_scanline;
    jpeg_read_scanlines(&c, &row, 1);
    if (e.hit_eof) goto fail;
  }
  jpeg_finish_decompress(&c);
  if (e.hit_eof) goto fail;
  jpeg_destroy_decompress(&c);
  return IIO_OK;
fail:
  jpeg_destroy_decompress(&c);
  iio_bitmap_free(out);
  return rc;
}

static iio_rc encode(iio_enc *en) {
  if (en->count != 1) return IIO_UNSUPPORTED;
  const iio_bitmap *bm = &en->frames[0].bm;
  CFDictionaryRef props = en->frames[0].props;
  double q = -1;
  if (!iio_get_double(props, kCGImageDestinationLossyCompressionQuality, &q))
    iio_get_double(en->container, kCGImageDestinationLossyCompressionQuality, &q);
  int quality = q < 0 ? 75 : q > 1 ? 100 : (int)(q * 100 + 0.5);
  struct jpeg_compress_struct c;
  jerr e;
  memset(&e, 0, sizeof e);
  c.err = jpeg_std_error(&e.pub);
  e.pub.error_exit = on_error;
  e.pub.emit_message = on_message;
  unsigned char *volatile mem = NULL;
  unsigned long memn = 0;
  iio_buf exif = {0};
  if (setjmp(e.jb)) { jpeg_destroy_compress(&c); free(mem); iio_buf_free(&exif); return IIO_INVALID; }
  jpeg_create_compress(&c);
  jpeg_mem_dest(&c, (unsigned char **)&mem, &memn);
  c.image_width = bm->w; c.image_height = bm->h;
  c.input_components = bm->gray ? 1 : 4;
  c.in_color_space = bm->gray ? JCS_GRAYSCALE : JCS_EXT_RGBX; /* alpha is dropped: JPEG has none */
  jpeg_set_defaults(&c);
  jpeg_set_quality(&c, quality, TRUE);
  double dx, dy;
  if (iio_get_double(props, kCGImagePropertyDPIWidth, &dx) && iio_get_double(props, kCGImagePropertyDPIHeight, &dy) && dx > 0 && dy > 0 && dx < 65536 && dy < 65536) {
    c.density_unit = 1; c.X_density = (UINT16)(dx + 0.5); c.Y_density = (UINT16)(dy + 0.5);
  } else {
    c.density_unit = 1; c.X_density = 72; c.Y_density = 72;
  }
  jpeg_start_compress(&c, TRUE);
  if (iio_exif_build(props, &exif) && !exif.oom && exif.n + 6 <= 65533) {
    iio_buf app1 = {0};
    iio_buf_put(&app1, "Exif\0\0", 6); iio_buf_put(&app1, exif.p, exif.n);
    if (!app1.oom) jpeg_write_marker(&c, JPEG_APP0 + 1, app1.p, (unsigned)app1.n);
    iio_buf_free(&app1);
  }
  size_t stride = (size_t)bm->w * (bm->gray ? 1 : 4);
  while (c.next_scanline < c.image_height) {
    JSAMPROW row = bm->px + stride * c.next_scanline;
    jpeg_write_scanlines(&c, &row, 1);
  }
  jpeg_finish_compress(&c);
  jpeg_destroy_compress(&c);
  iio_buf_put(&en->out, mem, memn);
  free(mem); iio_buf_free(&exif);
  return en->out.oom ? IIO_NOMEM : IIO_OK;
}

const iio_codec iio_jpeg = {"public.jpeg", "jpeg", sniff, scan, NULL, frame_props, decode, encode};
