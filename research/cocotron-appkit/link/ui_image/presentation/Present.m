// SPDX-License-Identifier: Apache-2.0
#import <AppKit/NSView.h>
#import "Present.h"
#import <AppKit/NSGraphicsContext.h>
#import <CoreGraphics/CoreGraphics.h>
#include <stdlib.h>

double TirolWidth(NSView *view) { return view.bounds.size.width; }
double TirolHeight(NSView *view) { return view.bounds.size.height; }

int TirolPresent(NSView *view, const unsigned char *src, int width, int height) {
    CGContextRef ctx = [[NSGraphicsContext currentContext] CGContext];
    if (!ctx || width < 1 || height < 1 || width > 4096 || height > 4096) return 0;
    int length = width * height * 4;
    unsigned char *pixels = malloc(length);
    if (!pixels) return 0;
    for (int i = 0; i < length; i += 4) {
        int alpha = src[i+3];
        for (int j = 0; j < 3; ++j)
            pixels[i+j] = (src[i+j] * alpha + 127) / 255;
        pixels[i+3] = alpha;
    }
    CFDataRef data = CFDataCreate(NULL, pixels, length);
    free(pixels);
    if (!data) return 0;
    CGDataProviderRef provider = CGDataProviderCreateWithCFData(data);
    CFRelease(data);
    if (!provider) return 0;
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    CGImageRef image = rgb ? CGImageCreate(width, height, 8, 32, width * 4, rgb,
        kCGBitmapByteOrder32Big | kCGImageAlphaPremultipliedLast, provider, NULL,
        false, kCGRenderingIntentDefault) : NULL;
    if (rgb) CGColorSpaceRelease(rgb);
    CGDataProviderRelease(provider);
    if (!image) return 0;
    NSRect bounds = view.bounds;
    CGContextSaveGState(ctx);
    CGContextClipToRect(ctx, bounds);
    CGContextTranslateCTM(ctx, NSMinX(bounds), view.isFlipped ? NSMinY(bounds) + height : NSMaxY(bounds) - height);
    if (view.isFlipped) CGContextScaleCTM(ctx, 1, -1);
    CGContextDrawImage(ctx, CGRectMake(0, 0, width, height), image);
    CGContextRestoreGState(ctx);
    CGImageRelease(image);
    return 1;
}
