/* TEST STUB CoreGraphics subset for Q03 (see CoreGraphics.h). Original code. */
#include <CoreGraphics/CoreGraphics.h>

#include <math.h>
#include <stdlib.h>
#include <string.h>

static void *xrealloc(void *p, size_t sz) {
  p = realloc(p, sz ? sz : 1);
  if (!p) abort();
  return p;
}

const CGAffineTransform CGAffineTransformIdentity = {1, 0, 0, 1, 0, 0};
const CGPoint CGPointZero = {0, 0};
const CGSize CGSizeZero = {0, 0};
const CGRect CGRectZero = {{0, 0}, {0, 0}};
const CGRect CGRectNull = {{INFINITY, INFINITY}, {0, 0}};

CGRect CGRectStandardize(CGRect r) {
  if (r.size.width < 0) { r.origin.x += r.size.width; r.size.width = -r.size.width; }
  if (r.size.height < 0) { r.origin.y += r.size.height; r.size.height = -r.size.height; }
  return r;
}
CGFloat CGRectGetMinX(CGRect r) { return CGRectStandardize(r).origin.x; }
CGFloat CGRectGetMinY(CGRect r) { return CGRectStandardize(r).origin.y; }
CGFloat CGRectGetMaxX(CGRect r) { r = CGRectStandardize(r); return r.origin.x + r.size.width; }
CGFloat CGRectGetMaxY(CGRect r) { r = CGRectStandardize(r); return r.origin.y + r.size.height; }
CGFloat CGRectGetWidth(CGRect r) { return fabs(r.size.width); }
CGFloat CGRectGetHeight(CGRect r) { return fabs(r.size.height); }
bool CGRectIsNull(CGRect r) { return isinf(r.origin.x) || isinf(r.origin.y); }
bool CGRectIsEmpty(CGRect r) { return CGRectIsNull(r) || r.size.width == 0 || r.size.height == 0; }
CGRect CGRectUnion(CGRect a, CGRect b) {
  if (CGRectIsNull(a)) return CGRectStandardize(b);
  if (CGRectIsNull(b)) return CGRectStandardize(a);
  CGFloat x0 = fmin(CGRectGetMinX(a), CGRectGetMinX(b)), y0 = fmin(CGRectGetMinY(a), CGRectGetMinY(b));
  CGFloat x1 = fmax(CGRectGetMaxX(a), CGRectGetMaxX(b)), y1 = fmax(CGRectGetMaxY(a), CGRectGetMaxY(b));
  return CGRectMake(x0, y0, x1 - x0, y1 - y0);
}

CGAffineTransform CGAffineTransformMake(CGFloat a, CGFloat b, CGFloat c, CGFloat d, CGFloat tx, CGFloat ty) {
  CGAffineTransform t = {a, b, c, d, tx, ty};
  return t;
}
CGAffineTransform CGAffineTransformMakeScale(CGFloat sx, CGFloat sy) { return CGAffineTransformMake(sx, 0, 0, sy, 0, 0); }
CGAffineTransform CGAffineTransformMakeTranslation(CGFloat tx, CGFloat ty) { return CGAffineTransformMake(1, 0, 0, 1, tx, ty); }
/* t1 then t2 (row-vector convention). */
CGAffineTransform CGAffineTransformConcat(CGAffineTransform t1, CGAffineTransform t2) {
  return CGAffineTransformMake(t1.a * t2.a + t1.b * t2.c, t1.a * t2.b + t1.b * t2.d, t1.c * t2.a + t1.d * t2.c,
                               t1.c * t2.b + t1.d * t2.d, t1.tx * t2.a + t1.ty * t2.c + t2.tx,
                               t1.tx * t2.b + t1.ty * t2.d + t2.ty);
}
bool CGAffineTransformIsIdentity(CGAffineTransform t) {
  return t.a == 1 && t.b == 0 && t.c == 0 && t.d == 1 && t.tx == 0 && t.ty == 0;
}
CGPoint CGPointApplyAffineTransform(CGPoint p, CGAffineTransform t) {
  return CGPointMake(t.a * p.x + t.c * p.y + t.tx, t.b * p.x + t.d * p.y + t.ty);
}

/* ---- paths ---- */
struct CGPath {
  int rc;
  size_t n, cap;
  CGPathElementType *types;
  CGPoint (*pts)[3];
};

