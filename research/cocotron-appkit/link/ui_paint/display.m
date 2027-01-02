// SPDX-License-Identifier: Apache-2.0
#include "canvas.h"
#import <AppKit/NSGraphicsContext.h>
#import <CoreGraphics/CoreGraphics.h>

// NSView's default coordinate system is bottom-up. The CGImage's first
// scanline is the top row. Copy it so deferred drawing cannot outlive data.
int leaf_display(const LeafCanvas *c, double x, double y) {
    CGContextRef ctx = [[NSGraphicsContext currentContext] CGContext];
    if (!ctx) return 0;
    CFDataRef data = CFDataCreate(NULL, c->pixels, 4 * c->width * c->height);
    if (!data) return 0;
    CGDataProviderRef provider = CGDataProviderCreateWithCFData(data);
    CFRelease(data);
    if (!provider) return 0;
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    CGImageRef image = rgb ? CGImageCreate(c->width, c->height, 8, 32, c->width * 4, rgb,
        kCGBitmapByteOrder32Big | kCGImageAlphaPremultipliedLast, provider, NULL,
        false, kCGRenderingIntentDefault) : NULL;
    if (rgb) CGColorSpaceRelease(rgb);
    CGDataProviderRelease(provider);
    if (!image) return 0;
    CGRect rect = CGRectMake(x, y, c->width, c->height);
    CGContextSaveGState(ctx);
    CGContextClearRect(ctx, rect);
    CGContextDrawImage(ctx, rect, image);
    CGContextRestoreGState(ctx);
    CGImageRelease(image);
    return 1;
}
