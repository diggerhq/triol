/* Q01 ABI layout facts for the public CoreGraphics types (LP64, arm64 and
 * x86_64). Values are from Apple's public headers/documentation (interface
 * facts, not code). Compiled for the host and, freestanding, for
 * arm64-apple-macos14 by check.sh. A wrong size, offset or constant fails the
 * build. Original code (Q01). */
#include <CoreGraphics/CoreGraphics.h>

#define OFF(t, m) __builtin_offsetof(t, m)
_Static_assert(sizeof(CGFloat) == 8, "CGFloat is double on LP64");
_Static_assert(sizeof(CGPoint) == 16 && OFF(CGPoint, y) == 8, "CGPoint");
_Static_assert(sizeof(CGSize) == 16 && OFF(CGSize, height) == 8, "CGSize");
_Static_assert(sizeof(CGVector) == 16 && OFF(CGVector, dy) == 8, "CGVector");
_Static_assert(sizeof(CGRect) == 32 && OFF(CGRect, size) == 16, "CGRect");
_Static_assert(sizeof(CGAffineTransform) == 48 && OFF(CGAffineTransform, b) == 8 && OFF(CGAffineTransform, c) == 16 &&
               OFF(CGAffineTransform, d) == 24 && OFF(CGAffineTransform, tx) == 32 && OFF(CGAffineTransform, ty) == 40,
               "CGAffineTransform");
_Static_assert(sizeof(CGPathElement) == 16 && OFF(CGPathElement, points) == 8, "CGPathElement");
_Static_assert(sizeof(CGBlendMode) == 4 && sizeof(CGLineCap) == 4 && sizeof(CGLineJoin) == 4 &&
               sizeof(CGInterpolationQuality) == 4 && sizeof(CGPathDrawingMode) == 4, "int32 enums");
_Static_assert(sizeof(CGBitmapInfo) == 4 && sizeof(CGImageAlphaInfo) == 4 && sizeof(CGGradientDrawingOptions) == 4,
               "uint32 enums");

_Static_assert(kCGLineJoinMiter == 0 && kCGLineJoinRound == 1 && kCGLineJoinBevel == 2, "CGLineJoin");
_Static_assert(kCGLineCapButt == 0 && kCGLineCapRound == 1 && kCGLineCapSquare == 2, "CGLineCap");
_Static_assert(kCGPathFill == 0 && kCGPathEOFill == 1 && kCGPathStroke == 2 && kCGPathFillStroke == 3 &&
               kCGPathEOFillStroke == 4, "CGPathDrawingMode");
_Static_assert(kCGPathElementMoveToPoint == 0 && kCGPathElementAddLineToPoint == 1 &&
               kCGPathElementAddQuadCurveToPoint == 2 && kCGPathElementAddCurveToPoint == 3 &&
               kCGPathElementCloseSubpath == 4, "CGPathElementType");
_Static_assert(kCGBlendModeNormal == 0 && kCGBlendModeLuminosity == 15 && kCGBlendModeClear == 16 &&
               kCGBlendModeCopy == 17 && kCGBlendModeXOR == 25 && kCGBlendModePlusDarker == 26 &&
               kCGBlendModePlusLighter == 27, "CGBlendMode");
_Static_assert(kCGInterpolationDefault == 0 && kCGInterpolationNone == 1 && kCGInterpolationLow == 2 &&
               kCGInterpolationHigh == 3 && kCGInterpolationMedium == 4, "CGInterpolationQuality");
_Static_assert(kCGImageAlphaNone == 0 && kCGImageAlphaPremultipliedLast == 1 && kCGImageAlphaPremultipliedFirst == 2 &&
               kCGImageAlphaLast == 3 && kCGImageAlphaFirst == 4 && kCGImageAlphaNoneSkipLast == 5 &&
               kCGImageAlphaNoneSkipFirst == 6 && kCGImageAlphaOnly == 7, "CGImageAlphaInfo");
_Static_assert(kCGBitmapAlphaInfoMask == 0x1F && kCGBitmapByteOrder32Little == (2u << 12) &&
               kCGBitmapByteOrder32Big == (4u << 12), "CGBitmapInfo");
_Static_assert(kCGGradientDrawsBeforeStartLocation == 1 && kCGGradientDrawsAfterEndLocation == 2, "gradient options");
_Static_assert(kCGTextFill == 0 && kCGTextClip == 7, "CGTextDrawingMode");

int tirol_cg_layout_ok(void) { return 1; }
