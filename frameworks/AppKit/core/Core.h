#import <Foundation/Foundation.h>

@class NSWindow;
@interface NSEvent : NSObject {
    NSPoint location;
    NSWindow *target;
    NSUInteger kind;
}
- (id)initWithType:(NSUInteger)t window:(NSWindow *)w location:(NSPoint)p;
- (NSUInteger)type;
- (NSPoint)locationInWindow;
- (NSWindow *)window;
@end

@interface NSResponder : NSObject {
    NSResponder *next;
}
- (NSResponder *)nextResponder;
- (void)setNextResponder:(NSResponder *)r;
- (void)mouseDown:(NSEvent *)e;
- (void)keyDown:(NSEvent *)e;
@end

// Supplied by the runtime. Must report a kernel-visible unsupported operation.
_Noreturn void U01Unsupported(const char *reason);
