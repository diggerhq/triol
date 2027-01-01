/* Tirol CoreGraphics 2D: bitmap context, graphics state, compositing,
 * blend modes, clipping and transparency layers. Original code (Q01).
 *
 * Device model: user space starts as the identity with y up; pixel row r of
 * the raster covers y in [r, r+1) and is stored at memory row height-1-r.
 * Every drawing operation produces a coverage mask (shape x clip) and a
 * source (solid, gradient, image, layer). The result at each pixel is
 * lerp(D, B(S, D), coverage) where B is the blend mode applied to the
 * premultiplied source (already scaled by the global alpha) and destination:
 * shape and clip bound every mode, including Copy and the Porter-Duff ones. */
#include "cg_internal.h"

#define MAX_GSTATE 64
#define MAX_LAYERS 16
#define DEV_TOL 0.025

typedef struct gstate {
    CGAffineTransform ctm;
    double fill[4], stroke[4]; /* straight RGBA */
    CGColorSpaceModel fill_model, stroke_model;
    size_t fill_n, stroke_n;
    double lw, miter, phase;
    CGLineCap cap;
    CGLineJoin join;
    double *dash;
    size_t ndash;
    double alpha;
    CGBlendMode blend;
    bool aa, allow_aa;
    CGInterpolationQuality interp;
    float *clip; /* NULL: unclipped; else w*h coverage, owned */
    int layer;   /* index of the layer this state draws into (-1 base) */
} gstate;

typedef struct layer {
    uint8_t *buf; /* premultiplied RGBA8, w*h*4, y-down rows like the base */
    int gdepth;   /* gstate depth at begin */
} layer;

struct CGContext {
    cg_obj hdr;
    int w, h;
    size_t bpr;
    uint8_t *data;
    bool owns;
    CGBitmapContextReleaseDataCallback rel;
    void *rel_info;
    cg_fmt fmt;
    struct CGColorSpace *space;
    CGBitmapInfo info;
    size_t bpc, bpp;
    gstate gs[MAX_GSTATE];
    int depth;
    layer layers[MAX_LAYERS];
    int nlayers;
    struct CGPath *path; /* device space */
    float *mask;         /* scratch w*h */
    int mbox[4];         /* region of mask written by the last mask_path: x0 r0 x1 r1, zero outside */
};

static const cg_fmt k_rgba = {3, 4, 0, 1, 2, 3, true};

#define G(c) (&(c)->gs[(c)->depth])

/* ---- lifetime ---- */

static void gs_free(gstate *g) {
    free(g->dash);
    free(g->clip);
    g->dash = NULL;
    g->clip = NULL;
}

static void ctx_fin(void *o) {
    struct CGContext *c = o;
    for (int i = 0; i <= c->depth; i++) gs_free(&c->gs[i]);
    for (int i = 0; i < c->nlayers; i++) free(c->layers[i].buf);
    cg_obj_release(c->path);
    cg_obj_release(c->space);
    free(c->mask);
    if (c->owns) free(c->data);
    else if (c->rel) c->rel(c->rel_info, c->data);
}

CGContextRef CGBitmapContextCreateWithData(void *data, size_t w, size_t h, size_t bpc, size_t bpr,
                                           CGColorSpaceRef space, uint32_t info,
                                           CGBitmapContextReleaseDataCallback rel, void *rel_info) {
    if (w == 0 || h == 0 || w > 16384 || h > 16384) return NULL;
    CGImageAlphaInfo a = info & kCGBitmapAlphaInfoMask;
    /* contexts accept premultiplied or skipped alpha only */
    if (a == kCGImageAlphaLast || a == kCGImageAlphaFirst) return NULL;
    CGColorSpaceModel m = space ? space->model : kCGColorSpaceModelUnknown;
    size_t bpp;
    if (a == kCGImageAlphaOnly) bpp = 8;
    else if (m == kCGColorSpaceModelRGB) bpp = 32;
    else if (m == kCGColorSpaceModelMonochrome) bpp = a == kCGImageAlphaNone ? 8 : 16;
    else return NULL;
    cg_fmt f;
    if (!cg_fmt_from(m, bpc, bpp, info, &f)) return NULL;
    if (f.ncomp_color == 3 && f.ai < 0 && a != kCGImageAlphaNoneSkipFirst && a != kCGImageAlphaNoneSkipLast) return NULL;
    size_t minbpr = w * (size_t)f.bytes;
    if (bpr == 0) bpr = minbpr;
    if (bpr < minbpr) return NULL;
    struct CGContext *c = cg_obj_new(sizeof *c, ctx_fin);
    if (!c) return NULL;
    c->w = (int)w; c->h = (int)h; c->bpr = bpr; c->fmt = f; c->info = info; c->bpc = bpc; c->bpp = bpp;
    c->space = cg_obj_retain(space);
    c->data = data;
    c->rel = rel; c->rel_info = rel_info;
    if (!data) {
        c->data = calloc(h, bpr);
        c->owns = true;
    }
    c->mask = malloc(sizeof(float) * w * h);
    c->path = cg_path_alloc();
    if (!c->data || !c->mask || !c->path) { cg_obj_release(c); return NULL; }
    gstate *g = G(c);
    g->ctm = CGAffineTransformIdentity;
    g->fill[3] = g->stroke[3] = 1; /* opaque black */
    g->fill_model = g->stroke_model = kCGColorSpaceModelMonochrome;
    g->fill_n = g->stroke_n = 2;
    g->lw = 1; g->miter = 10; g->cap = kCGLineCapButt; g->join = kCGLineJoinMiter;
    g->alpha = 1; g->blend = kCGBlendModeNormal; g->aa = g->allow_aa = true;
    g->interp = kCGInterpolationDefault;
    g->layer = -1;
    return c;
}
CGContextRef CGBitmapContextCreate(void *data, size_t w, size_t h, size_t bpc, size_t bpr, CGColorSpaceRef space,
                                   uint32_t info) {
    return CGBitmapContextCreateWithData(data, w, h, bpc, bpr, space, info, NULL, NULL);
}
CGContextRef CGContextRetain(CGContextRef c) { return cg_obj_retain(c); }
void CGContextRelease(CGContextRef c) { cg_obj_release(c); }
void CGContextFlush(CGContextRef c) { (void)c; }
void CGContextSynchronize(CGContextRef c) { (void)c; }

