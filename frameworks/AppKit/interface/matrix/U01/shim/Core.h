// U01 adoption shim: what frameworks/AppKit/core/Core.h becomes when U01
// takes the U01-3 headers as its public interface. Public classes and
// selectors come from <AppKit/AppKit.h>; only U01-private names stay here.
#import <AppKit/AppKit.h>

@interface U01Object : NSObject
- (void)doesNotRecognizeSelector:(SEL)selector;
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

// Not in U01-3's scope (separate interface tickets); unchanged from U01.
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

// U01-private methods of the public classes.
@interface NSEvent (U01Private)
- (id)initWithType:(NSUInteger)t window:(NSWindow *)w location:(NSPoint)p;
@end

@interface NSWindow (U01Private)
- (void)attachSheet:(NSWindow *)child;
- (void)endSheet:(NSWindow *)child;
@end
