/* Introspection and metadata: classes, metaclasses, methods, ivars,
   properties, protocols, selectors, images, dynamic classes.
   Original tests (Apache-2.0), MRC. */
#include "classes.h"

struct R5Pair { int a; int b; };

@protocol R5BaseProto
- (void)baseThing;
@end
@protocol R5Proto <R5BaseProto>
- (int)req;
@optional
- (void)opt:(int)x;
@required
+ (int)clsReq;
@end

@interface R5Meta : NSObject <R5Proto> {
  int ivInt;
  id ivObj;
  double ivDbl;
  R5Obj *ivName;
  int ivCount;
}
@property (nonatomic, copy) R5Obj *name;
@property (readonly) int count;
- (int)ivInt;
- (void)setIvInt:(int)v;
- (id)objAt:(long)i with:(double)d;
@end
@implementation R5Meta
@synthesize name = ivName;
@synthesize count = ivCount;
- (int)ivInt { return ivInt; }
- (void)setIvInt:(int)v { ivInt = v; }
- (id)objAt:(long)i with:(double)d { return nil; }
- (void)baseThing {}
- (int)req { return 1; }
+ (int)clsReq { return 2; }
@end
@interface R5MetaSub : R5Meta
@end
@implementation R5MetaSub
@end

static int cmpstr(const char *a, const char *b) { return strcmp(a, b); }
static void sort_names(const char **v, unsigned n) {
  for (unsigned i = 1; i < n; i++)
    for (unsigned j = i; j > 0 && cmpstr(v[j - 1], v[j]) > 0; j--) {
      const char *t = v[j]; v[j] = v[j - 1]; v[j - 1] = t;
    }
}
static const char *base_name(const char *p) {
  const char *b = p;
  for (; p && *p; p++) if (*p == '/') b = p + 1;
  return b;
}

TEST(class_lookup) {
  Class c = objc_getClass("R5Obj");
  P("getClass name: %s\n", class_getName(c));
  P("lookUpClass same: %d\n", objc_lookUpClass("R5Obj") == c);
  P("getClass unknown: %d\n", objc_getClass("R5NoSuchClass") == Nil);
  P("lookUpClass unknown: %d\n", objc_lookUpClass("R5NoSuchClass") == Nil);
  Class m = objc_getMetaClass("R5Obj");
  P("metaclass: %d %d %d\n", m == object_getClass((id)c), class_isMetaClass(m), class_isMetaClass(c));
  P("metaclass name: %s\n", class_getName(m));
  P("super: %s\n", class_getName(class_getSuperclass(c)));
  P("root super nil: %d\n", class_getSuperclass(objc_getClass("NSObject")) == Nil);
  Class rootmeta = objc_getMetaClass("NSObject");
  P("root meta super is root: %d\n", class_getSuperclass(rootmeta) == objc_getClass("NSObject"));
  P("root meta isa self: %d\n", object_getClass((id)rootmeta) == rootmeta);
  P("meta super is super meta: %d\n", class_getSuperclass(m) == rootmeta);
  P("sizes: %lu %lu %lu\n", (unsigned long)class_getInstanceSize(objc_getClass("NSObject")),
    (unsigned long)class_getInstanceSize(c), (unsigned long)class_getInstanceSize(objc_getClass("R5Meta")));
  P("nil names: %s %s\n", class_getName(Nil), object_getClassName(nil));
  P("object_getClass nil: %d\n", object_getClass(nil) == Nil);
  P("NSObject via symbol: %d\n", (Class)[NSObject class] == objc_getClass("NSObject"));
}

TEST(class_list_and_images) {
  int n = objc_getClassList(0, 0);
  P("count positive: %d\n", n > 10);
  Class *all = malloc(sizeof(Class) * (unsigned)n);
  int m = objc_getClassList(all, n);
  int found = 0, foundRoot = 0;
  for (int i = 0; i < m; i++) {
    if (all[i] == objc_getClass("R5Meta")) found = 1;
    if (all[i] == objc_getClass("NSObject")) foundRoot = 1;
  }
  P("same count: %d\n", m == n);
  P("lists R5Meta and NSObject: %d %d\n", found, foundRoot);
  const char *img = class_getImageName(objc_getClass("R5Meta"));
  P("image: %s\n", base_name(img));
  P("NSObject image: %s\n", base_name(class_getImageName(objc_getClass("NSObject"))));
  unsigned k = 0;
  const char **names = objc_copyClassNamesForImage(img, &k);
  int has = 0, mine = 0;
  for (unsigned i = 0; i < k; i++) if (strcmp(names[i], "R5Meta") == 0) has = 1;
  for (int i = 0; i < m; i++) {
    const char *in = class_getImageName(all[i]);
    if (in && strcmp(in, img) == 0) mine++;
  }
  P("names for image has R5Meta: %d\n", has);
  P("names match class list: %d\n", (int)k == mine);
  free(names);
  free(all);
  unsigned z = 7;
  P("unknown image: %d %u\n", objc_copyClassNamesForImage("/no/such/image", &z) == 0, z);
}

