/* Tirol ImageIO (Q04): TIFF over libtiff. The IFD walk (page count, status) is our
 * own, from TIFF 6.0; tags, pixels and writing go through libtiff. Original code. */
#include "iio.h"
#include <stdlib.h>
#include <string.h>
#include <tiffio.h>

static int sniff(const uint8_t *p, size_t n) {
  static const uint8_t le[4] = {'I', 'I', 42, 0}, be[4] = {'M', 'M', 0, 42}, ble[4] = {'I', 'I', 43, 0}, bbe[4] = {'M', 'M', 0, 43};
  size_t k = n < 4 ? n : 4;
  if (memcmp(p, le, k) && memcmp(p, be, k) && memcmp(p, ble, k) && memcmp(p, bbe, k)) return 0;
  return n < 4 ? -1 : 1;
}

#define MAX_PAGES 4096
static uint32_t g16(const uint8_t *p, bool le) { return le ? rd_le16(p) : rd_be16(p); }
static uint32_t g32(const uint8_t *p, bool le) { return le ? rd_le32(p) : rd_be32(p); }

/* End of the pixel data an IFD references (max offset+count over strips or tiles);
 * *ok false when the arrays themselves lie beyond the data. */
static uint64_t data_end(const uint8_t *p, size_t n, bool le, size_t ifd, uint16_t k, bool *ok) {
  size_t offs_at = 0, cnts_at = 0;
  uint32_t offs_n = 0, cnts_n = 0;
  uint16_t offs_t = 0, cnts_t = 0;
  *ok = true;
  for (uint16_t i = 0; i < k; i++) {
    const uint8_t *e = p + ifd + 2 + (size_t)i * 12;
    uint16_t tag = (uint16_t)g16(e, le), type = (uint16_t)g16(e + 2, le);
    uint32_t cnt = g32(e + 4, le);
    size_t sz = type == 3 ? 2 : type == 4 ? 4 : 0;
    if (!sz) continue;
    if (cnt > n / sz + 1) { *ok = false; return 0; }
    size_t at = (size_t)cnt * sz <= 4 ? (size_t)(e + 8 - p) : g32(e + 8, le);
    if (tag == 273 || tag == 324) { offs_at = at; offs_n = cnt; offs_t = type; }
    if (tag == 279 || tag == 325) { cnts_at = at; cnts_n = cnt; cnts_t = type; }
  }
  if (!offs_n || offs_n != cnts_n) return 0;
  size_t os = offs_t == 3 ? 2 : 4, cs = cnts_t == 3 ? 2 : 4;
  if (!fits(offs_at, (size_t)offs_n * os, n) || !fits(cnts_at, (size_t)cnts_n * cs, n)) { *ok = false; return 0; }
  uint64_t end = 0;
  for (uint32_t i = 0; i < offs_n; i++) {
    uint64_t o = os == 2 ? g16(p + offs_at + i * os, le) : g32(p + offs_at + i * os, le);
    uint64_t c = cs == 2 ? g16(p + cnts_at + i * cs, le) : g32(p + cnts_at + i * cs, le);
    if (o + c > end) end = o + c;
  }
  return end;
}

static iio_rc scan(iio_in in, iio_scan *s) {
  const uint8_t *p = in.p;
  size_t n = in.n;
  if (n < 8) return IIO_NEED_MORE;
  bool le = p[0] == 'I';
  if (g16(p + 2, le) == 43) { iio_unsupported("imageio_bigtiff"); return IIO_INVALID; }
  size_t ifd = g32(p + 4, le);
  size_t seen[64];
  int nseen = 0;
  while (ifd) {
    if (ifd < 8 || s->count >= MAX_PAGES) return IIO_INVALID;
    for (int i = 0; i < nseen; i++) if (seen[i] == ifd) return IIO_INVALID; /* loop */
    if (nseen < 64) seen[nseen++] = ifd;
    if (!fits(ifd, 2, n)) return s->count ? IIO_OK : IIO_NEED_MORE;
    uint16_t k = (uint16_t)g16(p + ifd, le);
    if (!k) return IIO_INVALID;
    if (!fits(ifd + 2, (size_t)k * 12 + 4, n)) return s->count ? IIO_OK : IIO_NEED_MORE;
    s->count++;
    bool ok;
    uint64_t end = data_end(p, n, le, ifd, k, &ok);
    if (ok && end <= n && s->complete == s->count - 1) s->complete = s->count;
    ifd = g32(p + ifd + 2 + (size_t)k * 12, le);
  }
  s->end = true;
  return IIO_OK;
}

