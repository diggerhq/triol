// SPDX-License-Identifier: Apache-2.0
// Linux unit-test boundary only. CALayer is supplied by QuartzCore on arm64.
#import <Foundation/NSObject.h>
#import <Foundation/NSAutoreleasePool.h>
#include <cairo.h>

typedef struct { double x, y; } CGPoint;
typedef struct { double width, height; } CGSize;
typedef struct { CGPoint origin; CGSize size; } CGRect;
typedef cairo_t *CGContextRef;
#define CGContextSaveGState cairo_save
#define CGContextRestoreGState cairo_restore
#define CGContextTranslateCTM cairo_translate
#define CGContextScaleCTM cairo_scale

@interface CALayer : NSObject {
    CGRect _frame, _bounds;
    BOOL _flipped;
    id _name;
    unsigned _changes;
}
+ (instancetype)layer;
- (instancetype)initWithLayer:(id)layer;
- (void)setName:(id)name;
- (void)setNeedsDisplay;
- (void)renderInContext:(CGContextRef)ctx;
- (BOOL)contentsAreFlipped;
@property CGRect frame, bounds;
@property(getter=isGeometryFlipped) BOOL geometryFlipped;
@end
