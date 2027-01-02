/* Tirol ImageIO (Q04): GIF over giflib. The block walk (frames, status, properties)
 * is our own, from the GIF89a specification; LZW decoding/encoding and colour
 * quantization come from giflib. Frames are composited onto the logical screen with
 * the GIF disposal rules. Original code. */
#include "iio.h"
#include <gif_lib.h>
/* giflib ships its median-cut quantizer (quantize.c) in libgif but declares it only
 * in the utilities' getarg.h; declared here with the same signature. */
int GifQuantizeBuffer(unsigned int Width, unsigned int Height, int *ColorMapSize, GifByteType *RedInput,
                      GifByteType *GreenInput, GifByteType *BlueInput, GifByteType *OutputBuffer,
                      GifColorType *OutputColorMap);
#include <stdlib.h>
#include <string.h>

static int sniff(const uint8_t *p, size_t n) {
  static const char a[] = "GIF87a", b[] = "GIF89a";
  size_t k = n < 6 ? n : 6;
  if (memcmp(p, a, k) && memcmp(p, b, k)) return 0;
  return n < 6 ? -1 : 1;
}

typedef struct {
  size_t desc;            /* offset of the 0x2C image separator */
  uint16_t left, top, w, h;
  uint16_t delay_cs;      /* hundredths of a second */
  int transparent;        /* -1 none */
  uint8_t disposal;
  bool gce;
} gif_frame;
typedef struct {
  uint16_t sw, sh;
  bool gct;
  int loop;               /* -1 when no NETSCAPE2.0 block */
  gif_frame *f;
  size_t n, cap;
} gif_priv;
static void priv_free(void *v) { gif_priv *g = v; if (g) { free(g->f); free(g); } }

/* Skip data sub-blocks starting at *o; false when the data ends first. */
static bool sub_blocks(const uint8_t *p, size_t n, size_t *o) {
  for (;;) {
    if (*o >= n) return false;
    uint8_t k = p[*o];
    if (!fits(*o + 1, k, n)) return false;
    *o += 1 + (size_t)k;
    if (!k) return true;
  }
}

static iio_rc scan(iio_in in, iio_scan *s) {
  const uint8_t *p = in.p;
  size_t n = in.n;
  if (n < 13) return IIO_NEED_MORE;
  if (sniff(p, n) != 1) return IIO_INVALID;
  gif_priv *g = calloc(1, sizeof *g);
  if (!g) return IIO_NOMEM;
  g->sw = rd_le16(p + 6); g->sh = rd_le16(p + 8); g->loop = -1;
  g->gct = p[10] & 0x80;
  size_t o = 13;
  if (g->gct) o += 3u << ((p[10] & 7) + 1);
  s->priv = g; s->free_priv = priv_free;
  if (!g->sw || !g->sh) return IIO_INVALID;
  gif_frame pending = {.transparent = -1};
  for (;;) {
    if (o >= n) return IIO_OK;
    uint8_t b = p[o];
    if (b == 0x3b) { s->end = true; return IIO_OK; }
    if (b == 0x21) {
      if (!fits(o, 2, n)) return IIO_OK;
      uint8_t label = p[o + 1];
      size_t q = o + 2;
      if (label == 0xf9 && fits(q, 6, n) && p[q] == 4) {
        pending.gce = true;
        pending.disposal = (p[q + 1] >> 2) & 7;
        pending.delay_cs = rd_le16(p + q + 2);
        pending.transparent = (p[q + 1] & 1) ? p[q + 4] : -1;
      } else if (label == 0xff && fits(q, 12 + 4, n) && p[q] == 11 && !memcmp(p + q + 1, "NETSCAPE2.0", 11) &&
                 p[q + 12] == 3 && p[q + 13] == 1) {
        g->loop = rd_le16(p + q + 14);
      }
      if (!sub_blocks(p, n, &q)) return IIO_OK;
      o = q;
    } else if (b == 0x2c) {
      if (!fits(o, 10, n)) return IIO_OK;
      gif_frame f = pending;
      f.desc = o;
      f.left = rd_le16(p + o + 1); f.top = rd_le16(p + o + 3);
      f.w = rd_le16(p + o + 5); f.h = rd_le16(p + o + 7);
      if (!f.w || !f.h) return IIO_INVALID;
      if (!g->gct && !(p[o + 9] & 0x80)) return IIO_INVALID; /* no colour table at all */
      if (g->n == g->cap) {
        size_t c = g->cap ? g->cap * 2 : 8;
        gif_frame *nf = realloc(g->f, c * sizeof *nf);
        if (!nf) return IIO_NOMEM;
        g->f = nf; g->cap = c;
      }
      g->f[g->n++] = f;
      s->count = g->n;
      pending = (gif_frame){.transparent = -1};
      size_t q = o + 10;
      if (p[o + 9] & 0x80) q += 3u << ((p[o + 9] & 7) + 1);
      q += 1; /* LZW minimum code size */
      if (q > n || !sub_blocks(p, n, &q)) return IIO_OK;
      s->complete = g->n;
      o = q;
    } else {
      /* Junk after the last frame: like most decoders, treat it as the end. */
      if (g->n) { s->end = true; return IIO_OK; }
      return IIO_INVALID;
    }
  }
}

