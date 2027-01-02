/* Q04 probe: drives the ImageIO API on files and prints what it observes as JSON,
 * one object per line; decoded pixels go to OUTDIR as raw RGBA8 (gray expanded,
 * skipped alpha set to 255). grade.py compares the output with vectors/v0.json.
 *
 *   probe OUTDIR read FILE...                     CGImageSource on each file
 *   probe OUTDIR incremental STEP FILE            status after every STEP bytes
 *   probe OUTDIR thumb MAX TRANSFORM FILE         CreateThumbnailAtIndex(0, Always)
 *   probe OUTDIR write UTI QUALITY ORIENT IN OUT  re-encode every image of IN to OUT
 *   probe OUTDIR writeurl UTI IN OUT              same through CreateWithURL
 *   probe OUTDIR count-mismatch UTI IN            finalize with fewer images than declared
 *
 * Original Tirol test code. */
#include <ImageIO/ImageIO.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static char t0[16][64];
static int nt0;
static void on_t0(const char *what) { if (nt0 < 16) snprintf(t0[nt0++], sizeof t0[0], "%s", what); }

static void jstr(const char *s) {
  putchar('"');
  for (; *s; s++) {
    unsigned char c = (unsigned char)*s;
    if (c == '"' || c == '\\') printf("\\%c", c);
    else if (c < 0x20) printf("\\u%04x", c);
    else putchar(c);
  }
  putchar('"');
}

static void jcf(CFTypeRef v) {
  if (!v) { printf("null"); return; }
  CFTypeID t = CFGetTypeID(v);
  if (t == CFDictionaryGetTypeID()) {
    CFIndex n = CFDictionaryGetCount(v);
    const void **k = malloc(sizeof *k * (n ? n : 1)), **vv = malloc(sizeof *vv * (n ? n : 1));
    CFDictionaryGetKeysAndValues(v, k, vv);
    /* sort keys for stable output */
    for (CFIndex i = 0; i < n; i++)
      for (CFIndex j = i + 1; j < n; j++)
        if (strcmp(CFStringGetCStringPtr(k[j], kCFStringEncodingUTF8), CFStringGetCStringPtr(k[i], kCFStringEncodingUTF8)) < 0) {
          const void *a = k[i]; k[i] = k[j]; k[j] = a; a = vv[i]; vv[i] = vv[j]; vv[j] = a;
        }
    putchar('{');
    for (CFIndex i = 0; i < n; i++) {
      if (i) putchar(',');
      jstr(CFStringGetCStringPtr(k[i], kCFStringEncodingUTF8));
      putchar(':');
      jcf(vv[i]);
    }
    putchar('}');
    free(k); free(vv);
  } else if (t == CFArrayGetTypeID()) {
    putchar('[');
    for (CFIndex i = 0; i < CFArrayGetCount(v); i++) { if (i) putchar(','); jcf(CFArrayGetValueAtIndex(v, i)); }
    putchar(']');
  } else if (t == CFStringGetTypeID()) {
    char buf[1024];
    CFStringGetCString(v, buf, sizeof buf, kCFStringEncodingUTF8);
    jstr(buf);
  } else if (t == CFBooleanGetTypeID()) {
    printf(CFBooleanGetValue(v) ? "true" : "false");
  } else if (t == CFNumberGetTypeID()) {
    if (CFNumberIsFloatType(v)) { double d; CFNumberGetValue(v, kCFNumberDoubleType, &d); printf("%.6g", d); }
    else { long long x; CFNumberGetValue(v, kCFNumberLongLongType, &x); printf("%lld", x); }
  } else {
    printf("\"<unknown>\"");
  }
}

static void jt0(void) {
  printf(",\"t0\":[");
  for (int i = 0; i < nt0; i++) { if (i) putchar(','); jstr(t0[i]); }
  printf("]");
  nt0 = 0;
}