CGMutablePathRef CGPathCreateMutable(void) {
  CGMutablePathRef p = calloc(1, sizeof(*p));
  if (!p) abort();
  p->rc = 1;
  return p;
}
CGPathRef CGPathRetain(CGPathRef p) {
  if (p) ((CGMutablePathRef)p)->rc++;
  return p;
}
void CGPathRelease(CGPathRef cp) {
  CGMutablePathRef p = (CGMutablePathRef)cp;
  if (!p) return;
  if (p->rc <= 0) abort();
  if (--p->rc == 0) {
    free(p->types);
    free(p->pts);
    free(p);
  }
}
static void add(CGMutablePathRef p, CGPathElementType t, const CGAffineTransform *m, const CGPoint *pts, int n) {
  if (p->n == p->cap) {
    p->cap = p->cap ? p->cap * 2 : 16;
    p->types = xrealloc(p->types, p->cap * sizeof(*p->types));
    p->pts = xrealloc(p->pts, p->cap * sizeof(*p->pts));
  }
  p->types[p->n] = t;
  for (int i = 0; i < 3; i++) p->pts[p->n][i] = i < n ? (m ? CGPointApplyAffineTransform(pts[i], *m) : pts[i]) : CGPointZero;
  p->n++;
}
void CGPathMoveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y) {
  CGPoint a[1] = {{x, y}};
  add(p, kCGPathElementMoveToPoint, m, a, 1);
}
void CGPathAddLineToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y) {
  CGPoint a[1] = {{x, y}};
  add(p, kCGPathElementAddLineToPoint, m, a, 1);
}
void CGPathAddQuadCurveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat cx, CGFloat cy, CGFloat x, CGFloat y) {
  CGPoint a[2] = {{cx, cy}, {x, y}};
  add(p, kCGPathElementAddQuadCurveToPoint, m, a, 2);
}
void CGPathAddCurveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat c1x, CGFloat c1y, CGFloat c2x,
                           CGFloat c2y, CGFloat x, CGFloat y) {
  CGPoint a[3] = {{c1x, c1y}, {c2x, c2y}, {x, y}};
  add(p, kCGPathElementAddCurveToPoint, m, a, 3);
}
void CGPathCloseSubpath(CGMutablePathRef p) { add(p, kCGPathElementCloseSubpath, NULL, NULL, 0); }
void CGPathAddRect(CGMutablePathRef p, const CGAffineTransform *m, CGRect r) {
  r = CGRectStandardize(r);
  CGPathMoveToPoint(p, m, r.origin.x, r.origin.y);
  CGPathAddLineToPoint(p, m, r.origin.x + r.size.width, r.origin.y);
  CGPathAddLineToPoint(p, m, r.origin.x + r.size.width, r.origin.y + r.size.height);
  CGPathAddLineToPoint(p, m, r.origin.x, r.origin.y + r.size.height);
  CGPathCloseSubpath(p);
}
CGPathRef CGPathCreateWithRect(CGRect r, const CGAffineTransform *m) {
  CGMutablePathRef p = CGPathCreateMutable();
  CGPathAddRect(p, m, r);
  return p;
}
void CGPathAddPath(CGMutablePathRef p, const CGAffineTransform *m, CGPathRef o) {
  static const int npts[] = {1, 1, 2, 3, 0};
  for (size_t i = 0; i < o->n; i++) add(p, o->types[i], m, o->pts[i], npts[o->types[i]]);
}
bool CGPathIsEmpty(CGPathRef p) { return !p || p->n == 0; }

/* A rect path: move + 3 axis-aligned lines (+ optional line back) + close. */
bool CGPathIsRect(CGPathRef p, CGRect *rect) {
  if (!p || (p->n != 5 && p->n != 6) || p->types[0] != kCGPathElementMoveToPoint ||
      p->types[p->n - 1] != kCGPathElementCloseSubpath)
    return false;
  for (size_t i = 1; i + 1 < p->n; i++)
    if (p->types[i] != kCGPathElementAddLineToPoint) return false;
  CGPoint q[4];
  for (int i = 0; i < 4; i++) q[i] = p->pts[i][0];
  for (int i = 0; i < 4; i++) {
    CGPoint a = q[i], b = q[(i + 1) % 4];
    if (a.x != b.x && a.y != b.y) return false;
  }
  if (rect) *rect = CGPathGetBoundingBox(p);
  return true;
}