/* ---- libtiff over memory */
typedef struct { uint8_t *p; size_t n, cap, pos; bool ro, oom; } memf;
static tmsize_t m_read(thandle_t h, void *buf, tmsize_t k) {
  memf *m = h;
  size_t want = k < 0 ? 0 : (size_t)k;
  if (m->pos >= m->n) return 0;
  if (want > m->n - m->pos) want = m->n - m->pos;
  memcpy(buf, m->p + m->pos, want); m->pos += want;
  return (tmsize_t)want;
}
static tmsize_t m_write(thandle_t h, void *buf, tmsize_t k) {
  memf *m = h;
  if (m->ro || k < 0) return -1;
  size_t need = m->pos + (size_t)k;
  if (need > m->cap) {
    size_t c = m->cap ? m->cap : 4096;
    while (c < need) c *= 2;
    uint8_t *q = realloc(m->p, c);
    if (!q) { m->oom = true; return -1; }
    memset(q + m->cap, 0, c - m->cap);
    m->p = q; m->cap = c;
  }
  memcpy(m->p + m->pos, buf, (size_t)k); m->pos = need;
  if (need > m->n) m->n = need;
  return k;
}
static toff_t m_seek(thandle_t h, toff_t off, int whence) {
  memf *m = h;
  uint64_t base = whence == SEEK_SET ? 0 : whence == SEEK_CUR ? m->pos : m->n;
  uint64_t np = base + off;
  if (np > (uint64_t)1 << 40) return (toff_t)-1;
  m->pos = (size_t)np;
  return np;
}
static int m_close(thandle_t h) { (void)h; return 0; }
static toff_t m_size(thandle_t h) { return ((memf *)h)->n; }
static int m_map(thandle_t h, void **base, toff_t *size) { (void)h; (void)base; (void)size; return 0; }
static void m_unmap(thandle_t h, void *base, toff_t size) { (void)h; (void)base; (void)size; }
static int quiet(TIFF *t, void *ud, const char *mod, const char *fmt, va_list ap) {
  (void)t; (void)ud; (void)mod; (void)fmt; (void)ap;
  return 1; /* handled: libtiff prints nothing */
}

static TIFF *open_mem(memf *m, const char *mode) {
  TIFFOpenOptions *o = TIFFOpenOptionsAlloc();
  if (!o) return NULL;
  TIFFOpenOptionsSetErrorHandlerExtR(o, quiet, NULL);
  TIFFOpenOptionsSetWarningHandlerExtR(o, quiet, NULL);
  TIFFOpenOptionsSetMaxSingleMemAlloc(o, (tmsize_t)1 << 30);
  TIFF *t = TIFFClientOpenExt("mem", mode, m, m_read, m_write, m_seek, m_close, m_size, m_map, m_unmap, o);
  TIFFOpenOptionsFree(o);
  return t;
}

static TIFF *open_page(iio_in in, memf *m, size_t i) {
  *m = (memf){(uint8_t *)in.p, in.n, in.n, 0, true, false};
  TIFF *t = open_mem(m, "rm");
  if (!t) return NULL;
  if (i > 65535 || !TIFFSetDirectory(t, (tdir_t)i)) { TIFFClose(t); return NULL; }
  return t;
}