static CFDataRef load(const char *path) {
  FILE *f = fopen(path, "rb");
  if (!f) { fprintf(stderr, "probe: cannot open %s\n", path); exit(2); }
  fseek(f, 0, SEEK_END);
  long n = ftell(f);
  fseek(f, 0, SEEK_SET);
  UInt8 *b = malloc(n ? (size_t)n : 1);
  if (fread(b, 1, (size_t)n, f) != (size_t)n) exit(2);
  fclose(f);
  CFDataRef d = CFDataCreate(NULL, b, n);
  free(b);
  return d;
}
static const char *base(const char *p) { const char *s = strrchr(p, '/'); return s ? s + 1 : p; }

/* Describe a CGImage and dump its pixels as RGBA8. */
static void jimage(CGImageRef img, const char *outdir, const char *tag) {
  if (!img) { printf("null"); return; }
  size_t w = CGImageGetWidth(img), h = CGImageGetHeight(img), bpr = CGImageGetBytesPerRow(img);
  size_t bpp = CGImageGetBitsPerPixel(img), bpc = CGImageGetBitsPerComponent(img);
  CGImageAlphaInfo ai = CGImageGetAlphaInfo(img);
  CGColorSpaceModel m = CGColorSpaceGetModel(CGImageGetColorSpace(img));
  CFDataRef d = CGDataProviderCopyData(CGImageGetDataProvider(img));
  const UInt8 *p = CFDataGetBytePtr(d);
  char path[1024];
  snprintf(path, sizeof path, "%s/%s.rgba", outdir, tag);
  FILE *f = fopen(path, "wb");
  for (size_t y = 0; y < h; y++)
    for (size_t x = 0; x < w; x++) {
      const UInt8 *q = p + y * bpr + x * (bpp / 8);
      UInt8 o[4];
      if (bpp == 8) { o[0] = o[1] = o[2] = q[0]; o[3] = 255; }
      else { memcpy(o, q, 4); if (ai == kCGImageAlphaNoneSkipLast) o[3] = 255; }
      fwrite(o, 1, 4, f);
    }
  fclose(f);
  CFRelease(d);
  printf("{\"w\":%zu,\"h\":%zu,\"bpc\":%zu,\"bpp\":%zu,\"alpha_info\":%d,\"model\":%d,\"rgba\":", w, h, bpc, bpp, (int)ai, (int)m);
  jstr(base(path));
  putchar('}');
}

static void read_one(const char *outdir, const char *path) {
  CFDataRef d = load(path);
  CGImageSourceRef s = CGImageSourceCreateWithData(d, NULL);
  CFRelease(d);
  printf("{\"mode\":\"read\",\"file\":");
  jstr(base(path));
  if (!s) { printf(",\"source\":null"); jt0(); printf("}\n"); return; }
  printf(",\"type\":");
  CFStringRef t = CGImageSourceGetType(s);
  if (t) jcf(t); else printf("null");
  size_t n = CGImageSourceGetCount(s);
  printf(",\"status\":%d,\"count\":%zu,\"props\":", (int)CGImageSourceGetStatus(s), n);
  CFDictionaryRef p = CGImageSourceCopyProperties(s, NULL);
  jcf(p);
  if (p) CFRelease(p);
  printf(",\"images\":[");
  for (size_t i = 0; i < n + 1; i++) { /* one past the end must fail cleanly */
    if (i) putchar(',');
    printf("{\"status\":%d,\"props\":", (int)CGImageSourceGetStatusAtIndex(s, i));
    CFDictionaryRef ip = CGImageSourceCopyPropertiesAtIndex(s, i, NULL);
    jcf(ip);
    if (ip) CFRelease(ip);
    char tag[512];
    snprintf(tag, sizeof tag, "%s.%zu", base(path), i);
    CGImageRef img = CGImageSourceCreateImageAtIndex(s, i, NULL);
    printf(",\"image\":");
    jimage(img, outdir, tag);
    if (img) CGImageRelease(img);
    putchar('}');
  }
  printf("]");
  CFRelease(s);
  jt0();
  printf("}\n");
}

