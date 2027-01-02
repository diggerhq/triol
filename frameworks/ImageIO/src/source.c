/* Tirol ImageIO (Q04): CGImageSource. Original code. */
#include "iio.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static const iio_codec *const all_codecs[] = {&iio_png, &iio_jpeg, &iio_gif, &iio_tiff,
                                              &iio_webp, &iio_bmp, &iio_ico, &iio_icns};
const iio_codec *const *iio_codecs(size_t *n) { *n = sizeof all_codecs / sizeof *all_codecs; return all_codecs; }
const iio_codec *iio_codec_for_uti(const char *uti) {
  for (size_t i = 0; i < sizeof all_codecs / sizeof *all_codecs; i++)
    if (!strcmp(all_codecs[i]->uti, uti)) return all_codecs[i];
  return NULL;
}

struct CGImageSource {
  CFTypeID type; long rc; /* CF object header (stub layout) */
  CFDataRef data;         /* retained; NULL for an empty incremental source */
  bool final;
  const iio_codec *codec; /* NULL until sniffed */
  bool unknown;           /* sniffing failed for good */
  iio_scan scan;
  iio_rc scan_rc;
};

static void scan_free(iio_scan *s) {
  if (s->free_priv && s->priv) s->free_priv(s->priv);
  memset(s, 0, sizeof *s);
}
static void src_finalize(void *o) {
  CGImageSourceRef s = o;
  scan_free(&s->scan);
  if (s->data) CFRelease(s->data);
}
static CFTypeID src_type;
__attribute__((constructor(310))) static void src_register(void) {
  static const TirolStubClass cls = {"CGImageSource", src_finalize};
  src_type = TirolStubRegisterClass(&cls);
}
CFTypeID CGImageSourceGetTypeID(void) { return src_type; }

static iio_in input(CGImageSourceRef s) {
  iio_in in = {NULL, 0, s->final};
  if (s->data) { in.p = CFDataGetBytePtr(s->data); in.n = (size_t)CFDataGetLength(s->data); }
  return in;
}

/* Re-sniff and re-scan after the data changed. */
static void refresh(CGImageSourceRef s, CFStringRef hint) {
  iio_in in = input(s);
  scan_free(&s->scan);
  s->scan_rc = IIO_NEED_MORE;
  if (!s->codec && in.n == 0) { s->unknown = in.final; return; } /* nothing to sniff yet */
  if (!s->codec) {
    size_t n;
    const iio_codec *const *cs = iio_codecs(&n);
    bool more = false;
    char h[128];
    const iio_codec *first = NULL;
    if (hint && CFGetTypeID(hint) == CFStringGetTypeID() && CFStringGetCString(hint, h, sizeof h, kCFStringEncodingUTF8))
      first = iio_codec_for_uti(h);
    /* The hint only orders the probes; the bytes decide (as the public docs describe). */
    if (first && first->sniff(in.p, in.n) == 1) s->codec = first;
    for (size_t i = 0; !s->codec && i < n; i++) {
      int r = cs[i]->sniff(in.p, in.n);
      if (r == 1) s->codec = cs[i];
      else if (r < 0) more = true;
    }
    if (!s->codec && iio_looks_heif(in.p, in.n)) iio_unsupported("imageio_heic"); /* deferred (patents) */
    if (!s->codec) { s->unknown = !more || in.final; return; }
  }
  s->scan_rc = s->codec->scan(in, &s->scan);
}

static CGImageSourceRef src_new(CFDataRef data, bool final, CFDictionaryRef options) {
  CGImageSourceRef s = TirolStubCreateInstance(src_type, sizeof *s);
  s->data = data ? CFRetain(data) : NULL;
  s->final = final;
  refresh(s, options ? CFDictionaryGetValue(options, kCGImageSourceTypeIdentifierHint) : NULL);
  return s;
}

