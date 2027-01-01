// Tirol AppKit U10: appearance, colors, fonts and images. Original code
// written from public interface facts (class and selector names). No SDK
// headers, no Apple artwork or palette values.
#import <Foundation/Foundation.h>

// ---- Appearance ----------------------------------------------------------

typedef NSString *NSAppearanceName;
extern NSAppearanceName const NSAppearanceNameAqua;
extern NSAppearanceName const NSAppearanceNameDarkAqua;
extern NSAppearanceName const NSAppearanceNameVibrantLight;
extern NSAppearanceName const NSAppearanceNameVibrantDark;
extern NSAppearanceName const NSAppearanceNameAccessibilityHighContrastAqua;
extern NSAppearanceName const NSAppearanceNameAccessibilityHighContrastDarkAqua;

@interface NSAppearance : NSObject {
    NSAppearanceName name;
    BOOL dark;
    BOOL vibrant;
}
+ (NSAppearance *)appearanceNamed:(NSAppearanceName)name;
+ (NSAppearance *)currentAppearance;            // deprecated alias of the drawing appearance
+ (void)setCurrentAppearance:(NSAppearance *)a;  // nil restores the system appearance
+ (NSAppearance *)currentDrawingAppearance;
- (NSAppearanceName)name;
- (BOOL)allowsVibrancy;
- (NSAppearanceName)bestMatchFromAppearancesWithNames:(NSArray *)names;
@end

// Host hooks (not Apple API). The window server or NSApplication owner sets
// the system-wide choice; views set the drawing appearance around drawRect:.
void U10SetSystemAppearance(NSAppearance *a);
NSAppearance *U10SystemAppearance(void);
BOOL U10AppearanceIsDark(NSAppearance *a);

// ---- Colors --------------------------------------------------------------

@interface NSColor : NSObject
+ (NSColor *)colorWithSRGBRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a;
+ (NSColor *)colorWithRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a;
+ (NSColor *)colorWithCalibratedRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a;
+ (NSColor *)colorWithWhite:(CGFloat)w alpha:(CGFloat)a;
+ (NSColor *)colorWithCalibratedWhite:(CGFloat)w alpha:(CGFloat)a;
+ (NSColor *)colorWithCatalogName:(NSString *)catalog colorName:(NSString *)role;

+ (NSColor *)blackColor;
+ (NSColor *)whiteColor;
+ (NSColor *)clearColor;
+ (NSColor *)grayColor;
+ (NSColor *)redColor;
+ (NSColor *)greenColor;
+ (NSColor *)blueColor;

// Semantic roles; each resolves against the current drawing appearance.
+ (NSColor *)labelColor;
+ (NSColor *)secondaryLabelColor;
+ (NSColor *)tertiaryLabelColor;
+ (NSColor *)quaternaryLabelColor;
+ (NSColor *)textColor;
+ (NSColor *)textBackgroundColor;
+ (NSColor *)placeholderTextColor;
+ (NSColor *)selectedTextColor;
+ (NSColor *)selectedTextBackgroundColor;
+ (NSColor *)windowBackgroundColor;
+ (NSColor *)underPageBackgroundColor;
+ (NSColor *)controlBackgroundColor;
+ (NSColor *)controlColor;
+ (NSColor *)controlTextColor;
+ (NSColor *)disabledControlTextColor;
+ (NSColor *)selectedContentBackgroundColor;
+ (NSColor *)unemphasizedSelectedContentBackgroundColor;
+ (NSColor *)separatorColor;
+ (NSColor *)gridColor;
+ (NSColor *)linkColor;
+ (NSColor *)controlAccentColor;
+ (NSColor *)headerTextColor;
+ (NSColor *)windowFrameTextColor;
+ (NSColor *)findHighlightColor;
+ (NSColor *)systemRedColor;
+ (NSColor *)systemGreenColor;
+ (NSColor *)systemBlueColor;
+ (NSColor *)systemOrangeColor;
+ (NSColor *)systemYellowColor;
+ (NSColor *)systemPurpleColor;
+ (NSColor *)systemPinkColor;
+ (NSColor *)systemGrayColor;

- (NSString *)catalogNameComponent;  // "System" for semantic roles
- (NSString *)colorNameComponent;    // role name, e.g. "labelColor"
// Component accessors need a resolved color; on a dynamic role they trap
// (Apple raises). Resolve with -colorUsingColorSpaceName: style call below.
- (CGFloat)redComponent;
- (CGFloat)greenComponent;
- (CGFloat)blueComponent;
- (CGFloat)alphaComponent;
- (void)getRed:(CGFloat *)r green:(CGFloat *)g blue:(CGFloat *)b alpha:(CGFloat *)a;
- (NSColor *)colorWithAlphaComponent:(CGFloat)a;
- (NSColor *)blendedColorWithFraction:(CGFloat)f ofColor:(NSColor *)c;
- (void)set;
- (void)setFill;
- (void)setStroke;
@end