TEST(selectors) {
  SEL a = sel_registerName("r5Selector:with:");
  P("register == getUid: %d\n", a == sel_getUid("r5Selector:with:"));
  P("register == @selector: %d\n", a == @selector(r5Selector:with:));
  P("name: %s\n", sel_getName(a));
  P("distinct: %d\n", a != sel_registerName("r5Selector:"));
  P("init name: %s\n", sel_getName(@selector(init)));
  P("nil sel name: %s\n", sel_getName((SEL)0));
}

TEST(methods) {
  Class c = objc_getClass("R5Meta");
  Method m = class_getInstanceMethod(c, S("setIvInt:"));
  P("name: %s\n", sel_getName(method_getName(m)));
  P("types: %s\n", method_getTypeEncoding(m));
  P("args: %u\n", method_getNumberOfArguments(m));
  char *t0 = method_copyArgumentType(m, 0), *t1 = method_copyArgumentType(m, 1), *t2 = method_copyArgumentType(m, 2);
  P("copyArgumentType: %s %s %s out-of-range %d\n", t0, t1, t2, method_copyArgumentType(m, 3) == 0);
  free(t0); free(t1); free(t2);
  char buf[16];
  method_getArgumentType(m, 2, buf, sizeof buf);
  P("getArgumentType: %s\n", buf);
  method_getArgumentType(m, 9, buf, sizeof buf);
  P("getArgumentType out-of-range empty: %d\n", buf[0] == 0);
  Method o = class_getInstanceMethod(c, S("objAt:with:"));
  P("objAt types: %s args %u\n", method_getTypeEncoding(o), method_getNumberOfArguments(o));
  P("ivInt types: %s\n", method_getTypeEncoding(class_getInstanceMethod(c, S("ivInt"))));
  Method cm = class_getClassMethod(c, S("clsReq"));
  P("class method: %s %s\n", sel_getName(method_getName(cm)), method_getTypeEncoding(cm));
  P("class method not instance: %d\n", class_getInstanceMethod(c, S("clsReq")) == 0);
  P("inherited is root's: %d\n",
    class_getInstanceMethod(objc_getClass("R5MetaSub"), S("init")) == class_getInstanceMethod(objc_getClass("NSObject"), S("init")));
  P("imp agrees: %d\n", method_getImplementation(m) == class_getMethodImplementation(c, S("setIvInt:")));
  P("missing: %d\n", class_getInstanceMethod(c, S("r5Missing")) == 0);
  unsigned n = 0;
  Method *list = class_copyMethodList(c, &n);
  const char *names[32];
  for (unsigned i = 0; i < n && i < 32; i++) names[i] = sel_getName(method_getName(list[i]));
  sort_names(names, n);
  P("instance methods %u:", n);
  for (unsigned i = 0; i < n; i++) P(" %s", names[i]);
  P("\n");
  P("list null-terminated: %d\n", list[n] == 0);
  free(list);
  list = class_copyMethodList(object_getClass((id)c), &n);
  P("class methods %u: %s\n", n, n ? sel_getName(method_getName(list[0])) : "-");
  free(list);
  list = class_copyMethodList(objc_getClass("R5MetaSub"), &n);
  P("subclass own methods: %u %d\n", n, list == 0);
}

TEST(ivars) {
  Class c = objc_getClass("R5Meta");
  unsigned n = 0;
  Ivar *iv = class_copyIvarList(c, &n);
  P("ivars %u\n", n);
  for (unsigned i = 0; i < n; i++)
    P("  %s %s %ld\n", ivar_getName(iv[i]), ivar_getTypeEncoding(iv[i]), (long)ivar_getOffset(iv[i]));
  free(iv);
  Ivar one = class_getInstanceVariable(c, "ivDbl");
  P("getInstanceVariable: %s\n", ivar_getName(one));
  P("inherited isa ivar: %s\n", ivar_getName(class_getInstanceVariable(objc_getClass("R5MetaSub"), "ivObj")));
  P("missing: %d\n", class_getInstanceVariable(c, "nope") == 0);
  id o = objc_alloc_init(c);
  id v = objc_alloc_init(objc_getClass("R5Obj"));
  object_setIvar(o, class_getInstanceVariable(c, "ivObj"), v);
  P("object_getIvar: %d\n", object_getIvar(o, class_getInstanceVariable(c, "ivObj")) == v);
  void *out = 0;
  Ivar got = object_getInstanceVariable(o, "ivObj", &out);
  P("object_getInstanceVariable: %s %d\n", ivar_getName(got), out == (void *)v);
  P("subclass ivars: %u\n", (free(class_copyIvarList(objc_getClass("R5MetaSub"), &n)), n));
}

