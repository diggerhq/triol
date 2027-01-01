// U03 adoption shim: replaces controls/tests/Core.h (the private U01 stub).
// Public AppKit names now come from the U01-3 interface headers. What is left
// below is U01- or U03-private and not part of the public interface.
#import <AppKit/AppKit.h>

@interface U01Object : NSObject
- (void)doesNotRecognizeSelector:(SEL)selector;
@end

_Noreturn void U01Unsupported(const char *reason);

// Test-only event constructor used by the U03 replay (U01 private).
@interface NSEvent (U01Test)
- (id)initWithType:(NSUInteger)t window:(NSWindow *)w location:(NSPoint)p
        characters:(NSString *)c;
@end

// Foundation gap, not AppKit: U03's host Foundation stub has no NSArray.
// Real NSArray comes from the N-series Foundation.
@interface NSArray : NSObject
- (NSUInteger)count;
- (id)objectAtIndex:(NSUInteger)index;
@end
