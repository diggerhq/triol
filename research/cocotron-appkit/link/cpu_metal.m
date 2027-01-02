// CPU QuartzCore profile. Only completed, shared BGRA8 buffers can be displayed.
#import <QuartzCore/CAMetalLayer.h>
#import <QuartzCore/CAMediaTiming.h>
#import <CoreGraphics/CoreGraphics.h>
#include "cpu_metal.h"
#include <stdlib.h>
#include <string.h>

@interface CAMetalLayer (CPU)
- (void)releaseSlot;
@end

@interface TirolDrawable : NSObject <CAMetalDrawable>
- (id)initWithLayer:(CAMetalLayer *)layer buffer:(id<MTLBuffer>)buffer
            texture:(id<MTLTexture>)texture row:(NSUInteger)row;
@end

@implementation CAMetalLayer {
    NSUInteger _live;
}

@synthesize device, pixelFormat, framebufferOnly, drawableSize, presentsWithTransaction;
@synthesize displaySyncEnabled, wantsExtendedDynamicRangeContent, EDRMetadata;
@synthesize maximumDrawableCount, allowsNextDrawableTimeout, developerHUDProperties;
@synthesize colorspace;

- (id)init {
    if ((self = [super init])) {
        pixelFormat = MTLPixelFormatBGRA8Unorm;
        framebufferOnly = YES;
        maximumDrawableCount = 3;
        allowsNextDrawableTimeout = YES;
    }
    return self;
}
- (void)setColorspace:(CGColorSpaceRef)value {
    CGColorSpaceRef prior = colorspace;
    colorspace = value ? CGColorSpaceRetain(value) : NULL;
    if (prior) CGColorSpaceRelease(prior);
}
- (void)dealloc {
    if (colorspace) CGColorSpaceRelease(colorspace);
    [device release];
    [EDRMetadata release];
    [developerHUDProperties release];
    [super dealloc];
}
- (id<MTLDevice>)preferredDevice {
    return [MTLCreateSystemDefaultDevice() autorelease];
}
- (id<MTLResidencySet>)residencySet { return nil; }
- (void)releaseSlot { __atomic_sub_fetch(&_live, 1, __ATOMIC_RELEASE); }

- (id<CAMetalDrawable>)nextDrawable {
    CGFloat w = drawableSize.width, h = drawableSize.height;
    if (!device || pixelFormat != MTLPixelFormatBGRA8Unorm ||
        maximumDrawableCount < 2 || maximumDrawableCount > 3 ||
        presentsWithTransaction || wantsExtendedDynamicRangeContent ||
        displaySyncEnabled || EDRMetadata || colorspace) return nil;
    NSUInteger alignment = [device minimumLinearTextureAlignmentForPixelFormat:pixelFormat];
    NSUInteger row = tirolDrawableRow(w, h, alignment);
    if (!row) return nil;
    if (__atomic_add_fetch(&_live, 1, __ATOMIC_ACQUIRE) > maximumDrawableCount) {
        [self releaseSlot];
        return nil;
    }
    id<MTLBuffer> buffer = nil;
    id<MTLTexture> texture = nil;
    TirolDrawable *result = nil;
    @try {
        buffer = [device newBufferWithLength:row * (NSUInteger)h options:MTLResourceStorageModeShared];
        if (![buffer contents]) return nil;
        MTLTextureDescriptor *desc = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:pixelFormat
            width:w height:h mipmapped:NO];
        desc.storageMode = MTLStorageModeShared;
        desc.usage = MTLTextureUsageRenderTarget | (framebufferOnly ? 0 : MTLTextureUsageShaderRead);
        texture = [buffer newTextureWithDescriptor:desc offset:0 bytesPerRow:row];
        if (texture) result = [[TirolDrawable alloc] initWithLayer:self buffer:buffer texture:texture row:row];
    } @finally {
        [texture release];
        [buffer release];
        if (!result) [self releaseSlot];
    }
    return [result autorelease];
}
@end

static void disposePixels(void *info, const void *pixels, size_t size) {
    free((void *)pixels);
}

@implementation TirolDrawable {
    id<MTLBuffer> _buffer;
    NSUInteger _row;
    NSMutableArray *_handlers;
    BOOL _claimed;
}
@synthesize texture, layer, drawableID, presentedTime;

- (id)initWithLayer:(CAMetalLayer *)owner buffer:(id<MTLBuffer>)storage
            texture:(id<MTLTexture>)target row:(NSUInteger)stride {
    static NSUInteger nextID;
    if ((self = [super init])) {
        layer = [owner retain];
        texture = [target retain];
        _buffer = [storage retain];
        _row = stride;
        drawableID = __atomic_add_fetch(&nextID, 1, __ATOMIC_RELAXED);
        _handlers = [NSMutableArray new];
    }
    return self;
}
- (void)dealloc {
    [_handlers release];
    [texture release];
    [_buffer release];
    [layer releaseSlot];
    [layer release];
    [super dealloc];
}
- (void)addPresentedHandler:(MTLDrawablePresentedHandler)handler {
    @synchronized(self) {
        if (handler && !_claimed) [_handlers addObject:[[handler copy] autorelease]];
    }
}
// Direct callers must finish writing first. Command buffers use the completion hook.
- (void)present { [self _tirolPresentAfterCompletion:YES]; }
- (void)presentAtTime:(CFTimeInterval)t { [self doesNotRecognizeSelector:_cmd]; }
- (void)presentAfterMinimumDuration:(CFTimeInterval)t { [self doesNotRecognizeSelector:_cmd]; }

- (void)_tirolPresentAfterCompletion:(BOOL)success {
    NSArray *callbacks;
    @synchronized(self) {
        if (_claimed) return;
        _claimed = YES;
        callbacks = [_handlers autorelease];
        _handlers = nil;
    }
    if (!success || layer.device != texture.device ||
        layer.drawableSize.width != texture.width || layer.drawableSize.height != texture.height) return;
    size_t bytes = _row * texture.height;
    void *copy = malloc(bytes);
    if (!copy) return;
    const void *source = [_buffer contents];
    if (!source) { free(copy); return; }
    memcpy(copy, source, bytes);
    CGDataProviderRef data = CGDataProviderCreateWithData(NULL, copy, bytes, disposePixels);
    if (!data) { free(copy); return; }
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    CGImageRef image = rgb ? CGImageCreate(texture.width, texture.height, 8, 32, _row, rgb,
        kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst, data, NULL, false,
        kCGRenderingIntentDefault) : NULL;
    if (rgb) CGColorSpaceRelease(rgb);
    CGDataProviderRelease(data);
    if (!image) return;
    layer.contents = (id)image;
    CGImageRelease(image);
    presentedTime = CACurrentMediaTime();
    for (MTLDrawablePresentedHandler handler in callbacks) handler(self);
}
@end
