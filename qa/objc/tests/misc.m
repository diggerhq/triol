/* Blocks as IMPs, objc_retainBlock, associated objects, @synchronized,
   property accessors, fast enumeration. Original tests (Apache-2.0), MRC. */
#include "classes.h"
void _Block_release(const void *);
#define RC(o) ((unsigned long)((unsigned long (*)(id, SEL))objc_msgSend)((id)(o), S("retainCount")))

@interface R5Host : NSObject
@end
@implementation R5Host
@end

TEST(block_imps) {
  Class c = objc_getClass("R5Host");
  id o = objc_alloc(c);
  int k = 3;
  int (^blk)(id, int) = ^int(id self, int a) { return a * k + (self == o); };
  IMP imp = imp_implementationWithBlock((id)blk);
  P("added: %d\n", class_addMethod(c, S("r5Times:"), imp, "i20@0:8i16"));
  P("times: %d\n", ((int (*)(id, SEL, int))objc_msgSend)(o, S("r5Times:"), 7));
  IMP g = imp_implementationWithBlock((id)^int(id self) { return 42; });
  class_addMethod(c, S("r5Answer"), g, "i16@0:8");
  P("global: %d\n", MSG_I(o, S("r5Answer")));
  /* enough trampolines to need more than one page of them */
  static IMP many[600];
  for (int i = 0; i < 600; i++) {
    int v = i;
    many[i] = imp_implementationWithBlock((id)^int(id self) { return v; });
  }
  int sum = 0;
  for (int i = 0; i < 600; i += 100) sum += ((int (*)(id, SEL))many[i])(o, S("x"));
  P("many: %d distinct %d\n", sum, many[0] != many[599]);
  P("remove: %d again %d\n", imp_removeBlock(many[7]), imp_removeBlock(many[7]));
  P("remove unknown: %d\n", imp_removeBlock((IMP)_objc_msgForward));
  P("still: %d\n", MSG_I(o, S("r5Answer")));
}

TEST(retain_block) {
  int k = 5;
  int (^stack)(void) = ^int(void) { return k * 2; };
  int (^heap)(void) = (int (^)(void))objc_retainBlock((id)stack);
  P("copied off stack: %d\n", (void *)heap != (void *)stack);
  P("heap call: %d\n", heap());
  int (^again)(void) = (int (^)(void))objc_retainBlock((id)heap);
  P("heap retain same: %d\n", again == heap);
  _Block_release(again);
  _Block_release(heap);
  int (^global)(void) = ^int(void) { return 9; };
  P("global same: %d %d\n", objc_retainBlock((id)global) == (id)global, global());
  P("nil: %d\n", objc_retainBlock(nil) == nil);
}

static char key1, key2;
TEST(assoc_assign) {
  id o = objc_alloc_init(objc_getClass("R5Obj"));
  id v = objc_alloc_init(objc_getClass("R5Obj"));
  objc_setAssociatedObject(o, &key1, v, OBJC_ASSOCIATION_ASSIGN);
  P("get: %d other key nil %d\n", objc_getAssociatedObject(o, &key1) == v, objc_getAssociatedObject(o, &key2) == nil);
  objc_setAssociatedObject(o, &key1, nil, OBJC_ASSOCIATION_ASSIGN);
  P("cleared: %d\n", objc_getAssociatedObject(o, &key1) == nil);
  objc_setAssociatedObject(o, &key1, v, OBJC_ASSOCIATION_ASSIGN);
  objc_setAssociatedObject(o, &key2, o, OBJC_ASSOCIATION_ASSIGN);
  objc_removeAssociatedObjects(o);
  P("removed: %d %d\n", objc_getAssociatedObject(o, &key1) == nil, objc_getAssociatedObject(o, &key2) == nil);
  P("on class object: ");
  objc_setAssociatedObject((id)objc_getClass("R5Host"), &key1, v, OBJC_ASSOCIATION_ASSIGN);
  P("%d\n", objc_getAssociatedObject((id)objc_getClass("R5Host"), &key1) == v);
}

