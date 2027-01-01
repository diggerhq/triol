/* Tirol CoreGraphics 2D: geometry, affine transforms, objects, traps.
 * Original code (Q01). Semantics from public documentation of the API. */
#include "cg_internal.h"

const CGPoint CGPointZero = {0, 0};
const CGSize CGSizeZero = {0, 0};
const CGRect CGRectZero = {{0, 0}, {0, 0}};
const CGRect CGRectNull = {{__builtin_inf(), __builtin_inf()}, {0, 0}};
const CGRect CGRectInfinite = {{-8.9884656743115785e+307, -8.9884656743115785e+307},
                               {1.7976931348623157e+308, 1.7976931348623157e+308}};
const CGAffineTransform CGAffineTransformIdentity = {1, 0, 0, 1, 0, 0};

/* ---- objects ---- */

void *cg_obj_new(size_t size, void (*finalize)(void *)) {
    cg_obj *o = calloc(1, size);
    if (!o) return NULL;
    o->refs = 1;
    o->finalize = finalize;
    return o;
}
void *cg_obj_retain(void *p) {
    if (p) ((cg_obj *)p)->refs++;
    return p;
}
void cg_obj_release(void *p) {
    cg_obj *o = p;
    if (!o) return;
    if (--o->refs > 0) return;
    if (o->finalize) o->finalize(o);
    free(o);
}

/* ---- unsupported entry points ---- */

static size_t cg_strlen(const char *s) { size_t n = 0; while (s[n]) n++; return n; }

__attribute__((weak)) void tirol_cg_unsupported(const char *what) {
    /* Record in the v0 failure-record shape. The launch number belongs to the
     * kernel; a user-space framework does not know it, so 0 is written and the
     * runner is expected to attribute it (see README "Unsupported"). */
    static const char pre[] = "T0 UNSUPPORTED 0 ";
    write(2, pre, sizeof pre - 1);
    write(2, what, cg_strlen(what));
    write(2, "\n", 1);
    __builtin_trap();
}
void cg_unsupported(const char *what) { tirol_cg_unsupported(what); }

/* ---- geometry ---- */

CGPoint CGPointMake(CGFloat x, CGFloat y) { CGPoint p = {x, y}; return p; }
CGSize CGSizeMake(CGFloat w, CGFloat h) { CGSize s = {w, h}; return s; }
CGRect CGRectMake(CGFloat x, CGFloat y, CGFloat w, CGFloat h) { CGRect r = {{x, y}, {w, h}}; return r; }

CGRect CGRectStandardize(CGRect r) {
    if (CGRectIsNull(r)) return r;
    if (r.size.width < 0) { r.origin.x += r.size.width; r.size.width = -r.size.width; }
    if (r.size.height < 0) { r.origin.y += r.size.height; r.size.height = -r.size.height; }
    return r;
}
CGFloat CGRectGetMinX(CGRect r) { r = CGRectStandardize(r); return r.origin.x; }
CGFloat CGRectGetMinY(CGRect r) { r = CGRectStandardize(r); return r.origin.y; }
CGFloat CGRectGetMaxX(CGRect r) { r = CGRectStandardize(r); return r.origin.x + r.size.width; }
CGFloat CGRectGetMaxY(CGRect r) { r = CGRectStandardize(r); return r.origin.y + r.size.height; }
CGFloat CGRectGetMidX(CGRect r) { r = CGRectStandardize(r); return r.origin.x + r.size.width / 2; }
CGFloat CGRectGetMidY(CGRect r) { r = CGRectStandardize(r); return r.origin.y + r.size.height / 2; }
CGFloat CGRectGetWidth(CGRect r) { return fabs(r.size.width); }
CGFloat CGRectGetHeight(CGRect r) { return fabs(r.size.height); }

