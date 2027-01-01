/* Allocation, reference counting, autorelease pools, the ARC entry points
   called explicitly, and weak references. Original tests (Apache-2.0), MRC. */
#include "classes.h"

static Class obj_cls(void) { return objc_getClass("R5Obj"); }
#define RC(o) ((unsigned long)((unsigned long (*)(id, SEL))objc_msgSend)((id)(o), S("retainCount")))

TEST(alloc_entry_points) {
  Class c = obj_cls();
  id a = objc_alloc(c);
  P("objc_alloc class: %s\n", object_getClassName(a));
  a = MSG_O(a, S("init"));
  id b = objc_allocWithZone(c);
  P("objc_allocWithZone class: %s\n", object_getClassName(b));
  id d = objc_alloc_init(c);
  P("objc_alloc_init class: %s\n", object_getClassName(d));
  id e = objc_opt_new(c);
  P("objc_opt_new class: %s\n", object_getClassName(e));
  P("distinct: %d\n", a != b && b != d && d != e && a != e);
  P("zeroed tag: %d %d\n", ((R5Obj *)d)->tag, ((R5Obj *)e)->tag);
  P("objc_alloc(Nil): %d\n", objc_alloc(Nil) == nil);
  P("objc_opt_new(Nil): %d\n", objc_opt_new(Nil) == nil);
}

TEST(opt_entry_points) {
  Class c = obj_cls();
  id o = objc_alloc_init(c);
  P("opt_self obj: %d\n", objc_opt_self(o) == o);
  P("opt_self class: %d\n", objc_opt_self((id)c) == (id)c);
  P("opt_self nil: %d\n", objc_opt_self(nil) == nil);
  P("opt_class obj: %s\n", class_getName(objc_opt_class(o)));
  P("opt_class class: %d\n", objc_opt_class((id)c) == c);
  P("opt_class nil: %d\n", objc_opt_class(nil) == Nil);
  P("isKind self: %d\n", objc_opt_isKindOfClass(o, c));
  P("isKind NSObject: %d\n", objc_opt_isKindOfClass(o, objc_getClass("NSObject")));
  P("isKind other: %d\n", objc_opt_isKindOfClass(o, objc_getClass("R5Base")));
  P("isKind nil: %d\n", objc_opt_isKindOfClass(nil, c));
  P("class isKind NSObject: %d\n", objc_opt_isKindOfClass((id)c, objc_getClass("NSObject")));
  P("responds tag: %d\n", objc_opt_respondsToSelector(o, S("tag")));
  P("responds nope: %d\n", objc_opt_respondsToSelector(o, S("nope")));
  P("responds nil: %d\n", objc_opt_respondsToSelector(nil, S("tag")));
  P("class responds withTag: %d\n", objc_opt_respondsToSelector((id)c, S("withTag:")));
}

TEST(retain_release) {
  r5_deallocs = 0;
  id o = objc_alloc_init(obj_cls());
  P("rc new: %lu\n", RC(o));
  P("retain returns: %d\n", objc_retain(o) == o);
  P("rc retained: %lu\n", RC(o));
  objc_release(o);
  P("rc released: %lu\n", RC(o));
  P("retain nil: %d\n", objc_retain(nil) == nil);
  objc_release(nil);
  for (int i = 0; i < 1000; i++) objc_retain(o);
  P("rc 1001: %lu\n", RC(o));
  for (int i = 0; i < 1000; i++) objc_release(o);
  P("deallocs before: %d\n", r5_deallocs);
  objc_release(o);
  P("deallocs after: %d\n", r5_deallocs);
  id m = MSG_O(o = objc_alloc_init(obj_cls()), S("retain"));
  P("msg retain: %d rc %lu\n", m == o, RC(o));
  MSG_V(o, S("release"));
  MSG_V(o, S("release"));
  P("deallocs msg: %d\n", r5_deallocs);
}

TEST(autorelease_pool) {
  r5_deallocs = 0;
  void *outer = objc_autoreleasePoolPush();
  id a = objc_alloc_init(obj_cls());
  P("autorelease returns: %d\n", objc_autorelease(a) == a);
  void *inner = objc_autoreleasePoolPush();
  for (int i = 0; i < 5000; i++) objc_autorelease(objc_alloc_init(obj_cls()));
  P("inner live: %d\n", r5_deallocs);
  objc_autoreleasePoolPop(inner);
  P("after inner pop: %d\n", r5_deallocs);
  objc_autoreleasePoolPop(outer);
  P("after outer pop: %d\n", r5_deallocs);
  /* the underscore variants the compiler emits for @autoreleasepool */
  void *p = _objc_autoreleasePoolPush();
  objc_autorelease(objc_alloc_init(obj_cls()));
  _objc_autoreleasePoolPop(p);
  P("after _pop: %d\n", r5_deallocs);
  /* popping an outer pool pops the pools pushed inside it */
  void *o2 = objc_autoreleasePoolPush();
  objc_autorelease(objc_alloc_init(obj_cls()));
  objc_autoreleasePoolPush();
  objc_autorelease(objc_alloc_init(obj_cls()));
  objc_autoreleasePoolPop(o2);
  P("after nested pop: %d\n", r5_deallocs);
  P("autorelease nil: %d\n", objc_autorelease(nil) == nil);
}

