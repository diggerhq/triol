/* Q04 TEST STUB: CGImage / CGColorSpace / CGDataProvider for host tests until Q01 lands.
 * Stores exactly what CGImageCreate is given; no drawing. Tirol original. */
#include <CoreGraphics/CoreGraphics.h>
#include <stdlib.h>

typedef struct { CFTypeID type; long rc; } Hdr;
struct CGColorSpace { Hdr h; CGColorSpaceModel model; };
struct CGDataProvider { Hdr h; CFDataRef data; };
struct CGImage {
  Hdr h; size_t w, ht, bpc, bpp, bpr; CGColorSpaceRef cs; CGBitmapInfo info; CGDataProviderRef prov;
};
static CFTypeID tCS, tProv, tImage;
static void fin_cs(void *o) { (void)o; }
static void fin_prov(void *o) { CFRelease(((struct CGDataProvider *)o)->data); }
static void fin_image(void *o) {
  struct CGImage *i = o; CGColorSpaceRelease(i->cs); CGDataProviderRelease(i->prov);
}
__attribute__((constructor(102))) static void init(void) {
  static const TirolStubClass a = {"CGColorSpace", fin_cs}, b = {"CGDataProvider", fin_prov}, c = {"CGImage", fin_image};
  tCS = TirolStubRegisterClass(&a); tProv = TirolStubRegisterClass(&b); tImage = TirolStubRegisterClass(&c);
}
static CGColorSpaceRef mkcs(CGColorSpaceModel m) {
  struct CGColorSpace *c = TirolStubCreateInstance(tCS, sizeof *c); c->model = m; return c;
}
CGColorSpaceRef CGColorSpaceCreateDeviceRGB(void) { return mkcs(kCGColorSpaceModelRGB); }
CGColorSpaceRef CGColorSpaceCreateDeviceGray(void) { return mkcs(kCGColorSpaceModelMonochrome); }
CGColorSpaceModel CGColorSpaceGetModel(CGColorSpaceRef cs) { return cs ? cs->model : kCGColorSpaceModelUnknown; }
size_t CGColorSpaceGetNumberOfComponents(CGColorSpaceRef cs) { return cs->model == kCGColorSpaceModelRGB ? 3 : 1; }
CGColorSpaceRef CGColorSpaceRetain(CGColorSpaceRef cs) { if (cs) CFRetain(cs); return cs; }
void CGColorSpaceRelease(CGColorSpaceRef cs) { if (cs) CFRelease(cs); }

CGDataProviderRef CGDataProviderCreateWithCFData(CFDataRef data) {
  if (!data) return NULL;
  struct CGDataProvider *p = TirolStubCreateInstance(tProv, sizeof *p); p->data = CFRetain(data); return p;
}
CFDataRef CGDataProviderCopyData(CGDataProviderRef p) { return p ? CFRetain(p->data) : NULL; }
CGDataProviderRef CGDataProviderRetain(CGDataProviderRef p) { if (p) CFRetain(p); return p; }
void CGDataProviderRelease(CGDataProviderRef p) { if (p) CFRelease(p); }

CFTypeID CGImageGetTypeID(void) { return tImage; }
CGImageRef CGImageCreate(size_t w, size_t h, size_t bpc, size_t bpp, size_t bpr, CGColorSpaceRef cs,
                         CGBitmapInfo info, CGDataProviderRef prov, const CGFloat *decode, bool interp,
                         CGColorRenderingIntent intent) {
  (void)decode; (void)interp; (void)intent;
  if (!w || !h || !bpc || !bpp || !prov || bpr < (w * bpp + 7) / 8) return NULL;
  CFDataRef d = CGDataProviderCopyData(prov);
  size_t have = (size_t)CFDataGetLength(d); CFRelease(d);
  if (have < bpr * (h - 1) + (w * bpp + 7) / 8) return NULL;
  struct CGImage *i = TirolStubCreateInstance(tImage, sizeof *i);
  i->w = w; i->ht = h; i->bpc = bpc; i->bpp = bpp; i->bpr = bpr; i->info = info;
  i->cs = CGColorSpaceRetain(cs); i->prov = CGDataProviderRetain(prov);
  return i;
}
CGImageRef CGImageRetain(CGImageRef i) { if (i) CFRetain(i); return i; }
void CGImageRelease(CGImageRef i) { if (i) CFRelease(i); }
size_t CGImageGetWidth(CGImageRef i) { return i ? i->w : 0; }
size_t CGImageGetHeight(CGImageRef i) { return i ? i->ht : 0; }
size_t CGImageGetBitsPerComponent(CGImageRef i) { return i ? i->bpc : 0; }
size_t CGImageGetBitsPerPixel(CGImageRef i) { return i ? i->bpp : 0; }
size_t CGImageGetBytesPerRow(CGImageRef i) { return i ? i->bpr : 0; }
CGColorSpaceRef CGImageGetColorSpace(CGImageRef i) { return i ? i->cs : NULL; }
CGImageAlphaInfo CGImageGetAlphaInfo(CGImageRef i) { return i ? (CGImageAlphaInfo)(i->info & kCGBitmapAlphaInfoMask) : kCGImageAlphaNone; }
CGBitmapInfo CGImageGetBitmapInfo(CGImageRef i) { return i ? i->info : 0; }
CGDataProviderRef CGImageGetDataProvider(CGImageRef i) { return i ? i->prov : NULL; }