CGRect CGPathGetBoundingBox(CGPathRef p) {
  static const int npts[] = {1, 1, 2, 3, 0};
  if (CGPathIsEmpty(p)) return CGRectNull;
  CGFloat x0 = INFINITY, y0 = INFINITY, x1 = -INFINITY, y1 = -INFINITY;
  for (size_t i = 0; i < p->n; i++)
    for (int k = 0; k < npts[p->types[i]]; k++) {
      CGPoint q = p->pts[i][k];
      x0 = fmin(x0, q.x); y0 = fmin(y0, q.y); x1 = fmax(x1, q.x); y1 = fmax(y1, q.y);
    }
  return CGRectMake(x0, y0, x1 - x0, y1 - y0);
}

void CGPathApply(CGPathRef p, void *info, CGPathApplierFunction f) {
  for (size_t i = 0; i < p->n; i++) {
    CGPoint pts[3];
    memcpy(pts, p->pts[i], sizeof(pts));
    CGPathElement e = {p->types[i], pts};
    f(info, &e);
  }
}

/* ---- recording context ---- */
#define MAX_GSTATE 16
struct gstate {
  CGAffineTransform ctm, textMatrix;
};
struct CGContext {
  int rc;
  struct gstate gs[MAX_GSTATE];
  int depth;
  CGMutablePathRef path;
  TirolStubCGRecord rec;
};
CGContextRef TirolStubCGContextCreateRecording(void) {
  CGContextRef c = calloc(1, sizeof(*c));
  if (!c) abort();
  c->rc = 1;
  c->gs[0].ctm = c->gs[0].textMatrix = CGAffineTransformIdentity;
  c->path = CGPathCreateMutable();
  c->rec.bounds = CGRectNull;
  return c;
}
const TirolStubCGRecord *TirolStubCGContextGetRecord(CGContextRef c) { return &c->rec; }
CGContextRef CGContextRetain(CGContextRef c) { if (c) c->rc++; return c; }
void CGContextRelease(CGContextRef c) {
  if (c && --c->rc == 0) { CGPathRelease(c->path); free(c); }
}
void CGContextSaveGState(CGContextRef c) {
  if (c->depth + 1 >= MAX_GSTATE) abort();
  c->gs[c->depth + 1] = c->gs[c->depth];
  c->depth++;
}
void CGContextRestoreGState(CGContextRef c) { if (c->depth > 0) c->depth--; }
void CGContextSetTextMatrix(CGContextRef c, CGAffineTransform t) { c->gs[c->depth].textMatrix = t; }
CGAffineTransform CGContextGetTextMatrix(CGContextRef c) { return c->gs[c->depth].textMatrix; }
void CGContextSetTextPosition(CGContextRef c, CGFloat x, CGFloat y) {
  c->gs[c->depth].textMatrix.tx = x;
  c->gs[c->depth].textMatrix.ty = y;
}
CGPoint CGContextGetTextPosition(CGContextRef c) {
  return CGPointMake(c->gs[c->depth].textMatrix.tx, c->gs[c->depth].textMatrix.ty);
}
void CGContextConcatCTM(CGContextRef c, CGAffineTransform t) {
  c->gs[c->depth].ctm = CGAffineTransformConcat(t, c->gs[c->depth].ctm);
}
void CGContextTranslateCTM(CGContextRef c, CGFloat tx, CGFloat ty) {
  CGContextConcatCTM(c, CGAffineTransformMakeTranslation(tx, ty));
}
CGAffineTransform CGContextGetCTM(CGContextRef c) { return c->gs[c->depth].ctm; }
void CGContextBeginPath(CGContextRef c) {
  CGPathRelease(c->path);
  c->path = CGPathCreateMutable();
}
void CGContextAddPath(CGContextRef c, CGPathRef p) {
  CGAffineTransform m = c->gs[c->depth].ctm;
  CGPathAddPath(c->path, &m, p);
}
void CGContextFillPath(CGContextRef c) {
  c->rec.fills++;
  c->rec.elements += c->path->n;
  if (!CGPathIsEmpty(c->path)) c->rec.bounds = CGRectUnion(c->rec.bounds, CGPathGetBoundingBox(c->path));
  CGContextBeginPath(c);
}