void *CGBitmapContextGetData(CGContextRef c) { return c ? c->data : NULL; }
size_t CGBitmapContextGetWidth(CGContextRef c) { return c ? (size_t)c->w : 0; }
size_t CGBitmapContextGetHeight(CGContextRef c) { return c ? (size_t)c->h : 0; }
size_t CGBitmapContextGetBitsPerComponent(CGContextRef c) { return c ? c->bpc : 0; }
size_t CGBitmapContextGetBitsPerPixel(CGContextRef c) { return c ? c->bpp : 0; }
size_t CGBitmapContextGetBytesPerRow(CGContextRef c) { return c ? c->bpr : 0; }
CGColorSpaceRef CGBitmapContextGetColorSpace(CGContextRef c) { return c ? c->space : NULL; }
CGImageAlphaInfo CGBitmapContextGetAlphaInfo(CGContextRef c) { return c ? (c->info & kCGBitmapAlphaInfoMask) : 0; }
CGBitmapInfo CGBitmapContextGetBitmapInfo(CGContextRef c) { return c ? c->info : 0; }

CGImageRef CGBitmapContextCreateImage(CGContextRef c) {
    if (!c) return NULL;
    CGDataProviderRef p = CGDataProviderCreateWithData(NULL, c->data, c->bpr * (size_t)c->h, NULL);
    CGImageRef im = CGImageCreate((size_t)c->w, (size_t)c->h, c->bpc, c->bpp, c->bpr, c->space, c->info, p, NULL,
                                  true, kCGRenderingIntentDefault);
    CGDataProviderRelease(p); /* the image copied the pixels */
    return im;
}

/* ---- graphics state ---- */

static bool gs_copy(gstate *dst, const gstate *src, size_t n) {
    *dst = *src;
    dst->dash = NULL;
    dst->clip = NULL;
    if (src->ndash) {
        dst->dash = malloc(src->ndash * sizeof(double));
        if (!dst->dash) return false;
        cg_memcpy(dst->dash, src->dash, src->ndash * sizeof(double));
    }
    if (src->clip) {
        dst->clip = malloc(n * sizeof(float));
        if (!dst->clip) { free(dst->dash); dst->dash = NULL; return false; }
        cg_memcpy(dst->clip, src->clip, n * sizeof(float));
    }
    return true;
}

void CGContextSaveGState(CGContextRef c) {
    if (!c || c->depth + 1 >= MAX_GSTATE) return;
    if (gs_copy(&c->gs[c->depth + 1], G(c), (size_t)c->w * (size_t)c->h)) c->depth++;
}
void CGContextRestoreGState(CGContextRef c) {
    if (!c || c->depth == 0) return;
    /* a restore may not cross an open transparency layer */
    if (c->nlayers && c->layers[c->nlayers - 1].gdepth >= c->depth) return;
    gs_free(G(c));
    c->depth--;
}

void CGContextScaleCTM(CGContextRef c, CGFloat sx, CGFloat sy) { if (c) G(c)->ctm = CGAffineTransformScale(G(c)->ctm, sx, sy); }
void CGContextTranslateCTM(CGContextRef c, CGFloat tx, CGFloat ty) { if (c) G(c)->ctm = CGAffineTransformTranslate(G(c)->ctm, tx, ty); }
void CGContextRotateCTM(CGContextRef c, CGFloat a) { if (c) G(c)->ctm = CGAffineTransformRotate(G(c)->ctm, a); }
void CGContextConcatCTM(CGContextRef c, CGAffineTransform t) { if (c) G(c)->ctm = CGAffineTransformConcat(t, G(c)->ctm); }
CGAffineTransform CGContextGetCTM(CGContextRef c) { return c ? G(c)->ctm : CGAffineTransformIdentity; }
/* Device space of a bitmap context is pixels with y up, the same as the
 * default user space, so user->device is the CTM. */
CGAffineTransform CGContextGetUserSpaceToDeviceSpaceTransform(CGContextRef c) { return CGContextGetCTM(c); }
CGPoint CGContextConvertPointToDeviceSpace(CGContextRef c, CGPoint p) { return CGPointApplyAffineTransform(p, CGContextGetCTM(c)); }
CGPoint CGContextConvertPointToUserSpace(CGContextRef c, CGPoint p) {
    return CGPointApplyAffineTransform(p, CGAffineTransformInvert(CGContextGetCTM(c)));
}
CGRect CGContextConvertRectToDeviceSpace(CGContextRef c, CGRect r) { return CGRectApplyAffineTransform(r, CGContextGetCTM(c)); }
CGRect CGContextConvertRectToUserSpace(CGContextRef c, CGRect r) {
    return CGRectApplyAffineTransform(r, CGAffineTransformInvert(CGContextGetCTM(c)));
}

void CGContextSetLineWidth(CGContextRef c, CGFloat w) { if (c && w >= 0) G(c)->lw = w; }
void CGContextSetLineCap(CGContextRef c, CGLineCap k) { if (c && k >= 0 && k <= 2) G(c)->cap = k; }
void CGContextSetLineJoin(CGContextRef c, CGLineJoin k) { if (c && k >= 0 && k <= 2) G(c)->join = k; }
void CGContextSetMiterLimit(CGContextRef c, CGFloat m) { if (c) G(c)->miter = m; }
void CGContextSetLineDash(CGContextRef c, CGFloat phase, const CGFloat *len, size_t n) {
    if (!c) return;
    gstate *g = G(c);
    free(g->dash);
    g->dash = NULL;
    g->ndash = 0;
    g->phase = phase;
    if (!len || !n) return;
    g->dash = malloc(n * sizeof(double));
    if (!g->dash) return;
    for (size_t i = 0; i < n; i++) g->dash[i] = len[i];
    g->ndash = n;
}
void CGContextSetFlatness(CGContextRef c, CGFloat f) { (void)c; (void)f; /* fixed 0.1 device px tolerance */ }
void CGContextSetAlpha(CGContextRef c, CGFloat a) { if (c) G(c)->alpha = cg_clamp01(a); }
void CGContextSetBlendMode(CGContextRef c, CGBlendMode m) { if (c && m >= 0 && m <= kCGBlendModePlusLighter) G(c)->blend = m; }
void CGContextSetShouldAntialias(CGContextRef c, bool b) { if (c) G(c)->aa = b; }
void CGContextSetAllowsAntialiasing(CGContextRef c, bool b) { if (c) G(c)->allow_aa = b; }
void CGContextSetInterpolationQuality(CGContextRef c, CGInterpolationQuality q) { if (c) G(c)->interp = q; }
CGInterpolationQuality CGContextGetInterpolationQuality(CGContextRef c) { return c ? G(c)->interp : 0; }

