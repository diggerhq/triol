// Tirol AppKit U10: NSAppearance, NSColor, NSFont and the fill target.
// Original. The palette below is Tirol's own; only the role names and their
// light/dark relationships follow the public AppKit interface.
#import "Appearance.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>

_Noreturn void U10Unsupported(const char *what) {
    fprintf(stderr, "T0 UNSUPPORTED 0 %s\n", what);
    exit(77);
}

NSAppearanceName const NSAppearanceNameAqua = @"NSAppearanceNameAqua";
NSAppearanceName const NSAppearanceNameDarkAqua = @"NSAppearanceNameDarkAqua";
NSAppearanceName const NSAppearanceNameVibrantLight = @"NSAppearanceNameVibrantLight";
NSAppearanceName const NSAppearanceNameVibrantDark = @"NSAppearanceNameVibrantDark";
NSAppearanceName const NSAppearanceNameAccessibilityHighContrastAqua =
    @"NSAppearanceNameAccessibilityHighContrastAqua";
NSAppearanceName const NSAppearanceNameAccessibilityHighContrastDarkAqua =
    @"NSAppearanceNameAccessibilityHighContrastDarkAqua";

// ---- Appearance ----------------------------------------------------------

enum { kAqua, kDark, kVLight, kVDark, kAppearances };
static NSAppearance *appearances[kAppearances];
static NSAppearance *systemAppearance;
static NSAppearance *drawingAppearance;

@implementation NSAppearance
- (id)initWithName:(NSAppearanceName)n dark:(BOOL)d vibrant:(BOOL)v {
    name = n;
    dark = d;
    vibrant = v;
    return self;
}
static NSAppearance *appearanceAt(int i) {
    if (!appearances[i]) {
        static NSString *const *names[] = {&NSAppearanceNameAqua, &NSAppearanceNameDarkAqua,
                                           &NSAppearanceNameVibrantLight, &NSAppearanceNameVibrantDark};
        appearances[i] = [[NSAppearance alloc] initWithName:*names[i]
                                                       dark:(i == kDark || i == kVDark)
                                                    vibrant:(i >= kVLight)];
    }
    return appearances[i];
}
+ (NSAppearance *)appearanceNamed:(NSAppearanceName)n {
    if ([n isEqualToString:NSAppearanceNameAqua]) return appearanceAt(kAqua);
    if ([n isEqualToString:NSAppearanceNameDarkAqua]) return appearanceAt(kDark);
    if ([n isEqualToString:NSAppearanceNameVibrantLight]) return appearanceAt(kVLight);
    if ([n isEqualToString:NSAppearanceNameVibrantDark]) return appearanceAt(kVDark);
    // High-contrast appearances come from the system setting only; a Mac
    // returns nil when an app asks for them by name.
    return nil;
}
+ (NSAppearance *)currentDrawingAppearance {
    if (drawingAppearance) return drawingAppearance;
    return U10SystemAppearance();
}
+ (NSAppearance *)currentAppearance { return [self currentDrawingAppearance]; }
+ (void)setCurrentAppearance:(NSAppearance *)a { drawingAppearance = a; }
- (NSAppearanceName)name { return name; }
- (BOOL)allowsVibrancy { return vibrant; }
- (BOOL)isDark { return dark; }
- (NSAppearanceName)bestMatchFromAppearancesWithNames:(NSArray *)names {
    NSUInteger n = [names count];
    for (NSUInteger i = 0; i < n; i++)
        if ([[names objectAtIndex:i] isEqualToString:name]) return [names objectAtIndex:i];
    // Same light/dark family (vibrant variants match their base and back).
    for (NSUInteger i = 0; i < n; i++) {
        NSAppearance *other = [NSAppearance appearanceNamed:[names objectAtIndex:i]];
        if (other && [other isDark] == dark) return [names objectAtIndex:i];
    }
    return nil;
}
@end

void U10SetSystemAppearance(NSAppearance *a) { systemAppearance = a; }
NSAppearance *U10SystemAppearance(void) {
    return systemAppearance ? systemAppearance : appearanceAt(kAqua);
}
BOOL U10AppearanceIsDark(NSAppearance *a) { return a && [a isDark]; }

// ---- Colors --------------------------------------------------------------

typedef struct {
    const char *role;
    float light[4];
    float dark[4];
} Role;