static void container_props(iio_in in, const iio_scan *s, CFMutableDictionaryRef d) {
  (void)in;
  const gif_priv *g = s->priv;
  CFMutableDictionaryRef gd = iio_sub(d, kCGImagePropertyGIFDictionary);
  iio_set_bool(gd, kCGImagePropertyGIFHasGlobalColorMap, g->gct);
  iio_set_int(gd, kCGImagePropertyGIFCanvasPixelWidth, g->sw);
  iio_set_int(gd, kCGImagePropertyGIFCanvasPixelHeight, g->sh);
  if (g->loop >= 0) iio_set_int(gd, kCGImagePropertyGIFLoopCount, g->loop);
}

static iio_rc frame_props(iio_in in, const iio_scan *s, size_t i, CFMutableDictionaryRef d) {
  (void)in;
  const gif_priv *g = s->priv;
  const gif_frame *f = &g->f[i];
  iio_set_basic(d, g->sw, g->sh, 8, false, true, false);
  CFMutableDictionaryRef gd = iio_sub(d, kCGImagePropertyGIFDictionary);
  double un = f->delay_cs / 100.0;
  iio_set_double(gd, kCGImagePropertyGIFUnclampedDelayTime, un);
  iio_set_double(gd, kCGImagePropertyGIFDelayTime, un < 0.011 ? 0.1 : un);
  return IIO_OK;
}

/* ---- decode: composite frames 0..i */
typedef struct { const uint8_t *p; size_t n, o; } memsrc;
static int mem_read(GifFileType *gf, GifByteType *out, int k) {
  memsrc *m = gf->UserData;
  size_t want = k < 0 ? 0 : (size_t)k;
  if (want > m->n - m->o) want = m->n - m->o;
  memcpy(out, m->p + m->o, want); m->o += want;
  return (int)want;
}

/* Decode the raster of the frame whose descriptor starts at f->desc into idx (w*h). */
static iio_rc raster(iio_in in, const gif_frame *f, uint8_t *idx, ColorMapObject **lcm_out, GifFileType **gf_out) {
  /* giflib wants a stream starting with a header: hand it the file header + screen
   * descriptor + global table, then continue at the image descriptor. */
  int err = 0;
  memsrc *m = malloc(sizeof *m);
  if (!m) return IIO_NOMEM;
  m->p = in.p; m->n = in.n; m->o = 0;
  GifFileType *gf = DGifOpen(m, mem_read, &err);
  if (!gf) { free(m); return IIO_INVALID; }
  *gf_out = gf;
  m->o = f->desc + 1; /* giflib reads the separator via DGifGetRecordType; we skip to the descriptor body */
  if (DGifGetImageDesc(gf) != GIF_OK) return IIO_INVALID;
  *lcm_out = gf->Image.ColorMap;
  if (gf->Image.Width != f->w || gf->Image.Height != f->h) return IIO_INVALID;
  static const int start[4] = {0, 4, 2, 1}, step[4] = {8, 8, 4, 2};
  if (gf->Image.Interlace) {
    for (int pass = 0; pass < 4; pass++)
      for (int y = start[pass]; y < f->h; y += step[pass])
        if (DGifGetLine(gf, idx + (size_t)y * f->w, f->w) != GIF_OK) return IIO_INVALID;
  } else {
    for (int y = 0; y < f->h; y++)
      if (DGifGetLine(gf, idx + (size_t)y * f->w, f->w) != GIF_OK) return IIO_INVALID;
  }
  return IIO_OK;
}
static void close_gif(GifFileType *gf) {
  if (!gf) return;
  void *m = gf->UserData;
  int err;
  DGifCloseFile(gf, &err);
  free(m);
}

