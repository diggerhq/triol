#import <Foundation/Foundation.h>

@class NSWindow;
@interface U01Object : NSObject
- (void)doesNotRecognizeSelector:(SEL)selector;
@end

@interface NSEvent : U01Object {
    NSPoint location;
    NSWindow *target;
    NSUInteger kind;
}
- (id)initWithType:(NSUInteger)t window:(NSWindow *)w location:(NSPoint)p;
- (NSUInteger)type;
- (NSPoint)locationInWindow;
- (NSWindow *)window;
@end

@interface NSResponder : U01Object {
    NSResponder *next;
}
- (NSResponder *)nextResponder;
- (void)setNextResponder:(NSResponder *)r;
- (void)mouseDown:(NSEvent *)e;
- (void)keyDown:(NSEvent *)e;
@end

// Supplied by the runtime. Must report a kernel-visible unsupported operation.
_Noreturn void U01Unsupported(const char *reason);

enum { U01MouseDown = 1, U01KeyDown = 10, U01Titled = 1 };
typedef struct { NSUInteger type; NSPoint screen; } U01Input;

// Private single-threaded ports. Coordinates in screen points, y increases up.
BOOL U01Next(U01Input *event);
NSRect U01ScreenFrame(void);
void U01SetCursor(NSUInteger shape);
void *U01Begin(NSPoint origin, NSRect clip, id layerOwner);
void U01End(void *context);
void U01DropLayer(id owner);
void U01Clear(NSRect damage);
void U01Present(NSRect damage);

@interface NSScreen : U01Object
+ (NSScreen *)mainScreen;
- (NSRect)frame;
@end

@interface NSCursor : U01Object {
    NSUInteger shape;
}
+ (NSCursor *)arrowCursor;
+ (NSCursor *)crosshairCursor;
- (void)set;
@end

@interface NSGraphicsContext : U01Object {
    void *port;
}
+ (NSGraphicsContext *)currentContext;
- (void *)CGContext;
@end

@interface NSView : NSResponder {
    NSRect frame;
    NSView *parent;
    NSWindow *owner;
    NSView *children[32];
    unsigned count;
    BOOL backed;
}
- (id)initWithFrame:(NSRect)rect;
- (NSRect)frame;
- (NSView *)superview;
- (NSWindow *)window;
- (void)addSubview:(NSView *)child;
- (NSView *)hitTest:(NSPoint)point;
- (void)setNeedsDisplayInRect:(NSRect)rect;
- (void)setWantsLayer:(BOOL)flag;
- (BOOL)wantsLayer;
- (void)drawRect:(NSRect)dirty;
@end

@interface NSWindow : NSResponder {
    NSRect frame;
    NSUInteger style;
    NSInteger level;
    NSView *content;
    NSResponder *first;
    NSWindow *sheet, *host;
}
- (id)initWithContentRect:(NSRect)r styleMask:(NSUInteger)s
                  backing:(NSUInteger)b defer:(BOOL)d;
- (NSUInteger)styleMask;
- (NSInteger)level;
- (void)setLevel:(NSInteger)value;
- (NSRect)frame;
- (NSView *)contentView;
- (BOOL)makeFirstResponder:(NSResponder *)r;
- (NSResponder *)firstResponder;
- (void)makeKeyAndOrderFront:(id)sender;
- (BOOL)isKeyWindow;
- (BOOL)isMainWindow;
- (void)sendEvent:(NSEvent *)event;
- (void)attachSheet:(NSWindow *)child;
- (void)endSheet:(NSWindow *)child;
- (NSWindow *)attachedSheet;
@end

@interface NSApplication : NSResponder {
    NSWindow *windows[32];
    unsigned count;
    NSWindow *key, *main;
    NSRect damage;
    BOOL running, painting;
}
+ (NSApplication *)sharedApplication;
- (NSWindow *)keyWindow;
- (NSWindow *)mainWindow;
- (void)sendEvent:(NSEvent *)event;
- (void)run;
- (void)stop:(id)sender;
- (void)updateWindows;
@end