CGImageSourceRef CGImageSourceCreateWithData(CFDataRef data, CFDictionaryRef options) {
  if (!data) return NULL;
  return src_new(data, true, options);
}
CGImageSourceRef CGImageSourceCreateWithURL(CFURLRef url, CFDictionaryRef options) {
  char path[4096];
  if (!url || !CFURLGetFileSystemRepresentation(url, 1, (UInt8 *)path, sizeof path)) return NULL;
  FILE *f = fopen(path, "rb");
  if (!f) return NULL;
  CFMutableDataRef d = CFDataCreateMutable(NULL, 0);
  uint8_t buf[65536];
  size_t k;
  while ((k = fread(buf, 1, sizeof buf, f)) > 0) CFDataAppendBytes(d, buf, (CFIndex)k);
  bool err = ferror(f);
  fclose(f);
  if (err) { CFRelease(d); return NULL; }
  CGImageSourceRef s = src_new(d, true, options);
  CFRelease(d);
  return s;
}
CGImageSourceRef CGImageSourceCreateWithDataProvider(CGDataProviderRef provider, CFDictionaryRef options) {
  if (!provider) return NULL;
  CFDataRef d = CGDataProviderCopyData(provider);
  if (!d) return NULL;
  CGImageSourceRef s = src_new(d, true, options);
  CFRelease(d);
  return s;
}
CGImageSourceRef CGImageSourceCreateIncremental(CFDictionaryRef options) { return src_new(NULL, false, options); }
void CGImageSourceUpdateData(CGImageSourceRef s, CFDataRef data, bool final) {
  if (!s || s->final) return; /* a finished source keeps its data */
  if (data) CFRetain(data);
  if (s->data) CFRelease(s->data);
  s->data = data;
  s->final = final;
  s->unknown = false;
  refresh(s, NULL);
}
void CGImageSourceUpdateDataProvider(CGImageSourceRef s, CGDataProviderRef provider, bool final) {
  CFDataRef d = provider ? CGDataProviderCopyData(provider) : NULL;
  CGImageSourceUpdateData(s, d, final);
  if (d) CFRelease(d);
}

CFArrayRef CGImageSourceCopyTypeIdentifiers(void) {
  CFMutableArrayRef a = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
  size_t n;
  const iio_codec *const *cs = iio_codecs(&n);
  for (size_t i = 0; i < n; i++) {
    CFStringRef u = CFStringCreateWithCString(NULL, cs[i]->uti, kCFStringEncodingUTF8);
    CFArrayAppendValue(a, u); CFRelease(u);
  }
  return a;
}
CFStringRef CGImageSourceGetType(CGImageSourceRef s) {
  if (!s || !s->codec) return NULL;
  static CFStringRef cache[16];
  size_t n;
  const iio_codec *const *cs = iio_codecs(&n);
  for (size_t i = 0; i < n; i++)
    if (cs[i] == s->codec) return cache[i] ? cache[i] : (cache[i] = __CFStringMakeConstantString(cs[i]->uti));
  return NULL;
}
size_t CGImageSourceGetCount(CGImageSourceRef s) {
  if (!s || !s->codec || s->scan_rc == IIO_INVALID) return 0;
  return s->scan.count;
}
size_t CGImageSourceGetPrimaryImageIndex(CGImageSourceRef s) { (void)s; return 0; }

CGImageSourceStatus CGImageSourceGetStatus(CGImageSourceRef s) {
  if (!s) return kCGImageStatusInvalidData;
  if (!s->codec) return s->unknown ? kCGImageStatusUnknownType : kCGImageStatusReadingHeader;
  switch (s->scan_rc) {
  case IIO_INVALID: return kCGImageStatusInvalidData;
  case IIO_OK: break;
  default:
    if (s->scan.count == 0) return s->final ? kCGImageStatusUnexpectedEOF : kCGImageStatusReadingHeader;
    break;
  }
  if (s->scan.end && s->scan.complete == s->scan.count) return kCGImageStatusComplete;
  return s->final ? kCGImageStatusUnexpectedEOF : kCGImageStatusIncomplete;
}
CGImageSourceStatus CGImageSourceGetStatusAtIndex(CGImageSourceRef s, size_t i) {
  CGImageSourceStatus st = CGImageSourceGetStatus(s);
  if (st == kCGImageStatusUnknownType || st == kCGImageStatusInvalidData) return st;
  if (i < s->scan.complete) return kCGImageStatusComplete;
  if (i < s->scan.count) return s->final ? kCGImageStatusUnexpectedEOF : kCGImageStatusIncomplete;
  if (s->scan.end || s->final) return s->scan.end ? kCGImageStatusInvalidData : kCGImageStatusUnexpectedEOF;
  return kCGImageStatusReadingHeader;
}

static CFMutableDictionaryRef new_dict(void) {
  return CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
}
CFDictionaryRef CGImageSourceCopyProperties(CGImageSourceRef s, CFDictionaryRef options) {
  (void)options;
  if (!s || !s->codec || s->scan_rc == IIO_INVALID) return NULL;
  CFMutableDictionaryRef d = new_dict();
  iio_in in = input(s);
  iio_set_int(d, kCGImagePropertyFileSize, (long long)in.n);
  if (s->codec->container_props) s->codec->container_props(in, &s->scan, d);
  return d;
}
CFDictionaryRef CGImageSourceCopyPropertiesAtIndex(CGImageSourceRef s, size_t i, CFDictionaryRef options) {
  (void)options;
  if (!s || !s->codec || s->scan_rc == IIO_INVALID || i >= s->scan.count) return NULL;
  CFMutableDictionaryRef d = new_dict();
  if (s->codec->frame_props(input(s), &s->scan, i, d) != IIO_OK) { CFRelease(d); return NULL; }
  return d;
}

