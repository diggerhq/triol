// SPDX-License-Identifier: Apache-2.0
#import "LayerHost.h"
#include <stdlib.h>

// Like the CPU layer tree, registration, drawing and final release are
// confined to the main thread. Neither the registry nor a consumer owns
// a producer. Unlink before releasing a root that may reenter the registry.
static CAContext *live;
static uint64_t issued;
static uint32_t firstID;

@implementation CAContext
+ (instancetype)localContext {
    CAContext *context = [self new];
    if (!context) return nil;
    if (!issued) arc4random_buf(&firstID, sizeof(firstID));
    // Walk all nonzero IDs once. Never rebind a stale host on wraparound.
    do {
        if (issued > UINT32_MAX) {
            [context release];
            return nil;
        }
        context->_identifier = firstID + (uint32_t)issued++;
    } while (!context->_identifier);
    context->_next = live;
    live = context;
    return [context autorelease];
}
- (uint32_t)contextId { return _identifier; }
- (CALayer *)layer { return _root; }
+ (CAContext *)tirolContextForID:(uint32_t)key {
    for (CAContext *c = live; c; c = c->_next)
        if (c->_identifier == key) return c;
    return nil;
}
- (void)setLayer:(CALayer *)layer {
    if (_root == layer || [CAContext tirolContextForID:_identifier] != self) return;
    CALayer *old = _root;
    _root = [layer retain];
    [old release];
}
- (void)invalidate {
    CAContext **link = &live;
    while (*link && *link != self) link = &(*link)->_next;
    if (!*link) return;
    *link = _next;
    _next = nil;
    CALayer *old = _root;
    _root = nil;
    [old release];
}
- (void)dealloc {
    [self invalidate];
    [super dealloc];
}
@end

@implementation CALayerHost
- (instancetype)initWithLayer:(id)layer {
    self = [super initWithLayer:layer];
    if (self && [layer isKindOfClass:[CALayerHost class]]) {
        _identifier = [layer contextId];
        _bound = ((CALayerHost *)layer)->_bound;
        _preserve = [layer preservesFlip];
    }
    return self;
}
- (uint32_t)contextId { return _identifier; }
- (void)setContextId:(uint32_t)key {
    // An unknown ID cannot silently start drawing a future local tree.
    BOOL bound = key && [CAContext tirolContextForID:key] != nil;
    if (_identifier == key && _bound == bound) return;
    _bound = bound;
    _identifier = key;
    [self setNeedsDisplay];
}
- (BOOL)preservesFlip { return _preserve; }
- (void)setPreservesFlip:(BOOL)value {
    if (_preserve == value) return;
    _preserve = value;
    [self setNeedsDisplay];
}

// CALayerRender calls this inside its existing clip, opacity and mask,
// before drawing the host's sublayers. Pull a live model tree on each
// explicit render without reparenting it or retaining the producer.
- (void)_renderContentsInContext:(CGContextRef)ctx {
    if (_drawing || !ctx) return;
    CALayer *root = _bound ? [[[CAContext tirolContextForID:_identifier] layer] retain] : nil;
    if (!root) {
        [super _renderContentsInContext:ctx];
        return;
    }
    _drawing = YES;
    CGContextSaveGState(ctx);
    @try {
        CGRect frame = [root frame], bounds = [root bounds];
        if (frame.size.width <= 0 || frame.size.height <= 0) return;
        CGContextTranslateCTM(ctx, frame.origin.x, frame.origin.y);
        BOOL flip = [root isGeometryFlipped];
        if (!_preserve && [self contentsAreFlipped]) flip = !flip;
        if (flip) {
            CGContextTranslateCTM(ctx, 0, frame.size.height);
            CGContextScaleCTM(ctx, 1, -1);
        }
        CGContextTranslateCTM(ctx, -bounds.origin.x, -bounds.origin.y);
        [root renderInContext:ctx];
    } @finally {
        CGContextRestoreGState(ctx);
        _drawing = NO;
        [root release];
    }
}
@end