static void incremental(const char *outdir, size_t step, const char *path) {
  (void)outdir;
  CFDataRef all = load(path);
  size_t n = (size_t)CFDataGetLength(all);
  CGImageSourceRef s = CGImageSourceCreateIncremental(NULL);
  printf("{\"mode\":\"incremental\",\"file\":");
  jstr(base(path));
  printf(",\"steps\":[");
  bool first = true;
  for (size_t k = 0;; k += step) {
    if (k > n) k = n;
    CFDataRef part = CFDataCreate(NULL, CFDataGetBytePtr(all), (CFIndex)k);
    CGImageSourceUpdateData(s, part, false);
    CFRelease(part);
    CGImageRef img = CGImageSourceCreateImageAtIndex(s, 0, NULL);
    printf("%s[%zu,%d,%zu,%d]", first ? "" : ",", k, (int)CGImageSourceGetStatus(s), CGImageSourceGetCount(s), img != NULL);
    if (img) CGImageRelease(img);
    first = false;
    if (k == n) break;
  }
  CGImageSourceUpdateData(s, all, true);
  printf("],\"final\":%d", (int)CGImageSourceGetStatus(s));
  CFRelease(s);
  CFRelease(all);
  jt0();
  printf("}\n");
}

static CFNumberRef num(long long v) { return CFNumberCreate(NULL, kCFNumberLongLongType, &v); }

static void thumb(const char *outdir, long long max, int transform, const char *path) {
  CFDataRef d = load(path);
  CGImageSourceRef s = CGImageSourceCreateWithData(d, NULL);
  CFRelease(d);
  CFMutableDictionaryRef o = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  CFDictionarySetValue(o, kCGImageSourceCreateThumbnailFromImageAlways, kCFBooleanTrue);
  CFDictionarySetValue(o, kCGImageSourceCreateThumbnailWithTransform, transform ? kCFBooleanTrue : kCFBooleanFalse);
  if (max) { CFNumberRef m = num(max); CFDictionarySetValue(o, kCGImageSourceThumbnailMaxPixelSize, m); CFRelease(m); }
  CGImageRef img = s ? CGImageSourceCreateThumbnailAtIndex(s, 0, o) : NULL;
  /* Without FromImage* options: Tirol has no embedded thumbnails. */
  CGImageRef none = s ? CGImageSourceCreateThumbnailAtIndex(s, 0, NULL) : NULL;
  char tag[512];
  snprintf(tag, sizeof tag, "%s.thumb%lld%s", base(path), max, transform ? "t" : "");
  printf("{\"mode\":\"thumb\",\"file\":");
  jstr(base(path));
  printf(",\"max\":%lld,\"transform\":%s,\"image\":", max, transform ? "true" : "false");
  jimage(img, outdir, tag);
  printf(",\"no_options\":%s", none ? "true" : "false");
  if (img) CGImageRelease(img);
  if (none) CGImageRelease(none);
  CFRelease(o);
  if (s) CFRelease(s);
  jt0();
  printf("}\n");
}