static iio_rc decode(iio_in in, const iio_scan *s, size_t i, iio_bitmap *out) {
  const gif_priv *g = s->priv;
  if (!iio_bitmap_alloc(out, g->sw, g->sh, false)) return IIO_NOMEM;
  out->alpha = true;
  size_t cw = g->sw, ch = g->sh, bytes = cw * ch * 4;
  uint8_t *prev = NULL;
  iio_rc rc = IIO_OK;
  ColorMapObject *gcm = NULL;
  if (g->gct) { /* global table straight from the file */
    int k = 1 << ((in.p[10] & 7) + 1);
    gcm = GifMakeMapObject(k, (const GifColorType *)(in.p + 13));
    if (!gcm) return IIO_NOMEM;
  }
  for (size_t fi = 0; fi <= i && rc == IIO_OK; fi++) {
    const gif_frame *f = &g->f[fi];
    if (f->disposal == 3 && fi < i) {
      free(prev);
      prev = malloc(bytes);
      if (!prev) { rc = IIO_NOMEM; break; }
      memcpy(prev, out->px, bytes);
    }
    uint8_t *idx = malloc((size_t)f->w * f->h);
    if (!idx) { rc = IIO_NOMEM; break; }
    ColorMapObject *lcm = NULL;
    GifFileType *gf = NULL;
    rc = raster(in, f, idx, &lcm, &gf);
    if (rc == IIO_OK) {
      const ColorMapObject *cm = lcm ? lcm : gcm;
      for (size_t y = 0; y < f->h; y++) {
        size_t cy = f->top + y;
        if (cy >= ch) break;
        for (size_t x = 0; x < f->w; x++) {
          size_t cx = f->left + x;
          if (cx >= cw) break;
          int v = idx[y * f->w + x];
          if (v == f->transparent) continue;
          uint8_t *q = out->px + (cy * cw + cx) * 4;
          if (cm && v < cm->ColorCount) { q[0] = cm->Colors[v].Red; q[1] = cm->Colors[v].Green; q[2] = cm->Colors[v].Blue; }
          else { q[0] = q[1] = q[2] = 0; }
          q[3] = 255;
        }
      }
    }
    free(idx);
    close_gif(gf);
    if (rc != IIO_OK || fi == i) break;
    /* dispose before the next frame */
    if (f->disposal == 2) {
      for (size_t y = f->top; y < (size_t)f->top + f->h && y < ch; y++)
        for (size_t x = f->left; x < (size_t)f->left + f->w && x < cw; x++) memset(out->px + (y * cw + x) * 4, 0, 4);
    } else if (f->disposal == 3 && prev) {
      memcpy(out->px, prev, bytes);
    }
  }
  free(prev);
  GifFreeMapObject(gcm);
  return rc;
}

/* ---- encode */
static int mem_write(GifFileType *gf, const GifByteType *d, int k) {
  iio_buf *b = gf->UserData;
  iio_buf_put(b, d, (size_t)k);
  return b->oom ? 0 : k;
}

/* Build a palette and index buffer for one frame. Exact when the frame has at most
 * 255 opaque colours (one index is reserved for transparency); otherwise giflib's
 * median-cut quantizer on the RGB channels. */
static iio_rc palettize(const iio_bitmap *bm, uint8_t *idx, ColorMapObject **cm_out, int *transparent) {
  size_t n = (size_t)bm->w * bm->h;
  GifColorType pal[256];
  int count = 0;
  bool any_t = false, exact = true;
  for (size_t i = 0; i < n && exact; i++) {
    const uint8_t *q = bm->px + i * 4;
    if (bm->alpha && q[3] < 128) { any_t = true; continue; }
    int k;
    for (k = 0; k < count; k++) if (pal[k].Red == q[0] && pal[k].Green == q[1] && pal[k].Blue == q[2]) break;
    if (k == count) { if (count == 255) exact = false; else { pal[count].Red = q[0]; pal[count].Green = q[1]; pal[count].Blue = q[2]; count++; } }
  }
  *transparent = -1;
  if (exact) {
    if (any_t) { *transparent = count; pal[count].Red = pal[count].Green = pal[count].Blue = 0; count++; }
    for (size_t i = 0; i < n; i++) {
      const uint8_t *q = bm->px + i * 4;
      if (bm->alpha && q[3] < 128) { idx[i] = (uint8_t)*transparent; continue; }
      int k;
      for (k = 0; k < count; k++) if (pal[k].Red == q[0] && pal[k].Green == q[1] && pal[k].Blue == q[2]) break;
      idx[i] = (uint8_t)k;
    }
  } else {
    uint8_t *r = malloc(n), *g = malloc(n), *b = malloc(n);
    if (!r || !g || !b) { free(r); free(g); free(b); return IIO_NOMEM; }
    for (size_t i = 0; i < n; i++) { r[i] = bm->px[4 * i]; g[i] = bm->px[4 * i + 1]; b[i] = bm->px[4 * i + 2]; }
    int size = any_t ? 255 : 256;
    int rc = GifQuantizeBuffer(bm->w, bm->h, &size, r, g, b, idx, pal);
    free(r); free(g); free(b);
    if (rc != GIF_OK) return IIO_NOMEM;
    count = size;
    if (any_t) {
      *transparent = count; pal[count].Red = pal[count].Green = pal[count].Blue = 0; count++;
      for (size_t i = 0; i < n; i++) if (bm->px[4 * i + 3] < 128) idx[i] = (uint8_t)*transparent;
    }
  }
  int pow2 = 2;
  while (pow2 < count) pow2 <<= 1;
  GifColorType full[256];
  memset(full, 0, sizeof full);
  memcpy(full, pal, sizeof *pal * (size_t)count);
  *cm_out = GifMakeMapObject(pow2, full);
  return *cm_out ? IIO_OK : IIO_NOMEM;
}

