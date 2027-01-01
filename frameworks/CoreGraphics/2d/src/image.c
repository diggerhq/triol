/* Tirol CoreGraphics 2D: pixel formats, data providers, images.
 * Original code (Q01). Only 8 bits per component in v0. */
#include "cg_internal.h"

bool cg_fmt_from(CGColorSpaceModel model, size_t bpc, size_t bpp, CGBitmapInfo info, cg_fmt *f) {
    CGImageAlphaInfo a = info & kCGBitmapAlphaInfoMask;
    uint32_t order = info & kCGBitmapByteOrderMask;
    if (bpc != 8 || (info & kCGBitmapFloatComponents)) return false;
    f->ri = f->gi = f->bi = f->ai = -1;
    f->premul = a == kCGImageAlphaPremultipliedFirst || a == kCGImageAlphaPremultipliedLast;
    if (a == kCGImageAlphaOnly) {
        if (bpp != 8) return false;
        f->ncomp_color = 0; f->bytes = 1; f->ai = 0; f->premul = true;
        return true;
    }
    if (model == kCGColorSpaceModelMonochrome) {
        f->ncomp_color = 1;
        if (bpp == 8 && a == kCGImageAlphaNone) { f->bytes = 1; f->ri = f->gi = f->bi = 0; return true; }
        if (bpp == 16 && (a == kCGImageAlphaLast || a == kCGImageAlphaPremultipliedLast || a == kCGImageAlphaNoneSkipLast)) {
            f->bytes = 2; f->ri = f->gi = f->bi = 0; if (a != kCGImageAlphaNoneSkipLast) f->ai = 1;
            return true;
        }
        return false;
    }
    if (model != kCGColorSpaceModelRGB) return false;
    f->ncomp_color = 3;
    if (bpp == 24 && a == kCGImageAlphaNone) { f->bytes = 3; f->ri = 0; f->gi = 1; f->bi = 2; return true; }
    if (bpp != 32 || a == kCGImageAlphaNone) return false;
    f->bytes = 4;
    bool first = a == kCGImageAlphaFirst || a == kCGImageAlphaPremultipliedFirst || a == kCGImageAlphaNoneSkipFirst;
    bool skip = a == kCGImageAlphaNoneSkipFirst || a == kCGImageAlphaNoneSkipLast;
    int big[4]; /* R G B A positions in big-endian word order */
    if (first) { big[3] = 0; big[0] = 1; big[1] = 2; big[2] = 3; }
    else { big[0] = 0; big[1] = 1; big[2] = 2; big[3] = 3; }
    if (order == kCGBitmapByteOrder32Little)
        for (int i = 0; i < 4; i++) big[i] = 3 - big[i];
    else if (order != kCGBitmapByteOrderDefault && order != kCGBitmapByteOrder32Big)
        return false;
    f->ri = big[0]; f->gi = big[1]; f->bi = big[2]; f->ai = skip ? -1 : big[3];
    return true;
}

void cg_fmt_read(const cg_fmt *f, const uint8_t *px, double o[4]) {
    double a = f->ai >= 0 ? px[f->ai] / 255.0 : 1.0;
    if (f->ncomp_color == 0) { o[0] = o[1] = o[2] = 0; o[3] = a; return; }
    double r = px[f->ri] / 255.0, g = px[f->gi] / 255.0, b = px[f->bi] / 255.0;
    if (!f->premul) { r *= a; g *= a; b *= a; }
    o[0] = r; o[1] = g; o[2] = b; o[3] = a;
}

static uint8_t q8(double v) {
    if (!(v > 0)) return 0;
    if (v >= 1) return 255;
    return (uint8_t)(v * 255.0 + 0.5);
}

void cg_fmt_write(const cg_fmt *f, uint8_t *px, const double in[4]) {
    double a = cg_clamp01(in[3]);
    double r = cg_min(cg_clamp01(in[0]), a), g = cg_min(cg_clamp01(in[1]), a), b = cg_min(cg_clamp01(in[2]), a);
    if (f->ai < 0) { /* no stored alpha: keep the colour as composited */
        r = cg_clamp01(in[0]); g = cg_clamp01(in[1]); b = cg_clamp01(in[2]);
    } else if (!f->premul) {
        if (a > 0) { r /= a; g /= a; b /= a; } else r = g = b = 0;
    }
    if (f->ai >= 0) px[f->ai] = q8(a);
    if (f->ncomp_color == 1) px[f->ri] = q8(0.2126 * r + 0.7152 * g + 0.0722 * b);
    else if (f->ncomp_color == 3) { px[f->ri] = q8(r); px[f->gi] = q8(g); px[f->bi] = q8(b); }
}

/* ---- data providers ---- */

static void prov_fin(void *o) {
    struct CGDataProvider *p = o;
    if (p->release) p->release(p->info, p->data, p->size);
}
CGDataProviderRef CGDataProviderCreateWithData(void *info, const void *data, size_t size,
                                               CGDataProviderReleaseDataCallback rel) {
    struct CGDataProvider *p = cg_obj_new(sizeof *p, prov_fin);
    if (!p) return NULL;
    p->info = info; p->data = data; p->size = size; p->release = rel;
    return p;
}
CGDataProviderRef CGDataProviderRetain(CGDataProviderRef p) { return cg_obj_retain(p); }
void CGDataProviderRelease(CGDataProviderRef p) { cg_obj_release(p); }

/* ---- images ---- */

static void img_fin(void *o) {
    struct CGImage *i = o;
    cg_obj_release(i->space);
    free(i->pixels);
}