// Tirol's palette (sRGB, non-premultiplied). Chosen for the role contracts
// in roles.json: text roles keep their contrast order in both appearances,
// backgrounds invert, accents stay saturated.
static const Role roles[] = {
    {"labelColor", {0.08, 0.08, 0.10, 0.90}, {0.96, 0.96, 0.97, 0.90}},
    {"secondaryLabelColor", {0.08, 0.08, 0.10, 0.60}, {0.96, 0.96, 0.97, 0.58}},
    {"tertiaryLabelColor", {0.08, 0.08, 0.10, 0.34}, {0.96, 0.96, 0.97, 0.30}},
    {"quaternaryLabelColor", {0.08, 0.08, 0.10, 0.18}, {0.96, 0.96, 0.97, 0.14}},
    {"textColor", {0.04, 0.04, 0.05, 1.0}, {0.96, 0.96, 0.97, 1.0}},
    {"textBackgroundColor", {1.0, 1.0, 1.0, 1.0}, {0.12, 0.12, 0.13, 1.0}},
    {"placeholderTextColor", {0.08, 0.08, 0.10, 0.32}, {0.96, 0.96, 0.97, 0.28}},
    {"selectedTextColor", {0.04, 0.04, 0.05, 1.0}, {0.96, 0.96, 0.97, 1.0}},
    {"selectedTextBackgroundColor", {0.70, 0.82, 0.98, 1.0}, {0.20, 0.35, 0.60, 1.0}},
    {"windowBackgroundColor", {0.92, 0.92, 0.91, 1.0}, {0.17, 0.17, 0.18, 1.0}},
    {"underPageBackgroundColor", {0.62, 0.62, 0.63, 1.0}, {0.11, 0.11, 0.12, 1.0}},
    {"controlBackgroundColor", {1.0, 1.0, 1.0, 1.0}, {0.12, 0.12, 0.13, 1.0}},
    {"controlColor", {1.0, 1.0, 1.0, 1.0}, {1.0, 1.0, 1.0, 0.22}},
    {"controlTextColor", {0.08, 0.08, 0.10, 0.88}, {0.96, 0.96, 0.97, 0.88}},
    {"disabledControlTextColor", {0.08, 0.08, 0.10, 0.30}, {0.96, 0.96, 0.97, 0.28}},
    {"selectedContentBackgroundColor", {0.10, 0.42, 0.86, 1.0}, {0.05, 0.36, 0.78, 1.0}},
    {"unemphasizedSelectedContentBackgroundColor", {0.85, 0.85, 0.85, 1.0}, {0.27, 0.27, 0.28, 1.0}},
    {"separatorColor", {0.0, 0.0, 0.0, 0.14}, {1.0, 1.0, 1.0, 0.16}},
    {"gridColor", {0.87, 0.87, 0.87, 1.0}, {0.26, 0.26, 0.27, 1.0}},
    {"linkColor", {0.02, 0.36, 0.82, 1.0}, {0.36, 0.64, 1.0, 1.0}},
    {"controlAccentColor", {0.03, 0.42, 0.88, 1.0}, {0.14, 0.54, 1.0, 1.0}},
    {"headerTextColor", {0.06, 0.06, 0.08, 1.0}, {0.97, 0.97, 0.98, 1.0}},
    {"windowFrameTextColor", {0.08, 0.08, 0.10, 0.90}, {0.96, 0.96, 0.97, 0.90}},
    {"findHighlightColor", {1.0, 0.86, 0.10, 1.0}, {1.0, 0.86, 0.10, 1.0}},
    {"systemRedColor", {0.90, 0.20, 0.18, 1.0}, {1.0, 0.33, 0.30, 1.0}},
    {"systemGreenColor", {0.16, 0.66, 0.26, 1.0}, {0.24, 0.80, 0.36, 1.0}},
    {"systemBlueColor", {0.03, 0.42, 0.88, 1.0}, {0.14, 0.54, 1.0, 1.0}},
    {"systemOrangeColor", {0.95, 0.55, 0.05, 1.0}, {1.0, 0.64, 0.14, 1.0}},
    {"systemYellowColor", {0.92, 0.76, 0.02, 1.0}, {1.0, 0.84, 0.12, 1.0}},
    {"systemPurpleColor", {0.62, 0.28, 0.80, 1.0}, {0.74, 0.42, 0.92, 1.0}},
    {"systemPinkColor", {0.94, 0.20, 0.42, 1.0}, {1.0, 0.32, 0.52, 1.0}},
    {"systemGrayColor", {0.55, 0.55, 0.58, 1.0}, {0.58, 0.58, 0.61, 1.0}},
};
enum { kRoles = sizeof roles / sizeof roles[0] };

