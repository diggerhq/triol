/* Tirol CoreGraphics 2D: colour spaces, colours, gradients. Original code (Q01).
 * No colour management in v0: every RGB space is treated as the device's
 * sRGB and gray maps to equal RGB (README limits). */
#include "cg_internal.h"

/* Stand-ins for CFString constants until N02 provides CFString (stub). */
static const char n_srgb[] = "kCGColorSpaceSRGB", n_grgb[] = "kCGColorSpaceGenericRGB",
                  n_gray[] = "kCGColorSpaceGenericGrayGamma2_2", n_lin[] = "kCGColorSpaceLinearSRGB",
                  n_p3[] = "kCGColorSpaceDisplayP3";
const CFStringRef kCGColorSpaceSRGB = (CFStringRef)n_srgb;
const CFStringRef kCGColorSpaceGenericRGB = (CFStringRef)n_grgb;
const CFStringRef kCGColorSpaceGenericGrayGamma2_2 = (CFStringRef)n_gray;
const CFStringRef kCGColorSpaceLinearSRGB = (CFStringRef)n_lin;
const CFStringRef kCGColorSpaceDisplayP3 = (CFStringRef)n_p3;

static struct CGColorSpace *space_new(CGColorSpaceModel m, size_t n, CFStringRef name) {
    struct CGColorSpace *s = cg_obj_new(sizeof *s, NULL);
    if (!s) return NULL;
    s->model = m;
    s->ncomp = n;
    s->name = name;
    return s;
}
CGColorSpaceRef CGColorSpaceCreateDeviceRGB(void) { return space_new(kCGColorSpaceModelRGB, 3, NULL); }
CGColorSpaceRef CGColorSpaceCreateDeviceGray(void) { return space_new(kCGColorSpaceModelMonochrome, 1, NULL); }
CGColorSpaceRef CGColorSpaceCreateDeviceCMYK(void) { return space_new(kCGColorSpaceModelCMYK, 4, NULL); }
CGColorSpaceRef CGColorSpaceCreateWithName(CFStringRef name) {
    if (name == kCGColorSpaceSRGB || name == kCGColorSpaceGenericRGB || name == kCGColorSpaceLinearSRGB ||
        name == kCGColorSpaceDisplayP3)
        return space_new(kCGColorSpaceModelRGB, 3, name);
    if (name == kCGColorSpaceGenericGrayGamma2_2) return space_new(kCGColorSpaceModelMonochrome, 1, name);
    return NULL;
}
CGColorSpaceRef CGColorSpaceRetain(CGColorSpaceRef s) { return cg_obj_retain(s); }
void CGColorSpaceRelease(CGColorSpaceRef s) { cg_obj_release(s); }
size_t CGColorSpaceGetNumberOfComponents(CGColorSpaceRef s) { return s ? s->ncomp : 0; }
CGColorSpaceModel CGColorSpaceGetModel(CGColorSpaceRef s) { return s ? s->model : kCGColorSpaceModelUnknown; }
CFStringRef CGColorSpaceGetName(CGColorSpaceRef s) { return s ? s->name : NULL; }

void cg_color_to_rgba(CGColorSpaceModel m, size_t n, const CGFloat *c, double o[4]) {
    double a = n ? cg_clamp01(c[n - 1]) : 1;
    if (m == kCGColorSpaceModelMonochrome) {
        o[0] = o[1] = o[2] = cg_clamp01(c[0]);
    } else if (m == kCGColorSpaceModelCMYK) {
        double k = cg_clamp01(c[3]);
        o[0] = (1 - cg_clamp01(c[0])) * (1 - k);
        o[1] = (1 - cg_clamp01(c[1])) * (1 - k);
        o[2] = (1 - cg_clamp01(c[2])) * (1 - k);
    } else {
        o[0] = cg_clamp01(c[0]); o[1] = cg_clamp01(c[1]); o[2] = cg_clamp01(c[2]);
    }
    o[3] = a;
}

static void color_fin(void *o) { cg_obj_release(((struct CGColor *)o)->space); }

