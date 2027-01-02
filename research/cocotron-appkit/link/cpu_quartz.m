// Host link experiment. The generated includes are local to the pinned build.
#import "animation.inc"
#import <QuartzCore/CALayerContext.h>
#import <CoreGraphics/CGBitmapContext.h>

@implementation CALayerContext {
    CGContextRef _bitmap;
}

- (id)initWithFrame:(CGRect)frame {
    if ((self = [super init])) {
        _frame = frame;
        _clipRect = CGRectInfinite;
    }
    return self;
}

- (CALayer *)layer { return _layer; }
- (void)setLayer:(CALayer *)layer {
    if (_layer == layer) return;
    if ([_layer _context] == self) [_layer _setContext:nil];
    [layer retain];
    [_layer release];
    _layer = layer;
    [_layer _setContext:self];
    _renderRequested = YES;
}

- (void)invalidate {
    [self setLayer:nil];
    if (_bitmap) CGContextRelease(_bitmap);
    _bitmap = NULL;
}

- (void)dealloc {
    [self invalidate];
    [super dealloc];
}

- (void)setFrame:(CGRect)frame { _frame = frame; _renderRequested = YES; }
- (void)setClipRect:(CGRect)clip { _clipRect = clip; _renderRequested = YES; }
- (void)setHidden:(BOOL)hidden { _hidden = hidden; _renderRequested = YES; }
- (void)startTimerIfNeeded { _renderRequested = YES; }

// Synchronous scale-one snapshot. AppKit retains its own bitmap fallback.
- (void)render {
    if (_passDraws) return;
    if (_bitmap) CGContextRelease(_bitmap);
    _bitmap = NULL;
    if (_hidden || !_layer || CGRectIsEmpty(_frame)) return;
    CGFloat w = ceil(_frame.size.width), h = ceil(_frame.size.height);
    if (!(w > 0 && h > 0 && w <= 800 && h <= 600))
        [NSException raise:NSInvalidArgumentException format:@"Invalid CPU layer extent"];
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    if (rgb) {
        _bitmap = CGBitmapContextCreate(NULL, w, h, 8, 0, rgb,
                kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst);
        CGColorSpaceRelease(rgb);
    }
    if (!_bitmap)
        [NSException raise:NSInternalInconsistencyException format:@"CPU layer allocation failed"];
    _renderRequested = NO;
    _passDraws = YES;
    CALayer *root = [_layer retain];
    CGContextRef target = CGContextRetain(_bitmap);
    uint64_t frame = CAFrameBegin();
    @try {
        if (!CGRectIsInfinite(_clipRect))
            CGContextClipToRect(target, CGRectOffset(_clipRect, -_frame.origin.x, -_frame.origin.y));
        startAnimationsInLayer(root, timeOfSuperlayer(root, CACurrentMediaTime()));
        [root renderInContext:target];
    } @finally {
        CAFrameEnd(frame);
        CGContextRelease(target);
        [root release];
        _passDraws = NO;
    }
}

- (void)flush {
    if (_renderRequested && !_passDraws) [self render];
    if (_bitmap) CGContextFlush(_bitmap);
}

- (CGImageRef)copyCPUImage {
    [self flush];
    return _bitmap ? CGBitmapContextCreateImage(_bitmap) : NULL;
}

- (CGSubWindow *)subwindow { return nil; }
- (void)setSubwindow:(CGSubWindow *)window {
    if (window) [self doesNotRecognizeSelector:_cmd];
}
- (CGLContextObj)glContext { return NULL; }
- (uint32_t)hiddenMetalRefreshRate { return 0; }
- (BOOL)renderPendingPresents { return NO; }
- (void)deleteTextureId:(NSNumber *)texture {
    if (texture) [self doesNotRecognizeSelector:_cmd];
}
@end

// Keep the pinned superclass and its property implementation for NSOpenGLLayer.
#import "superclass.inc"
- (BOOL)canDrawInCGLContext:(CGLContextObj)c pixelFormat:(CGLPixelFormatObj)p
              forLayerTime:(CFTimeInterval)t displayTime:(const CVTimeStamp *)ts { return NO; }
- (CGLPixelFormatObj)copyCGLPixelFormatForDisplayMask:(uint32_t)mask { return NULL; }
- (CGLContextObj)copyCGLContextForPixelFormat:(CGLPixelFormatObj)p { return NULL; }
- (void)display { [self doesNotRecognizeSelector:_cmd]; }
- (void)drawInCGLContext:(CGLContextObj)c pixelFormat:(CGLPixelFormatObj)p
            forLayerTime:(CFTimeInterval)t displayTime:(const CVTimeStamp *)ts {
    [self doesNotRecognizeSelector:_cmd];
}
- (void)releaseCGLPixelFormat:(CGLPixelFormatObj)p { if (p) [self doesNotRecognizeSelector:_cmd]; }
- (void)releaseCGLContext:(CGLContextObj)c { if (c) [self doesNotRecognizeSelector:_cmd]; }
@end
