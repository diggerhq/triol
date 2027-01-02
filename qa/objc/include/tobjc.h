/* R05 test declarations (original, Apache-2.0).
 * The public Objective-C runtime interface the suite calls, declared from the
 * documented C API (names, argument and result types). No SDK or objc4 header
 * is used, so the same file builds for the Mac capture and the host run. */
#ifndef TOBJC_H
#define TOBJC_H
/* No system headers: the compiler's own type macros keep it self-contained. */
typedef __SIZE_TYPE__ size_t;
typedef __PTRDIFF_TYPE__ ptrdiff_t;
typedef __UINTPTR_TYPE__ uintptr_t;
typedef __INTPTR_TYPE__ intptr_t;
typedef __UINT8_TYPE__ uint8_t;
typedef __UINT32_TYPE__ uint32_t;
typedef __UINT64_TYPE__ uint64_t;

typedef struct objc_class *Class;
typedef struct objc_object { Class isa; } *id;
typedef struct objc_selector *SEL;
typedef id (*IMP)(id, SEL, ...);
typedef _Bool BOOL;            /* arm64 Darwin: BOOL is bool */
#define YES ((BOOL)1)
#define NO ((BOOL)0)
#define nil ((id)0)
#define Nil ((Class)0)
typedef struct objc_method *Method;
typedef struct objc_ivar *Ivar;
typedef struct objc_property *objc_property_t;
typedef struct objc_category *Category;
#ifdef __OBJC__
@class Protocol;
#else
typedef struct objc_object Protocol;
#endif
struct objc_method_description { SEL name; char *types; };
typedef struct { const char *name; const char *value; } objc_property_attribute_t;
struct objc_super { id receiver; Class super_class; };
enum { OBJC_ASSOCIATION_ASSIGN = 0, OBJC_ASSOCIATION_RETAIN_NONATOMIC = 1,
       OBJC_ASSOCIATION_COPY_NONATOMIC = 3, OBJC_ASSOCIATION_RETAIN = 01401,
       OBJC_ASSOCIATION_COPY = 01403 };
typedef uintptr_t objc_AssociationPolicy;

/* ARC needs an ownership on pointers to object pointers. */
#if __has_feature(objc_arc)
#define R5_UU __unsafe_unretained
#else
#define R5_UU
#endif

/* libc the tests use (libSystem on the Mac, the harness on the host) */
int printf(const char *, ...);
int snprintf(char *, size_t, const char *, ...);
int strcmp(const char *, const char *);
size_t strlen(const char *);
void *malloc(size_t);
void *calloc(size_t, size_t);
void free(void *);
void *memset(void *, int, size_t);

/* messaging */
id objc_msgSend(id, SEL, ...);
id objc_msgSendSuper(struct objc_super *, SEL, ...);
id objc_msgSendSuper2(struct objc_super *, SEL, ...);
void _objc_msgForward(void);

/* classes */
Class objc_getClass(const char *);
Class objc_getMetaClass(const char *);
Class objc_lookUpClass(const char *);
int objc_getClassList(Class *, int);
Class objc_allocateClassPair(Class, const char *, size_t);
void objc_registerClassPair(Class);
void objc_disposeClassPair(Class);
const char **objc_copyClassNamesForImage(const char *, unsigned *);
const char *class_getName(Class);
Class class_getSuperclass(Class);
BOOL class_isMetaClass(Class);
size_t class_getInstanceSize(Class);
Method class_getInstanceMethod(Class, SEL);
Method class_getClassMethod(Class, SEL);
IMP class_getMethodImplementation(Class, SEL);
BOOL class_addMethod(Class, SEL, IMP, const char *);
IMP class_replaceMethod(Class, SEL, IMP, const char *);
BOOL class_addIvar(Class, const char *, size_t, uint8_t, const char *);
Ivar class_getInstanceVariable(Class, const char *);
Ivar *class_copyIvarList(Class, unsigned *);
Method *class_copyMethodList(Class, unsigned *);
Protocol * R5_UU *class_copyProtocolList(Class, unsigned *);
objc_property_t *class_copyPropertyList(Class, unsigned *);
objc_property_t class_getProperty(Class, const char *);
BOOL class_conformsToProtocol(Class, Protocol *);
const char *class_getImageName(Class);
BOOL class_respondsToSelector(Class, SEL);

/* objects */
Class object_getClass(id);
Class object_setClass(id, Class);
const char *object_getClassName(id);
id object_getIvar(id, Ivar);
void object_setIvar(id, Ivar, id);
Ivar object_getInstanceVariable(id, const char *, void **);