/* ---- colours ---- */

static void set_col(double *dst, CGColorSpaceModel *dm, size_t *dn, CGColorSpaceModel m, size_t n, const CGFloat *k) {
    cg_color_to_rgba(m, n, k, dst);
    *dm = m;
    *dn = n;
}
void CGContextSetFillColorWithColor(CGContextRef c, CGColorRef k) {
    if (c && k) set_col(G(c)->fill, &G(c)->fill_model, &G(c)->fill_n, k->space->model, k->n, k->comp);
}
void CGContextSetStrokeColorWithColor(CGContextRef c, CGColorRef k) {
    if (c && k) set_col(G(c)->stroke, &G(c)->stroke_model, &G(c)->stroke_n, k->space->model, k->n, k->comp);
}
static const CGFloat k_black[5] = {0, 0, 0, 0, 1};
void CGContextSetFillColorSpace(CGContextRef c, CGColorSpaceRef s) {
    /* resets the colour to opaque black in the new space */
    if (!c || !s) return;
    CGFloat k[5] = {0, 0, 0, 0, 1};
    if (s->model == kCGColorSpaceModelCMYK) k[3] = 1;
    k[s->ncomp] = 1;
    set_col(G(c)->fill, &G(c)->fill_model, &G(c)->fill_n, s->model, s->ncomp + 1, k);
    (void)k_black;
}
void CGContextSetStrokeColorSpace(CGContextRef c, CGColorSpaceRef s) {
    if (!c || !s) return;
    CGFloat k[5] = {0, 0, 0, 0, 1};
    if (s->model == kCGColorSpaceModelCMYK) k[3] = 1;
    k[s->ncomp] = 1;
    set_col(G(c)->stroke, &G(c)->stroke_model, &G(c)->stroke_n, s->model, s->ncomp + 1, k);
}
void CGContextSetFillColor(CGContextRef c, const CGFloat *k) {
    if (c && k) set_col(G(c)->fill, &G(c)->fill_model, &G(c)->fill_n, G(c)->fill_model, G(c)->fill_n, k);
}
void CGContextSetStrokeColor(CGContextRef c, const CGFloat *k) {
    if (c && k) set_col(G(c)->stroke, &G(c)->stroke_model, &G(c)->stroke_n, G(c)->stroke_model, G(c)->stroke_n, k);
}
void CGContextSetGrayFillColor(CGContextRef c, CGFloat g, CGFloat a) {
    CGFloat k[2] = {g, a};
    if (c) set_col(G(c)->fill, &G(c)->fill_model, &G(c)->fill_n, kCGColorSpaceModelMonochrome, 2, k);
}
void CGContextSetGrayStrokeColor(CGContextRef c, CGFloat g, CGFloat a) {
    CGFloat k[2] = {g, a};
    if (c) set_col(G(c)->stroke, &G(c)->stroke_model, &G(c)->stroke_n, kCGColorSpaceModelMonochrome, 2, k);
}
void CGContextSetRGBFillColor(CGContextRef c, CGFloat r, CGFloat g, CGFloat b, CGFloat a) {
    CGFloat k[4] = {r, g, b, a};
    if (c) set_col(G(c)->fill, &G(c)->fill_model, &G(c)->fill_n, kCGColorSpaceModelRGB, 4, k);
}
void CGContextSetRGBStrokeColor(CGContextRef c, CGFloat r, CGFloat g, CGFloat b, CGFloat a) {
    CGFloat k[4] = {r, g, b, a};
    if (c) set_col(G(c)->stroke, &G(c)->stroke_model, &G(c)->stroke_n, kCGColorSpaceModelRGB, 4, k);
}

/* ---- blend modes (premultiplied in, premultiplied out) ---- */

static double sep(CGBlendMode m, double s, double d) {
    switch (m) {
    case kCGBlendModeMultiply: return s * d;
    case kCGBlendModeScreen: return s + d - s * d;
    case kCGBlendModeOverlay: return sep(kCGBlendModeHardLight, d, s);
    case kCGBlendModeDarken: return cg_min(s, d);
    case kCGBlendModeLighten: return cg_max(s, d);
    case kCGBlendModeColorDodge:
        if (d <= 0) return 0;
        if (s >= 1) return 1;
        return cg_min(1, d / (1 - s));
    case kCGBlendModeColorBurn:
        if (d >= 1) return 1;
        if (s <= 0) return 0;
        return 1 - cg_min(1, (1 - d) / s);
    case kCGBlendModeHardLight:
        return s <= 0.5 ? d * 2 * s : sep(kCGBlendModeScreen, 2 * s - 1, d);
    case kCGBlendModeSoftLight: {
        if (s <= 0.5) return d - (1 - 2 * s) * d * (1 - d);
        double dd = d <= 0.25 ? ((16 * d - 12) * d + 4) * d : sqrt(d);
        return d + (2 * s - 1) * (dd - d);
    }
    case kCGBlendModeDifference: return fabs(s - d);
    case kCGBlendModeExclusion: return s + d - 2 * s * d;
    default: return s;
    }
}

