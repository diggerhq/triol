#import "Core.h"

@implementation NSEvent
- (id)initWithType:(NSUInteger)t window:(NSWindow *)w location:(NSPoint)p {
    if ((self = [super init])) {
        kind = t;
        location = p;
        target = [(id)w retain];
    }
    return self;
}
- (NSUInteger)type { return kind; }
- (NSPoint)locationInWindow { return location; }
- (NSWindow *)window { return target; }
- (void)dealloc {
    [(id)target release];
    [super dealloc];
}
@end

@implementation NSResponder
- (NSResponder *)nextResponder { return next; }
- (void)setNextResponder:(NSResponder *)r {
    for (NSResponder *p = r; p; p = [p nextResponder])
        if (p == self) U01Unsupported("responder_cycle");
    next = r;
}
- (void)mouseDown:(NSEvent *)e { [next mouseDown:e]; }
- (void)keyDown:(NSEvent *)e { [next keyDown:e]; }
@end
