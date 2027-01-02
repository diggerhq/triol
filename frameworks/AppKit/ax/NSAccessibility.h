// Tirol AppKit accessibility (U11): the NSAccessibility protocol subset on
// views, controls and windows. Original code, Apache-2.0.
//
// Host contract (what this file needs from U01/U03 views; see README.md):
//   NSView     -subviews -superview -window -frame -isFlipped -isHidden
//   NSControl  -isEnabled -stringValue -performClick:
//   NSButton   -title -state            NSTextField -isEditable -isBezeled
//   NSProgressIndicator -doubleValue -minValue -maxValue -isIndeterminate
//   NSWindow   -contentView -title -frame -contentRectForFrameRect:
//              -isKeyWindow -firstResponder -isVisible
//   every view's and window's -dealloc calls TirolAccessibilityForget(self).
//   optional   -tirolAccessibilityRole (NSString *) overrides the class default,
//              e.g. a switch-type NSButton answers AXCheckBox.
#ifndef TIROL_NSACCESSIBILITY_H
#define TIROL_NSACCESSIBILITY_H
#import <AppKit/AppKit.h>

typedef NSString *NSAccessibilityRole;
typedef NSString *NSAccessibilitySubrole;

// Role and subrole names (public AX attribute vocabulary). Interned; never nil.
NSString *TirolAXName(const char *utf8);
#define NSAccessibilityApplicationRole TirolAXName("AXApplication")
#define NSAccessibilityWindowRole TirolAXName("AXWindow")
#define NSAccessibilityGroupRole TirolAXName("AXGroup")
#define NSAccessibilityButtonRole TirolAXName("AXButton")
#define NSAccessibilityCheckBoxRole TirolAXName("AXCheckBox")
#define NSAccessibilityStaticTextRole TirolAXName("AXStaticText")
#define NSAccessibilityTextFieldRole TirolAXName("AXTextField")
#define NSAccessibilityProgressIndicatorRole TirolAXName("AXProgressIndicator")
#define NSAccessibilityUnknownRole TirolAXName("AXUnknown")
#define NSAccessibilityCloseButtonSubrole TirolAXName("AXCloseButton")
#define NSAccessibilityMinimizeButtonSubrole TirolAXName("AXMinimizeButton")
#define NSAccessibilityZoomButtonSubrole TirolAXName("AXZoomButton")
#define NSAccessibilityStandardWindowSubrole TirolAXName("AXStandardWindow")

// The accessibility surface every element answers. Frames are Cocoa screen
// coordinates (bottom-left origin); the AX client API flips them.
@protocol NSAccessibility
- (NSAccessibilityRole)accessibilityRole;
- (NSAccessibilitySubrole)accessibilitySubrole;
- (NSString *)accessibilityTitle;
- (NSString *)accessibilityLabel;
- (id)accessibilityValue;
- (NSString *)accessibilityIdentifier;
- (id)accessibilityParent;
- (NSArray *)accessibilityChildren;
- (NSRect)accessibilityFrame;
- (BOOL)isAccessibilityElement;
- (BOOL)isAccessibilityEnabled;
- (BOOL)isAccessibilityFocused;
- (BOOL)accessibilityPerformPress; // NO when the element has no press action
@end

// Setters; an explicit value wins over the class default. nil restores it.
@protocol TirolAccessibilityOverrides
- (void)setAccessibilityRole:(NSAccessibilityRole)r;
- (void)setAccessibilityLabel:(NSString *)s;
- (void)setAccessibilityTitle:(NSString *)s;
- (void)setAccessibilityIdentifier:(NSString *)s;
- (void)setAccessibilityElement:(BOOL)yes;
@end

@interface NSView (NSAccessibility) <NSAccessibility, TirolAccessibilityOverrides>
@end
@interface NSWindow (NSAccessibility) <NSAccessibility, TirolAccessibilityOverrides>
@end

// A free-standing element (window chrome, custom elements).
@interface NSAccessibilityElement : NSObject <NSAccessibility, TirolAccessibilityOverrides> {
    id parent;      // not retained: parents outlive their elements
    NSString *role, *subrole, *title, *label, *ident;
    id value;
    NSRect frame;
    BOOL enabled;
}
+ (id)elementWithRole:(NSAccessibilityRole)r frame:(NSRect)f parent:(id)p;
- (void)setAccessibilitySubrole:(NSAccessibilitySubrole)s;
- (void)setAccessibilityValue:(id)v;
- (void)setAccessibilityFrame:(NSRect)f;
@end

// Must run in every view's and window's -dealloc: drops overrides and makes
// AX elements that point at the object report kAXErrorInvalidUIElement.
void TirolAccessibilityForget(id obj);
// Generation of a live object as the AX layer knows it; 0 when not live.
unsigned long long TirolAccessibilityGeneration(id obj);
// Registers obj as live (first AX touch) and returns its generation; 0 when
// the fixed-size table is full (reported as T0 UNSUPPORTED ax_table_full).
unsigned long long TirolAccessibilityTrack(id obj);

// The application object whose -windows the AX tree starts from; parent of
// every window. Not retained.
void TirolAccessibilitySetApplication(id app);
id TirolAccessibilityApplication(void);

// Primary screen height in points, for flipping to top-left AX coordinates.
void TirolAccessibilitySetScreenHeight(double h);
double TirolAccessibilityScreenHeight(void);

// Writes `T0 UNSUPPORTED <launch> <what>` to stderr and exits 77 (U01 convention).
void TirolAXUnsupported(const char *what) __attribute__((noreturn));
#endif
