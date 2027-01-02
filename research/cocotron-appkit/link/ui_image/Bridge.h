// SPDX-License-Identifier: Apache-2.0
#pragma once
#import <AppKit/NSImage.h>
#import <AppKit/NSBitmapImageRep.h>
#import <AppKit/NSColor.h>
#import <Foundation/NSBundle.h>
#include <string.h>

static inline NSImage * _Nullable TirolLookup(const char * _Nonnull utf8, NSBundle * _Nullable bundle, int symbol) {
    NSString *name = [NSString stringWithUTF8String:utf8];
    if (!name.length) return nil;
    if (symbol) return [NSImage imageWithSystemSymbolName:name accessibilityDescription:nil];
    if (!bundle) return [NSImage imageNamed:name];
    NSString *path = [bundle pathForResource:name ofType:nil];
    if (!path) return nil;
    NSImage *image = [[NSImage alloc] initWithContentsOfFile:path];
#if !__has_feature(objc_arc)
    return [image autorelease];
#else
    return image;
#endif
}

static inline NSBitmapImageRep * _Nullable TirolRep(NSImage * _Nonnull image) {
    NSSize size = image.size;
    if (!(size.width > 0 && size.height > 0 && size.width <= 4096 && size.height <= 4096)) return nil;
    for (NSImageRep *rep in image.representations) {
        if ([rep isKindOfClass:[NSBitmapImageRep class]] &&
            rep.pixelsWide == size.width && rep.pixelsHigh == size.height)
            return (NSBitmapImageRep *)rep;
    }
    CGImageRef cg = [image CGImageForProposedRect:NULL context:nil hints:nil];
    if (!cg) return nil;
    NSBitmapImageRep *result = [[NSBitmapImageRep alloc] initWithCGImage:cg];
#if !__has_feature(objc_arc)
    return [result autorelease];
#else
    return result;
#endif
}

static inline int TirolRGBA(NSBitmapImageRep * _Nonnull rep, unsigned char * _Nonnull dst, int w, int h) {
    if (w < 1 || h < 1 || w > 4096 || h > 4096 || rep.pixelsWide != w || rep.pixelsHigh != h) return 0;
    for (int y = 0; y < h; y++) {
        @autoreleasepool {
            for (int x = 0; x < w; x++) {
                NSColor *rgb = [[rep colorAtX:x y:y] colorUsingColorSpaceName:NSDeviceRGBColorSpace];
                if (!rgb) return 0;
                CGFloat c[4];
                [rgb getRed:c green:c+1 blue:c+2 alpha:c+3];
                for (int i = 0; i < 4; i++) {
                    if (!(c[i] >= 0 && c[i] <= 1)) return 0;
                    *dst++ = (unsigned char)(c[i]*255 + 0.5);
                }
            }
        }
    }
    return 1;
}

static inline NSImage * _Nullable TirolImage(const unsigned char * _Nonnull src, int w, int h) {
    if (w < 1 || h < 1 || w > 4096 || h > 4096) return nil;
    NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
        pixelsWide:w pixelsHigh:h bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
        colorSpaceName:NSDeviceRGBColorSpace bitmapFormat:NSBitmapFormatAlphaNonpremultiplied
        bytesPerRow:w*4 bitsPerPixel:32];
    NSImage *image = nil;
    if (rep.bitmapData) {
        memcpy(rep.bitmapData, src, w*h*4);
        image = [[NSImage alloc] initWithSize:NSMakeSize(w,h)];
        [image addRepresentation:rep];
    }
#if !__has_feature(objc_arc)
    [rep release];
    return [image autorelease];
#else
    return image;
#endif
}
