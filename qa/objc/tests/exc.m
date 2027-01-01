/* Exceptions: @throw/@try/@catch/@finally, rethrow, typed catch clauses,
   objc_terminate. Original tests (Apache-2.0), MRC. */
#include "classes.h"

__attribute__((noinline)) static void thrower(int t) {
  @throw [R5Obj withTag:t];
}

TEST(exc_catch_id) {
  @try {
    P("try\n");
    objc_exception_throw([R5Obj withTag:1]);
    P("not reached\n");
  } @catch (id e) {
    P("caught id: %s tag %d\n", object_getClassName(e), ((R5Obj *)e)->tag);
  } @finally {
    P("finally\n");
  }
  P("after\n");
}

@interface R5Other : NSObject
@end
@implementation R5Other
@end

TEST(exc_catch_class) {
  @try {
    thrower(2);
  } @catch (R5Other *e) {
    P("wrong clause\n");
  } @catch (R5Obj *e) {
    P("caught R5Obj tag %d\n", e->tag);
  } @catch (id e) {
    P("catch-all\n");
  }
  @try {
    @throw [R5Other new];
  } @catch (R5Obj *e) {
    P("wrong clause\n");
  } @catch (NSObject *e) {
    P("caught as NSObject: %s\n", object_getClassName(e));
  }
}

TEST(exc_rethrow) {
  @try {
    @try {
      thrower(3);
    } @catch (id e) {
      P("inner caught %d\n", ((R5Obj *)e)->tag);
      @throw;
    } @finally {
      P("inner finally\n");
    }
  } @catch (R5Obj *e) {
    P("outer caught %d\n", e->tag);
  }
  @try {
    @try { thrower(4); } @finally { P("finally on the way out\n"); }
  } @catch (id e) {
    P("outer caught %d\n", ((R5Obj *)e)->tag);
  }
}

TEST(exc_terminate) {
  P("before terminate\n");
  objc_terminate();
  P("not reached\n");
}
