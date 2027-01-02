/* Messaging: objc_msgSend, objc_msgSendSuper(2), nil receivers, argument
   passing, _objc_msgForward, +resolveInstanceMethod:, forwarding targets.
   Original tests (Apache-2.0), MRC. */
#include "classes.h"

@interface R5Base : NSObject
- (int)who;
- (int)sum:(int)a :(int)b :(int)c :(int)d :(int)e :(int)f :(int)g :(int)h :(int)i :(int)j;
- (double)half:(double)x;
- (long)mix:(char)c :(short)s :(long)l :(float)f :(double)d;
+ (int)classWho;
@end
@implementation R5Base
- (int)who { return 1; }
- (int)sum:(int)a :(int)b :(int)c :(int)d :(int)e :(int)f :(int)g :(int)h :(int)i :(int)j {
  return a + b * 2 + c * 3 + d * 4 + e * 5 + f * 6 + g * 7 + h * 8 + i * 9 + j * 10;
}
- (double)half:(double)x { return x / 2; }
- (long)mix:(char)c :(short)s :(long)l :(float)f :(double)d { return c + s + l + (long)f + (long)d; }
+ (int)classWho { return 10; }
@end

@interface R5Sub : R5Base
@end
@implementation R5Sub
- (int)who { return 2 + [super who] * 100; }          /* objc_msgSendSuper2 */
+ (int)classWho { return 20 + [super classWho] * 100; }
@end

@interface R5Sub2 : R5Sub
@end
@implementation R5Sub2
- (int)who { return 3 + [super who] * 1000; }
@end

TEST(msgsend_basic) {
  id o = objc_alloc(objc_getClass("R5Base"));
  o = MSG_O(o, S("init"));
  P("who: %d\n", MSG_I(o, S("who")));
  P("classWho: %d\n", MSG_I(objc_getClass("R5Base"), S("classWho")));
  P("half x1000: %ld\n", (long)(((double (*)(id, SEL, double))objc_msgSend)(o, S("half:"), 5.0) * 1000));
  P("mix: %ld\n", ((long (*)(id, SEL, char, short, long, float, double))objc_msgSend)(
                      o, S("mix:::::"), 1, 20, 300, 4000.5f, 50000.25));
  P("sum10: %d\n", [(R5Base *)o sum:1 :2 :3 :4 :5 :6 :7 :8 :9 :10]);
  P("repeat: %d %d %d\n", MSG_I(o, S("who")), MSG_I(o, S("who")), MSG_I(o, S("who")));
}

TEST(msgsend_nil) {
  P("nil int: %d\n", MSG_I(nil, S("who")));
  P("nil obj: %d\n", MSG_O(nil, S("anything")) == nil);
  P("nil double is 0: %d\n", ((double (*)(id, SEL, double))objc_msgSend)(nil, S("half:"), 9.0) == 0.0);
  P("nil long: %ld\n", ((long (*)(id, SEL))objc_msgSend)(nil, S("who")));
}

TEST(msgsend_super) {
  id s = MSG_O(objc_alloc(objc_getClass("R5Sub2")), S("init"));
  P("sub2 who: %d\n", MSG_I(s, S("who")));
  P("sub classWho: %d\n", MSG_I(objc_getClass("R5Sub"), S("classWho")));
  /* objc_msgSendSuper: super_class is the class to start searching at. */
  struct objc_super sup = { s, objc_getClass("R5Base") };
  P("explicit super (Base): %d\n", ((int (*)(struct objc_super *, SEL))objc_msgSendSuper)(&sup, S("who")));
  sup.super_class = objc_getClass("R5Sub");
  P("explicit super (Sub): %d\n", ((int (*)(struct objc_super *, SEL))objc_msgSendSuper)(&sup, S("who")));
  /* objc_msgSendSuper2: super_class is the current class; search starts at its superclass. */
  sup.super_class = objc_getClass("R5Sub2");
  P("super2 from Sub2: %d\n", ((int (*)(struct objc_super *, SEL))objc_msgSendSuper2)(&sup, S("who")));
  struct objc_super msup = { (id)objc_getClass("R5Sub"), objc_getMetaClass("R5Base") };
  P("explicit class super: %d\n", ((int (*)(struct objc_super *, SEL))objc_msgSendSuper)(&msup, S("classWho")));
}

/* Dynamic method resolution and forwarding targets. */
static int dyn_imp(id self, SEL _cmd) { return 77; }
static int dyn_cls_imp(id self, SEL _cmd) { return 88; }
@interface R5Resolver : NSObject
@end
@implementation R5Resolver
+ (BOOL)resolveInstanceMethod:(SEL)sel {
  if (strcmp(sel_getName(sel), "dynamicThing") == 0) {
    r5_log("resolveInstance:dynamicThing");
    return class_addMethod(self, sel, (IMP)dyn_imp, "i16@0:8");
  }
  return [super resolveInstanceMethod:sel];
}
+ (BOOL)resolveClassMethod:(SEL)sel {
  if (strcmp(sel_getName(sel), "dynamicClassThing") == 0) {
    r5_log("resolveClass:dynamicClassThing");
    return class_addMethod(object_getClass(self), sel, (IMP)dyn_cls_imp, "i16@0:8");
  }
  return [super resolveClassMethod:sel];
}
@end

@interface R5Target : NSObject
- (int)known;
@end
@implementation R5Target
- (int)known { return 55; }
@end

/* Without CoreFoundation nothing installs a forward handler, so only the
   lookup side of forwarding is observable: unknown selectors resolve to
   _objc_msgForward, and NSObject's -forwardingTargetForSelector: says nil. */
TEST(msgforward_imp) {
  Class c = objc_getClass("R5Target");
  id o = objc_alloc_init(c);
  P("known: %d\n", MSG_I(o, S("known")));
  P("unknown imp is msgForward: %d\n", class_getMethodImplementation(c, S("unknownThing")) == (IMP)_objc_msgForward);
  P("known imp is not: %d\n", class_getMethodImplementation(c, S("known")) != (IMP)_objc_msgForward);
  P("known imp matches method: %d\n",
    class_getMethodImplementation(c, S("known")) == method_getImplementation(class_getInstanceMethod(c, S("known"))));
  P("default forwarding target nil: %d\n",
    ((id (*)(id, SEL, SEL))objc_msgSend)(o, S("forwardingTargetForSelector:"), S("unknownThing")) == nil);
  P("respondsToSelector unknown: %d\n", ((BOOL (*)(id, SEL, SEL))objc_msgSend)(o, S("respondsToSelector:"), S("unknownThing")));
}
