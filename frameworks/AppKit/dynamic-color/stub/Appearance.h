// Stub of U10's appearance interface, pinned to worker/U10 be094f3
// (frameworks/AppKit/appearance/Appearance.h). Only the subset U10-3 uses;
// every declaration here is identical to that commit. Replaced by the real
// U10 module when it lands (check.sh then also builds against it).
#import <Foundation/Foundation.h>

typedef NSString *NSAppearanceName;
extern NSAppearanceName const NSAppearanceNameAqua;
extern NSAppearanceName const NSAppearanceNameDarkAqua;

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
@end

void U10SetSystemAppearance(NSAppearance *a);
NSAppearance *U10SystemAppearance(void);
BOOL U10AppearanceIsDark(NSAppearance *a);

@interface NSColor : NSObject
+ (NSColor *)colorWithSRGBRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a;
+ (NSColor *)colorWithWhite:(CGFloat)w alpha:(CGFloat)a;
+ (NSColor *)labelColor;
+ (NSColor *)windowBackgroundColor;
- (NSString *)catalogNameComponent;
- (NSString *)colorNameComponent;
- (CGFloat)redComponent;
- (CGFloat)greenComponent;
- (CGFloat)blueComponent;
- (CGFloat)alphaComponent;
- (NSColor *)colorWithAlphaComponent:(CGFloat)a;
- (NSColor *)blendedColorWithFraction:(CGFloat)f ofColor:(NSColor *)c;
- (void)set;
- (void)setFill;
- (void)setStroke;
@end

void U10ResolveColor(NSColor *c, NSAppearance *a, CGFloat rgba[4]);
NSColor *U10ResolvedColor(NSColor *c, NSAppearance *a);

_Noreturn void U10Unsupported(const char *what);