@interface U10RGBColor : NSColor {
@public
    CGFloat c[4];
    NSString *fixedName;
}
@end
@interface U10DynamicColor : NSColor {
@public
    int role;
    CGFloat alphaScale;
    NSString *roleName;
}
@end

static NSColor *rgb(CGFloat r, CGFloat g, CGFloat b, CGFloat a) {
    U10RGBColor *col = [U10RGBColor alloc];
    col->c[0] = r < 0 ? 0 : r > 1 ? 1 : r;
    col->c[1] = g < 0 ? 0 : g > 1 ? 1 : g;
    col->c[2] = b < 0 ? 0 : b > 1 ? 1 : b;
    col->c[3] = a < 0 ? 0 : a > 1 ? 1 : a;
    return [col autorelease];
}

static NSColor *dynamicRoles[kRoles];
static NSColor *roleColor(int i) {
    if (!dynamicRoles[i]) {
        U10DynamicColor *d = [U10DynamicColor alloc];
        d->role = i;
        d->alphaScale = 1;
        d->roleName = [NSString stringWithUTF8String:roles[i].role];
        dynamicRoles[i] = d;
    }
    return dynamicRoles[i];
}
static int roleIndex(const char *name) {
    for (int i = 0; i < kRoles; i++)
        if (strcmp(roles[i].role, name) == 0) return i;
    return -1;
}
#define ROLE(sel)                                                   \
    +(NSColor *)sel {                                               \
        static int i = -2;                                          \
        if (i == -2) i = roleIndex(#sel);                           \
        return roleColor(i);                                        \
    }

static NSColor *currentFill;

void U10ResolveColor(NSColor *col, NSAppearance *a, CGFloat out[4]) {
    if (!a) a = [NSAppearance currentDrawingAppearance];
    if ([col class] == [U10DynamicColor class]) {
        U10DynamicColor *d = (U10DynamicColor *)col;
        const float *v = U10AppearanceIsDark(a) ? roles[d->role].dark : roles[d->role].light;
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
+ (NSColor *)colorWithRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a {
    return rgb(r, g, b, a);
}
// Calibrated (generic RGB) is treated as sRGB in this slice; see README.
+ (NSColor *)colorWithCalibratedRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a {
    return rgb(r, g, b, a);
}
+ (NSColor *)colorWithWhite:(CGFloat)w alpha:(CGFloat)a { return rgb(w, w, w, a); }
+ (NSColor *)colorWithCalibratedWhite:(CGFloat)w alpha:(CGFloat)a { return rgb(w, w, w, a); }
+ (NSColor *)colorWithCatalogName:(NSString *)catalog colorName:(NSString *)n {
    if (![catalog isEqualToString:@"System"]) return nil;
    int i = roleIndex([n UTF8String]);
    return i < 0 ? nil : roleColor(i);
}
+ (NSColor *)blackColor { return rgb(0, 0, 0, 1); }
+ (NSColor *)whiteColor { return rgb(1, 1, 1, 1); }
+ (NSColor *)clearColor { return rgb(0, 0, 0, 0); }
+ (NSColor *)grayColor { return rgb(0.5, 0.5, 0.5, 1); }
+ (NSColor *)redColor { return rgb(1, 0, 0, 1); }
+ (NSColor *)greenColor { return rgb(0, 1, 0, 1); }
+ (NSColor *)blueColor { return rgb(0, 0, 1, 1); }
ROLE(labelColor)
ROLE(secondaryLabelColor)
ROLE(tertiaryLabelColor)
ROLE(quaternaryLabelColor)
ROLE(textColor)
ROLE(textBackgroundColor)
ROLE(placeholderTextColor)
ROLE(selectedTextColor)
ROLE(selectedTextBackgroundColor)
ROLE(windowBackgroundColor)
ROLE(underPageBackgroundColor)
ROLE(controlBackgroundColor)
ROLE(controlColor)
ROLE(controlTextColor)
ROLE(disabledControlTextColor)
ROLE(selectedContentBackgroundColor)
ROLE(unemphasizedSelectedContentBackgroundColor)
ROLE(separatorColor)
ROLE(gridColor)
ROLE(linkColor)
ROLE(controlAccentColor)
ROLE(headerTextColor)
ROLE(windowFrameTextColor)
ROLE(findHighlightColor)
ROLE(systemRedColor)
ROLE(systemGreenColor)
ROLE(systemBlueColor)
ROLE(systemOrangeColor)
ROLE(systemYellowColor)
ROLE(systemPurpleColor)
ROLE(systemPinkColor)
ROLE(systemGrayColor)
- (NSString *)catalogNameComponent { U10Unsupported("nscolor_catalog_of_rgb"); }
- (NSString *)colorNameComponent { U10Unsupported("nscolor_name_of_rgb"); }
- (CGFloat)redComponent { U10Unsupported("nscolor_abstract"); }
- (CGFloat)greenComponent { U10Unsupported("nscolor_abstract"); }
- (CGFloat)blueComponent { U10Unsupported("nscolor_abstract"); }
- (CGFloat)alphaComponent { U10Unsupported("nscolor_abstract"); }
- (void)getRed:(CGFloat *)r green:(CGFloat *)g blue:(CGFloat *)b alpha:(CGFloat *)a {
    *r = [self redComponent];
    *g = [self greenComponent];
    *b = [self blueComponent];
    *a = [self alphaComponent];
}
- (NSColor *)colorWithAlphaComponent:(CGFloat)a { (void)a; U10Unsupported("nscolor_abstract"); }
- (NSColor *)blendedColorWithFraction:(CGFloat)f ofColor:(NSColor *)o {
    CGFloat x[4], y[4];
    U10ResolveColor(self, nil, x);
    U10ResolveColor(o, nil, y);
    if (f < 0) f = 0;
    if (f > 1) f = 1;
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

@implementation U10RGBColor
- (CGFloat)redComponent { return c[0]; }
- (CGFloat)greenComponent { return c[1]; }
- (CGFloat)blueComponent { return c[2]; }
- (CGFloat)alphaComponent { return c[3]; }
- (NSColor *)colorWithAlphaComponent:(CGFloat)a { return rgb(c[0], c[1], c[2], a); }
- (BOOL)isEqual:(id)o {
    if (!o || [o class] != [U10RGBColor class]) return NO;
    U10RGBColor *x = o;
    return x->c[0] == c[0] && x->c[1] == c[1] && x->c[2] == c[2] && x->c[3] == c[3];
}
@end

@implementation U10DynamicColor
- (NSString *)catalogNameComponent { return @"System"; }
- (NSString *)colorNameComponent { return roleName; }
// A Mac raises here for a catalog color; the app must convert first.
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
    d->role = role;
    d->roleName = roleName;
    // Relative to the role's own alpha in each appearance.
    d->alphaScale = a;
    return [d autorelease];
}
@end


// ---- Fill target ---------------------------------------------------------

static NSBitmapImageRep *target;
static CGFloat targetScale = 1;

void U10SetDrawingTarget(NSBitmapImageRep *t, CGFloat scale) {
    target = t;
    targetScale = scale > 0 ? scale : 1;
}

void U10BlendPixel(unsigned char *p, const CGFloat src[4]);
void U10BlendPixel(unsigned char *p, const CGFloat s[4]) {
    CGFloat sa = s[3], da = p[3] / 255.0;
    CGFloat oa = sa + da * (1 - sa);
    for (int k = 0; k < 3; k++) {
        CGFloat d = p[k] / 255.0;
        CGFloat o = oa > 0 ? (s[k] * sa + d * da * (1 - sa)) / oa : 0;
        p[k] = (unsigned char)lround(o * 255);
    }
    p[3] = (unsigned char)lround(oa * 255);
}

// Pixel span of a rect in the target, clipped. Returns NO when empty.
BOOL U10TargetSpan(NSRect r, long span[4], CGFloat *scale);
BOOL U10TargetSpan(NSRect r, long span[4], CGFloat *scale) {
    if (!target) U10Unsupported("draw_without_context");
    CGFloat s = targetScale;
    long x0 = lround(r.origin.x * s), y0 = lround(r.origin.y * s);
    long x1 = lround((r.origin.x + r.size.width) * s), y1 = lround((r.origin.y + r.size.height) * s);
    long w = [target pixelsWide], h = [target pixelsHigh];
    span[0] = x0 < 0 ? 0 : x0;
    span[1] = y0 < 0 ? 0 : y0;
    span[2] = x1 > w ? w : x1;
    span[3] = y1 > h ? h : y1;
    if (scale) *scale = s;
    return span[0] < span[2] && span[1] < span[3];
}
unsigned char *U10TargetPixel(long x, long y);
unsigned char *U10TargetPixel(long x, long y) {
    return [target bitmapData] + y * [target bytesPerRow] + x * 4;
}

void NSRectFill(NSRect r) {
    long s[4];
    if (!U10TargetSpan(r, s, NULL)) return;
    CGFloat c[4] = {0, 0, 0, 1};
    if (currentFill) U10ResolveColor(currentFill, nil, c);
    for (long y = s[1]; y < s[3]; y++)
        for (long x = s[0]; x < s[2]; x++) U10BlendPixel(U10TargetPixel(x, y), c);
}

// ---- Fonts ---------------------------------------------------------------

const NSFontWeight NSFontWeightRegular = 0.0;
const NSFontWeight NSFontWeightMedium = 0.23;
const NSFontWeight NSFontWeightSemibold = 0.3;
const NSFontWeight NSFontWeightBold = 0.4;

// Tirol's own family names. Glyph outlines and text layout are not in this
// slice; metrics are proportional placeholders.
@implementation NSFont
static NSFont *makeFont(NSString *n, CGFloat size, NSFontWeight w, BOOL fixed) {
    if (size <= 0) size = 13;
    NSFont *f = [NSFont alloc];
    f->fontName = n;
    f->pointSize = size;
    f->weight = w;
    f->fixedPitch = fixed;
    return [f autorelease];
}
+ (NSFont *)systemFontOfSize:(CGFloat)s { return makeFont(@".TirolSystemUI", s, NSFontWeightRegular, NO); }
+ (NSFont *)boldSystemFontOfSize:(CGFloat)s { return makeFont(@".TirolSystemUI-Bold", s, NSFontWeightBold, NO); }
+ (NSFont *)systemFontOfSize:(CGFloat)s weight:(NSFontWeight)w {
    return makeFont(w >= NSFontWeightSemibold ? @".TirolSystemUI-Bold" : @".TirolSystemUI", s, w, NO);
}
+ (NSFont *)monospacedSystemFontOfSize:(CGFloat)s weight:(NSFontWeight)w {
    return makeFont(@".TirolSystemUIMono", s, w, YES);
}
+ (NSFont *)userFontOfSize:(CGFloat)s { return makeFont(@"TirolSans", s, NSFontWeightRegular, NO); }
+ (NSFont *)labelFontOfSize:(CGFloat)s { return [self systemFontOfSize:s]; }
+ (NSFont *)fontWithName:(NSString *)n size:(CGFloat)s {
    if ([n isEqualToString:@"TirolSans"] || [n isEqualToString:@".TirolSystemUI"])
        return makeFont(n, s, NSFontWeightRegular, NO);
    if ([n isEqualToString:@".TirolSystemUI-Bold"]) return makeFont(n, s, NSFontWeightBold, NO);
    if ([n isEqualToString:@"TirolMono"] || [n isEqualToString:@".TirolSystemUIMono"])
        return makeFont(n, s, NSFontWeightRegular, YES);
    return nil; // unknown family: a Mac also returns nil
}
+ (CGFloat)systemFontSize { return 13; }
+ (CGFloat)smallSystemFontSize { return 11; }
+ (CGFloat)labelFontSize { return 10; }
- (NSString *)fontName { return fontName; }
- (CGFloat)pointSize { return pointSize; }
- (BOOL)isFixedPitch { return fixedPitch; }
- (CGFloat)ascender { return pointSize * 0.95; }
- (CGFloat)descender { return -pointSize * 0.24; }
- (CGFloat)capHeight { return pointSize * 0.70; }
- (CGFloat)xHeight { return pointSize * 0.52; }
- (CGFloat)leading { return 0; }
@end
