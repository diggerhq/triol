/* Tirol ImageIO (Q04): ICO (Windows icon) reader. Each directory entry is a PNG or
 * a DIB with an AND mask. Own code from Microsoft's published ICONDIR layout. */
#include "iio.h"
#include <stdlib.h>
#include <string.h>

static int sniff(const uint8_t *p, size_t n) {
  static const uint8_t ico[4] = {0, 0, 1, 0}, cur[4] = {0, 0, 2, 0};
  size_t k = n < 4 ? n : 4;
  if (memcmp(p, ico, k) && memcmp(p, cur, k)) return 0;
  if (n < 6) return -1;
  return rd_le16(p + 4) ? 1 : 0;
}

static const uint8_t PNGSIG[8] = {0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n'};

static void entry(iio_in in, size_t i, size_t *off, size_t *len) {
  const uint8_t *e = in.p + 6 + 16 * i;
  *len = rd_le32(e + 8); *off = rd_le32(e + 12);
}

static iio_rc scan(iio_in in, iio_scan *s) {
  if (in.n < 6) return IIO_NEED_MORE;
  if (sniff(in.p, in.n) != 1) return IIO_INVALID;
  size_t k = rd_le16(in.p + 4);
  if (!fits(6, 16 * k, in.n)) return IIO_NEED_MORE;
  for (size_t i = 0; i < k; i++) {
    size_t off, len;
    entry(in, i, &off, &len);
    if (off < 6 + 16 * k || len < 12) return IIO_INVALID;
  }
  s->count = k;
  s->complete = 0;
  bool all = true;
  for (size_t i = 0; i < k; i++) {
    size_t off, len;
    entry(in, i, &off, &len);
    if (!fits(off, len, in.n)) { all = false; continue; }
    if (all) s->complete = i + 1;
  }
  s->end = all;
  return IIO_OK;
}

static iio_rc info(iio_in in, size_t i, uint32_t *w, uint32_t *h, bool *alpha, bool *indexed, bool *png) {
  size_t off, len;
  entry(in, i, &off, &len);
  if (!fits(off, len, in.n)) return IIO_NEED_MORE;
  const uint8_t *p = in.p + off;
  *png = len >= 8 && !memcmp(p, PNGSIG, 8);
  if (*png) {
    int depth; bool gray;
    iio_rc rc = iio_png_info_mem(p, len, w, h, &depth, alpha, &gray, indexed);
    return rc == IIO_NEED_MORE ? IIO_INVALID : rc;
  }
  iio_dib_info di;
  if (iio_dib_info_mem(p, len, true, &di) != IIO_OK) return IIO_INVALID;
  *w = di.w; *h = di.h; *alpha = true; *indexed = di.indexed;
  return IIO_OK;
}

static iio_rc frame_props(iio_in in, const iio_scan *s, size_t i, CFMutableDictionaryRef d) {
  (void)s;
  uint32_t w, h; bool alpha, indexed, png;
  iio_rc rc = info(in, i, &w, &h, &alpha, &indexed, &png);
  if (rc == IIO_NEED_MORE) { /* directory values until the image data arrives */
    const uint8_t *e = in.p + 6 + 16 * i;
    w = e[0] ? e[0] : 256; h = e[1] ? e[1] : 256; alpha = true; indexed = false;
  } else if (rc != IIO_OK) {
    return rc;
  }
  iio_set_basic(d, w, h, 8, false, alpha, indexed);
  return IIO_OK;
}

static iio_rc decode(iio_in in, const iio_scan *s, size_t i, iio_bitmap *out) {
  (void)s;
  size_t off, len;
  entry(in, i, &off, &len);
  const uint8_t *p = in.p + off;
  iio_rc rc;
  if (len >= 8 && !memcmp(p, PNGSIG, 8)) rc = iio_png_decode_mem(p, len, out);
  else rc = iio_dib_decode_mem(p, len, 0, true, out);
  return rc == IIO_NEED_MORE ? IIO_INVALID : rc;
}

const iio_codec iio_ico = {"com.microsoft.ico", "ico", sniff, scan, NULL, frame_props, decode, NULL};
