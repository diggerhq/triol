// STUB (test configuration only): the few Foundation classes the AX layer
// needs, until the real Foundation lands. Single-threaded. No SDK headers.
#ifndef TIROL_TEST_FOUNDATION_H
#define TIROL_TEST_FOUNDATION_H
#include <stddef.h>
typedef signed char BOOL;
typedef long NSInteger;
typedef unsigned long NSUInteger;
typedef struct { double x, y; } NSPoint;
typedef struct { double width, height; } NSSize;
typedef struct { NSPoint origin; NSSize size; } NSRect;
typedef struct objc_selector *SEL;
static inline NSRect NSMakeRect(double x, double y, double w, double h) {
    NSRect r = {{x, y}, {w, h}};
    return r;
}
#define nil ((id)0)
#define YES ((BOOL)1)
#define NO ((BOOL)0)

__attribute__((objc_root_class))
@interface NSObject {
    Class cls_; // the runtime's class pointer (first word)
    unsigned refs;
}
+ (id)alloc;
+ (id)new;
+ (Class)class;
- (Class)class;
- (id)init;
- (id)retain;
- (void)release;
- (id)autorelease;
- (void)dealloc;
- (BOOL)isKindOfClass:(Class)c;
- (BOOL)respondsToSelector:(SEL)s;
- (BOOL)isEqual:(id)other;
@end

@interface NSString : NSObject {
    char *bytes;
    NSUInteger len;
}
+ (id)stringWithUTF8String:(const char *)s;
- (id)initWithUTF8String:(const char *)s;
- (const char *)UTF8String;
- (NSUInteger)length;
@end

@interface NSNumber : NSObject {
    double d;
    BOOL isBool;
}
+ (id)numberWithDouble:(double)v;
+ (id)numberWithBool:(BOOL)v;
- (double)doubleValue;
- (BOOL)boolValue;
- (BOOL)isBoolean; // stub-only: stands in for objCType == 'c'
@end

@interface NSArray : NSObject {
    id *items;
    NSUInteger n, cap;
}
+ (id)array;
+ (id)arrayWithObjects:(const id *)objs count:(NSUInteger)count;
- (NSUInteger)count;
- (id)objectAtIndex:(NSUInteger)i;
- (NSUInteger)indexOfObjectIdenticalTo:(id)o; // NSNotFound when absent
@end

@interface NSMutableArray : NSArray
- (void)addObject:(id)o;
- (void)removeObjectIdenticalTo:(id)o;
@end

#define NSNotFound ((NSUInteger)-1)

// Test pool: -autorelease parks an object until TFDrain().
void TFDrain(void);
extern int TFLive; // live NSObject instances, for leak checks
#endif
