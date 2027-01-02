/* Tirol ImageIO (Q04): WebP over libwebp (decode only; ImageIO lists WebP as a
 * read-only type). The RIFF walk (frames, status, properties) is our own, from the
 * WebP container specification. Original code. */
#include "iio.h"
#include <stdlib.h>
#include <string.h>
#include <webp/decode.h>
#include <webp/demux.h>

static int sniff(const uint8_t *p, size_t n) {
  if (n >= 4 && memcmp(p, "RIFF", 4)) return 0;
  if (n < 4) return memcmp(p, "RIFF", n) ? 0 : -1;
  if (n < 12) return -1;
  return !memcmp(p + 8, "WEBP", 4);
}

typedef struct { uint32_t delay_ms; } webp_frame;
typedef struct {
  uint32_t cw, ch;
  bool animated, alpha;
  int loop;
  size_t exif_off, exif_len;
  webp_frame *f;
  size_t nf, cap;
} webp_priv;
static void priv_free(void *v) { webp_priv *w = v; if (w) { free(w->f); free(w); } }

static iio_rc scan(iio_in in, iio_scan *s) {
  const uint8_t *p = in.p;
  size_t n = in.n;
  if (n < 12) return IIO_NEED_MORE;
  if (sniff(p, n) != 1) return IIO_INVALID;
  size_t riff_end = (size_t)rd_le32(p + 4) + 8;
  if (riff_end < 20) return IIO_INVALID;
  webp_priv *w = calloc(1, sizeof *w);
  if (!w) return IIO_NOMEM;
  w->loop = -1;
  s->priv = w; s->free_priv = priv_free;
  size_t o = 12;
  bool image = false;
  while (o < riff_end) {
    if (!fits(o, 8, n)) break;
    const uint8_t *t = p + o;
    size_t len = rd_le32(p + o + 4);
    if (!fits(o + 8, len, riff_end)) return IIO_INVALID;
    bool whole = fits(o + 8, len, n);
    const uint8_t *d = p + o + 8;
    if (!memcmp(t, "VP8X", 4)) {
      if (len < 10) return IIO_INVALID;
      if (!whole) break;
      w->animated = d[0] & 0x02; w->alpha = d[0] & 0x10;
      w->cw = 1 + (d[4] | d[5] << 8 | (uint32_t)d[6] << 16);
      w->ch = 1 + (d[7] | d[8] << 8 | (uint32_t)d[9] << 16);
    } else if (!memcmp(t, "ANIM", 4) && len >= 6 && whole) {
      w->loop = rd_le16(d + 4);
    } else if (!memcmp(t, "ANMF", 4)) {
      if (len < 16) return IIO_INVALID;
      if (!fits(o + 8, 16, n)) break;
      if (w->nf == w->cap) {
        size_t c = w->cap ? w->cap * 2 : 8;
        webp_frame *nf = realloc(w->f, c * sizeof *nf);
        if (!nf) return IIO_NOMEM;
        w->f = nf; w->cap = c;
      }
      w->f[w->nf++].delay_ms = d[12] | d[13] << 8 | (uint32_t)d[14] << 16;
      s->count = w->nf;
      if (!whole) break;
    } else if (!memcmp(t, "VP8 ", 4) || !memcmp(t, "VP8L", 4)) {
      if (!image && !w->animated) {
        WebPBitstreamFeatures f;
        VP8StatusCode st = WebPGetFeatures(p, n, &f);
        if (st != VP8_STATUS_OK && st != VP8_STATUS_NOT_ENOUGH_DATA) return IIO_INVALID;
        if (st == VP8_STATUS_OK) {
          if (!w->cw) { w->cw = (uint32_t)f.width; w->ch = (uint32_t)f.height; }
          w->alpha = w->alpha || f.has_alpha;
          s->count = 1;
        }
        image = true;
      }
      if (!whole) break;
      if (!w->animated) s->complete = 1;
    } else if (!memcmp(t, "EXIF", 4) && whole) {
      w->exif_off = o + 8; w->exif_len = len;
    }
    o += 8 + len + (len & 1);
  }
  if (o >= riff_end && n >= riff_end) {
    s->end = true;
    if (w->animated) s->complete = w->nf; /* the animation decoder needs the whole file */
  }
  if (!s->count && s->end) return IIO_INVALID;
  return IIO_OK;
}

static void container_props(iio_in in, const iio_scan *s, CFMutableDictionaryRef d) {
  (void)in;
  const webp_priv *w = s->priv;
  if (!w->animated) return;
  CFMutableDictionaryRef wd = iio_sub(d, kCGImagePropertyWebPDictionary);
  iio_set_int(wd, kCGImagePropertyWebPCanvasPixelWidth, w->cw);
  iio_set_int(wd, kCGImagePropertyWebPCanvasPixelHeight, w->ch);
  if (w->loop >= 0) iio_set_int(wd, kCGImagePropertyWebPLoopCount, w->loop);
}

static iio_rc frame_props(iio_in in, const iio_scan *s, size_t i, CFMutableDictionaryRef d) {
  const webp_priv *w = s->priv;
  iio_set_basic(d, w->cw, w->ch, 8, false, w->alpha, false);
  if (w->animated) {
    CFMutableDictionaryRef wd = iio_sub(d, kCGImagePropertyWebPDictionary);
    double un = w->f[i].delay_ms / 1000.0;
    iio_set_double(wd, kCGImagePropertyWebPUnclampedDelayTime, un);
    iio_set_double(wd, kCGImagePropertyWebPDelayTime, un < 0.011 ? 0.1 : un);
  }
  if (w->exif_len) iio_exif_props(in.p + w->exif_off, w->exif_len, 0, d);
  return IIO_OK;
}

static iio_rc decode(iio_in in, const iio_scan *s, size_t i, iio_bitmap *out) {
  const webp_priv *w = s->priv;
  memset(out, 0, sizeof *out);
  if (!w->animated) {
    int iw, ih;
    uint8_t *px = WebPDecodeRGBA(in.p, in.n, &iw, &ih);
    if (!px) return IIO_INVALID;
    iio_rc rc = IIO_NOMEM;
    if (iio_bitmap_alloc(out, (uint32_t)iw, (uint32_t)ih, false)) {
      memcpy(out->px, px, (size_t)iw * ih * 4);
      out->alpha = w->alpha;
      rc = IIO_OK;
    }
    WebPFree(px);
    return rc;
  }
  WebPAnimDecoderOptions o;
  if (!WebPAnimDecoderOptionsInit(&o)) return IIO_NOMEM;
  o.color_mode = MODE_RGBA;
  o.use_threads = 0;
  WebPData wd = {in.p, in.n};
  WebPAnimDecoder *dec = WebPAnimDecoderNew(&wd, &o);
  if (!dec) return IIO_INVALID;
  iio_rc rc = IIO_INVALID;
  uint8_t *buf = NULL;
  int ts;
  for (size_t k = 0; k <= i; k++)
    if (!WebPAnimDecoderGetNext(dec, &buf, &ts)) { buf = NULL; break; }
  if (buf) {
    rc = IIO_NOMEM;
    if (iio_bitmap_alloc(out, w->cw, w->ch, false)) {
      memcpy(out->px, buf, (size_t)w->cw * w->ch * 4);
      out->alpha = true;
      rc = IIO_OK;
    }
  }
  WebPAnimDecoderDelete(dec);
  return rc;
}

const iio_codec iio_webp = {"org.webmproject.webp", "webp", sniff, scan, container_props, frame_props, decode, NULL};