bool CGPointEqualToPoint(CGPoint a, CGPoint b) { return a.x == b.x && a.y == b.y; }
bool CGSizeEqualToSize(CGSize a, CGSize b) { return a.width == b.width && a.height == b.height; }
bool CGRectEqualToRect(CGRect a, CGRect b) {
    if (CGRectIsNull(a) || CGRectIsNull(b)) return CGRectIsNull(a) && CGRectIsNull(b);
    a = CGRectStandardize(a);
    b = CGRectStandardize(b);
    return CGPointEqualToPoint(a.origin, b.origin) && CGSizeEqualToSize(a.size, b.size);
}
bool CGRectIsNull(CGRect r) { return r.origin.x == CG_INF || r.origin.y == CG_INF; }
bool CGRectIsEmpty(CGRect r) { return CGRectIsNull(r) || r.size.width == 0 || r.size.height == 0; }
bool CGRectIsInfinite(CGRect r) { return CGRectEqualToRect(r, CGRectInfinite); }

CGRect CGRectInset(CGRect r, CGFloat dx, CGFloat dy) {
    if (CGRectIsNull(r)) return r;
    r = CGRectStandardize(r);
    r.origin.x += dx; r.origin.y += dy;
    r.size.width -= 2 * dx; r.size.height -= 2 * dy;
    if (r.size.width < 0 || r.size.height < 0) return CGRectNull;
    return r;
}
CGRect CGRectIntegral(CGRect r) {
    if (CGRectIsNull(r)) return r;
    r = CGRectStandardize(r);
    double x0 = floor(r.origin.x), y0 = floor(r.origin.y);
    double x1 = ceil(r.origin.x + r.size.width), y1 = ceil(r.origin.y + r.size.height);
    return CGRectMake(x0, y0, x1 - x0, y1 - y0);
}
CGRect CGRectUnion(CGRect a, CGRect b) {
    if (CGRectIsNull(a)) return CGRectStandardize(b);
    if (CGRectIsNull(b)) return CGRectStandardize(a);
    a = CGRectStandardize(a);
    b = CGRectStandardize(b);
    double x0 = cg_min(a.origin.x, b.origin.x), y0 = cg_min(a.origin.y, b.origin.y);
    double x1 = cg_max(a.origin.x + a.size.width, b.origin.x + b.size.width);
    double y1 = cg_max(a.origin.y + a.size.height, b.origin.y + b.size.height);
    return CGRectMake(x0, y0, x1 - x0, y1 - y0);
}
CGRect CGRectIntersection(CGRect a, CGRect b) {
    if (CGRectIsNull(a) || CGRectIsNull(b)) return CGRectNull;
    a = CGRectStandardize(a);
    b = CGRectStandardize(b);
    double x0 = cg_max(a.origin.x, b.origin.x), y0 = cg_max(a.origin.y, b.origin.y);
    double x1 = cg_min(a.origin.x + a.size.width, b.origin.x + b.size.width);
    double y1 = cg_min(a.origin.y + a.size.height, b.origin.y + b.size.height);
    if (x1 < x0 || y1 < y0) return CGRectNull;
    return CGRectMake(x0, y0, x1 - x0, y1 - y0);
}
CGRect CGRectOffset(CGRect r, CGFloat dx, CGFloat dy) {
    if (CGRectIsNull(r)) return r;
    r = CGRectStandardize(r);
    r.origin.x += dx; r.origin.y += dy;
    return r;
}
void CGRectDivide(CGRect r, CGRect *slice, CGRect *rem, CGFloat amount, CGRectEdge edge) {
    r = CGRectStandardize(r);
    CGRect s = r, m = r;
    double w = r.size.width, h = r.size.height;
    if (amount < 0) amount = 0;
    switch (edge) {
    case CGRectMinXEdge: if (amount > w) amount = w; s.size.width = amount; m.origin.x += amount; m.size.width -= amount; break;
    case CGRectMaxXEdge: if (amount > w) amount = w; s.origin.x += w - amount; s.size.width = amount; m.size.width -= amount; break;
    case CGRectMinYEdge: if (amount > h) amount = h; s.size.height = amount; m.origin.y += amount; m.size.height -= amount; break;
    default: if (amount > h) amount = h; s.origin.y += h - amount; s.size.height = amount; m.size.height -= amount; break;
    }
    if (slice) *slice = s;
    if (rem) *rem = m;
}
bool CGRectContainsPoint(CGRect r, CGPoint p) {
    if (CGRectIsNull(r)) return false;
    r = CGRectStandardize(r);
    return p.x >= r.origin.x && p.x < r.origin.x + r.size.width &&
           p.y >= r.origin.y && p.y < r.origin.y + r.size.height;
}
bool CGRectContainsRect(CGRect a, CGRect b) { return CGRectEqualToRect(CGRectUnion(a, b), CGRectStandardize(a)); }
bool CGRectIntersectsRect(CGRect a, CGRect b) { return !CGRectIsEmpty(CGRectIntersection(a, b)); }