static void write_file(const char *uti, double q, long long orient, const char *in, const char *out, bool url) {
  CFDataRef d = load(in);
  CGImageSourceRef s = CGImageSourceCreateWithData(d, NULL);
  CFRelease(d);
  size_t n = s ? CGImageSourceGetCount(s) : 0;
  CFStringRef type = CFStringCreateWithCString(NULL, uti, kCFStringEncodingUTF8);
  CFMutableDataRef buf = CFDataCreateMutable(NULL, 0);
  CFURLRef u = url ? CFURLCreateFromFileSystemRepresentation(NULL, (const UInt8 *)out, (CFIndex)strlen(out), false) : NULL;
  CGImageDestinationRef dst = url ? CGImageDestinationCreateWithURL(u, type, n, NULL) : CGImageDestinationCreateWithData(buf, type, n, NULL);
  bool ok = false;
  if (dst) {
    CFMutableDictionaryRef p = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    if (q >= 0) { CFNumberRef x = CFNumberCreate(NULL, kCFNumberDoubleType, &q); CFDictionarySetValue(p, kCGImageDestinationLossyCompressionQuality, x); CFRelease(x); }
    if (orient) { CFNumberRef x = num(orient); CFDictionarySetValue(p, kCGImagePropertyOrientation, x); CFRelease(x); }
    for (size_t i = 0; i < n; i++) CGImageDestinationAddImageFromSource(dst, s, i, p);
    CFRelease(p);
    ok = CGImageDestinationFinalize(dst);
    CFRelease(dst);
  }
  if (ok && !url) {
    FILE *f = fopen(out, "wb");
    fwrite(CFDataGetBytePtr(buf), 1, (size_t)CFDataGetLength(buf), f);
    fclose(f);
  }
  printf("{\"mode\":\"write\",\"file\":");
  jstr(base(in));
  printf(",\"uti\":");
  jstr(uti);
  printf(",\"url\":%s,\"dest\":%s,\"ok\":%s,\"bytes\":%ld", url ? "true" : "false", dst ? "true" : "false", ok ? "true" : "false",
         (long)CFDataGetLength(buf));
  CFRelease(buf);
  CFRelease(type);
  if (u) CFRelease(u);
  if (s) CFRelease(s);
  jt0();
  printf("}\n");
}

static void count_mismatch(const char *uti, const char *in) {
  CFDataRef d = load(in);
  CGImageSourceRef s = CGImageSourceCreateWithData(d, NULL);
  CFRelease(d);
  CFStringRef type = CFStringCreateWithCString(NULL, uti, kCFStringEncodingUTF8);
  CFMutableDataRef buf = CFDataCreateMutable(NULL, 0);
  CGImageDestinationRef dst = CGImageDestinationCreateWithData(buf, type, 2, NULL);
  CGImageDestinationAddImageFromSource(dst, s, 0, NULL);
  bool ok = CGImageDestinationFinalize(dst);
  printf("{\"mode\":\"count-mismatch\",\"file\":");
  jstr(base(in));
  printf(",\"ok\":%s,\"bytes\":%ld", ok ? "true" : "false", (long)CFDataGetLength(buf));
  CFRelease(dst); CFRelease(buf); CFRelease(type); CFRelease(s);
  jt0();
  printf("}\n");
}

int main(int argc, char **argv) {
  TirolImageIOSetUnsupportedHook(on_t0);
  if (argc < 3) { fprintf(stderr, "usage: see probe.c\n"); return 2; }
  const char *outdir = argv[1], *mode = argv[2];
  long live0 = TirolStubLiveObjects();
  if (!strcmp(mode, "read")) for (int i = 3; i < argc; i++) read_one(outdir, argv[i]);
  else if (!strcmp(mode, "incremental") && argc == 5) incremental(outdir, (size_t)atol(argv[3]), argv[4]);
  else if (!strcmp(mode, "thumb") && argc == 6) thumb(outdir, atoll(argv[3]), atoi(argv[4]), argv[5]);
  else if (!strcmp(mode, "write") && argc == 8) write_file(argv[3], atof(argv[4]), atoll(argv[5]), argv[6], argv[7], false);
  else if (!strcmp(mode, "writeurl") && argc == 6) write_file(argv[3], -1, 0, argv[4], argv[5], true);
  else if (!strcmp(mode, "count-mismatch") && argc == 5) count_mismatch(argv[3], argv[4]);
  else { fprintf(stderr, "probe: bad arguments\n"); return 2; }
  long leaked = TirolStubLiveObjects() - live0;
  printf("{\"mode\":\"leaks\",\"objects\":%ld}\n", leaked);
  return 0;
}