static iio_rc frame_props(iio_in in, const iio_scan *s, size_t i, CFMutableDictionaryRef d) {
  (void)s;
  memf m;
  TIFF *t = open_page(in, &m, i);
  if (!t) return IIO_INVALID;
  uint32_t w = 0, h = 0;
  uint16_t bps = 1, spp = 1, photo = PHOTOMETRIC_MINISBLACK, nextra = 0, *extra = NULL, unit = RESUNIT_INCH;
  float xr = 0, yr = 0;
  TIFFGetField(t, TIFFTAG_IMAGEWIDTH, &w);
  TIFFGetField(t, TIFFTAG_IMAGELENGTH, &h);
  TIFFGetFieldDefaulted(t, TIFFTAG_BITSPERSAMPLE, &bps);
  TIFFGetFieldDefaulted(t, TIFFTAG_SAMPLESPERPIXEL, &spp);
  TIFFGetField(t, TIFFTAG_PHOTOMETRIC, &photo);
  TIFFGetFieldDefaulted(t, TIFFTAG_EXTRASAMPLES, &nextra, &extra);
  TIFFGetFieldDefaulted(t, TIFFTAG_RESOLUTIONUNIT, &unit);
  bool have_x = TIFFGetField(t, TIFFTAG_XRESOLUTION, &xr), have_y = TIFFGetField(t, TIFFTAG_YRESOLUTION, &yr);
  TIFFClose(t);
  bool gray = photo == PHOTOMETRIC_MINISBLACK || photo == PHOTOMETRIC_MINISWHITE;
  iio_set_basic(d, w, h, bps, gray, nextra > 0, photo == PHOTOMETRIC_PALETTE);
  if (photo == PHOTOMETRIC_SEPARATED) CFDictionarySetValue(d, kCGImagePropertyColorModel, kCGImagePropertyColorModelCMYK);
  double k = unit == RESUNIT_CENTIMETER ? 2.54 : unit == RESUNIT_INCH ? 1 : 0;
  if (k && have_x && have_y) {
    iio_set_double(d, kCGImagePropertyDPIWidth, xr * k);
    iio_set_double(d, kCGImagePropertyDPIHeight, yr * k);
  }
  iio_exif_props(in.p, in.n, i, d);
  return IIO_OK;
}

static iio_rc decode(iio_in in, const iio_scan *s, size_t i, iio_bitmap *out) {
  (void)s;
  memset(out, 0, sizeof *out);
  memf m;
  TIFF *t = open_page(in, &m, i);
  if (!t) return IIO_INVALID;
  iio_rc rc = IIO_INVALID;
  char emsg[1024];
  TIFFRGBAImage img;
  uint32_t *raster = NULL;
  uint16_t photo = 0, orient = ORIENTATION_TOPLEFT;
  TIFFGetField(t, TIFFTAG_PHOTOMETRIC, &photo);
  TIFFGetFieldDefaulted(t, TIFFTAG_ORIENTATION, &orient);
  if (!TIFFRGBAImageOK(t, emsg) || !TIFFRGBAImageBegin(&img, t, 0, emsg)) {
    iio_unsupported("imageio_tiff_variant");
    TIFFClose(t);
    return IIO_UNSUPPORTED;
  }
  /* Ask for the stored orientation: ImageIO hands back stored pixels and reports
   * the Orientation property separately. */
  img.req_orientation = orient;
  uint32_t w = img.width, h = img.height;
  bool gray = (photo == PHOTOMETRIC_MINISBLACK || photo == PHOTOMETRIC_MINISWHITE) && !img.alpha;
  if (!iio_bitmap_alloc(out, w, h, false)) { rc = IIO_NOMEM; goto done; }
  raster = malloc((size_t)w * h * 4);
  if (!raster) { rc = IIO_NOMEM; goto done; }
  if (!TIFFRGBAImageGet(&img, raster, w, h)) goto done;
  for (size_t k = 0, n = (size_t)w * h; k < n; k++) {
    uint32_t v = raster[k];
    uint8_t *q = out->px + 4 * k, a = (uint8_t)TIFFGetA(v);
    q[0] = (uint8_t)TIFFGetR(v); q[1] = (uint8_t)TIFFGetG(v); q[2] = (uint8_t)TIFFGetB(v); q[3] = a;
    if (img.alpha && a && a < 255) /* TIFFRGBAImage yields premultiplied samples */
      for (int c = 0; c < 3; c++) { unsigned x = (q[c] * 255u + a / 2) / a; q[c] = (uint8_t)(x > 255 ? 255 : x); }
  }
  out->alpha = img.alpha != 0;
  if (gray) {
    size_t n = (size_t)w * h;
    for (size_t k = 0; k < n; k++) out->px[k] = out->px[4 * k];
    out->gray = true;
  }
  rc = IIO_OK;
done:
  free(raster);
  TIFFRGBAImageEnd(&img);
  TIFFClose(t);
  if (rc != IIO_OK) iio_bitmap_free(out);
  return rc;
}

static bool put_str(TIFF *t, uint32_t tag, CFDictionaryRef d, CFStringRef k) {
  char s[256];
  return !iio_get_str(d, k, s, sizeof s) || TIFFSetField(t, tag, s);
}