TEST(properties) {
  Class c = objc_getClass("R5Meta");
  unsigned n = 0;
  objc_property_t *props = class_copyPropertyList(c, &n);
  const char *names[8];
  for (unsigned i = 0; i < n && i < 8; i++) names[i] = property_getName(props[i]);
  sort_names(names, n);
  P("properties %u:", n);
  for (unsigned i = 0; i < n; i++) P(" %s", names[i]);
  P("\n");
  free(props);
  objc_property_t p = class_getProperty(c, "name");
  P("name attrs: %s\n", property_getAttributes(p));
  char *T = property_copyAttributeValue(p, "T"), *V = property_copyAttributeValue(p, "V"),
       *C = property_copyAttributeValue(p, "C");
  P("T=%s V=%s C=[%s] R missing %d\n", T, V, C, property_copyAttributeValue(p, "R") == 0);
  free(T); free(V); free(C);
  P("count attrs: %s\n", property_getAttributes(class_getProperty(c, "count")));
  P("missing: %d\n", class_getProperty(c, "nope") == 0);
  P("subclass sees inherited: %d\n", class_getProperty(objc_getClass("R5MetaSub"), "name") == p);
}

TEST(protocols) {
  Protocol *p = objc_getProtocol("R5Proto");
  Protocol *b = objc_getProtocol("R5BaseProto");
  P("found: %d %d same as @protocol: %d\n", p != 0, b != 0, p == @protocol(R5Proto));
  P("names: %s %s\n", protocol_getName(p), protocol_getName(b));
  P("unknown: %d\n", objc_getProtocol("R5NoProto") == 0);
  Class c = objc_getClass("R5Meta");
  P("class conforms: %d %d\n", class_conformsToProtocol(c, p), class_conformsToProtocol(c, b));
  P("subclass class_conforms: %d\n", class_conformsToProtocol(objc_getClass("R5MetaSub"), p));
  P("subclass -conformsToProtocol: %d\n",
    ((BOOL (*)(id, SEL, Protocol *))objc_msgSend)((id)objc_getClass("R5MetaSub"), S("conformsToProtocol:"), p));
  P("protocol conforms: %d %d\n", protocol_conformsToProtocol(p, b), protocol_conformsToProtocol(b, p));
  struct objc_method_description d = protocol_getMethodDescription(p, S("req"), YES, YES);
  P("req: %s %s\n", sel_getName(d.name), d.types);
  d = protocol_getMethodDescription(p, S("opt:"), NO, YES);
  P("opt: %s %s\n", sel_getName(d.name), d.types);
  d = protocol_getMethodDescription(p, S("opt:"), YES, YES);
  P("opt as required: %d\n", d.name == 0);
  d = protocol_getMethodDescription(p, S("clsReq"), YES, NO);
  P("clsReq: %s %s\n", sel_getName(d.name), d.types);
  d = protocol_getMethodDescription(p, S("baseThing"), YES, YES);
  P("inherited req: %s\n", d.name ? sel_getName(d.name) : "(none)");
  unsigned n = 0;
  struct objc_method_description *l = protocol_copyMethodDescriptionList(p, YES, YES, &n);
  P("required instance list: %u %s\n", n, n ? sel_getName(l[0].name) : "-");
  free(l);
  l = protocol_copyMethodDescriptionList(p, NO, NO, &n);
  P("optional class list: %u %d\n", n, l == 0);
  Protocol **pl = protocol_copyProtocolList(p, &n);
  P("incorporated: %u %s\n", n, n ? protocol_getName(pl[0]) : "-");
  free(pl);
  pl = class_copyProtocolList(c, &n);
  P("class protocols: %u %s\n", n, n ? protocol_getName(pl[0]) : "-");
  free(pl);
}