static struct CGImage *img_alloc(size_t w, size_t h) {
    if (w == 0 || h == 0 || w > (1u << 15) || h > (1u << 15)) return NULL;
    struct CGImage *im = cg_obj_new(sizeof *im, img_fin);
    if (!im) return NULL;
    im->w = w; im->h = h;
    im->pixels = malloc(w * h * 4);
    if (!im->pixels) { cg_obj_release(im); return NULL; }
    return im;
}

CGImageRef CGImageCreate(size_t w, size_t h, size_t bpc, size_t bpp, size_t bpr, CGColorSpaceRef space,
                         CGBitmapInfo info, CGDataProviderRef prov, const CGFloat *decode, bool interp,
                         CGColorRenderingIntent intent) {
    (void)intent;
    if (!prov || decode) return NULL; /* decode arrays: not in v0 */
    cg_fmt f;
    CGColorSpaceModel m = space ? space->model : kCGColorSpaceModelUnknown;
    if (!cg_fmt_from(m, bpc, bpp, info, &f)) return NULL;
    if (f.ncomp_color != 0 && !space) return NULL;
    if (bpr < w * (size_t)f.bytes) return NULL;
    if (h > 0 && (prov->size < (h - 1) * bpr + w * (size_t)f.bytes)) return NULL;
    struct CGImage *im = img_alloc(w, h);
    if (!im) return NULL;
    im->bpc = bpc; im->bpp = bpp; im->bpr = bpr; im->info = info; im->interpolate = interp;
    im->space = cg_obj_retain(space);
    static const cg_fmt rgba = {3, 4, 0, 1, 2, 3, true};
    for (size_t y = 0; y < h; y++)
        for (size_t x = 0; x < w; x++) {
            double c[4];
            cg_fmt_read(&f, prov->data + y * bpr + x * (size_t)f.bytes, c);
            cg_fmt_write(&rgba, im->pixels + (y * w + x) * 4, c);
        }
    return im;
}

CGImageRef CGImageMaskCreate(size_t w, size_t h, size_t bpc, size_t bpp, size_t bpr, CGDataProviderRef prov,
                             const CGFloat *decode, bool interp) {
    if (!prov || (bpc != 8 && bpc != 1) || bpp != bpc) return NULL;
    if (bpr < (w * bpc + 7) / 8 || (h > 0 && prov->size < (h - 1) * bpr + (w * bpc + 7) / 8)) return NULL;
    bool inv = decode && decode[0] > decode[1];
    struct CGImage *im = img_alloc(w, h);
    if (!im) return NULL;
    im->bpc = bpc; im->bpp = bpp; im->bpr = bpr; im->is_mask = true; im->interpolate = interp;
    for (size_t y = 0; y < h; y++)
        for (size_t x = 0; x < w; x++) {
            const uint8_t *row = prov->data + y * bpr;
            double s = bpc == 8 ? row[x] / 255.0 : ((row[x / 8] >> (7 - x % 8)) & 1);
            if (inv) s = 1 - s;
            /* mask sample 0 paints, 1 masks out */
            uint8_t a = q8(1 - s);
            uint8_t *p = im->pixels + (y * w + x) * 4;
            p[0] = p[1] = p[2] = 0; p[3] = a;
        }
    return im;
}

CGImageRef CGImageCreateWithImageInRect(CGImageRef src, CGRect r) {
    if (!src) return NULL;
    r = CGRectIntegral(CGRectIntersection(r, CGRectMake(0, 0, (double)src->w, (double)src->h)));
    if (CGRectIsEmpty(r)) return NULL;
    size_t x0 = (size_t)r.origin.x, y0 = (size_t)r.origin.y, w = (size_t)r.size.width, h = (size_t)r.size.height;
    struct CGImage *im = img_alloc(w, h);
    if (!im) return NULL;
    im->bpc = src->bpc; im->bpp = src->bpp; im->bpr = w * (src->bpp / 8 ? src->bpp / 8 : 1);
    im->info = src->info; im->is_mask = src->is_mask; im->interpolate = src->interpolate;
    im->space = cg_obj_retain(src->space);
    for (size_t y = 0; y < h; y++) cg_memcpy(im->pixels + y * w * 4, src->pixels + ((y0 + y) * src->w + x0) * 4, w * 4);
    return im;
}
CGImageRef CGImageCreateCopy(CGImageRef src) {
    return src ? CGImageCreateWithImageInRect(src, CGRectMake(0, 0, (double)src->w, (double)src->h)) : NULL;
}
CGImageRef CGImageRetain(CGImageRef i) { return cg_obj_retain(i); }
void CGImageRelease(CGImageRef i) { cg_obj_release(i); }
bool CGImageIsMask(CGImageRef i) { return i && i->is_mask; }
size_t CGImageGetWidth(CGImageRef i) { return i ? i->w : 0; }
size_t CGImageGetHeight(CGImageRef i) { return i ? i->h : 0; }
size_t CGImageGetBitsPerComponent(CGImageRef i) { return i ? i->bpc : 0; }
size_t CGImageGetBitsPerPixel(CGImageRef i) { return i ? i->bpp : 0; }
size_t CGImageGetBytesPerRow(CGImageRef i) { return i ? i->bpr : 0; }
CGColorSpaceRef CGImageGetColorSpace(CGImageRef i) { return i ? i->space : NULL; }
CGImageAlphaInfo CGImageGetAlphaInfo(CGImageRef i) { return i ? (i->info & kCGBitmapAlphaInfoMask) : 0; }
CGBitmapInfo CGImageGetBitmapInfo(CGImageRef i) { return i ? i->info : 0; }
bool CGImageGetShouldInterpolate(CGImageRef i) { return i && i->interpolate; }
