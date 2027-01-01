/* Tirol ImageIO (Q04): CGImageDestination. Original code. */
#include "iio.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct CGImageDestination {
  CFTypeID type; long rc; /* CF object header (stub layout) */
  const iio_codec *codec;
  CFMutableDataRef data;  /* retained output, or NULL when writing to a path */
  char *path;
  size_t capacity;        /* image count promised at creation */
  iio_frame *frames;
  size_t count;
  CFDictionaryRef container;
  bool failed, finalized;
};

static void free_frames(CGImageDestinationRef d) {
  for (size_t i = 0; i < d->count; i++) {
    iio_bitmap_free(&d->frames[i].bm);
    if (d->frames[i].props) CFRelease(d->frames[i].props);
  }
  free(d->frames); d->frames = NULL; d->count = 0;
}
static void dst_finalize(void *o) {
  CGImageDestinationRef d = o;
  free_frames(d);
  if (d->container) CFRelease(d->container);
  if (d->data) CFRelease(d->data);
  free(d->path);
}
static CFTypeID dst_type;
__attribute__((constructor(311))) static void dst_register(void) {
  static const TirolStubClass cls = {"CGImageDestination", dst_finalize};
  dst_type = TirolStubRegisterClass(&cls);
}
CFTypeID CGImageDestinationGetTypeID(void) { return dst_type; }

CFArrayRef CGImageDestinationCopyTypeIdentifiers(void) {
  CFMutableArrayRef a = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
  size_t n;
  const iio_codec *const *cs = iio_codecs(&n);
  for (size_t i = 0; i < n; i++) {
    if (!cs[i]->encode) continue;
    CFStringRef u = CFStringCreateWithCString(NULL, cs[i]->uti, kCFStringEncodingUTF8);
    CFArrayAppendValue(a, u); CFRelease(u);
  }
  return a;
}

static const iio_codec *writer_for(CFStringRef type) {
  char t[128];
  if (!type || !CFStringGetCString(type, t, sizeof t, kCFStringEncodingUTF8)) return NULL;
  if (iio_is_heif_uti(t)) { iio_unsupported("imageio_heic"); return NULL; } /* deferred (patents) */
  const iio_codec *c = iio_codec_for_uti(t);
  if (c && !c->encode) {
    char what[40];
    snprintf(what, sizeof what, "imageio_write_%s", c->name);
    iio_unsupported(what);
    return NULL;
  }
  return c;
}
static CGImageDestinationRef dst_new(const iio_codec *c, size_t count, CFDictionaryRef options) {
  if (!c || count == 0) return NULL;
  CGImageDestinationRef d = TirolStubCreateInstance(dst_type, sizeof *d);
  d->codec = c;
  d->capacity = count;
  d->frames = calloc(count, sizeof *d->frames);
  if (!d->frames) { CFRelease(d); return NULL; }
  if (options) d->container = CFRetain(options);
  return d;
}
CGImageDestinationRef CGImageDestinationCreateWithData(CFMutableDataRef data, CFStringRef type, size_t count, CFDictionaryRef options) {
  if (!data) return NULL;
  CGImageDestinationRef d = dst_new(writer_for(type), count, options);
  if (d) d->data = (CFMutableDataRef)CFRetain(data);
  return d;
}
CGImageDestinationRef CGImageDestinationCreateWithURL(CFURLRef url, CFStringRef type, size_t count, CFDictionaryRef options) {
  char path[4096];
  if (!url || !CFURLGetFileSystemRepresentation(url, 1, (UInt8 *)path, sizeof path)) return NULL;
  CGImageDestinationRef d = dst_new(writer_for(type), count, options);
  if (d && !(d->path = strdup(path))) { CFRelease(d); return NULL; }
  return d;
}
void CGImageDestinationSetProperties(CGImageDestinationRef d, CFDictionaryRef props) {
  if (!d || !props || d->finalized) return;
  if (d->container) CFRelease(d->container);
  d->container = CFRetain(props);
}