/* Decode one image into a bitmap; a truncated image is never returned. */
static iio_rc decode(CGImageSourceRef s, size_t i, iio_bitmap *bm) {
  memset(bm, 0, sizeof *bm);
  if (!s || !s->codec || s->scan_rc == IIO_INVALID || i >= s->scan.count) return IIO_INVALID;
  if (i >= s->scan.complete) return IIO_NEED_MORE;
  iio_rc rc = s->codec->decode(input(s), &s->scan, i, bm);
  if (rc != IIO_OK) iio_bitmap_free(bm);
  return rc;
}

CGImageRef iio_image_from_bitmap(iio_bitmap *bm);
CGImageRef iio_image_from_bitmap(iio_bitmap *bm) {
  size_t bpp = bm->gray ? 1 : 4, bpr = (size_t)bm->w * bpp;
  CFDataRef d = CFDataCreate(NULL, bm->px, (CFIndex)(bpr * bm->h));
  CGDataProviderRef p = CGDataProviderCreateWithCFData(d);
  CGColorSpaceRef cs = bm->gray ? CGColorSpaceCreateDeviceGray() : CGColorSpaceCreateDeviceRGB();
  CGBitmapInfo info = bm->gray ? kCGImageAlphaNone : bm->alpha ? kCGImageAlphaLast : kCGImageAlphaNoneSkipLast;
  CGImageRef img = CGImageCreate(bm->w, bm->h, 8, bpp * 8, bpr, cs, info, p, NULL, false, kCGRenderingIntentDefault);
  CGColorSpaceRelease(cs); CGDataProviderRelease(p); CFRelease(d);
  return img;
}

CGImageRef CGImageSourceCreateImageAtIndex(CGImageSourceRef s, size_t i, CFDictionaryRef options) {
  (void)options;
  iio_bitmap bm;
  if (decode(s, i, &bm) != IIO_OK) return NULL;
  CGImageRef img = iio_image_from_bitmap(&bm);
  iio_bitmap_free(&bm);
  return img;
}

/* Tirol has no embedded-thumbnail extraction yet: a thumbnail is always made from the
 * full image, and only when the options ask for that. */
CGImageRef CGImageSourceCreateThumbnailAtIndex(CGImageSourceRef s, size_t i, CFDictionaryRef options) {
  bool always = false, ifabsent = false, transform = false;
  long long max = 0;
  iio_get_bool(options, kCGImageSourceCreateThumbnailFromImageAlways, &always);
  iio_get_bool(options, kCGImageSourceCreateThumbnailFromImageIfAbsent, &ifabsent);
  iio_get_bool(options, kCGImageSourceCreateThumbnailWithTransform, &transform);
  iio_get_int(options, kCGImageSourceThumbnailMaxPixelSize, &max);
  if (!always && !ifabsent) {
    /* Only JPEG (EXIF IFD1) can carry an embedded thumbnail among Tirol's formats. */
    if (s && s->codec == &iio_jpeg) iio_unsupported("imageio_embedded_thumbnail");
    return NULL;
  }
  iio_bitmap bm;
  if (decode(s, i, &bm) != IIO_OK) return NULL;
  CGImageRef img = NULL;
  if (transform) {
    CFDictionaryRef p = CGImageSourceCopyPropertiesAtIndex(s, i, NULL);
    int o = iio_orientation(p);
    if (p) CFRelease(p);
    if (!iio_bitmap_orient(&bm, o)) goto out;
  }
  if (max > 0 && !iio_bitmap_downscale(&bm, max > UINT32_MAX ? UINT32_MAX : (uint32_t)max)) goto out;
  img = iio_image_from_bitmap(&bm);
out:
  iio_bitmap_free(&bm);
  return img;
}

void CGImageSourceRemoveCacheAtIndex(CGImageSourceRef s, size_t i) { (void)s; (void)i; /* no cache kept */ }
CGImageMetadataRef CGImageSourceCopyMetadataAtIndex(CGImageSourceRef s, size_t i, CFDictionaryRef o) {
  (void)s; (void)i; (void)o;
  iio_unsupported("imageio_copy_metadata");
  return NULL;
}
CFDictionaryRef CGImageSourceCopyAuxiliaryDataInfoAtIndex(CGImageSourceRef s, size_t i, CFStringRef t) {
  (void)s; (void)i; (void)t;
  iio_unsupported("imageio_auxiliary_data");
  return NULL;
}

/* Used by CGImageDestinationAddImageFromSource. */
iio_rc iio_source_decode(CGImageSourceRef s, size_t i, iio_bitmap *bm);
iio_rc iio_source_decode(CGImageSourceRef s, size_t i, iio_bitmap *bm) { return decode(s, i, bm); }
