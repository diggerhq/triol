// U06 host test root. Stands in for N01/N03 Foundation. No SDK headers.
#ifndef U06_FOUNDATION_STUB
#define U06_FOUNDATION_STUB
typedef signed char BOOL;
typedef long NSInteger;
typedef unsigned long NSUInteger;
typedef struct { double x, y; } NSPoint;
typedef struct { double width, height; } NSSize;
typedef struct { NSPoint origin; NSSize size; } NSRect;
#define nil ((id)0)
#define YES ((BOOL)1)
#define NO ((BOOL)0)
#define NSNotFound ((NSInteger)0x7fffffffffffffffL)

__attribute__((objc_root_class))
@interface NSObject {
    Class isa;  // sole ivar: literals are laid out {isa, bytes, len}
}
+ (id)alloc;
+ (Class)class;
- (id)init;
- (id)retain;
- (void)release;
- (void)dealloc;
- (Class)class;
- (BOOL)isKindOfClass:(Class)c;
- (BOOL)respondsToSelector:(SEL)s;
- (id)performSelector:(SEL)s withObject:(id)o;
@end

@protocol NSObject
@end

// Immutable UTF-8 bytes. Only what U06 needs.
@interface NSString : NSObject
+ (id)stringWithUTF8String:(const char *)s;
- (const char *)UTF8String;
- (NSUInteger)length;
- (BOOL)isEqualToString:(NSString *)other;
@end

@interface NSConstantString : NSString {
    const char *bytes;
    unsigned int len;
}
@end
#endif
