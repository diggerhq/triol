#include "probe.h"
#ifdef __APPLE__
#include <objc/runtime.h>

// Use libobjc alone. MRC makes the autorelease and weak-slot lifetime explicit.
extern id objc_autorelease(id);
extern id objc_initWeak(id *, id);
extern void objc_destroyWeak(id *);

@protocol Answer
- (int)answer;
@end

__attribute__((objc_root_class))
@interface Probe {
    Class isa;
}
+ (BOOL)resolveInstanceMethod:(SEL)sel;
- (void)dealloc;
@end

@interface Probe (Dynamic)
- (int)dynamicAnswer;
@end
@interface Probe (Extra) <Answer>
@end

static int freed;
static int resolved(id self, SEL cmd) {
    (void)self;
    (void)cmd;
    return 42;
}

@implementation Probe
+ (BOOL)resolveInstanceMethod:(SEL)sel {
    if (!sel_isEqual(sel, @selector(dynamicAnswer))) return NO;
    return class_addMethod(self, sel, (IMP)resolved, "i@:");
}
- (void)dealloc {
    freed++;
    object_dispose(self);
}
@end

@implementation Probe (Extra)
- (int)answer { return 41; }
@end

int main(void) {
    id weak = nil;
    @autoreleasepool {
        Class cls = objc_getClass("Probe");
        CHECK(class_conformsToProtocol(cls, @protocol(Answer)));
        Probe *p = class_createInstance(cls, 0);
        CHECK(p && [p answer] == 41 && [p dynamicAnswer] == 42);
        CHECK(objc_initWeak(&weak, p) == p);
        objc_autorelease(p);
        CHECK(weak == p && !freed);
    }
    CHECK(!weak && freed == 1);
    objc_destroyWeak(&weak);
    puts("category=41 protocol=1 resolved=42 weak=cleared drained=1");
}
#else
int main(void) {
    puts("objc=unsupported");
}
#endif
