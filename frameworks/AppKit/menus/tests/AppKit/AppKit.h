// Stand-in for U01 (frameworks/AppKit/core/). Just enough NSResponder,
// NSEvent, NSView, NSWindow and NSApplication for U06's menus. The real
// U01 types replace this file; see README "Stubs".
#import <Foundation/Foundation.h>

enum {
    NSEventTypeKeyDown = 10,
    NSEventTypeRightMouseDown = 3,
};
enum {
    NSEventModifierFlagShift = 1UL << 17,
    NSEventModifierFlagControl = 1UL << 18,
    NSEventModifierFlagOption = 1UL << 19,
    NSEventModifierFlagCommand = 1UL << 20,
    NSEventModifierFlagDeviceIndependentFlagsMask = 0xffff0000UL,
};

@class NSMenu, NSWindow;

@interface NSEvent : NSObject {
    NSUInteger kind, flags;
    NSString *chars;
    NSPoint location;
    NSWindow *target;
}
+ (NSEvent *)keyWithFlags:(NSUInteger)f characters:(NSString *)c;
+ (NSEvent *)rightMouseAt:(NSPoint)p window:(NSWindow *)w;
- (NSUInteger)type;
- (NSUInteger)modifierFlags;
- (NSString *)charactersIgnoringModifiers;
- (NSPoint)locationInWindow;
- (NSWindow *)window;
@end

@interface NSResponder : NSObject {
    NSResponder *next;
    NSMenu *menu;
}
- (NSResponder *)nextResponder;
- (void)setNextResponder:(NSResponder *)r;
- (NSMenu *)menu;
- (void)setMenu:(NSMenu *)m;
@end

@interface NSView : NSResponder
- (NSMenu *)menuForEvent:(NSEvent *)e;
- (void)rightMouseDown:(NSEvent *)e;
@end

@interface NSWindow : NSResponder {
    NSView *content;
    NSResponder *first;
    id delegate;
}
- (id)initWithContentView:(NSView *)v;
- (NSView *)contentView;
- (NSResponder *)firstResponder;
- (id)delegate;
- (void)setDelegate:(id)d;
- (void)performClose:(id)sender;
@end

@interface NSApplication : NSResponder {
    NSWindow *windows[8];
    unsigned count;
    NSMenu *mainMenu, *servicesMenu;
    id delegate;
    BOOL running;
}
+ (NSApplication *)sharedApplication;
- (id)delegate;
- (void)setDelegate:(id)d;
- (NSMenu *)mainMenu;
- (void)setMainMenu:(NSMenu *)m;
- (NSMenu *)servicesMenu;
- (void)setServicesMenu:(NSMenu *)m;
- (NSWindow *)keyWindow;
- (void)addWindow:(NSWindow *)w;
- (void)removeWindow:(NSWindow *)w;
- (id)targetForAction:(SEL)a to:(id)t from:(id)s;
- (BOOL)sendAction:(SEL)a to:(id)t from:(id)s;
- (void)sendEvent:(NSEvent *)e;
- (BOOL)isRunning;
- (void)terminate:(id)sender;
- (void)hide:(id)sender;
- (void)orderFrontStandardAboutPanel:(id)sender;
@end

extern NSApplication *NSApp;