static double lum(const double *c) { return 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]; }
static void clip_color(double *c) {
    double l = lum(c), n = cg_min(c[0], cg_min(c[1], c[2])), x = cg_max(c[0], cg_max(c[1], c[2]));
    for (int i = 0; i < 3; i++) {
        if (n < 0 && l - n > 0) c[i] = l + (c[i] - l) * l / (l - n);
        if (x > 1 && x - l > 0) c[i] = l + (c[i] - l) * (1 - l) / (x - l);
    }
}
static void set_lum(double *c, double l) {
    double d = l - lum(c);
    for (int i = 0; i < 3; i++) c[i] += d;
    clip_color(c);
}
static double sat(const double *c) { return cg_max(c[0], cg_max(c[1], c[2])) - cg_min(c[0], cg_min(c[1], c[2])); }
static void set_sat(double *c, double s) {
    int mx = 0, mn = 0;
    for (int i = 1; i < 3; i++) {
        if (c[i] > c[mx]) mx = i;
        if (c[i] < c[mn]) mn = i;
    }
    if (mx == mn) { c[0] = c[1] = c[2] = 0; return; }
    int md = 3 - mx - mn;
    double range = c[mx] - c[mn];
    c[md] = (c[md] - c[mn]) * s / range;
    c[mx] = s;
    c[mn] = 0;
}

static void blend(CGBlendMode m, const double *s, const double *d, double *r) {
    double sa = s[3], da = d[3];
    switch (m) {
    case kCGBlendModeNormal: for (int i = 0; i < 4; i++) r[i] = s[i] + d[i] * (1 - sa); return;
    case kCGBlendModeClear: r[0] = r[1] = r[2] = r[3] = 0; return;
    case kCGBlendModeCopy: for (int i = 0; i < 4; i++) r[i] = s[i]; return;
    case kCGBlendModeSourceIn: for (int i = 0; i < 4; i++) r[i] = s[i] * da; return;
    case kCGBlendModeSourceOut: for (int i = 0; i < 4; i++) r[i] = s[i] * (1 - da); return;
    case kCGBlendModeSourceAtop: for (int i = 0; i < 4; i++) r[i] = s[i] * da + d[i] * (1 - sa); return;
    case kCGBlendModeDestinationOver: for (int i = 0; i < 4; i++) r[i] = s[i] * (1 - da) + d[i]; return;
    case kCGBlendModeDestinationIn: for (int i = 0; i < 4; i++) r[i] = d[i] * sa; return;
    case kCGBlendModeDestinationOut: for (int i = 0; i < 4; i++) r[i] = d[i] * (1 - sa); return;
    case kCGBlendModeDestinationAtop: for (int i = 0; i < 4; i++) r[i] = s[i] * (1 - da) + d[i] * sa; return;
    case kCGBlendModeXOR: for (int i = 0; i < 4; i++) r[i] = s[i] * (1 - da) + d[i] * (1 - sa); return;
    case kCGBlendModePlusLighter: for (int i = 0; i < 4; i++) r[i] = cg_min(1, s[i] + d[i]); return;
    case kCGBlendModePlusDarker: {
        /* R = max(0, 1 - ((1 - D) + (1 - S))) on unpremultiplied colour,
         * alpha by addition (Apple's description; Mac-graded unknown) */
        r[3] = cg_min(1, sa + da);
        for (int i = 0; i < 3; i++) r[i] = cg_max(0, r[3] - ((sa - s[i]) + (da - d[i])));
        return;
    }
    default: break;
    }
    /* PDF separable / non-separable modes */
    double cs[3], cd[3], b[3];
    for (int i = 0; i < 3; i++) {
        cs[i] = sa > 0 ? s[i] / sa : 0;
        cd[i] = da > 0 ? d[i] / da : 0;
    }
    if (m <= kCGBlendModeExclusion) {
        for (int i = 0; i < 3; i++) b[i] = sep(m, cs[i], cd[i]);
    } else {
        double t[3];
        switch (m) {
        case kCGBlendModeHue:
            for (int i = 0; i < 3; i++) t[i] = cs[i];
            set_sat(t, sat(cd)); set_lum(t, lum(cd));
            break;
        case kCGBlendModeSaturation:
            for (int i = 0; i < 3; i++) t[i] = cd[i];
            set_sat(t, sat(cs)); set_lum(t, lum(cd));
            break;
        case kCGBlendModeColor:
            for (int i = 0; i < 3; i++) t[i] = cs[i];
            set_lum(t, lum(cd));
            break;
        default: /* Luminosity */
            for (int i = 0; i < 3; i++) t[i] = cd[i];
            set_lum(t, lum(cs));
            break;
        }
        for (int i = 0; i < 3; i++) b[i] = t[i];
    }
    r[3] = sa + da - sa * da;
    for (int i = 0; i < 3; i++) r[i] = (1 - da) * s[i] + (1 - sa) * d[i] + sa * da * b[i];
}

/* ---- sources ---- */

typedef struct source {
    int kind; /* 0 solid, 1 linear, 2 radial, 3 image, 4 layer */
    double color[4];                  /* premultiplied, alpha-scaled for solid */
    const struct CGGradient *grad;
    CGAffineTransform inv;            /* device -> user (gradients) or device -> image */
    double p0x, p0y, p1x, p1y, r0, r1;
    CGGradientDrawingOptions opts;
    const struct CGImage *img;
    bool nearest;
    const uint8_t *lbuf;
    double alpha;
} source;

static bool grad_t(const source *s, double x, double y, double *out) {
    CGPoint u = cg_xf(&s->inv, x, y);
    bool before = s->opts & kCGGradientDrawsBeforeStartLocation, after = s->opts & kCGGradientDrawsAfterEndLocation;
    double t;
    if (s->kind == 1) {
        double dx = s->p1x - s->p0x, dy = s->p1y - s->p0y, l2 = dx * dx + dy * dy;
        if (l2 == 0) return false;
        t = ((u.x - s->p0x) * dx + (u.y - s->p0y) * dy) / l2;
        if (t < 0 && !before) return false;
        if (t > 1 && !after) return false;
    } else {
        double cdx = s->p1x - s->p0x, cdy = s->p1y - s->p0y, dr = s->r1 - s->r0;
        double px = u.x - s->p0x, py = u.y - s->p0y;
        double a = cdx * cdx + cdy * cdy - dr * dr;
        double b = px * cdx + py * cdy + s->r0 * dr;
        double cc = px * px + py * py - s->r0 * s->r0;
        double ts[2];
        int n = 0;
        if (fabs(a) < 1e-12) {
            if (fabs(b) < 1e-12) return false;
            ts[n++] = cc / (2 * b);
        } else {
            double disc = b * b - a * cc;
            if (disc < 0) return false;
            double sq = sqrt(disc);
            double t1 = (b + sq) / a, t2 = (b - sq) / a;
            ts[n++] = cg_max(t1, t2);
            ts[n++] = cg_min(t1, t2);
        }
        bool ok = false;
        for (int i = 0; i < n && !ok; i++) {
            double tt = ts[i];
            if (s->r0 + tt * dr < 0) continue;
            if (tt < 0 && !before) continue;
            if (tt > 1 && !after) continue;
            t = tt;
            ok = true;
        }
        if (!ok) return false;
    }
    *out = t < 0 ? 0 : (t > 1 ? 1 : t);
    return true;
}