/* ---- affine ---- */

CGAffineTransform CGAffineTransformMake(CGFloat a, CGFloat b, CGFloat c, CGFloat d, CGFloat tx, CGFloat ty) {
    CGAffineTransform t = {a, b, c, d, tx, ty};
    return t;
}
CGAffineTransform CGAffineTransformMakeTranslation(CGFloat tx, CGFloat ty) { return CGAffineTransformMake(1, 0, 0, 1, tx, ty); }
CGAffineTransform CGAffineTransformMakeScale(CGFloat sx, CGFloat sy) { return CGAffineTransformMake(sx, 0, 0, sy, 0, 0); }
CGAffineTransform CGAffineTransformMakeRotation(CGFloat a) {
    double s = sin(a), c = cos(a);
    return CGAffineTransformMake(c, s, -s, c, 0, 0);
}
bool CGAffineTransformIsIdentity(CGAffineTransform t) {
    return CGAffineTransformEqualToTransform(t, CGAffineTransformIdentity);
}
bool CGAffineTransformEqualToTransform(CGAffineTransform x, CGAffineTransform y) {
    return x.a == y.a && x.b == y.b && x.c == y.c && x.d == y.d && x.tx == y.tx && x.ty == y.ty;
}
CGAffineTransform CGAffineTransformConcat(CGAffineTransform t1, CGAffineTransform t2) {
    return CGAffineTransformMake(t1.a * t2.a + t1.b * t2.c, t1.a * t2.b + t1.b * t2.d,
                                 t1.c * t2.a + t1.d * t2.c, t1.c * t2.b + t1.d * t2.d,
                                 t1.tx * t2.a + t1.ty * t2.c + t2.tx, t1.tx * t2.b + t1.ty * t2.d + t2.ty);
}
CGAffineTransform CGAffineTransformTranslate(CGAffineTransform t, CGFloat tx, CGFloat ty) {
    return CGAffineTransformConcat(CGAffineTransformMakeTranslation(tx, ty), t);
}
CGAffineTransform CGAffineTransformScale(CGAffineTransform t, CGFloat sx, CGFloat sy) {
    return CGAffineTransformConcat(CGAffineTransformMakeScale(sx, sy), t);
}
CGAffineTransform CGAffineTransformRotate(CGAffineTransform t, CGFloat a) {
    return CGAffineTransformConcat(CGAffineTransformMakeRotation(a), t);
}
CGAffineTransform CGAffineTransformInvert(CGAffineTransform t) {
    double det = t.a * t.d - t.b * t.c;
    if (det == 0) return t; /* documented: not invertible returns t unchanged */
    double ia = t.d / det, ib = -t.b / det, ic = -t.c / det, id = t.a / det;
    return CGAffineTransformMake(ia, ib, ic, id, -(t.tx * ia + t.ty * ic), -(t.tx * ib + t.ty * id));
}
CGPoint CGPointApplyAffineTransform(CGPoint p, CGAffineTransform t) { return cg_xf(&t, p.x, p.y); }
CGSize CGSizeApplyAffineTransform(CGSize s, CGAffineTransform t) {
    return CGSizeMake(t.a * s.width + t.c * s.height, t.b * s.width + t.d * s.height);
}
CGRect CGRectApplyAffineTransform(CGRect r, CGAffineTransform t) {
    if (CGRectIsNull(r)) return r;
    r = CGRectStandardize(r);
    double xs[2] = {r.origin.x, r.origin.x + r.size.width}, ys[2] = {r.origin.y, r.origin.y + r.size.height};
    double x0 = CG_INF, y0 = CG_INF, x1 = -CG_INF, y1 = -CG_INF;
    for (int i = 0; i < 2; i++)
        for (int j = 0; j < 2; j++) {
            CGPoint p = cg_xf(&t, xs[i], ys[j]);
            x0 = cg_min(x0, p.x); y0 = cg_min(y0, p.y);
            x1 = cg_max(x1, p.x); y1 = cg_max(y1, p.y);
        }
    return CGRectMake(x0, y0, x1 - x0, y1 - y0);
}

