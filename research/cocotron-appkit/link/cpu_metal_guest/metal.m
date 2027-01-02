#import <QuartzCore/CAMetalLayer.h>
#include <unistd.h>
#include "../cpu_metal.h"
#include "pixels.h"
#ifdef TIROL_ENUMERATE_METAL
#include "count.h"
#endif

#define STAGE(code, name) do { failure = code; (void)write(2, name "\n", sizeof(name)); } while (0)

#ifdef TIROL_METAL_DEPENDENCIES
#include "dependencies.h"
// Keep the same strong Metal, QuartzCore and CG references without invoking the factory.
__attribute__((used))
#endif
static int probe(void) {
    volatile int failure = 10;
    id<MTLDevice> device = nil;
    CAMetalLayer *layer = nil;
    @try {
#ifdef TIROL_ENUMERATE_METAL
        STAGE(6, "enumerate");
        NSArray<id<MTLDevice>> *devices = MTLCopyAllDevices();
        @try {
            if (!devices) {
                STAGE(7, "devices nil");
            } else {
                STAGE(8, "device count");
                NSUInteger count = [devices count];
                char digits[32];
                size_t length = formatCount(digits, count);
                (void)write(2, digits, length);
                for (NSUInteger i = 0; i < count; ++i) {
                    failure = 9;
                    if ([[devices objectAtIndex:i] isHeadless]) {
                        STAGE(9, "headless yes");
                    } else {
                        STAGE(9, "headless no");
                    }
                }
            }
        } @finally {
            [devices release];
        }
#endif
        STAGE(10, "device");
        device = MTLCreateSystemDefaultDevice();
        if (!device) return 11;

        STAGE(20, "drawable");
        layer = [CAMetalLayer new];
        if (!layer) return 21;
        layer.drawableSize = CGSizeMake(Width, Height);
        if ([layer nextDrawable]) return 22;
        layer.device = device;
        layer.framebufferOnly = NO;
        id<CAMetalDrawable> drawable = [layer nextDrawable];
        if (!drawable) return 23;
        id<MTLTexture> texture = drawable.texture;
        if (drawable.layer != layer || texture.device != device ||
            texture.pixelFormat != MTLPixelFormatBGRA8Unorm ||
            texture.width != Width || texture.height != Height) return 24;

        STAGE(30, "shared write");
        id<MTLBuffer> buffer = texture.buffer;
        if (!buffer || buffer.device != device || buffer.storageMode != MTLStorageModeShared ||
            texture.storageMode != MTLStorageModeShared || texture.bufferOffset) return 31;
        NSUInteger alignment = [device minimumLinearTextureAlignmentForPixelFormat:texture.pixelFormat];
        size_t row = texture.bufferBytesPerRow;
        if (!row || row != tirolDrawableRow(Width, Height, alignment)) return 32;
        if (!paint(buffer.contents, buffer.length, row) ||
            !matches(buffer.contents, buffer.length, row)) return 33;

        STAGE(40, "present");
        if (layer.contents || drawable.presentedTime) return 41;
        [drawable present];
        CGImageRef image = (CGImageRef)layer.contents;
        if (!image) return 42;
        if (!(drawable.presentedTime > 0)) return 43;

        STAGE(50, "snapshot");
        if (CGImageGetWidth(image) != Width || CGImageGetHeight(image) != Height ||
            CGImageGetBytesPerRow(image) != row || CGImageGetBitsPerPixel(image) != 32 ||
            CGImageGetBitsPerComponent(image) != 8 ||
            CGImageGetBitmapInfo(image) != (kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst))
            return 51;
        // Invalidate the original pixels before the first read of the snapshot.
        memset(buffer.contents, 0, row * Height);
        CGDataProviderRef provider = CGImageGetDataProvider(image);
        if (!provider) return 52;
        CFDataRef data = CGDataProviderCopyData(provider);
        if (!data) return 53;
        bool exact = CFDataGetLength(data) == (CFIndex)(row * Height) &&
            matches(CFDataGetBytePtr(data), row * Height, row);
        CFRelease(data);
        if (!exact) return 54;
        STAGE(60, "snapshot verified");
        return 0;
    } @catch (id exception) {
        return failure;
    } @finally {
        [layer release];
        [device release];
    }
}

int main(void) {
#ifdef TIROL_METAL_DEPENDENCIES
    @autoreleasepool {
        return inspectDependencies("/usr/lib/libLLVM-21.dylib", "/usr/lib/libvulkan.1.dylib");
    }
#else
    @autoreleasepool { return probe(); }
#endif
}