static void img_px(const struct CGImage *im, long x, long y, double o[4]) {
    if (x < 0) x = 0;
    if (y < 0) y = 0;
    if (x >= (long)im->w) x = (long)im->w - 1;
    if (y >= (long)im->h) y = (long)im->h - 1;
    const uint8_t *p = im->pixels + ((size_t)y * im->w + (size_t)x) * 4;
    for (int i = 0; i < 4; i++) o[i] = p[i] / 255.0;
}

/* Sample the source at device pixel centre (x+0.5, y_up+0.5). Returns false
 * where the source is undefined (no paint). */
static bool sample(const struct CGContext *c, const source *s, int x, int r, double o[4]) {
    double dx = x + 0.5, dy = r + 0.5;
    switch (s->kind) {
    case 0:
        for (int i = 0; i < 4; i++) o[i] = s->color[i];
        return true;
    case 1:
    case 2: {
        double t;
        if (!grad_t(s, dx, dy, &t)) return false;
        cg_gradient_eval(s->grad, t, o);
        break;
    }
    case 3: {
        CGPoint u = cg_xf(&s->inv, dx, dy); /* image pixel space, y down */
        if (s->nearest) {
            img_px(s->img, (long)floor(u.x), (long)floor(u.y), o);
        } else {
            double fx = u.x - 0.5, fy = u.y - 0.5;
            long x0 = (long)floor(fx), y0 = (long)floor(fy);
            double ax = fx - x0, ay = fy - y0, p00[4], p10[4], p01[4], p11[4];
            img_px(s->img, x0, y0, p00); img_px(s->img, x0 + 1, y0, p10);
            img_px(s->img, x0, y0 + 1, p01); img_px(s->img, x0 + 1, y0 + 1, p11);
            for (int i = 0; i < 4; i++)
                o[i] = (p00[i] * (1 - ax) + p10[i] * ax) * (1 - ay) + (p01[i] * (1 - ax) + p11[i] * ax) * ay;
        }
        if (s->img->is_mask) { /* paint the fill colour through the mask */
            double a = o[3];
            for (int i = 0; i < 4; i++) o[i] = s->color[i] * a;
            return true;
        }
        break;
    }
    case 4: {
        const uint8_t *p = s->lbuf + ((size_t)(c->h - 1 - r) * (size_t)c->w + (size_t)x) * 4;
        for (int i = 0; i < 4; i++) o[i] = p[i] / 255.0;
        break;
    }
    }
    for (int i = 0; i < 4; i++) o[i] *= s->alpha;
    return true;
}

/* Composite source through coverage (mask or full) and the clip. Only the
 * region where c->mask is non-zero is visited when mask is c->mask. */
static void paint(struct CGContext *c, const source *s, const float *mask) {
    gstate *g = G(c);
    uint8_t *base;
    const cg_fmt *f;
    size_t bpr;
    int L = g->layer;
    if (L >= 0) { base = c->layers[L].buf; f = &k_rgba; bpr = (size_t)c->w * 4; }
    else { base = c->data; f = &c->fmt; bpr = c->bpr; }
    int x0 = 0, r0 = 0, x1 = c->w, r1 = c->h;
    if (mask && mask == c->mask) { x0 = c->mbox[0]; r0 = c->mbox[1]; x1 = c->mbox[2]; r1 = c->mbox[3]; }
    /* An opaque solid source in Normal mode at full coverage replaces the
     * pixel: write its bytes directly (the general path gives the same bytes). */
    bool opaque = s->kind == 0 && g->blend == kCGBlendModeNormal && s->color[3] * s->alpha >= 1.0;
    uint8_t obytes[16] = {0};
    if (opaque) {
        double sv[4];
        sample(c, s, 0, 0, sv);
        cg_fmt_write(f, obytes, sv);
    }
    for (int r = r0; r < r1; r++) {
        uint8_t *row = base + (size_t)(c->h - 1 - r) * bpr;
        for (int x = x0; x < x1; x++) {
            size_t k = (size_t)r * (size_t)c->w + (size_t)x;
            double cov = mask ? mask[k] : 1.0;
            if (g->clip) cov *= g->clip[k];
            if (cov <= 0) continue;
            uint8_t *px = row + (size_t)x * (size_t)f->bytes;
            if (opaque && cov >= 1.0) { cg_memcpy(px, obytes, (size_t)f->bytes); continue; }
            double sv[4], dv[4], rv[4];
            if (!sample(c, s, x, r, sv)) continue;
            cg_fmt_read(f, px, dv);
            blend(g->blend, sv, dv, rv);
            if (cov < 1.0) /* full coverage keeps the blend result exactly */
                for (int i = 0; i < 4; i++) rv[i] = dv[i] + (rv[i] - dv[i]) * cov;
            cg_fmt_write(f, px, rv);
        }
    }
}

static void solid(const struct CGContext *c, const double *rgba, source *s) {
    cg_memset(s, 0, sizeof *s);
    s->kind = 0;
    double a = rgba[3] * G(c)->alpha;
    s->color[0] = rgba[0] * a; s->color[1] = rgba[1] * a; s->color[2] = rgba[2] * a; s->color[3] = a;
    s->alpha = 1;
}

static bool aa_on(const struct CGContext *c) { return G(c)->aa && G(c)->allow_aa; }

/* Rasterize a device-space path into c->mask. */
static void mask_path(struct CGContext *c, const struct CGPath *p, bool eo, bool aa) {
    cg_edges e = {0};
    cg_flatten(p, NULL, DEV_TOL, &e);
    cg_rasterize(&e, eo, aa, c->w, c->h, c->mask, c->mbox);
    cg_edges_free(&e);
}