/* ---- declared but unimplemented: trap (T0 UNSUPPORTED) ---- */

void CGContextSetShadow(CGContextRef c, CGSize o, CGFloat b) { (void)c; (void)o; (void)b; cg_unsupported("cg_set_shadow"); }
void CGContextSetShadowWithColor(CGContextRef c, CGSize o, CGFloat b, CGColorRef k) {
    (void)c; (void)o; (void)b; (void)k; cg_unsupported("cg_set_shadow_with_color");
}
void CGContextDrawShading(CGContextRef c, CGShadingRef s) { (void)c; (void)s; cg_unsupported("cg_draw_shading"); }
void CGContextSetFillPattern(CGContextRef c, CGPatternRef p, const CGFloat *k) { (void)c; (void)p; (void)k; cg_unsupported("cg_set_fill_pattern"); }
void CGContextSetStrokePattern(CGContextRef c, CGPatternRef p, const CGFloat *k) { (void)c; (void)p; (void)k; cg_unsupported("cg_set_stroke_pattern"); }
void CGContextSetFont(CGContextRef c, CGFontRef f) { (void)c; (void)f; cg_unsupported("cg_set_font"); }
void CGContextSetFontSize(CGContextRef c, CGFloat s) { (void)c; (void)s; cg_unsupported("cg_set_font_size"); }
void CGContextSetTextDrawingMode(CGContextRef c, CGTextDrawingMode m) { (void)c; (void)m; cg_unsupported("cg_set_text_drawing_mode"); }
void CGContextSetTextPosition(CGContextRef c, CGFloat x, CGFloat y) { (void)c; (void)x; (void)y; cg_unsupported("cg_set_text_position"); }
void CGContextShowGlyphsAtPositions(CGContextRef c, const CGGlyph *g, const CGPoint *p, size_t n) {
    (void)c; (void)g; (void)p; (void)n; cg_unsupported("cg_show_glyphs_at_positions");
}
void CGContextDrawPDFPage(CGContextRef c, CGPDFPageRef p) { (void)c; (void)p; cg_unsupported("cg_draw_pdf_page"); }
void CGContextDrawLayerInRect(CGContextRef c, CGRect r, CGLayerRef l) { (void)c; (void)r; (void)l; cg_unsupported("cg_draw_layer_in_rect"); }
CGLayerRef CGLayerCreateWithContext(CGContextRef c, CGSize s, CFDictionaryRef d) {
    (void)c; (void)s; (void)d; cg_unsupported("cg_layer_create_with_context"); return NULL;
}
CGDataProviderRef CGDataProviderCreateWithCFData(CFDataRef d) { (void)d; cg_unsupported("cg_data_provider_with_cfdata"); return NULL; }
CGDataProviderRef CGDataProviderCreateWithFilename(const char *f) { (void)f; cg_unsupported("cg_data_provider_with_filename"); return NULL; }
CGGradientRef CGGradientCreateWithColors(CGColorSpaceRef s, CFArrayRef c, const CGFloat *l) {
    (void)s; (void)c; (void)l; cg_unsupported("cg_gradient_create_with_colors"); return NULL;
}
