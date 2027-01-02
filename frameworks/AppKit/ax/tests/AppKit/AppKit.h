// STUB (test configuration only): the NSView/NSControl/NSWindow surface the
// AX layer reads, until U01 (window, view) and U03 (controls) land. Only the
// host contract in ../NSAccessibility.h; no drawing, events or layout.
#ifndef TIROL_TEST_APPKIT_H
#define TIROL_TEST_APPKIT_H
#import <Foundation/Foundation.h>

@class NSWindow;
@interface NSView : NSObject {
    NSRect frame_;
    NSView *superview_;   // not retained
    NSWindow *window_;    // not retained
    NSMutableArray *subviews_;
    BOOL hidden_;
}
- (id)initWithFrame:(NSRect)f;
- (NSRect)frame;
- (void)setFrame:(NSRect)f;
- (BOOL)isFlipped;
- (BOOL)isHidden;
- (void)setHidden:(BOOL)h;
- (NSArray *)subviews;
- (NSView *)superview;
- (NSWindow *)window;
- (void)addSubview:(NSView *)v;
- (void)removeFromSuperview;
@end

@interface NSFlippedView : NSView // stands in for the stand-in's Content view
@end

@interface NSControl : NSView {
    NSString *stringValue_;
    double doubleValue_;
    BOOL enabled_;
    id target_;
    SEL action_;
}
- (BOOL)isEnabled;
- (void)setEnabled:(BOOL)e;
- (NSString *)stringValue;
- (void)setStringValue:(NSString *)s;
- (double)doubleValue;
- (void)setDoubleValue:(double)d;
- (void)setTarget:(id)t;
- (void)setAction:(SEL)a;
- (void)performClick:(id)sender;
@end

@interface NSTextField : NSControl {
    BOOL editable_, bezeled_;
}
+ (id)labelWithString:(NSString *)s;
- (BOOL)isEditable;
- (BOOL)isBezeled;
@end

@interface NSButton : NSControl {
    NSString *title_;
    NSInteger state_;
    BOOL isSwitch_;
}
+ (id)buttonWithTitle:(NSString *)t target:(id)target action:(SEL)a;
+ (id)checkboxWithTitle:(NSString *)t target:(id)target action:(SEL)a;
- (NSString *)title;
- (NSInteger)state;
- (void)setState:(NSInteger)s;
- (NSString *)tirolAccessibilityRole;
@end

@interface NSProgressIndicator : NSView {
    double value_, min_, max_;
    BOOL indeterminate_;
}
- (double)doubleValue;
- (void)setDoubleValue:(double)v;
- (double)minValue;
- (double)maxValue;
- (void)setMinValue:(double)v;
- (void)setMaxValue:(double)v;
- (BOOL)isIndeterminate;
- (void)setIndeterminate:(BOOL)b;
@end

// Frames are Cocoa screen coordinates (bottom-left). Title bar 32 pt, the
// height a titled window adds in the Mac reference capture (232 - 200).
@interface NSWindow : NSObject {
    NSRect frame_;
    NSView *contentView_;
    NSString *title_;
    id firstResponder_;
    BOOL key_;
}
- (id)initWithContentRect:(NSRect)r;
- (NSRect)frame;
- (NSRect)contentRectForFrameRect:(NSRect)f;
- (NSView *)contentView;
- (void)setContentView:(NSView *)v;
- (NSString *)title;
- (void)setTitle:(NSString *)t;
- (BOOL)isKeyWindow;
- (void)makeKeyWindow;
- (id)firstResponder;
- (BOOL)makeFirstResponder:(id)r;
@end

@interface NSApplication : NSObject {
    NSMutableArray *windows_;
}
- (NSArray *)windows;
- (void)addWindow:(NSWindow *)w;
@end
#endif