/* Convert an 8-bit-per-component CGImage to an iio_bitmap. Other layouts are reported. */
static iio_rc bitmap_from_image(CGImageRef img, iio_bitmap *bm) {
  size_t w = CGImageGetWidth(img), h = CGImageGetHeight(img), bpc = CGImageGetBitsPerComponent(img);
  size_t bpp = CGImageGetBitsPerPixel(img), bpr = CGImageGetBytesPerRow(img);
  CGBitmapInfo info = CGImageGetBitmapInfo(img);
  CGImageAlphaInfo ai = (CGImageAlphaInfo)(info & kCGBitmapAlphaInfoMask);
  uint32_t order = info & kCGBitmapByteOrderMask;
  CGColorSpaceModel model = CGColorSpaceGetModel(CGImageGetColorSpace(img));
  if (bpc != 8 || (info & kCGBitmapFloatComponents) || w > UINT32_MAX || h > UINT32_MAX) return IIO_UNSUPPORTED;
  bool gray = model == kCGColorSpaceModelMonochrome;
  if (!gray && model != kCGColorSpaceModelRGB) return IIO_UNSUPPORTED;
  size_t nc = gray ? 1 : 3, has_a = (ai != kCGImageAlphaNone) ? 1 : 0;
  if (bpp != (nc + has_a) * 8) return IIO_UNSUPPORTED;
  if (order != kCGBitmapByteOrderDefault && order != kCGBitmapByteOrder32Big &&
      !(order == kCGBitmapByteOrder32Little && bpp == 32)) return IIO_UNSUPPORTED;
  CGDataProviderRef p = CGImageGetDataProvider(img);
  CFDataRef data = p ? CGDataProviderCopyData(p) : NULL;
  if (!data) return IIO_INVALID;
  if ((size_t)CFDataGetLength(data) < bpr * (h - 1) + w * bpp / 8) { CFRelease(data); return IIO_INVALID; }
  bool out_gray = gray && !has_a;
  if (!iio_bitmap_alloc(bm, (uint32_t)w, (uint32_t)h, out_gray)) { CFRelease(data); return IIO_NOMEM; }
  const uint8_t *src = CFDataGetBytePtr(data);
  bool first = ai == kCGImageAlphaPremultipliedFirst || ai == kCGImageAlphaFirst || ai == kCGImageAlphaNoneSkipFirst;
  bool premul = ai == kCGImageAlphaPremultipliedFirst || ai == kCGImageAlphaPremultipliedLast;
  bool real_alpha = ai != kCGImageAlphaNone && ai != kCGImageAlphaNoneSkipFirst && ai != kCGImageAlphaNoneSkipLast;
  for (size_t y = 0; y < h; y++) {
    const uint8_t *r = src + y * bpr;
    for (size_t x = 0; x < w; x++) {
      uint8_t px[4], c[4];
      size_t k = (nc + has_a);
      memcpy(px, r + x * k, k);
      if (order == kCGBitmapByteOrder32Little) { uint8_t t = px[0]; px[0] = px[3]; px[3] = t; t = px[1]; px[1] = px[2]; px[2] = t; }
      size_t ci = first && has_a ? 1 : 0;
      for (size_t j = 0; j < nc; j++) c[j] = px[ci + j];
      uint8_t a = !has_a ? 255 : first ? px[0] : px[nc];
      if (!real_alpha) a = 255;
      if (premul && a && a < 255)
        for (size_t j = 0; j < nc; j++) { unsigned v = (c[j] * 255u + a / 2) / a; c[j] = (uint8_t)(v > 255 ? 255 : v); }
      if (premul && !a) for (size_t j = 0; j < nc; j++) c[j] = 0;
      if (out_gray) { bm->px[y * w + x] = c[0]; continue; }
      uint8_t *d = bm->px + (y * w + x) * 4;
      if (gray) d[0] = d[1] = d[2] = c[0];
      else memcpy(d, c, 3);
      d[3] = a;
    }
  }
  bm->alpha = !out_gray && real_alpha; /* keep the image's declared alpha */
  CFRelease(data);
  return IIO_OK;
}

static void add_bitmap(CGImageDestinationRef d, iio_bitmap *bm, CFDictionaryRef props) {
  if (d->count >= d->capacity) { /* more images than promised */
    iio_bitmap_free(bm);
    d->failed = true;
    return;
  }
  d->frames[d->count].bm = *bm;
  d->frames[d->count].props = props ? CFRetain(props) : NULL;
  d->count++;
}
void CGImageDestinationAddImage(CGImageDestinationRef d, CGImageRef img, CFDictionaryRef props) {
  if (!d || !img || d->finalized) return;
  iio_bitmap bm;
  iio_rc rc = bitmap_from_image(img, &bm);
  if (rc != IIO_OK) {
    if (rc == IIO_UNSUPPORTED) iio_unsupported("imageio_dest_pixel_format");
    d->failed = true;
    return;
  }
  add_bitmap(d, &bm, props);
}
iio_rc iio_source_decode(CGImageSourceRef s, size_t i, iio_bitmap *bm);
void CGImageDestinationAddImageFromSource(CGImageDestinationRef d, CGImageSourceRef s, size_t i, CFDictionaryRef props) {
  if (!d || !s || d->finalized) return;
  iio_bitmap bm;
  if (iio_source_decode(s, i, &bm) != IIO_OK) { d->failed = true; return; }
  /* The source's properties carry over; explicitly given ones win (shallow merge). */
  CFDictionaryRef sp = CGImageSourceCopyPropertiesAtIndex(s, i, NULL);
  CFMutableDictionaryRef m = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  for (int pass = 0; pass < 2; pass++) {
    CFDictionaryRef from = pass ? props : sp;
    if (!from) continue;
    CFIndex n = CFDictionaryGetCount(from);
    const void **k = calloc((size_t)n + 1, sizeof *k), **v = calloc((size_t)n + 1, sizeof *v);
    if (k && v) {
      CFDictionaryGetKeysAndValues(from, k, v);
      for (CFIndex j = 0; j < n; j++) CFDictionarySetValue(m, k[j], v[j]);
    }
    free(k); free(v);
  }
  if (sp) CFRelease(sp);
  add_bitmap(d, &bm, m);
  CFRelease(m);
}

bool CGImageDestinationFinalize(CGImageDestinationRef d) {
  if (!d || d->finalized) return false;
  d->finalized = true;
  if (d->failed || d->count == 0 || d->count != d->capacity) { free_frames(d); return false; }
  iio_enc e = {d->frames, d->count, d->container, {0}};
  iio_rc rc = d->codec->encode(&e);
  bool ok = rc == IIO_OK && !e.out.oom;
  if (rc == IIO_UNSUPPORTED) {
    char what[40];
    snprintf(what, sizeof what, "imageio_write_%s_variant", d->codec->name);
    iio_unsupported(what);
  }
  if (ok && d->data) CFDataAppendBytes(d->data, e.out.p, (CFIndex)e.out.n);
  if (ok && d->path) {
    FILE *f = fopen(d->path, "wb");
    ok = f && fwrite(e.out.p, 1, e.out.n, f) == e.out.n;
    if (f && fclose(f) != 0) ok = false;
  }
  iio_buf_free(&e.out);
  free_frames(d);
  return ok;
}