/* methods, ivars, selectors, properties, protocols */
SEL method_getName(Method);
IMP method_getImplementation(Method);
const char *method_getTypeEncoding(Method);
unsigned method_getNumberOfArguments(Method);
char *method_copyArgumentType(Method, unsigned);
void method_getArgumentType(Method, unsigned, char *, size_t);
IMP method_setImplementation(Method, IMP);
void method_exchangeImplementations(Method, Method);
const char *ivar_getName(Ivar);
const char *ivar_getTypeEncoding(Ivar);
ptrdiff_t ivar_getOffset(Ivar);
const char *sel_getName(SEL);
SEL sel_registerName(const char *);
SEL sel_getUid(const char *);
const char *property_getName(objc_property_t);
const char *property_getAttributes(objc_property_t);
char *property_copyAttributeValue(objc_property_t, const char *);
Protocol *objc_getProtocol(const char *);
struct objc_method_description protocol_getMethodDescription(Protocol *, SEL, BOOL, BOOL);
struct objc_method_description *protocol_copyMethodDescriptionList(Protocol *, BOOL, BOOL, unsigned *);
Protocol * R5_UU *protocol_copyProtocolList(Protocol *, unsigned *);
const char *protocol_getName(Protocol *);
BOOL protocol_conformsToProtocol(Protocol *, Protocol *);

/* blocks as IMPs */
IMP imp_implementationWithBlock(id);
BOOL imp_removeBlock(IMP);

/* memory management entry points (ARC and MRC) */
id objc_retain(id);
void objc_release(id);
id objc_autorelease(id);
id objc_retainAutorelease(id);
id objc_autoreleaseReturnValue(id);
id objc_retainAutoreleaseReturnValue(id);
id objc_retainAutoreleasedReturnValue(id);
id objc_unsafeClaimAutoreleasedReturnValue(id);
id objc_claimAutoreleasedReturnValue(id);
void objc_storeStrong(id R5_UU *, id);
id objc_retainBlock(id);
void *objc_autoreleasePoolPush(void);
void objc_autoreleasePoolPop(void *);
void *_objc_autoreleasePoolPush(void);
void _objc_autoreleasePoolPop(void *);
id objc_initWeak(id R5_UU *, id);
void objc_destroyWeak(id R5_UU *);
id objc_loadWeak(id R5_UU *);
id objc_loadWeakRetained(id R5_UU *);
id objc_storeWeak(id R5_UU *, id);
void objc_copyWeak(id R5_UU *, id R5_UU *);
void objc_moveWeak(id R5_UU *, id R5_UU *);
id objc_alloc(Class);
id objc_allocWithZone(Class);
id objc_alloc_init(Class);
id objc_opt_new(Class);
id objc_opt_self(id);
Class objc_opt_class(id);
BOOL objc_opt_isKindOfClass(id, Class);
BOOL objc_opt_respondsToSelector(id, SEL);

/* associated objects, @synchronized, properties */
void objc_setAssociatedObject(id, const void *, id, objc_AssociationPolicy);
id objc_getAssociatedObject(id, const void *);
void objc_removeAssociatedObjects(id);
int objc_sync_enter(id);
int objc_sync_exit(id);
id objc_getProperty(id, SEL, ptrdiff_t, BOOL);
void objc_setProperty(id, SEL, ptrdiff_t, id, BOOL, signed char);
void objc_setProperty_atomic(id, SEL, id, ptrdiff_t);
void objc_setProperty_nonatomic(id, SEL, id, ptrdiff_t);
void objc_setProperty_atomic_copy(id, SEL, id, ptrdiff_t);
void objc_setProperty_nonatomic_copy(id, SEL, id, ptrdiff_t);
void objc_copyStruct(void *, const void *, ptrdiff_t, BOOL, BOOL);
void objc_enumerationMutation(id);
void objc_setEnumerationMutationHandler(void (*)(id));

/* exceptions */
void objc_exception_throw(id);
void objc_exception_rethrow(void);
id objc_begin_catch(void *);
void objc_end_catch(void);
void objc_terminate(void);

/* The root class, declared here; libobjc defines it. */
#ifdef __OBJC__
__attribute__((objc_root_class))
@interface NSObject { Class isa; }
+ (void)load;
+ (void)initialize;
+ (id)alloc;
+ (id)allocWithZone:(void *)zone;
+ (id)new;
+ (Class)class;
+ (Class)superclass;
+ (BOOL)instancesRespondToSelector:(SEL)sel;
+ (BOOL)resolveInstanceMethod:(SEL)sel;
+ (BOOL)resolveClassMethod:(SEL)sel;
+ (BOOL)isSubclassOfClass:(Class)c;
- (id)init;
- (void)dealloc;
- (id)self;
- (Class)class;
- (Class)superclass;
- (BOOL)isKindOfClass:(Class)c;
- (BOOL)isMemberOfClass:(Class)c;
- (BOOL)respondsToSelector:(SEL)sel;
- (BOOL)conformsToProtocol:(Protocol *)p;
- (id)retain;
- (void)release;
- (id)autorelease;
- (unsigned long)retainCount;
- (id)copy;
- (id)mutableCopy;
- (id)performSelector:(SEL)sel;
- (id)performSelector:(SEL)sel withObject:(id)o;
- (id)forwardingTargetForSelector:(SEL)sel;
- (IMP)methodForSelector:(SEL)sel;
- (BOOL)isEqual:(id)o;
- (unsigned long)hash;
@end
@protocol NSObject
@end
#endif
#endif