static double ctm_scale(const CGAffineTransform *m) {
    double sx = sqrt(m->a * m->a + m->b * m->b), sy = sqrt(m->c * m->c + m->d * m->d);
    double s = cg_max(sx, sy);
    return s > 0 ? s : 1;
}

/* Device-space outline of stroking device-space path p with the gstate. */
static struct CGPath *stroke_outline(struct CGContext *c, const struct CGPath *p) {
    gstate *g = G(c);
    CGAffineTransform inv = CGAffineTransformInvert(g->ctm);
    struct CGPath *user = CGPathCreateMutableCopyByTransformingPath(p, &inv);
    cg_stroke_style st = {g->lw, g->miter, g->cap, g->join, g->dash, g->ndash, g->phase};
    struct CGPath *o = cg_stroke_path(user, &st, DEV_TOL / ctm_scale(&g->ctm));
    cg_obj_release(user);
    struct CGPath *dev = CGPathCreateMutableCopyByTransformingPath(o, &g->ctm);
    cg_obj_release(o);
    return dev;
}

static void fill_dev(struct CGContext *c, const struct CGPath *p, bool eo) {
    source s;
    solid(c, G(c)->fill, &s);
    mask_path(c, p, eo, aa_on(c));
    paint(c, &s, c->mask);
}
static void stroke_dev(struct CGContext *c, const struct CGPath *p) {
    struct CGPath *o = stroke_outline(c, p);
    if (!o) return;
    source s;
    solid(c, G(c)->stroke, &s);
    mask_path(c, o, false, aa_on(c));
    paint(c, &s, c->mask);
    cg_obj_release(o);
}

/* ---- path construction (stored in device space) ---- */

static void reset_path(struct CGContext *c) {
    cg_obj_release(c->path);
    c->path = cg_path_alloc();
}
void CGContextBeginPath(CGContextRef c) { if (c) reset_path(c); }
void CGContextMoveToPoint(CGContextRef c, CGFloat x, CGFloat y) { if (c) CGPathMoveToPoint(c->path, &G(c)->ctm, x, y); }
void CGContextAddLineToPoint(CGContextRef c, CGFloat x, CGFloat y) { if (c) CGPathAddLineToPoint(c->path, &G(c)->ctm, x, y); }
void CGContextAddCurveToPoint(CGContextRef c, CGFloat a, CGFloat b, CGFloat d, CGFloat e, CGFloat x, CGFloat y) {
    if (c) CGPathAddCurveToPoint(c->path, &G(c)->ctm, a, b, d, e, x, y);
}
void CGContextAddQuadCurveToPoint(CGContextRef c, CGFloat a, CGFloat b, CGFloat x, CGFloat y) {
    if (c) CGPathAddQuadCurveToPoint(c->path, &G(c)->ctm, a, b, x, y);
}
void CGContextClosePath(CGContextRef c) { if (c) CGPathCloseSubpath(c->path); }
void CGContextAddRect(CGContextRef c, CGRect r) { if (c) CGPathAddRect(c->path, &G(c)->ctm, r); }
void CGContextAddRects(CGContextRef c, const CGRect *r, size_t n) { if (c) CGPathAddRects(c->path, &G(c)->ctm, r, n); }
void CGContextAddLines(CGContextRef c, const CGPoint *p, size_t n) { if (c) CGPathAddLines(c->path, &G(c)->ctm, p, n); }
void CGContextAddEllipseInRect(CGContextRef c, CGRect r) { if (c) CGPathAddEllipseInRect(c->path, &G(c)->ctm, r); }
void CGContextAddArc(CGContextRef c, CGFloat x, CGFloat y, CGFloat r, CGFloat a0, CGFloat a1, int cw) {
    if (c) CGPathAddArc(c->path, &G(c)->ctm, x, y, r, a0, a1, cw != 0);
}
void CGContextAddArcToPoint(CGContextRef c, CGFloat x1, CGFloat y1, CGFloat x2, CGFloat y2, CGFloat r) {
    if (c) CGPathAddArcToPoint(c->path, &G(c)->ctm, x1, y1, x2, y2, r);
}
void CGContextAddPath(CGContextRef c, CGPathRef p) { if (c) CGPathAddPath(c->path, &G(c)->ctm, p); }
void CGContextReplacePathWithStrokedPath(CGContextRef c) {
    if (!c) return;
    struct CGPath *o = stroke_outline(c, c->path);
    if (!o) return;
    cg_obj_release(c->path);
    c->path = o;
}
bool CGContextIsPathEmpty(CGContextRef c) { return !c || CGPathIsEmpty(c->path); }
CGPoint CGContextGetPathCurrentPoint(CGContextRef c) {
    if (!c || !c->path->has_cur) return CGPointZero;
    return CGContextConvertPointToUserSpace(c, c->path->cur);
}
CGRect CGContextGetPathBoundingBox(CGContextRef c) {
    if (!c || CGPathIsEmpty(c->path)) return CGRectNull;
    CGAffineTransform inv = CGAffineTransformInvert(G(c)->ctm);
    struct CGPath *u = CGPathCreateMutableCopyByTransformingPath(c->path, &inv);
    CGRect r = CGPathGetBoundingBox(u);
    cg_obj_release(u);
    return r;
}
CGPathRef CGContextCopyPath(CGContextRef c) {
    if (!c) return NULL;
    CGAffineTransform inv = CGAffineTransformInvert(G(c)->ctm);
    return CGPathCreateMutableCopyByTransformingPath(c->path, &inv);
}
bool CGContextPathContainsPoint(CGContextRef c, CGPoint p, CGPathDrawingMode mode) {
    if (!c) return false;
    CGPoint d = CGContextConvertPointToDeviceSpace(c, p);
    bool in = false;
    if (mode == kCGPathFill || mode == kCGPathFillStroke) in = CGPathContainsPoint(c->path, NULL, d, false);
    if (mode == kCGPathEOFill || mode == kCGPathEOFillStroke) in = CGPathContainsPoint(c->path, NULL, d, true);
    if (!in && mode >= kCGPathStroke) {
        struct CGPath *o = stroke_outline(c, c->path);
        in = CGPathContainsPoint(o, NULL, d, false);
        cg_obj_release(o);
    }
    return in;
}

