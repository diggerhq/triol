// SDK-free declarations for the arm64 Objective-C ABI.
extern id objc_getClass(const char *);
extern id class_createInstance(Class, unsigned long);
extern id object_dispose(id);
extern _Bool class_conformsToProtocol(Class, Protocol *);
extern id objc_msgSend(id, SEL, ...);
extern int printf(const char *, ...);

@protocol Greeting
- (const char *)greeting;
@end

__attribute__((objc_root_class))
@interface Messenger <Greeting> {
    Class isa;
    int initialized;
}
+ (id)alloc;
- (id)init;
- (int)ready;
@end

@implementation Messenger
+ (id)alloc { return class_createInstance(self, 0); }
- (id)init { initialized = 1; return self; }
- (int)ready { return initialized; }
- (const char *)greeting { return "base"; }
@end

@implementation Messenger (Local)
#ifdef WRONG_SELECTOR
- (const char *)otherGreeting
#else
- (const char *)greeting
#endif
{ return "Tirol"; }
@end

int main(void) {
    @autoreleasepool {
        // Keep both sends observable even on targets supporting objc_alloc_init.
        id (*send)(id, SEL) = (id (*)(id, SEL))objc_msgSend;
        Class cls = objc_getClass("Messenger");
        if (!cls) return 1;
        Messenger *m = send(send((id)cls, @selector(alloc)), @selector(init));
        if (![m ready]) return 2;
        int conforms = class_conformsToProtocol(cls, @protocol(Greeting));
        int written = printf("Hello, %s!\nGreeting: %d\n", [m greeting], conforms);
        object_dispose(m);
        if (!conforms || written < 0) return 3;
    }
    return 0;
}
