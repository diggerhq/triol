// SPDX-License-Identifier: Apache-2.0
#import "LayerHost.h"
#include <assert.h>

@implementation CALayer
@synthesize frame = _frame, bounds = _bounds, geometryFlipped = _flipped;
+ (instancetype)layer { return [[self new] autorelease]; }
- (instancetype)initWithLayer:(id)layer { return [super init]; }
- (void)setName:(id)name {
    id prior = _name;
    _name = [name copy];
    [prior release];
}
- (void)dealloc { [_name release]; [super dealloc]; }
- (void)setNeedsDisplay { ++_changes; }
- (BOOL)contentsAreFlipped { return _flipped; }
- (void)renderInContext:(CGContextRef)ctx { [self _renderContentsInContext:ctx]; }
- (void)_renderContentsInContext:(CGContextRef)ctx {
    // No independent backing contents in this fixture.
    assert(cairo_status(ctx) == CAIRO_STATUS_SUCCESS);
}
@end