TEST(assoc_retain) {
  r5_deallocs = 0; r5_copies = 0;
  void *pool = objc_autoreleasePoolPush();
  id o = objc_alloc_init(objc_getClass("R5Obj"));
  id v = objc_alloc_init(objc_getClass("R5Obj"));
  objc_setAssociatedObject(o, &key1, v, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  P("retained: rc %lu\n", RC(v));
  objc_release(v);
  P("alive: %d\n", r5_deallocs);
  objc_setAssociatedObject(o, &key1, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  P("released on clear: %d\n", r5_deallocs);
  id w = objc_alloc_init(objc_getClass("R5Obj"));
  objc_setAssociatedObject(o, &key1, w, OBJC_ASSOCIATION_RETAIN);
  P("atomic get: %d\n", objc_getAssociatedObject(o, &key1) == w);
  objc_release(w);
  id t = [R5Obj withTag:8];
  objc_setAssociatedObject(o, &key2, t, OBJC_ASSOCIATION_COPY_NONATOMIC);
  id got = objc_getAssociatedObject(o, &key2);
  P("copy: distinct %d tag %d copies %d\n", got != t, ((R5Obj *)got)->tag, r5_copies);
  objc_setAssociatedObject(o, &key2, t, OBJC_ASSOCIATION_COPY);
  P("atomic copy: copies %d\n", r5_copies);
  objc_release(t);
  objc_autoreleasePoolPop(pool);
  int before = r5_deallocs;
  objc_release(o);
  P("dealloc releases associations: %d\n", r5_deallocs - before);
}

TEST(synchronized) {
  id o = objc_alloc_init(objc_getClass("R5Obj"));
  id other = objc_alloc_init(objc_getClass("R5Obj"));
  P("enter: %d\n", objc_sync_enter(o));
  P("recursive enter: %d\n", objc_sync_enter(o));
  P("exit: %d %d\n", objc_sync_exit(o), objc_sync_exit(o));
  P("exit unowned: %d\n", objc_sync_exit(o));
  P("exit never entered: %d\n", objc_sync_exit(other));
  P("nil: %d %d\n", objc_sync_enter(nil), objc_sync_exit(nil));
  @synchronized(o) {
    @synchronized(other) { P("inside\n"); }
  }
  P("after: reenter %d exit %d\n", objc_sync_enter(o), objc_sync_exit(o));
}

struct R5Pt { long x, y, z; };
@interface R5Props : NSObject {
  R5Obj *_nc, *_ac, *_ar, *_nr;
  struct R5Pt _pt;
}
@property (nonatomic, copy) R5Obj *nc;
@property (atomic, copy) R5Obj *ac;
@property (atomic, retain) R5Obj *ar;
@property (nonatomic, retain) R5Obj *nr;
@property (atomic) struct R5Pt pt;
@end
@implementation R5Props
@synthesize nc = _nc, ac = _ac, ar = _ar, nr = _nr, pt = _pt;
@end

TEST(property_accessors) {
  r5_copies = 0;
  void *pool = objc_autoreleasePoolPush();
  R5Props *p = [[R5Props alloc] init];
  R5Obj *v = [R5Obj withTag:4];
  p.nc = v;
  P("nonatomic copy: distinct %d tag %d copies %d\n", p.nc != v, p.nc->tag, r5_copies);
  p.ac = v;
  P("atomic copy: distinct %d tag %d copies %d\n", p.ac != v, p.ac->tag, r5_copies);
  p.ar = v;
  P("atomic retain: same %d\n", p.ar == v);
  p.nr = v;
  P("nonatomic retain: same %d rc %lu\n", p.nr == v, RC(v));
  p.nr = v;
  P("same value again rc: %lu\n", RC(v));
  p.nr = nil;
  p.ar = nil;
  P("cleared rc: %lu\n", RC(v));
  struct R5Pt pt = {1, 2, 3};
  p.pt = pt;
  struct R5Pt back = p.pt;
  P("struct: %ld %ld %ld\n", back.x, back.y, back.z);
  struct R5Pt dst = {0, 0, 0};
  objc_copyStruct(&dst, &pt, sizeof pt, YES, NO);
  P("copyStruct: %ld %ld %ld\n", dst.x, dst.y, dst.z);
  objc_autoreleasePoolPop(pool);
}

typedef struct { unsigned long state; id *itemsPtr; unsigned long *mutationsPtr; unsigned long extra[5]; } R5FEState;
@interface R5Coll : NSObject { @public id items[4]; unsigned long mutations; }
- (unsigned long)countByEnumeratingWithState:(R5FEState *)st objects:(id *)buf count:(unsigned long)len;
@end
@implementation R5Coll
- (unsigned long)countByEnumeratingWithState:(R5FEState *)st objects:(id *)buf count:(unsigned long)len {
  if (st->state >= 4) return 0;
  st->mutationsPtr = &mutations;
  st->itemsPtr = items + st->state;
  st->state += 2;
  return 2;
}
@end
static int mutation_calls;
static id mutation_arg;
static void on_mutation(id coll) { mutation_calls++; mutation_arg = coll; }

TEST(fast_enumeration) {
  R5Coll *c = [[R5Coll alloc] init];
  for (int i = 0; i < 4; i++) c->items[i] = [R5Obj withTag:i + 1];
  int sum = 0;
  for (R5Obj *o in c) sum += o->tag;
  P("sum: %d mutations seen %d\n", sum, mutation_calls);
  objc_setEnumerationMutationHandler(on_mutation);
  int seen = 0;
  for (R5Obj *o in c) {
    seen++;
    if (o->tag == 2) c->mutations++;
  }
  P("seen: %d handler calls %d arg ok %d\n", seen, mutation_calls, mutation_arg == (id)c);
  objc_enumerationMutation((id)c);
  P("direct call: %d\n", mutation_calls);
}