static iio_rc encode(iio_enc *e) {
  memf m = {0};
  TIFF *t = open_mem(&m, "w");
  if (!t) return IIO_NOMEM;
  iio_rc rc = IIO_INVALID;
  for (size_t fi = 0; fi < e->count; fi++) {
    const iio_bitmap *bm = &e->frames[fi].bm;
    CFDictionaryRef props = e->frames[fi].props;
    CFDictionaryRef td = iio_get_dict(props, kCGImagePropertyTIFFDictionary);
    long long comp = COMPRESSION_NONE;
    iio_get_int(td, kCGImagePropertyTIFFCompression, &comp);
    if (comp != COMPRESSION_NONE && comp != COMPRESSION_LZW && comp != COMPRESSION_PACKBITS) comp = COMPRESSION_NONE;
    int spp = bm->gray ? 1 : bm->alpha ? 4 : 3;
    bool ok = TIFFSetField(t, TIFFTAG_IMAGEWIDTH, bm->w) && TIFFSetField(t, TIFFTAG_IMAGELENGTH, bm->h) &&
              TIFFSetField(t, TIFFTAG_BITSPERSAMPLE, 8) && TIFFSetField(t, TIFFTAG_SAMPLESPERPIXEL, spp) &&
              TIFFSetField(t, TIFFTAG_PHOTOMETRIC, bm->gray ? PHOTOMETRIC_MINISBLACK : PHOTOMETRIC_RGB) &&
              TIFFSetField(t, TIFFTAG_PLANARCONFIG, PLANARCONFIG_CONTIG) &&
              TIFFSetField(t, TIFFTAG_COMPRESSION, (uint16_t)comp) &&
              TIFFSetField(t, TIFFTAG_ROWSPERSTRIP, TIFFDefaultStripSize(t, 0));
    if (ok && bm->alpha && !bm->gray) { uint16_t ex = EXTRASAMPLE_UNASSALPHA; ok = TIFFSetField(t, TIFFTAG_EXTRASAMPLES, 1, &ex); }
    int o = iio_orientation(props);
    if (ok && o) ok = TIFFSetField(t, TIFFTAG_ORIENTATION, (uint16_t)o);
    double dx, dy;
    if (ok && iio_get_double(props, kCGImagePropertyDPIWidth, &dx) && iio_get_double(props, kCGImagePropertyDPIHeight, &dy))
      ok = TIFFSetField(t, TIFFTAG_XRESOLUTION, (float)dx) && TIFFSetField(t, TIFFTAG_YRESOLUTION, (float)dy) &&
           TIFFSetField(t, TIFFTAG_RESOLUTIONUNIT, RESUNIT_INCH);
    ok = ok && put_str(t, TIFFTAG_MAKE, td, kCGImagePropertyTIFFMake) && put_str(t, TIFFTAG_MODEL, td, kCGImagePropertyTIFFModel) &&
         put_str(t, TIFFTAG_SOFTWARE, td, kCGImagePropertyTIFFSoftware) && put_str(t, TIFFTAG_DATETIME, td, kCGImagePropertyTIFFDateTime);
    if (ok && e->count > 1) ok = TIFFSetField(t, TIFFTAG_SUBFILETYPE, FILETYPE_PAGE) && TIFFSetField(t, TIFFTAG_PAGENUMBER, (uint16_t)fi, (uint16_t)e->count);
    size_t src_stride = (size_t)bm->w * (bm->gray ? 1 : 4);
    uint8_t *row = ok ? malloc((size_t)bm->w * spp) : NULL;
    if (ok && !row) { rc = IIO_NOMEM; ok = false; }
    for (uint32_t y = 0; ok && y < bm->h; y++) {
      const uint8_t *src = bm->px + y * src_stride;
      if (spp == 3) for (uint32_t x = 0; x < bm->w; x++) memcpy(row + 3 * x, src + 4 * x, 3);
      else memcpy(row, src, (size_t)bm->w * spp);
      ok = TIFFWriteScanline(t, row, y, 0) == 1;
    }
    free(row);
    if (ok) ok = TIFFWriteDirectory(t);
    if (!ok) { TIFFClose(t); free(m.p); return m.oom ? IIO_NOMEM : rc; }
  }
  TIFFClose(t);
  if (!m.oom) { iio_buf_put(&e->out, m.p, m.n); rc = e->out.oom ? IIO_NOMEM : IIO_OK; }
  else rc = IIO_NOMEM;
  free(m.p);
  return rc;
}

const iio_codec iio_tiff = {"public.tiff", "tiff", sniff, scan, NULL, frame_props, decode, encode};