/* ---- painting ---- */

void CGContextDrawPath(CGContextRef c, CGPathDrawingMode mode) {
    if (!c) return;
    switch (mode) {
    case kCGPathFill: fill_dev(c, c->path, false); break;
    case kCGPathEOFill: fill_dev(c, c->path, true); break;
    case kCGPathStroke: stroke_dev(c, c->path); break;
    case kCGPathFillStroke: fill_dev(c, c->path, false); stroke_dev(c, c->path); break;
    case kCGPathEOFillStroke: fill_dev(c, c->path, true); stroke_dev(c, c->path); break;
    default: break;
    }
    reset_path(c);
}
void CGContextFillPath(CGContextRef c) { CGContextDrawPath(c, kCGPathFill); }
void CGContextEOFillPath(CGContextRef c) { CGContextDrawPath(c, kCGPathEOFill); }
void CGContextStrokePath(CGContextRef c) { CGContextDrawPath(c, kCGPathStroke); }

static void with_temp(CGContextRef c, void (*build)(struct CGPath *, const CGAffineTransform *, const void *),
                      const void *arg, int mode) {
    struct CGPath *p = cg_path_alloc();
    build(p, &G(c)->ctm, arg);
    if (mode == 0) fill_dev(c, p, false);
    else stroke_dev(c, p);
    cg_obj_release(p);
}
typedef struct { const CGRect *r; size_t n; } rects;
static void b_rects(struct CGPath *p, const CGAffineTransform *m, const void *a) {
    const rects *rs = a;
    CGPathAddRects(p, m, rs->r, rs->n);
}
static void b_ellipse(struct CGPath *p, const CGAffineTransform *m, const void *a) { CGPathAddEllipseInRect(p, m, *(const CGRect *)a); }
typedef struct { const CGPoint *p; size_t n; } segs;
static void b_segs(struct CGPath *p, const CGAffineTransform *m, const void *a) {
    const segs *s = a;
    for (size_t i = 0; i + 1 < s->n; i += 2) {
        CGPathMoveToPoint(p, m, s->p[i].x, s->p[i].y);
        CGPathAddLineToPoint(p, m, s->p[i + 1].x, s->p[i + 1].y);
    }
}

void CGContextFillRect(CGContextRef c, CGRect r) { if (c) { rects a = {&r, 1}; with_temp(c, b_rects, &a, 0); } }
void CGContextFillRects(CGContextRef c, const CGRect *r, size_t n) { if (c) { rects a = {r, n}; with_temp(c, b_rects, &a, 0); } }
void CGContextStrokeRect(CGContextRef c, CGRect r) { if (c) { rects a = {&r, 1}; with_temp(c, b_rects, &a, 1); } }
void CGContextStrokeRectWithWidth(CGContextRef c, CGRect r, CGFloat w) {
    if (!c) return;
    double old = G(c)->lw;
    G(c)->lw = w;
    CGContextStrokeRect(c, r);
    G(c)->lw = old;
}
void CGContextFillEllipseInRect(CGContextRef c, CGRect r) { if (c) with_temp(c, b_ellipse, &r, 0); }
void CGContextStrokeEllipseInRect(CGContextRef c, CGRect r) { if (c) with_temp(c, b_ellipse, &r, 1); }
void CGContextStrokeLineSegments(CGContextRef c, const CGPoint *p, size_t n) {
    if (c) { segs a = {p, n}; with_temp(c, b_segs, &a, 1); }
}
void CGContextClearRect(CGContextRef c, CGRect r) {
    if (!c) return;
    CGBlendMode old = G(c)->blend;
    G(c)->blend = kCGBlendModeClear;
    CGContextFillRect(c, r);
    G(c)->blend = old;
}

/* ---- clipping ---- */

static void clip_with_mask(struct CGContext *c) {
    gstate *g = G(c);
    size_t n = (size_t)c->w * (size_t)c->h;
    if (!g->clip) {
        g->clip = malloc(n * sizeof(float));
        if (!g->clip) return;
        cg_memcpy(g->clip, c->mask, n * sizeof(float));
        return;
    }
    for (size_t i = 0; i < n; i++) g->clip[i] *= c->mask[i];
}
static void clip_path(struct CGContext *c, const struct CGPath *p, bool eo) {
    mask_path(c, p, eo, aa_on(c));
    clip_with_mask(c);
}
void CGContextClip(CGContextRef c) { if (c) { clip_path(c, c->path, false); reset_path(c); } }
void CGContextEOClip(CGContextRef c) { if (c) { clip_path(c, c->path, true); reset_path(c); } }
void CGContextClipToRects(CGContextRef c, const CGRect *r, size_t n) {
    if (!c) return;
    struct CGPath *p = cg_path_alloc();
    CGPathAddRects(p, &G(c)->ctm, r, n);
    clip_path(c, p, false);
    cg_obj_release(p);
}
void CGContextClipToRect(CGContextRef c, CGRect r) { CGContextClipToRects(c, &r, 1); }

static void image_inv(struct CGContext *c, CGRect r, const struct CGImage *im, CGAffineTransform *inv) {
    /* user rect -> image pixels: u = (x - minx) * w / width, v = (maxy - y) * h / height */
    r = CGRectStandardize(r);
    CGAffineTransform u2i = CGAffineTransformMake((double)im->w / r.size.width, 0, 0, -(double)im->h / r.size.height,
                                                  -r.origin.x * (double)im->w / r.size.width,
                                                  (r.origin.y + r.size.height) * (double)im->h / r.size.height);
    *inv = CGAffineTransformConcat(CGAffineTransformInvert(G(c)->ctm), u2i);
}