static iio_rc encode(iio_enc *e) {
  int err = 0;
  uint32_t sw = e->frames[0].bm.w, sh = e->frames[0].bm.h;
  if (sw > 65535 || sh > 65535) return IIO_INVALID;
  GifFileType *gf = EGifOpen(&e->out, mem_write, &err);
  if (!gf) return IIO_NOMEM;
  iio_rc rc = IIO_INVALID;
  EGifSetGifVersion(gf, true);
  if (EGifPutScreenDesc(gf, (int)sw, (int)sh, 8, 0, NULL) != GIF_OK) goto out;
  long long loop = -1;
  CFDictionaryRef cg = iio_get_dict(e->container, kCGImagePropertyGIFDictionary);
  iio_get_int(cg, kCGImagePropertyGIFLoopCount, &loop);
  if (loop < 0 && e->count > 1) loop = 0;
  if (loop >= 0) {
    uint8_t sub[3] = {1, (uint8_t)(loop & 0xff), (uint8_t)((loop >> 8) & 0xff)};
    if (EGifPutExtensionLeader(gf, APPLICATION_EXT_FUNC_CODE) != GIF_OK ||
        EGifPutExtensionBlock(gf, 11, "NETSCAPE2.0") != GIF_OK || EGifPutExtensionBlock(gf, 3, sub) != GIF_OK ||
        EGifPutExtensionTrailer(gf) != GIF_OK) goto out;
  }
  for (size_t fi = 0; fi < e->count; fi++) {
    iio_bitmap bm = e->frames[fi].bm;
    iio_bitmap tmp = {0};
    if (bm.w != sw || bm.h != sh) goto out; /* frames of another size: not supported by this writer */
    if (bm.gray) {
      if (!iio_bitmap_alloc(&tmp, bm.w, bm.h, true)) { rc = IIO_NOMEM; goto out; }
      memcpy(tmp.px, bm.px, (size_t)bm.w * bm.h);
      if (!iio_bitmap_to_rgba(&tmp)) { iio_bitmap_free(&tmp); rc = IIO_NOMEM; goto out; }
      bm = tmp;
    }
    uint8_t *idx = malloc((size_t)bm.w * bm.h);
    ColorMapObject *cm = NULL;
    int tr = -1;
    iio_rc prc = idx ? palettize(&bm, idx, &cm, &tr) : IIO_NOMEM;
    if (prc != IIO_OK) { free(idx); iio_bitmap_free(&tmp); rc = prc; goto out; }
    double delay = 0;
    CFDictionaryRef fg = iio_get_dict(e->frames[fi].props, kCGImagePropertyGIFDictionary);
    if (!iio_get_double(fg, kCGImagePropertyGIFUnclampedDelayTime, &delay)) iio_get_double(fg, kCGImagePropertyGIFDelayTime, &delay);
    int cs = delay > 0 ? (int)(delay * 100 + 0.5) : 0;
    if (cs > 65535) cs = 65535;
    /* Every frame is a full composite, so clear it before the next one (disposal 2) whenever
     * there is a next one: otherwise the next frame's transparent pixels show this one. */
    int disposal = (e->count > 1 || tr >= 0) ? 2 : 1;
    uint8_t gce[4] = {(uint8_t)((disposal << 2) | (tr >= 0 ? 1 : 0)), (uint8_t)(cs & 0xff), (uint8_t)(cs >> 8), (uint8_t)(tr >= 0 ? tr : 0)};
    bool ok = EGifPutExtension(gf, GRAPHICS_EXT_FUNC_CODE, 4, gce) == GIF_OK &&
              EGifPutImageDesc(gf, 0, 0, (int)bm.w, (int)bm.h, false, cm) == GIF_OK;
    for (uint32_t y = 0; ok && y < bm.h; y++) ok = EGifPutLine(gf, idx + (size_t)y * bm.w, (int)bm.w) == GIF_OK;
    GifFreeMapObject(cm);
    free(idx);
    iio_bitmap_free(&tmp);
    if (!ok) goto out;
  }
  rc = IIO_OK;
out:
  if (EGifCloseFile(gf, &err) != GIF_OK && rc == IIO_OK) rc = IIO_NOMEM;
  return e->out.oom ? IIO_NOMEM : rc;
}

const iio_codec iio_gif = {"com.compuserve.gif", "gif", sniff, scan, container_props, frame_props, decode, encode};