CGColorRef CGColorCreate(CGColorSpaceRef space, const CGFloat *comp) {
    if (!space || !comp || space->ncomp > 4) return NULL;
    struct CGColor *c = cg_obj_new(sizeof *c, color_fin);
    if (!c) return NULL;
    c->space = cg_obj_retain(space);
    c->n = space->ncomp + 1;
    for (size_t i = 0; i < c->n; i++) c->comp[i] = comp[i];
    return c;
}
static CGColorRef make(CGColorSpaceRef s, const CGFloat *k) {
    CGColorRef c = CGColorCreate(s, k);
    CGColorSpaceRelease(s);
    return c;
}
CGColorRef CGColorCreateGenericRGB(CGFloat r, CGFloat g, CGFloat b, CGFloat a) {
    CGFloat k[4] = {r, g, b, a};
    return make(CGColorSpaceCreateWithName(kCGColorSpaceGenericRGB), k);
}
CGColorRef CGColorCreateSRGB(CGFloat r, CGFloat g, CGFloat b, CGFloat a) {
    CGFloat k[4] = {r, g, b, a};
    return make(CGColorSpaceCreateWithName(kCGColorSpaceSRGB), k);
}
CGColorRef CGColorCreateGenericGray(CGFloat g, CGFloat a) {
    CGFloat k[2] = {g, a};
    return make(CGColorSpaceCreateWithName(kCGColorSpaceGenericGrayGamma2_2), k);
}
CGColorRef CGColorCreateCopy(CGColorRef c) { return c ? CGColorCreate(c->space, c->comp) : NULL; }
CGColorRef CGColorCreateCopyWithAlpha(CGColorRef c, CGFloat a) {
    if (!c) return NULL;
    CGFloat k[5];
    for (size_t i = 0; i < c->n; i++) k[i] = c->comp[i];
    k[c->n - 1] = a;
    return CGColorCreate(c->space, k);
}
CGColorRef CGColorRetain(CGColorRef c) { return cg_obj_retain(c); }
void CGColorRelease(CGColorRef c) { cg_obj_release(c); }
bool CGColorEqualToColor(CGColorRef a, CGColorRef b) {
    if (a == b) return true;
    if (!a || !b || a->n != b->n || a->space->model != b->space->model) return false;
    for (size_t i = 0; i < a->n; i++)
        if (a->comp[i] != b->comp[i]) return false;
    return true;
}
size_t CGColorGetNumberOfComponents(CGColorRef c) { return c ? c->n : 0; }
const CGFloat *CGColorGetComponents(CGColorRef c) { return c ? c->comp : NULL; }
CGFloat CGColorGetAlpha(CGColorRef c) { return c ? c->comp[c->n - 1] : 0; }
CGColorSpaceRef CGColorGetColorSpace(CGColorRef c) { return c ? c->space : NULL; }

/* ---- gradients ---- */

static void grad_fin(void *o) {
    struct CGGradient *g = o;
    free(g->loc);
    free(g->rgba);
}

CGGradientRef CGGradientCreateWithColorComponents(CGColorSpaceRef space, const CGFloat *comp,
                                                  const CGFloat *locs, size_t n) {
    if (!space || !comp || n == 0) return NULL;
    struct CGGradient *g = cg_obj_new(sizeof *g, grad_fin);
    if (!g) return NULL;
    g->n = n;
    g->loc = malloc(n * sizeof(double));
    g->rgba = malloc(n * 4 * sizeof(double));
    if (!g->loc || !g->rgba) { cg_obj_release(g); return NULL; }
    size_t k = space->ncomp + 1;
    for (size_t i = 0; i < n; i++) {
        g->loc[i] = locs ? locs[i] : (n == 1 ? 0 : (double)i / (double)(n - 1));
        cg_color_to_rgba(space->model, k, comp + i * k, g->rgba + 4 * i);
    }
    return g;
}
CGGradientRef CGGradientRetain(CGGradientRef g) { return cg_obj_retain(g); }
void CGGradientRelease(CGGradientRef g) { cg_obj_release(g); }

/* Interpolate straight (unpremultiplied) components between stops, then
 * premultiply. Whether CG interpolates premultiplied is a Mac-graded unknown. */
void cg_gradient_eval(const struct CGGradient *g, double t, double o[4]) {
    size_t n = g->n;
    const double *c;
    if (t <= g->loc[0] || n == 1) c = g->rgba;
    else if (t >= g->loc[n - 1]) c = g->rgba + 4 * (n - 1);
    else {
        size_t i = 0;
        while (i + 1 < n && g->loc[i + 1] < t) i++;
        double l0 = g->loc[i], l1 = g->loc[i + 1];
        double f = l1 > l0 ? (t - l0) / (l1 - l0) : 0;
        const double *a = g->rgba + 4 * i, *b = a + 4;
        double s[4];
        for (int k = 0; k < 4; k++) s[k] = a[k] + (b[k] - a[k]) * f;
        o[0] = s[0] * s[3]; o[1] = s[1] * s[3]; o[2] = s[2] * s[3]; o[3] = s[3];
        return;
    }
    o[0] = c[0] * c[3]; o[1] = c[1] * c[3]; o[2] = c[2] * c[3]; o[3] = c[3];
}