void CGContextClipToMask(CGContextRef c, CGRect r, CGImageRef m) {
    if (!c || !m || CGRectIsEmpty(r)) return;
    CGAffineTransform inv;
    image_inv(c, r, m, &inv);
    struct CGPath *p = cg_path_alloc();
    CGPathAddRect(p, &G(c)->ctm, r);
    mask_path(c, p, false, aa_on(c));
    cg_obj_release(p);
    bool nearest = G(c)->interp == kCGInterpolationNone || !m->interpolate;
    for (int y = 0; y < c->h; y++)
        for (int x = 0; x < c->w; x++) {
            size_t k = (size_t)y * (size_t)c->w + (size_t)x;
            if (c->mask[k] <= 0) continue;
            CGPoint u = cg_xf(&inv, x + 0.5, y + 0.5);
            double o[4];
            if (nearest) img_px(m, (long)floor(u.x), (long)floor(u.y), o);
            else {
                double fx = u.x - 0.5, fy = u.y - 0.5;
                long x0 = (long)floor(fx), y0 = (long)floor(fy);
                double ax = fx - x0, ay = fy - y0, p00[4], p10[4], p01[4], p11[4];
                img_px(m, x0, y0, p00); img_px(m, x0 + 1, y0, p10); img_px(m, x0, y0 + 1, p01); img_px(m, x0 + 1, y0 + 1, p11);
                for (int i = 0; i < 4; i++)
                    o[i] = (p00[i] * (1 - ax) + p10[i] * ax) * (1 - ay) + (p01[i] * (1 - ax) + p11[i] * ax) * ay;
            }
            /* image masks: stored alpha; gray images: the gray value */
            c->mask[k] *= (float)(m->is_mask ? o[3] : o[0]);
        }
    clip_with_mask(c);
}

CGRect CGContextGetClipBoundingBox(CGContextRef c) {
    if (!c) return CGRectNull;
    gstate *g = G(c);
    CGRect dev = CGRectMake(0, 0, c->w, c->h);
    if (g->clip) {
        int x0 = c->w, y0 = c->h, x1 = -1, y1 = -1;
        for (int y = 0; y < c->h; y++)
            for (int x = 0; x < c->w; x++)
                if (g->clip[(size_t)y * (size_t)c->w + (size_t)x] > 0) {
                    if (x < x0) x0 = x;
                    if (x > x1) x1 = x;
                    if (y < y0) y0 = y;
                    if (y > y1) y1 = y;
                }
        if (x1 < 0) return CGRectNull;
        dev = CGRectMake(x0, y0, x1 - x0 + 1, y1 - y0 + 1);
    }
    return CGContextConvertRectToUserSpace(c, dev);
}

/* ---- images and gradients ---- */

void CGContextDrawImage(CGContextRef c, CGRect r, CGImageRef im) {
    if (!c || !im || CGRectIsEmpty(r)) return;
    source s;
    cg_memset(&s, 0, sizeof s);
    s.kind = 3;
    s.img = im;
    s.alpha = G(c)->alpha;
    s.nearest = G(c)->interp == kCGInterpolationNone || !im->interpolate;
    if (im->is_mask) { /* colour of the mask paint: fill colour, alpha applied below */
        double *f = G(c)->fill;
        s.color[0] = f[0] * f[3]; s.color[1] = f[1] * f[3]; s.color[2] = f[2] * f[3]; s.color[3] = f[3];
    }
    image_inv(c, r, im, &s.inv);
    struct CGPath *p = cg_path_alloc();
    CGPathAddRect(p, &G(c)->ctm, r);
    mask_path(c, p, false, aa_on(c));
    cg_obj_release(p);
    paint(c, &s, c->mask);
}

void CGContextDrawTiledImage(CGContextRef c, CGRect r, CGImageRef im) {
    (void)c; (void)r; (void)im;
    cg_unsupported("cg_draw_tiled_image");
}

static void draw_grad(CGContextRef c, source *s) {
    s->alpha = G(c)->alpha;
    s->inv = CGAffineTransformInvert(G(c)->ctm);
    paint(c, s, NULL);
}
void CGContextDrawLinearGradient(CGContextRef c, CGGradientRef g, CGPoint a, CGPoint b, CGGradientDrawingOptions o) {
    if (!c || !g) return;
    source s;
    cg_memset(&s, 0, sizeof s);
    s.kind = 1; s.grad = g; s.opts = o;
    s.p0x = a.x; s.p0y = a.y; s.p1x = b.x; s.p1y = b.y;
    draw_grad(c, &s);
}
void CGContextDrawRadialGradient(CGContextRef c, CGGradientRef g, CGPoint a, CGFloat ra, CGPoint b, CGFloat rb,
                                 CGGradientDrawingOptions o) {
    if (!c || !g) return;
    source s;
    cg_memset(&s, 0, sizeof s);
    s.kind = 2; s.grad = g; s.opts = o;
    s.p0x = a.x; s.p0y = a.y; s.p1x = b.x; s.p1y = b.y; s.r0 = ra; s.r1 = rb;
    draw_grad(c, &s);
}

/* ---- transparency layers ---- */

void CGContextBeginTransparencyLayerWithRect(CGContextRef c, CGRect rect, CFDictionaryRef aux) {
    (void)aux;
    if (!c || c->nlayers >= MAX_LAYERS || c->depth + 1 >= MAX_GSTATE) return;
    /* v0: the layer covers the whole context; rect only bounds it, and the
     * clip already limits what can be drawn */
    (void)rect;
    uint8_t *buf = calloc((size_t)c->w * (size_t)c->h, 4);
    if (!buf) return;
    CGContextSaveGState(c);
    layer *l = &c->layers[c->nlayers];
    l->buf = buf;
    l->gdepth = c->depth;
    gstate *g = G(c);
    g->alpha = 1;
    g->blend = kCGBlendModeNormal;
    g->layer = c->nlayers;
    c->nlayers++;
}
void CGContextBeginTransparencyLayer(CGContextRef c, CFDictionaryRef aux) {
    CGContextBeginTransparencyLayerWithRect(c, CGRectInfinite, aux);
}
void CGContextEndTransparencyLayer(CGContextRef c) {
    if (!c || !c->nlayers) return;
    layer *l = &c->layers[c->nlayers - 1];
    /* unwind any unbalanced saves inside the layer, then the layer's own */
    while (c->depth > l->gdepth) { gs_free(G(c)); c->depth--; }
    gs_free(G(c));
    c->depth--;
    c->nlayers--;
    source s;
    cg_memset(&s, 0, sizeof s);
    s.kind = 4;
    s.lbuf = l->buf;
    s.alpha = G(c)->alpha;
    paint(c, &s, NULL);
    free(l->buf);
    l->buf = NULL;
}
