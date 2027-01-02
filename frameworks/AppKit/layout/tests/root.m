// U07 test root: stub NSObject, stub NSView (U01 owns the real one) and the
// unsupported sink. Host-test configuration only.
#import "Layout.h"
#include <stdio.h>
#include <stdlib.h>

extern id class_createInstance(Class, unsigned long);
extern id object_dispose(id);
extern Class class_getSuperclass(Class);

int live;

@implementation NSObject
+ (Class)class { return self; }
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-objc-isa-usage"
- (Class)class { return isa; } // test stub: GCC runtime has no exported object_getClass
#pragma clang diagnostic pop
+ (id)alloc {
    NSObject *obj = class_createInstance(self, 0);
    obj->refs = 1;
    live++;
    return obj;
}
- (id)init { return self; }
- (id)retain { refs++; return self; }
- (void)release { if (!--refs) [self dealloc]; }
- (void)dealloc { live--; object_dispose(self); }
- (BOOL)isKindOfClass:(Class)c {
    for (Class k = [self class]; k; k = class_getSuperclass(k))
        if (k == c) return YES;
    return NO;
}
@end

@implementation NSView
- (id)initWithFrame:(NSRect)frame {
    _frame = frame;
    return self;
}
- (NSRect)frame { return _frame; }
- (void)setFrame:(NSRect)frame { _frame = frame; }
- (NSView *)superview { return _superview; }
- (void)addSubview:(NSView *)v {
    if (_nsubs == U07_STUB_MAX_SUBVIEWS) U07Unsupported("stub_subview_limit");
    _subs[_nsubs++] = v;
    v->_superview = self;
}
- (BOOL)isFlipped { return _flipped; }
- (NSUInteger)tl_subviewCount { return _nsubs; }
- (NSView *)tl_subviewAtIndex:(NSUInteger)i { return _subs[i]; }
- (const char *)tl_name { return _name; }
- (void)tl_setName:(const char *)name { _name = name; }
- (void)tl_setFlipped:(BOOL)f { _flipped = f; }
@end

_Noreturn void U07Unsupported(const char *reason) {
    fflush(stdout);
    fprintf(stderr, "T0 UNSUPPORTED 0 %s\n", reason);
    exit(77);
}
