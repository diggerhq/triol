// STUB (test configuration only). See Foundation.h.
#import <Foundation/Foundation.h>
#include <stdlib.h>
#include <string.h>

extern id class_createInstance(Class, size_t);
extern id object_dispose(id);
extern Class class_getSuperclass(Class);
extern BOOL class_respondsToSelector(Class, SEL);

int TFLive;
static id pool[4096];
static size_t npool;

void TFDrain(void) {
    while (npool)
        [pool[--npool] release];
}

@implementation NSObject
+ (Class)class { return self; }
- (Class)class { return cls_; } // object_getClass is inline-only in GCC's runtime
+ (id)alloc {
    NSObject *o = class_createInstance(self, 0);
    o->refs = 1;
    TFLive++;
    return o;
}
+ (id)new { return [[self alloc] init]; }
- (id)init { return self; }
- (id)retain { refs++; return self; }
- (void)release { if (!--refs) [self dealloc]; }
- (id)autorelease {
    if (npool == sizeof pool / sizeof pool[0])
        abort(); // fixed maximum; a test that overflows is a test bug
    pool[npool++] = self;
    return self;
}
- (void)dealloc { TFLive--; object_dispose(self); }
- (BOOL)isKindOfClass:(Class)c {
    for (Class k = cls_; k; k = class_getSuperclass(k))
        if (k == c) return YES;
    return NO;
}
- (BOOL)respondsToSelector:(SEL)s { return class_respondsToSelector(cls_, s); }
- (BOOL)isEqual:(id)other { return self == other; }
@end

@implementation NSString
+ (id)stringWithUTF8String:(const char *)s { return [[[self alloc] initWithUTF8String:s] autorelease]; }
- (id)initWithUTF8String:(const char *)s {
    len = strlen(s);
    bytes = malloc(len + 1);
    memcpy(bytes, s, len + 1);
    return self;
}
- (const char *)UTF8String { return bytes; }
- (NSUInteger)length { return len; }
- (BOOL)isEqual:(id)o {
    return o == self || ([o isKindOfClass:[NSString class]] && strcmp(bytes, [o UTF8String]) == 0);
}
- (void)dealloc { free(bytes); [super dealloc]; }
@end

@implementation NSNumber
+ (id)numberWithDouble:(double)v { NSNumber *x = [[self alloc] init]; x->d = v; return [x autorelease]; }
+ (id)numberWithBool:(BOOL)v { NSNumber *x = [[self alloc] init]; x->d = v ? 1 : 0; x->isBool = YES; return [x autorelease]; }
- (double)doubleValue { return d; }
- (BOOL)boolValue { return d != 0; }
- (BOOL)isBoolean { return isBool; }
- (BOOL)isEqual:(id)o { return [o isKindOfClass:[NSNumber class]] && [o doubleValue] == d; }
@end

@implementation NSArray
+ (id)array { return [[[self alloc] init] autorelease]; }
+ (id)arrayWithObjects:(const id *)objs count:(NSUInteger)count {
    NSMutableArray *a = [[NSMutableArray alloc] init];
    for (NSUInteger i = 0; i < count; i++)
        [a addObject:objs[i]];
    return [a autorelease];
}
- (NSUInteger)count { return n; }
- (id)objectAtIndex:(NSUInteger)i {
    if (i >= n) abort();
    return items[i];
}
- (NSUInteger)indexOfObjectIdenticalTo:(id)o {
    for (NSUInteger i = 0; i < n; i++)
        if (items[i] == o) return i;
    return NSNotFound;
}
- (void)dealloc {
    for (NSUInteger i = 0; i < n; i++)
        [items[i] release];
    free(items);
    [super dealloc];
}
@end

@implementation NSMutableArray
- (void)addObject:(id)o {
    if (n == cap) {
        cap = cap ? cap * 2 : 4;
        items = realloc(items, cap * sizeof(id));
        if (!items) abort();
    }
    items[n++] = [o retain];
}
- (void)removeObjectIdenticalTo:(id)o {
    NSUInteger i = [self indexOfObjectIdenticalTo:o];
    if (i == NSNotFound) return;
    memmove(items + i, items + i + 1, (n - i - 1) * sizeof(id));
    n--;
    [o release];
}
@end