/* --- method replacement and the method cache ---
   Each test sends a message first so the runtime caches the IMP, then changes
   the method and sends again: a stale cache shows up as the old result.
   These tests avoid retain/release so they isolate the cache. */
@interface R5Cache : NSObject
- (int)a;
- (int)b;
+ (int)ca;
+ (int)cb;
@end
@implementation R5Cache
- (int)a { return 1; }
- (int)b { return 2; }
+ (int)ca { return 10; }
+ (int)cb { return 20; }
@end
@interface R5CacheSub : R5Cache
@end
@implementation R5CacheSub
@end
static int imp_three(id s, SEL c) { return 3; }
static int imp_four(id s, SEL c) { return 4; }
static int imp_five(id s, SEL c) { return 5; }

TEST(cache_set_implementation) {
  Class c = objc_getClass("R5Cache");
  id o = objc_alloc(c);
  P("before: %d %d\n", MSG_I(o, S("a")), MSG_I(o, S("a")));
  Method m = class_getInstanceMethod(c, S("a"));
  IMP old = method_setImplementation(m, (IMP)imp_three);
  P("after: %d\n", MSG_I(o, S("a")));
  P("returned old: %d\n", ((int (*)(id, SEL))old)(o, S("a")));
  method_setImplementation(m, old);
  P("restored: %d\n", MSG_I(o, S("a")));
}

TEST(cache_exchange) {
  Class c = objc_getClass("R5Cache");
  id o = objc_alloc(c);
  P("before: %d %d\n", MSG_I(o, S("a")), MSG_I(o, S("b")));
  method_exchangeImplementations(class_getInstanceMethod(c, S("a")), class_getInstanceMethod(c, S("b")));
  P("after: %d %d\n", MSG_I(o, S("a")), MSG_I(o, S("b")));
  P("class before: %d %d\n", MSG_I(c, S("ca")), MSG_I(c, S("cb")));
  method_exchangeImplementations(class_getClassMethod(c, S("ca")), class_getClassMethod(c, S("cb")));
  P("class after: %d %d\n", MSG_I(c, S("ca")), MSG_I(c, S("cb")));
}

TEST(cache_replace_method) {
  Class c = objc_getClass("R5Cache");
  id o = objc_alloc(c);
  P("before: %d\n", MSG_I(o, S("b")));
  IMP old = class_replaceMethod(c, S("b"), (IMP)imp_four, "i16@0:8");
  P("after: %d old %d\n", MSG_I(o, S("b")), ((int (*)(id, SEL))old)(o, S("b")));
  P("replace adds when missing: %d\n", class_replaceMethod(c, S("r5New"), (IMP)imp_five, "i16@0:8") == 0);
  P("new: %d\n", MSG_I(o, S("r5New")));
}

TEST(cache_subclass_override) {
  Class sub = objc_getClass("R5CacheSub");
  id o = objc_alloc(sub);
  P("inherited: %d %d\n", MSG_I(o, S("a")), MSG_I(o, S("a")));
  P("addMethod: %d\n", class_addMethod(sub, S("a"), (IMP)imp_three, "i16@0:8"));
  P("override: %d\n", MSG_I(o, S("a")));
  P("base unchanged: %d\n", MSG_I(objc_alloc(objc_getClass("R5Cache")), S("a")));
  P("addMethod again: %d\n", class_addMethod(sub, S("a"), (IMP)imp_four, "i16@0:8"));
  P("still: %d\n", MSG_I(o, S("a")));
  P("class addMethod: %d\n", class_addMethod(object_getClass((id)sub), S("ca"), (IMP)imp_five, "i16@0:8"));
  P("class override: %d base %d\n", MSG_I(sub, S("ca")), MSG_I(objc_getClass("R5Cache"), S("ca")));
}

static int imp_sel_len(id s, SEL c) { return (int)strlen(sel_getName(c)); }
TEST(cache_growth) {
  /* Enough selectors to make the cache grow several times, then change one. */
  Class c = objc_getClass("R5CacheSub");
  id o = objc_alloc(c);
  char name[32];
  int total = 0;
  for (int i = 0; i < 300; i++) {
    snprintf(name, sizeof name, "r5grow%d", i);
    class_addMethod(c, S(name), (IMP)imp_sel_len, "i16@0:8");
  }
  for (int round = 0; round < 3; round++)
    for (int i = 0; i < 300; i++) {
      snprintf(name, sizeof name, "r5grow%d", i);
      total += MSG_I(o, S(name));
    }
  P("total: %d\n", total);
  method_setImplementation(class_getInstanceMethod(c, S("r5grow150")), (IMP)imp_three);
  P("changed: %d neighbour %d\n", MSG_I(o, S("r5grow150")), MSG_I(o, S("r5grow151")));
  P("inherited still: %d\n", MSG_I(o, S("b")));
}

