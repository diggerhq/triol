/* What N06 consumes from the objc runtime and from N02's value classes.
 *
 * Tirol-original, Apache-2.0. The shapes follow the public objc runtime C API
 * (object_getClass, object_setClass, class_getInstanceMethod, class_addMethod,
 * objc_allocateClassPair, class_getInstanceVariable) and the public NSNumber /
 * NSString / NSArray / NSNull behaviour, reduced to what KVC, KVO and NSPredicate
 * need. Neither provider is on main yet: tests/stub_rt.c implements this header
 * for host tests. When the real runtime lands this header becomes a thin adapter.
 *
 * Type encodings are the objc ones, reduced to one character per slot and no
 * frame offsets: "v@:i" is -(void)m:(int)x, "@@:" is -(id)m.
 */
#ifndef TK_RT_H
#define TK_RT_H

typedef __SIZE_TYPE__ tk_size;
typedef struct tk_object *id;
typedef struct tk_class *Class;
typedef const char *SEL; /* interned: equal selectors are equal pointers */
typedef void (*IMP)(void);

#define nil ((id)0)

/* ---- runtime */
SEL tk_sel(const char *name);
Class tk_object_getClass(id obj);                 /* the real isa */
Class tk_object_setClass(id obj, Class cls);      /* returns the previous isa */
Class tk_class_message(id obj);                   /* [obj class] (honours overrides) */
const char *tk_class_getName(Class cls);
Class tk_class_getSuperclass(Class cls);
Class tk_getClass(const char *name);
/* Instance method lookup through the superclass chain; *types gets the encoding. */
IMP tk_class_getMethod(Class cls, SEL sel, const char **types);
/* Class method (+) lookup through the superclass chain. */
IMP tk_class_getClassMethod(Class cls, SEL sel, const char **types);
/* Adds to cls itself; 0 if cls already defines sel. */
int tk_class_addMethod(Class cls, SEL sel, IMP imp, const char *types);
Class tk_allocateClassPair(Class super, const char *name);
void tk_registerClassPair(Class cls);
/* Byte offset of the ivar in cls or a superclass, or -1; *type gets its encoding. */
long tk_class_getIvar(Class cls, const char *name, char *type);

/* ---- values (N02). Numbers keep their objCType: 'q' integers, 'd' doubles, 'B' bools. */
id tk_num_ll(long long v);
id tk_num_d(double v);
id tk_num_b(int v);
int tk_is_num(id v);
char tk_num_type(id v);
long long tk_num_ll_value(id v);
double tk_num_d_value(id v);
id tk_str(const char *utf8);
int tk_is_str(id v);
const char *tk_str_utf8(id v);
id tk_arr(tk_size n, const id *items); /* nil items are not allowed */
int tk_is_arr(id v);
tk_size tk_arr_count(id v);
id tk_arr_at(id v, tk_size i);
id tk_null(void);                      /* [NSNull null] */
int tk_is_null(id v);
int tk_is_equal(id a, id b);           /* -isEqual:, nil-safe */
/* -compare: for two numbers or two strings: -1, 0, 1; 2 when not comparable. */
int tk_compare(id a, id b);
/* -description, malloc'd UTF-8; the caller frees. */
char *tk_describe(id v);

/* ---- exceptions: raise calls the installed handler. If it returns, the raising
 * entry point returns nil / 0 without side effects. */
typedef void (*tk_exception_handler)(const char *name, const char *reason);
void tk_raise(const char *name, const char *reason);
void tk_set_exception_handler(tk_exception_handler h);

/* ---- unimplemented entry points. Guest builds trap (T0 UNSUPPORTED); host test
 * builds call the hook. `what` matches [0-9a-z_]{1,32}. */
void tk_unsupported(const char *what);

/* ---- libc subset the core uses (the guest harness provides the same set). */
void *malloc(tk_size n);
void free(void *p);
void *memcpy(void *d, const void *s, tk_size n);
void *memset(void *d, int c, tk_size n);
int strcmp(const char *a, const char *b);
#endif
