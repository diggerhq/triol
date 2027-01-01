/*
 * TEST STUB, not Tirol's CoreGraphics (ticket Q01 owns frameworks/CoreGraphics/2d/).
 * The geometry, path and context subset Q03's CoreText calls, with Apple's public
 * names and struct layouts. The context only records what is drawn so tests can
 * check CTLineDraw/CTFrameDraw; Q01's bitmap context replaces it at integration.
 * Original code; API shape from Apple's public documentation only.
 */
#ifndef TIROL_STUB_COREGRAPHICS_H
#define TIROL_STUB_COREGRAPHICS_H

#include <CoreFoundation/CoreFoundation.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef double CGFloat;
typedef uint16_t CGGlyph;
typedef struct { CGFloat x, y; } CGPoint;
typedef struct { CGFloat width, height; } CGSize;
typedef struct { CGPoint origin; CGSize size; } CGRect;
typedef struct { CGFloat a, b, c, d, tx, ty; } CGAffineTransform;

extern const CGAffineTransform CGAffineTransformIdentity;
extern const CGPoint CGPointZero;
extern const CGSize CGSizeZero;
extern const CGRect CGRectZero;
extern const CGRect CGRectNull;

static inline CGPoint CGPointMake(CGFloat x, CGFloat y) { CGPoint p = {x, y}; return p; }
static inline CGSize CGSizeMake(CGFloat w, CGFloat h) { CGSize s = {w, h}; return s; }
static inline CGRect CGRectMake(CGFloat x, CGFloat y, CGFloat w, CGFloat h) { CGRect r = {{x, y}, {w, h}}; return r; }
CGFloat CGRectGetMinX(CGRect r);
CGFloat CGRectGetMaxX(CGRect r);
CGFloat CGRectGetMinY(CGRect r);
CGFloat CGRectGetMaxY(CGRect r);
CGFloat CGRectGetWidth(CGRect r);
CGFloat CGRectGetHeight(CGRect r);
bool CGRectIsNull(CGRect r);
bool CGRectIsEmpty(CGRect r);
CGRect CGRectStandardize(CGRect r);
CGRect CGRectUnion(CGRect a, CGRect b);
CGAffineTransform CGAffineTransformMake(CGFloat a, CGFloat b, CGFloat c, CGFloat d, CGFloat tx, CGFloat ty);
CGAffineTransform CGAffineTransformMakeScale(CGFloat sx, CGFloat sy);
CGAffineTransform CGAffineTransformMakeTranslation(CGFloat tx, CGFloat ty);
CGAffineTransform CGAffineTransformConcat(CGAffineTransform t1, CGAffineTransform t2);
bool CGAffineTransformIsIdentity(CGAffineTransform t);
CGPoint CGPointApplyAffineTransform(CGPoint p, CGAffineTransform t);

/* Paths. */
typedef const struct CGPath *CGPathRef;
typedef struct CGPath *CGMutablePathRef;
typedef enum {
  kCGPathElementMoveToPoint,
  kCGPathElementAddLineToPoint,
  kCGPathElementAddQuadCurveToPoint,
  kCGPathElementAddCurveToPoint,
  kCGPathElementCloseSubpath
} CGPathElementType;
typedef struct {
  CGPathElementType type;
  CGPoint *points;
} CGPathElement;
typedef void (*CGPathApplierFunction)(void *info, const CGPathElement *element);

CGMutablePathRef CGPathCreateMutable(void);
CGPathRef CGPathCreateWithRect(CGRect r, const CGAffineTransform *m);
CGPathRef CGPathRetain(CGPathRef p);
void CGPathRelease(CGPathRef p);
void CGPathMoveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y);
void CGPathAddLineToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y);
void CGPathAddQuadCurveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat cx, CGFloat cy, CGFloat x, CGFloat y);
void CGPathAddCurveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat c1x, CGFloat c1y, CGFloat c2x,
                           CGFloat c2y, CGFloat x, CGFloat y);
void CGPathCloseSubpath(CGMutablePathRef p);
void CGPathAddRect(CGMutablePathRef p, const CGAffineTransform *m, CGRect r);
void CGPathAddPath(CGMutablePathRef p, const CGAffineTransform *m, CGPathRef other);
bool CGPathIsEmpty(CGPathRef p);
bool CGPathIsRect(CGPathRef p, CGRect *rect);
CGRect CGPathGetBoundingBox(CGPathRef p);
void CGPathApply(CGPathRef p, void *info, CGPathApplierFunction f);

/* Context: records fills (the stub cannot rasterize). */
typedef struct CGContext *CGContextRef;
CGContextRef CGContextRetain(CGContextRef c);
void CGContextRelease(CGContextRef c);
void CGContextSaveGState(CGContextRef c);
void CGContextRestoreGState(CGContextRef c);
void CGContextSetTextMatrix(CGContextRef c, CGAffineTransform t);
CGAffineTransform CGContextGetTextMatrix(CGContextRef c);
void CGContextSetTextPosition(CGContextRef c, CGFloat x, CGFloat y);
CGPoint CGContextGetTextPosition(CGContextRef c);
void CGContextTranslateCTM(CGContextRef c, CGFloat tx, CGFloat ty);
void CGContextConcatCTM(CGContextRef c, CGAffineTransform t);
CGAffineTransform CGContextGetCTM(CGContextRef c);
void CGContextBeginPath(CGContextRef c);
void CGContextAddPath(CGContextRef c, CGPathRef p);
void CGContextFillPath(CGContextRef c);

/* Stub-only: a recording context and its log. */
typedef struct {
  size_t fills;        /* CGContextFillPath calls */
  size_t elements;     /* path elements filled */
  CGRect bounds;       /* device-space union of filled path bounds */
} TirolStubCGRecord;
CGContextRef TirolStubCGContextCreateRecording(void);
const TirolStubCGRecord *TirolStubCGContextGetRecord(CGContextRef c);

#ifdef __cplusplus
}
#endif
#endif