/* --- classes made at run time --- */
static int dyn_count(id self, SEL _cmd) {
  return *(int *)((char *)self + ivar_getOffset(class_getInstanceVariable(object_getClass(self), "count")));
}
TEST(dynamic_class) {
  Class base = objc_getClass("R5Obj");
  Class c = objc_allocateClassPair(base, "R5Dyn", 0);
  P("allocated: %d name %s\n", c != Nil, class_getName(c));
  P("duplicate name: %d\n", objc_allocateClassPair(base, "R5Obj", 0) == Nil);
  P("addIvar: %d %d dup %d\n", class_addIvar(c, "count", sizeof(int), 2, "i"),
    class_addIvar(c, "obj", sizeof(id), 3, "@"), class_addIvar(c, "count", sizeof(int), 2, "i"));
  P("addMethod: %d dup %d\n", class_addMethod(c, S("dynCount"), (IMP)dyn_count, "i16@0:8"),
    class_addMethod(c, S("dynCount"), (IMP)dyn_count, "i16@0:8"));
  P("not visible before register: %d\n", objc_lookUpClass("R5Dyn") == Nil);
  objc_registerClassPair(c);
  P("registered: %d super %s\n", objc_getClass("R5Dyn") == c, class_getName(class_getSuperclass(c)));
  P("addIvar after register: %d\n", class_addIvar(c, "late", sizeof(int), 2, "i"));
  P("meta: %d\n", objc_getMetaClass("R5Dyn") == object_getClass((id)c));
  P("size: %lu\n", (unsigned long)class_getInstanceSize(c));
  unsigned n = 0;
  Ivar *iv = class_copyIvarList(c, &n);
  for (unsigned i = 0; i < n; i++)
    P("ivar %s %s %ld\n", ivar_getName(iv[i]), ivar_getTypeEncoding(iv[i]), (long)ivar_getOffset(iv[i]));
  free(iv);
  id o = objc_alloc_init(c);
  *(int *)((char *)o + ivar_getOffset(class_getInstanceVariable(c, "count"))) = 7;
  P("dynCount: %d\n", MSG_I(o, S("dynCount")));
  P("inherited tag ivar offset: %ld\n", (long)ivar_getOffset(class_getInstanceVariable(c, "tag")));
  id v = objc_alloc_init(base);
  object_setIvar(o, class_getInstanceVariable(c, "obj"), v);
  void *out = 0;
  object_getInstanceVariable(o, "obj", &out);
  P("obj ivar: %d %d\n", object_getIvar(o, class_getInstanceVariable(c, "obj")) == v, out == (void *)v);
  P("isKind base: %d\n", objc_opt_isKindOfClass(o, base));

  Class t = objc_allocateClassPair(objc_getClass("NSObject"), "R5Tmp", 0);
  objc_registerClassPair(t);
  P("tmp registered: %d\n", objc_lookUpClass("R5Tmp") == t);
  objc_disposeClassPair(t);
  P("tmp disposed: %d\n", objc_lookUpClass("R5Tmp") == Nil);
  Class u = objc_allocateClassPair(objc_getClass("NSObject"), "R5Unreg", 0);
  objc_disposeClassPair(u);
  P("unregistered disposed: %d\n", objc_lookUpClass("R5Unreg") == Nil);
  P("name reusable: %d\n", objc_allocateClassPair(objc_getClass("NSObject"), "R5Tmp", 0) != Nil);
}

TEST(object_set_class) {
  Class a = objc_getClass("R5Meta"), b = objc_getClass("R5MetaSub");
  id o = objc_alloc_init(a);
  P("before: %s\n", object_getClassName(o));
  P("returns old: %d\n", object_setClass(o, b) == a);
  P("after: %s %d\n", object_getClassName(o), object_getClass(o) == b);
  P("class method: %s\n", class_getName(MSG_O(o, S("class"))));
  P("set on nil: %d\n", object_setClass(nil, a) == Nil);
}

extern void *_objc_empty_cache;
extern void *_objc_empty_vtable;
TEST(abi_symbols) {
  /* read through volatile so the reference survives as an import */
  void *volatile cache = &_objc_empty_cache, *volatile vtable = &_objc_empty_vtable;
  P("empty cache: %d\n", cache != 0);
  P("empty vtable: %d\n", vtable != 0);
}
