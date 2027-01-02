// U07 adoption shim: replaces layout/tests/AppKit/NSView.h (the private U01
// stub). NSView itself now comes from the U01-3 interface headers.
#include_next <AppKit/NSView.h>

// U07's own array capacity (Layout.h uses it for NSStackView); it only
// lived in the stub. Not an AppKit name.
#define U07_STUB_MAX_SUBVIEWS 64

// Test-only naming and flipping used by U07's frozen sets (not AppKit API).
@interface NSView (U07Test)
- (const char *)tl_name;
- (void)tl_setName:(const char *)name;
- (void)tl_setFlipped:(BOOL)flipped;
@end

// Foundation gap, not AppKit: U07's host Foundation stub has no NSArray.
@interface NSArray : NSObject
- (NSUInteger)count;
- (id)objectAtIndex:(NSUInteger)index;
@end
