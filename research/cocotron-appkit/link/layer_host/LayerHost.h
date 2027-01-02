// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <stdint.h>
#ifdef TIROL_LAYER_TEST
#import "test_adapter.h"
#else
#import <objc/NSObject.h>

// arm64 Darwin ABI. No private class layout: non-fragile superclass
// offsets are fixed up by libobjc when it realizes CALayerHost.
typedef struct CGPoint { double x, y; } CGPoint;
typedef struct CGSize { double width, height; } CGSize;
typedef struct CGRect { CGPoint origin; CGSize size; } CGRect;
typedef struct CGContext *CGContextRef;
void CGContextSaveGState(CGContextRef);
void CGContextRestoreGState(CGContextRef);
void CGContextTranslateCTM(CGContextRef, double, double);
void CGContextScaleCTM(CGContextRef, double, double);
@interface CALayer : NSObject
+ (instancetype)layer;
- (instancetype)initWithLayer:(id)layer;
- (void)setName:(id)name;
- (void)setNeedsDisplay;
- (void)renderInContext:(CGContextRef)ctx;
- (BOOL)contentsAreFlipped;
@property CGRect frame, bounds;
@property(getter=isGeometryFlipped) BOOL geometryFlipped;
@end
#endif

@interface CALayer (TirolCPUContents)
- (void)_renderContentsInContext:(CGContextRef)ctx;
@end

@interface CAContext : NSObject {
    uint32_t _identifier;
    CALayer *_root;
    CAContext *_next;
}
+ (instancetype)localContext;
@property(readonly) uint32_t contextId;
@property(retain) CALayer *layer;
- (void)invalidate;
@end

@interface CALayerHost : CALayer {
    uint32_t _identifier;
    BOOL _preserve, _drawing, _bound;
}
@property uint32_t contextId;
@property BOOL preservesFlip;
@end
