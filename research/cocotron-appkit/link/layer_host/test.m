// SPDX-License-Identifier: Apache-2.0
#import "LayerHost.h"
#include <stdio.h>
#include <stdlib.h>

#ifndef TIROL_LAYER_TEST
@interface NSAutoreleasePool : NSObject
- (void)drain;
@end
typedef struct CGColorSpace *CGColorSpaceRef;
CGColorSpaceRef CGColorSpaceCreateDeviceRGB(void);
void CGColorSpaceRelease(CGColorSpaceRef);
CGContextRef CGBitmapContextCreate(void *, size_t, size_t, size_t, size_t, CGColorSpaceRef, uint32_t);
void CGContextSetRGBFillColor(CGContextRef, double, double, double, double);
void CGContextFillRect(CGContextRef, CGRect);
void CGContextRelease(CGContextRef);
#endif

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "failed line %d\n", __LINE__); abort(); } } while (0)
static int freed;
@interface Stripe : CALayer
@end
@implementation Stripe
- (void)dealloc { ++freed; [super dealloc]; }
- (void)renderInContext:(CGContextRef)ctx {
#ifdef TIROL_LAYER_TEST
    cairo_set_source_rgba(ctx, 1, 0, 0, 1);
    cairo_rectangle(ctx, 0, 0, 2, 1);
    cairo_fill(ctx);
#else
    CGContextSetRGBFillColor(ctx, 1, 0, 0, 1);
    CGContextFillRect(ctx, (CGRect){{0, 0}, {2, 1}});
#endif
}
@end

// Compare exact coverage in a fresh bitmap. -1 means no hosted pixels.
static void draw(CALayerHost *host, int row) {
    uint32_t pixels[4][4] = {0};
#ifdef TIROL_LAYER_TEST
    cairo_surface_t *surface = cairo_image_surface_create_for_data(
        (unsigned char *)pixels, CAIRO_FORMAT_ARGB32, 4, 4, 16);
    CGContextRef ctx = cairo_create(surface);
#else
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    CGContextRef ctx = CGBitmapContextCreate(pixels, 4, 4, 8, 16, rgb, 0x2002);
    CGColorSpaceRelease(rgb);
    CHECK(ctx);
    // Native bitmap y=0 starts at memory row 3. Match Cairo's row 0
    // before applying the independent parent-layer transform below.
    CGContextTranslateCTM(ctx, 0, 4);
    CGContextScaleCTM(ctx, 1, -1);
#endif
    // A parent's sublayer traversal supplies this transform, while a
    // direct renderInContext: starts in the receiver's own coordinates.
    if (host.geometryFlipped) {
        CGContextTranslateCTM(ctx, 0, 4);
        CGContextScaleCTM(ctx, 1, -1);
    }
    [host renderInContext:ctx];
#ifdef TIROL_LAYER_TEST
    CHECK(cairo_status(ctx) == CAIRO_STATUS_SUCCESS);
    cairo_destroy(ctx);
    cairo_surface_destroy(surface);
#else
    CGContextRelease(ctx);
#endif
    for (int y = 0; y < 4; ++y)
        for (int x = 0; x < 4; ++x)
            CHECK(pixels[y][x] == ((y == row && (x == 1 || x == 2)) ? 0xffff0000u : 0));
}

static Stripe *stripe(void) {
    Stripe *s = [Stripe new];
    s.bounds = (CGRect){{0, 0}, {2, 2}};
    s.frame = (CGRect){{1, 0}, {2, 2}};
    return s;
}

int main(void) {
    NSAutoreleasePool *pool = [NSAutoreleasePool new];
    CALayerHost *host = [CALayerHost layer];
    [host setName:@"Hosting layer"];
    host.bounds = (CGRect){{0, 0}, {4, 4}};
    host.frame = host.bounds;
    CHECK(host.contextId == 0);
    draw(host, -1);
    CAContext *a = [CAContext localContext];
    CAContext *b = [CAContext localContext];
    CHECK(a.contextId && b.contextId && a.contextId != b.contextId);
    uint32_t key = a.contextId;
    uint32_t missing = 1;
    while (missing == key || missing == b.contextId) ++missing;
    host.contextId = missing;
    CHECK(host.contextId == missing);
    draw(host, -1);
    host.contextId = key;
    host.preservesFlip = NO;
    draw(host, -1);
    Stripe *s = stripe();
    a.layer = s;
    [s release];
    CHECK(a.layer == s && freed == 0);
    draw(host, 0);
    host.preservesFlip = YES;
    draw(host, 0);
    host.preservesFlip = NO;
    host.geometryFlipped = YES;
    draw(host, 2);
    host.preservesFlip = YES;
    draw(host, 3);
    CALayerHost *copy = [[CALayerHost alloc] initWithLayer:host];
    CHECK(copy.contextId == key && copy.preservesFlip);
    [copy release];
    host.contextId = b.contextId;
    draw(host, -1);
    b.layer = host; // A graph cycle must terminate.
    draw(host, -1);
    CALayerHost *peer = [CALayerHost layer];
    peer.bounds = host.bounds;
    peer.frame = peer.bounds;
    CAContext *third = [CAContext localContext];
    peer.contextId = third.contextId;
    third.layer = host;
    b.layer = peer;
    draw(host, -1); // host -> b -> peer -> third -> host
    third.layer = nil;
    b.layer = nil;
    host.contextId = key;
    draw(host, 3); // The cycle did not leave the drawing guard latched.
    host.contextId = 0;
    draw(host, -1);
    host.contextId = key;
    Stripe *next = stripe();
    next.geometryFlipped = YES;
    a.layer = next;
    [next release];
    CHECK(freed == 1);
    draw(host, 2);
    [a invalidate];
    [a invalidate];
    CHECK(freed == 2 && a.contextId == key && !a.layer);
    a.layer = host;
    CHECK(!a.layer);
    draw(host, -1);
    NSAutoreleasePool *inner = [NSAutoreleasePool new];
    CAContext *c = [CAContext localContext];
    s = stripe();
    c.layer = s;
    [s release];
    host.contextId = c.contextId;
    draw(host, 3);
    [inner drain];
    CHECK(freed == 3);
    draw(host, -1);
    host.contextId = 0;
    draw(host, -1);
    [pool drain];
    puts("PASS local context pixels, flip, detach, cycle, replacement, invalidation, lifetime");
    return 0;
}