/* The return-value handshake may or may not hand the object over without
   touching the pool; the test only observes what holds either way. */
__attribute__((noinline)) static id make_autoreleased(int t) {
  id o = objc_alloc_init(obj_cls());
  ((R5Obj *)o)->tag = t;
  return objc_autoreleaseReturnValue(o);
}
__attribute__((noinline)) static id make_retain_autoreleased(id o) {
  return objc_retainAutoreleaseReturnValue(o);
}

TEST(return_value_entry_points) {
  r5_deallocs = 0;
  void *pool = objc_autoreleasePoolPush();
  id a = objc_retainAutoreleasedReturnValue(make_autoreleased(1));
  id b = objc_claimAutoreleasedReturnValue(make_autoreleased(2));
  id c = objc_unsafeClaimAutoreleasedReturnValue(make_autoreleased(3));
  P("tags: %d %d\n", ((R5Obj *)a)->tag, ((R5Obj *)b)->tag);
  P("unsafe claim non-nil: %d\n", c != nil);
  objc_release(a);
  objc_release(b);
  objc_autoreleasePoolPop(pool);
  P("deallocs after pop: %d\n", r5_deallocs);

  id d = objc_alloc_init(obj_cls());
  pool = objc_autoreleasePoolPush();
  id e = objc_retainAutoreleasedReturnValue(make_retain_autoreleased(d));
  P("same: %d\n", e == d);
  objc_release(e);
  objc_autoreleasePoolPop(pool);
  P("rc back to: %lu\n", RC(d));
  pool = objc_autoreleasePoolPush();
  P("retainAutorelease same: %d\n", objc_retainAutorelease(d) == d);
  P("rc in pool: %lu\n", RC(d));
  objc_autoreleasePoolPop(pool);
  P("rc after pool: %lu\n", RC(d));
  objc_release(d);
  P("deallocs end: %d\n", r5_deallocs);
  P("nil: %d %d %d\n", objc_autoreleaseReturnValue(nil) == nil,
    objc_retainAutoreleasedReturnValue(nil) == nil, objc_retainAutorelease(nil) == nil);
}

TEST(store_strong) {
  r5_deallocs = 0;
  id slot = nil;
  id a = objc_alloc_init(obj_cls());
  objc_storeStrong(&slot, a);
  P("stored: %d rc %lu\n", slot == a, RC(a));
  objc_release(a);
  P("rc owned by slot: %lu\n", RC(slot));
  id b = objc_alloc_init(obj_cls());
  objc_storeStrong(&slot, b);
  P("replaced: %d deallocs %d\n", slot == b, r5_deallocs);
  objc_storeStrong(&slot, b);
  P("same again rc: %lu\n", RC(b));
  objc_release(b);
  objc_storeStrong(&slot, nil);
  P("cleared: %d deallocs %d\n", slot == nil, r5_deallocs);
}

/* objc_loadWeak returns an autoreleased object; drain it at once so the
   death checks below see only the test's own references. */
static int weak_is(id *w, id o) {
  void *pool = objc_autoreleasePoolPush();
  int r = objc_loadWeak(w) == o;
  objc_autoreleasePoolPop(pool);
  return r;
}

TEST(weak_refs) {
  r5_deallocs = 0;
  id o = objc_alloc_init(obj_cls());
  id w = (id)0x1;   /* initWeak ignores the old value */
  P("initWeak: %d\n", objc_initWeak(&w, o) == o);
  P("loadWeak: %d\n", weak_is(&w, o));
  id r = objc_loadWeakRetained(&w);
  P("loadWeakRetained: %d rc %lu\n", r == o, RC(o));
  objc_release(r);
  id w2;
  objc_copyWeak(&w2, &w);
  P("copyWeak: %d\n", weak_is(&w2, o));
  id w3;
  objc_moveWeak(&w3, &w2);
  P("moveWeak: %d src nil %d\n", weak_is(&w3, o), w2 == nil);
  id p = objc_alloc_init(obj_cls());
  P("storeWeak: %d\n", objc_storeWeak(&w3, p) == p);
  P("now p: %d\n", weak_is(&w3, p));
  objc_release(o);
  P("o dead: %d weak nil %d\n", r5_deallocs, weak_is(&w, nil));
  P("loadWeakRetained dead: %d\n", objc_loadWeakRetained(&w) == nil);
  objc_release(p);
  P("p dead: %d weak nil %d\n", r5_deallocs, weak_is(&w3, nil));
  objc_destroyWeak(&w);
  objc_destroyWeak(&w3);
  id z;
  P("initWeak nil: %d %d\n", objc_initWeak(&z, nil) == nil, z == nil);
  objc_destroyWeak(&z);
  P("destroyWeak done\n");
}
