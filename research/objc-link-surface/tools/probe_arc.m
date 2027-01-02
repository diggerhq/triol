// Original probe (Tirol N01-3), compiled with -fobjc-arc: observe the ARC
// runtime calls clang emits (retain/release, weak, autorelease-return).
#include <objc/NSObject.h>

@interface TArc : NSObject
@property (weak) id w;
@end

@implementation TArc
- (id)ret { return [[TArc alloc] init]; }
- (id)weakRead { __weak id x = self; id y = x; return y; }
- (void)weakMove:(id)o { __weak id a = o; __weak id b = a; (void)b; self.w = o; }
- (id)keep { id s = [self ret]; return s; }
@end
