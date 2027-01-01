/* Q04 TEST STUB of the CoreGraphics image interface ImageIO needs (Tirol original).
 * Stands in for Q01 (frameworks/CoreGraphics/2d/) until it lands. Names, types and
 * constant values follow the public CoreGraphics API documentation. */
#ifndef TIROL_STUB_COREGRAPHICS_H
#define TIROL_STUB_COREGRAPHICS_H
#include <CoreFoundation/CoreFoundation.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef double CGFloat;
typedef struct CGImage *CGImageRef;
typedef struct CGColorSpace *CGColorSpaceRef;
typedef struct CGDataProvider *CGDataProviderRef;
typedef enum {
  kCGImageAlphaNone = 0, kCGImageAlphaPremultipliedLast = 1, kCGImageAlphaPremultipliedFirst = 2,
  kCGImageAlphaLast = 3, kCGImageAlphaFirst = 4, kCGImageAlphaNoneSkipLast = 5,
  kCGImageAlphaNoneSkipFirst = 6, kCGImageAlphaOnly = 7
} CGImageAlphaInfo;
typedef uint32_t CGBitmapInfo;
enum {
  kCGBitmapAlphaInfoMask = 0x1F, kCGBitmapFloatComponents = 1u << 8,
  kCGBitmapByteOrderMask = 0x7000, kCGBitmapByteOrderDefault = 0,
  kCGBitmapByteOrder16Little = 1u << 12, kCGBitmapByteOrder32Little = 2u << 12,
  kCGBitmapByteOrder16Big = 3u << 12, kCGBitmapByteOrder32Big = 4u << 12
};
typedef enum {
  kCGColorSpaceModelUnknown = -1, kCGColorSpaceModelMonochrome = 0, kCGColorSpaceModelRGB = 1
} CGColorSpaceModel;
typedef enum { kCGRenderingIntentDefault = 0 } CGColorRenderingIntent;

CGColorSpaceRef CGColorSpaceCreateDeviceRGB(void);
CGColorSpaceRef CGColorSpaceCreateDeviceGray(void);
CGColorSpaceModel CGColorSpaceGetModel(CGColorSpaceRef cs);
size_t CGColorSpaceGetNumberOfComponents(CGColorSpaceRef cs);
CGColorSpaceRef CGColorSpaceRetain(CGColorSpaceRef cs);
void CGColorSpaceRelease(CGColorSpaceRef cs);

CGDataProviderRef CGDataProviderCreateWithCFData(CFDataRef data);
CFDataRef CGDataProviderCopyData(CGDataProviderRef p);
CGDataProviderRef CGDataProviderRetain(CGDataProviderRef p);
void CGDataProviderRelease(CGDataProviderRef p);

CFTypeID CGImageGetTypeID(void);
CGImageRef CGImageCreate(size_t width, size_t height, size_t bitsPerComponent, size_t bitsPerPixel,
                         size_t bytesPerRow, CGColorSpaceRef space, CGBitmapInfo bitmapInfo,
                         CGDataProviderRef provider, const CGFloat *decode, bool shouldInterpolate,
                         CGColorRenderingIntent intent);
CGImageRef CGImageRetain(CGImageRef image);
void CGImageRelease(CGImageRef image);
size_t CGImageGetWidth(CGImageRef image);
size_t CGImageGetHeight(CGImageRef image);
size_t CGImageGetBitsPerComponent(CGImageRef image);
size_t CGImageGetBitsPerPixel(CGImageRef image);
size_t CGImageGetBytesPerRow(CGImageRef image);
CGColorSpaceRef CGImageGetColorSpace(CGImageRef image);
CGImageAlphaInfo CGImageGetAlphaInfo(CGImageRef image);
CGBitmapInfo CGImageGetBitmapInfo(CGImageRef image);
CGDataProviderRef CGImageGetDataProvider(CGImageRef image);

#ifdef __cplusplus
}
#endif
#endif