// Resolve any color (dynamic or not) for an appearance into sRGB floats.
void U10ResolveColor(NSColor *c, NSAppearance *a, CGFloat rgba[4]);
NSColor *U10ResolvedColor(NSColor *c, NSAppearance *a);

// ---- Fonts ---------------------------------------------------------------

typedef CGFloat NSFontWeight;
extern const NSFontWeight NSFontWeightRegular;
extern const NSFontWeight NSFontWeightMedium;
extern const NSFontWeight NSFontWeightSemibold;
extern const NSFontWeight NSFontWeightBold;

@interface NSFont : NSObject {
    NSString *fontName;
    CGFloat pointSize;
    NSFontWeight weight;
    BOOL fixedPitch;
}
+ (NSFont *)systemFontOfSize:(CGFloat)size;
+ (NSFont *)boldSystemFontOfSize:(CGFloat)size;
+ (NSFont *)systemFontOfSize:(CGFloat)size weight:(NSFontWeight)w;
+ (NSFont *)monospacedSystemFontOfSize:(CGFloat)size weight:(NSFontWeight)w;
+ (NSFont *)userFontOfSize:(CGFloat)size;
+ (NSFont *)labelFontOfSize:(CGFloat)size;
+ (NSFont *)fontWithName:(NSString *)name size:(CGFloat)size;
+ (CGFloat)systemFontSize;
+ (CGFloat)smallSystemFontSize;
+ (CGFloat)labelFontSize;
- (NSString *)fontName;
- (CGFloat)pointSize;
- (BOOL)isFixedPitch;
- (CGFloat)ascender;
- (CGFloat)descender;
- (CGFloat)capHeight;
- (CGFloat)xHeight;
- (CGFloat)leading;
@end

// ---- Images --------------------------------------------------------------

@interface NSImageRep : NSObject {
    NSSize size;
    NSInteger pixelsWide, pixelsHigh;
}
- (NSSize)size;
- (void)setSize:(NSSize)s;
- (NSInteger)pixelsWide;
- (NSInteger)pixelsHigh;
@end

// 8-bit non-premultiplied RGBA, row 0 at the top.
@interface NSBitmapImageRep : NSImageRep {
    unsigned char *data;
}
- (id)initWithPixelsWide:(NSInteger)w pixelsHigh:(NSInteger)h;
- (unsigned char *)bitmapData;
- (NSInteger)bytesPerRow;
- (NSInteger)samplesPerPixel;
- (NSColor *)colorAtX:(NSInteger)x y:(NSInteger)y;
@end

@interface NSImage : NSObject {
    NSSize size;
    NSImageRep **reps;
    NSUInteger repCount;
    BOOL isTemplate;
    NSString *name;
    NSString *accessibilityDescription;
}
+ (NSImage *)imageNamed:(NSString *)name;
+ (NSImage *)imageWithSystemSymbolName:(NSString *)symbol accessibilityDescription:(NSString *)d;
- (id)initWithSize:(NSSize)s;
- (id)initWithContentsOfFile:(NSString *)path;
- (NSSize)size;
- (void)setSize:(NSSize)s;
- (void)addRepresentation:(NSImageRep *)rep;
- (NSArray *)representations;
- (BOOL)isTemplate;
- (void)setTemplate:(BOOL)t;
- (NSString *)name;
- (BOOL)setName:(NSString *)n;
- (NSString *)accessibilityDescription;
- (NSImageRep *)bestRepresentationForScale:(CGFloat)scale;
// Draws the raw pixels (templates are not tinted, as on the Mac).
- (void)drawInRect:(NSRect)r;
@end

// Host hooks (not Apple API).
// Drawing target: a bitmap and its backing scale (pixels per point). The
// view or graphics-context owner sets it around drawing; y grows downwards.
void U10SetDrawingTarget(NSBitmapImageRep *target, CGFloat scale);
// Fills r with the color set by -[NSColor set], resolved for the drawing appearance.
void NSRectFill(NSRect r);
// Draws an image, tinting template images with `tint` (resolved for the
// drawing appearance). Controls (U03) call this for their template content.
void U10DrawImageTinted(NSImage *img, NSRect r, NSColor *tint);

// PNG decoder used by NSImage (non-interlaced, 8-bit or less).
NSBitmapImageRep *U10DecodePNG(const unsigned char *bytes, size_t n);

// Traps an unimplemented entry point: prints `T0 UNSUPPORTED 0 <what>` on
// stderr and exits 77 (the runtime maps this to the kernel record).
_Noreturn void U10Unsupported(const char *what);
