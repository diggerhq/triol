// SPDX-License-Identifier: Apache-2.0
// Single-threaded GNU libobjc harness. Extra allocation holds the retain count.
#import "../Private.h"
extern id class_createInstance(Class, NSUInteger);
extern void *object_getIndexedIvars(id);
extern id object_dispose(id);
extern Class class_getSuperclass(Class);
extern unsigned char class_respondsToSelector(Class, SEL);
extern int puts(const char *);
extern _Noreturn void exit(int);
static id pool[512];
static NSUInteger pending, live;
static NSUInteger *refs(id o) { return object_getIndexedIvars(o); }

@implementation NSObject
+ (Class)class { return self; }
+ (instancetype)alloc {
    id o = class_createInstance(self, sizeof(NSUInteger));
    *refs(o) = 1;
    live++;
    return o;
}
+ (instancetype)new { return [[self alloc] init]; }
- (instancetype)init { return self; }
- (id)self { return self; }
- (Class)class { return _isa; }
- (BOOL)isKindOfClass:(Class)c {
    for (Class k = _isa; k; k = class_getSuperclass(k)) if (c == k) return 1;
    return 0;
}
- (BOOL)respondsToSelector:(SEL)s { return class_respondsToSelector(_isa, s); }
- (BOOL)isEqual:(id)o { return self == o; }
- (NSUInteger)hash { return (NSUInteger)self; }
- (id)retain { ++*refs(self); return self; }
- (oneway void)release { if (!--*refs(self)) [self dealloc]; }
- (id)autorelease {
    if (pending == 512) __builtin_trap();
    pool[pending++] = self;
    return self;
}
- (void)dealloc { live--; object_dispose(self); }
- (id)copy { return [self copyWithZone:0]; }
- (id)copyWithZone:(void *)zone { tirol_foundation_unsupported("host_copy"); }
- (NSString *)description { tirol_foundation_unsupported("host_description"); }
@end
_Noreturn void tirol_foundation_unsupported(const char *s) { puts(s); exit(78); }

// Provide test storage for the Darwin CF constant through a separate symbol.
NSString *hostKey __asm__("NSLocalizedDescriptionKey");
extern int probe(void);
extern int control(char);
int main(int argc, char **argv) {
    hostKey = [NSString stringWithUTF8String:"NSLocalizedDescription"];
    int status = argc == 1 ? probe() : control(argv[1][0]);
    while (pending) [pool[--pending] release];
    return live ? 99 : status;
}
