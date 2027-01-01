// Stub of U10's appearance behaviour at worker/U10 be094f3, original and
// minimal: two appearances, a system fallback for the drawing appearance,
// sRGB colors, two semantic roles (class U10DynamicColor, as in U10) and
// the fill color. Values are arbitrary test values, not a palette.
#import "Appearance.h"
#include <stdio.h>
#include <stdlib.h>

_Noreturn void U10Unsupported(const char *what) {
    fprintf(stderr, "T0 UNSUPPORTED 0 %s\n", what);
    exit(77);
}

NSAppearanceName const NSAppearanceNameAqua = @"NSAppearanceNameAqua";
NSAppearanceName const NSAppearanceNameDarkAqua = @"NSAppearanceNameDarkAqua";

static NSAppearance *aqua, *darkAqua, *systemAppearance, *drawingAppearance;

@implementation NSAppearance
+ (NSAppearance *)appearanceNamed:(NSAppearanceName)n {
    BOOL d = [n isEqualToString:NSAppearanceNameDarkAqua];
    if (!d && ![n isEqualToString:NSAppearanceNameAqua]) return nil;
    NSAppearance **slot = d ? &darkAqua : &aqua;
    if (!*slot) {
        *slot = [NSAppearance alloc];
        (*slot)->name = d ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua;
        (*slot)->dark = d;
    }
    return *slot;
}
+ (NSAppearance *)currentDrawingAppearance {
    return drawingAppearance ? drawingAppearance : U10SystemAppearance();
}
+ (NSAppearance *)currentAppearance { return [self currentDrawingAppearance]; }
+ (void)setCurrentAppearance:(NSAppearance *)a { drawingAppearance = a; }
- (NSAppearanceName)name { return name; }
- (BOOL)isDark { return dark; }
@end

void U10SetSystemAppearance(NSAppearance *a) { systemAppearance = a; }
NSAppearance *U10SystemAppearance(void) {
    return systemAppearance ? systemAppearance : [NSAppearance appearanceNamed:NSAppearanceNameAqua];
}
BOOL U10AppearanceIsDark(NSAppearance *a) { return a && [a isDark]; }

@interface U10RGBColor : NSColor {
@public
    CGFloat c[4];
}
@end
@interface U10DynamicColor : NSColor {
@public
    const CGFloat *light, *darkv;
    CGFloat alphaScale;
}
@end

static NSColor *rgb(CGFloat r, CGFloat g, CGFloat b, CGFloat a) {
    U10RGBColor *col = [U10RGBColor alloc];
    col->c[0] = r;
    col->c[1] = g;
    col->c[2] = b;
    col->c[3] = a;
    return [col autorelease];
}
static NSColor *role(const CGFloat *l, const CGFloat *d) {
    U10DynamicColor *x = [U10DynamicColor alloc];
    x->light = l;
    x->darkv = d;
    x->alphaScale = 1;
    return x;
}
static const CGFloat labelL[4] = {0.1, 0.1, 0.1, 0.9}, labelD[4] = {0.9, 0.9, 0.9, 0.9};
static const CGFloat windowL[4] = {0.9, 0.9, 0.9, 1}, windowD[4] = {0.2, 0.2, 0.2, 1};
static NSColor *currentFill;

void U10ResolveColor(NSColor *col, NSAppearance *a, CGFloat out[4]) {
    if (!a) a = [NSAppearance currentDrawingAppearance];
    if ([col class] == [U10DynamicColor class]) {
        U10DynamicColor *d = (U10DynamicColor *)col;
        const CGFloat *v = U10AppearanceIsDark(a) ? d->darkv : d->light;
        for (int k = 0; k < 4; k++) out[k] = v[k];
        out[3] *= d->alphaScale;
        return;
    }
    U10RGBColor *r = (U10RGBColor *)col;
    for (int k = 0; k < 4; k++) out[k] = r->c[k];
}
NSColor *U10ResolvedColor(NSColor *col, NSAppearance *a) {
    CGFloat v[4];
    U10ResolveColor(col, a, v);
    return rgb(v[0], v[1], v[2], v[3]);
}

@implementation NSColor
+ (NSColor *)colorWithSRGBRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a {
    return rgb(r, g, b, a);
}
+ (NSColor *)colorWithWhite:(CGFloat)w alpha:(CGFloat)a { return rgb(w, w, w, a); }
+ (NSColor *)labelColor {
    static NSColor *c;
    return c ? c : (c = role(labelL, labelD));
}
+ (NSColor *)windowBackgroundColor {
    static NSColor *c;
    return c ? c : (c = role(windowL, windowD));
}
- (NSString *)catalogNameComponent { U10Unsupported("nscolor_catalog_of_rgb"); }
- (NSString *)colorNameComponent { U10Unsupported("nscolor_name_of_rgb"); }
- (CGFloat)redComponent { U10Unsupported("nscolor_abstract"); }
- (CGFloat)greenComponent { U10Unsupported("nscolor_abstract"); }
- (CGFloat)blueComponent { U10Unsupported("nscolor_abstract"); }
- (CGFloat)alphaComponent { U10Unsupported("nscolor_abstract"); }
- (NSColor *)colorWithAlphaComponent:(CGFloat)a { (void)a; U10Unsupported("nscolor_abstract"); }
- (NSColor *)blendedColorWithFraction:(CGFloat)f ofColor:(NSColor *)o {
    CGFloat x[4], y[4];
    U10ResolveColor(self, nil, x);
    U10ResolveColor(o, nil, y);
    return rgb(x[0] + (y[0] - x[0]) * f, x[1] + (y[1] - x[1]) * f, x[2] + (y[2] - x[2]) * f,
               x[3] + (y[3] - x[3]) * f);
}
- (void)set { [self setFill]; }
- (void)setFill {
    [self retain];
    if (currentFill) [currentFill release];
    currentFill = self;
}
- (void)setStroke { U10Unsupported("nscolor_set_stroke"); }
@end

// Stub-only probe (not in U10): the color last set for filling.
NSColor *U103StubCurrentFill(void);
NSColor *U103StubCurrentFill(void) { return currentFill; }

@implementation U10RGBColor
- (CGFloat)redComponent { return c[0]; }
- (CGFloat)greenComponent { return c[1]; }
- (CGFloat)blueComponent { return c[2]; }
- (CGFloat)alphaComponent { return c[3]; }
- (NSColor *)colorWithAlphaComponent:(CGFloat)a { return rgb(c[0], c[1], c[2], a); }
@end

@implementation U10DynamicColor
- (CGFloat)redComponent { U10Unsupported("nscolor_components_of_dynamic"); }
- (CGFloat)greenComponent { U10Unsupported("nscolor_components_of_dynamic"); }
- (CGFloat)blueComponent { U10Unsupported("nscolor_components_of_dynamic"); }
- (CGFloat)alphaComponent {
    CGFloat v[4];
    U10ResolveColor(self, nil, v);
    return v[3];
}
- (NSColor *)colorWithAlphaComponent:(CGFloat)a {
    U10DynamicColor *d = [U10DynamicColor alloc];
    d->light = light;
    d->darkv = darkv;
    d->alphaScale = a;
    return [d autorelease];
}
@end
