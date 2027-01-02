/* What ARC-compiled code asks of the runtime: the return-value handshake,
   strong and weak variables. (Block objects under ARC are
   released with objc_release, which needs CoreFoundation's block classes, so
   block copies are tested from MRC with objc_retainBlock.) Original tests (Apache-2.0), ARC. */
#include "classes.h"

@interface R5Holder : NSObject
@property (nonatomic, strong) R5Obj *obj;
- (R5Obj *)get;
@end
@implementation R5Holder
- (R5Obj *)get { return _obj; }
@end

__attribute__((noinline)) static R5Obj *fresh(int t) { return [R5Obj make:t]; }

TEST(arc_strong_and_returns) {
  r5_deallocs = 0;
  @autoreleasepool {
    R5Obj *a = fresh(1);
    R5Holder *h = [[R5Holder alloc] init];
    h.obj = a;
    R5Obj *b = [h get];
    P("same: %d tag %d\n", a == b, b->tag);
    (void)fresh(2);
    __unsafe_unretained R5Obj *u = fresh(3);
    P("unretained non-nil: %d\n", u != nil);
    h = nil;
  }
  P("all released: %d\n", r5_deallocs);
}

TEST(arc_weak) {
  r5_deallocs = 0;
  __weak R5Obj *w;
  @autoreleasepool {
    R5Obj *s = [[R5Obj alloc] init];
    w = s;
    __weak R5Obj *w2 = w;
    R5Obj *t = w2;
    P("weak loads: %d %d\n", w == s, t == s);
    R5Obj *other = [[R5Obj alloc] init];
    w2 = other;
    P("reassigned: %d\n", w2 == other);
  }
  P("zeroed: %d deallocs %d\n", w == nil, r5_deallocs);
}
