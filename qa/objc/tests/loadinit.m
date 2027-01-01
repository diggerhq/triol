/* +load, +initialize and categories. Original tests (Apache-2.0), MRC.
   The subclass is defined first: the runtime must still load its superclass
   first, and classes before categories. */
#include "classes.h"

@interface R5Load : NSObject
@end
@interface R5LoadSub : R5Load
@end
@implementation R5LoadSub
+ (void)load { r5_log("R5LoadSub+load"); }
@end
@implementation R5Load
+ (void)load { r5_log("R5Load+load"); }
- (int)v { return 1; }
- (int)w { return 10; }
@end
@implementation R5Load (Cat)
+ (void)load { r5_log("R5Load(Cat)+load"); }
- (int)v { return 2; }
- (int)catOnly { return 3; }
@end

@interface R5Init : NSObject
+ (int)ping;
@end
@implementation R5Init
+ (void)initialize {
  char b[64];
  snprintf(b, sizeof b, "R5Init+initialize(%s)", class_getName(self));
  r5_log(b);
}
+ (int)ping { return 1; }
@end
@interface R5InitSub : R5Init
@end
@implementation R5InitSub
@end

TEST(load_order) {
  P("load: %s\n", r5_logged());
}

TEST(initialize) {
  r5_log_reset();
  P("lookup does not initialize: %d [%s]\n", objc_getClass("R5InitSub") != Nil, r5_logged());
  MSG_I(objc_getClass("R5InitSub"), S("ping"));
  P("first message: %s\n", r5_logged());
  r5_log_reset();
  MSG_I(objc_getClass("R5InitSub"), S("ping"));
  MSG_I(objc_getClass("R5Init"), S("ping"));
  P("again: [%s]\n", r5_logged());
}

TEST(categories) {
  Class c = objc_getClass("R5Load");
  id o = objc_alloc(c);
  P("category overrides: %d\n", MSG_I(o, S("v")));
  P("class method kept: %d\n", MSG_I(o, S("w")));
  P("category only: %d\n", MSG_I(o, S("catOnly")));
  unsigned n = 0;
  Method *l = class_copyMethodList(c, &n);
  int v = 0;
  for (unsigned i = 0; i < n; i++) if (strcmp(sel_getName(method_getName(l[i])), "v") == 0) v++;
  free(l);
  P("methods %u, v listed %d times\n", n, v);
  P("getInstanceMethod is category's: %d\n",
    ((int (*)(id, SEL))method_getImplementation(class_getInstanceMethod(c, S("v"))))(o, S("v")));
  P("subclass inherits override: %d\n", MSG_I(objc_alloc(objc_getClass("R5LoadSub")), S("v")));
}
