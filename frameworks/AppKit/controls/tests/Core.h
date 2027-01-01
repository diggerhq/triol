// STUB of frameworks/AppKit/core/Core.h (U01, worker/U01 265783f).
// Names below the ADDITIONS line are not in U01 yet; U03 needs them
// (reported as missing interfaces in the U03 PR).
#import <Foundation/Foundation.h>

@class NSWindow;
@interface U01Object : NSObject
- (void)doesNotRecognizeSelector:(SEL)selector;
@end

@interface NSEvent : U01Object {
    NSPoint location;
    NSWindow *target;
    NSUInteger kind;
    NSString *chars;
}
- (id)initWithType:(NSUInteger)t window:(NSWindow *)w location:(NSPoint)p;
- (NSUInteger)type;
- (NSPoint)locationInWindow;
- (NSWindow *)window;
// ADDITIONS
- (id)initWithType:(NSUInteger)t window:(NSWindow *)w location:(NSPoint)p
        characters:(NSString *)c;
- (NSString *)characters;
@end

@interface NSResponder : U01Object {
    NSResponder *next;
}
- (NSResponder *)nextResponder;
- (void)setNextResponder:(NSResponder *)r;
- (void)mouseDown:(NSEvent *)e;
- (void)keyDown:(NSEvent *)e;
// ADDITIONS
- (void)mouseUp:(NSEvent *)e;
- (void)mouseDragged:(NSEvent *)e;
@end

_Noreturn void U01Unsupported(const char *reason);

@interface NSView : NSResponder {
    NSRect frame;
    NSView *parent;
    NSWindow *owner;
    NSView *children[32];
    unsigned count;
}
- (id)initWithFrame:(NSRect)rect;
- (NSRect)frame;
- (NSView *)superview;
- (NSWindow *)window;
- (void)addSubview:(NSView *)child;
- (NSView *)hitTest:(NSPoint)point;
- (void)setNeedsDisplayInRect:(NSRect)rect;
- (void)drawRect:(NSRect)dirty;
// ADDITIONS
- (NSRect)bounds;
- (void)setFrame:(NSRect)rect;
- (void)setFrameSize:(NSSize)size;
- (unsigned)u03SubviewCount;
- (NSView *)u03SubviewAt:(unsigned)i;
- (NSPoint)convertPoint:(NSPoint)p fromView:(NSView *)v;
- (void)setNeedsDisplay:(BOOL)flag;
- (void)display;
@end

@interface NSWindow : NSResponder {
    NSRect frame;
    NSView *content;
    NSResponder *first;
}
- (id)initWithContentRect:(NSRect)r styleMask:(NSUInteger)s
                  backing:(NSUInteger)b defer:(BOOL)d;
- (NSRect)frame;
- (NSView *)contentView;
- (BOOL)makeFirstResponder:(NSResponder *)r;
- (NSResponder *)firstResponder;
- (void)sendEvent:(NSEvent *)event;
@end
