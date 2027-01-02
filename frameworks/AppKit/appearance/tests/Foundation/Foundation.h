// U10 test stub of the Foundation surface the appearance slice uses.
// Single-threaded host root, original, no SDK headers. Replaced by the real
// Foundation (N01) at integration.
#include <stddef.h>
#include <stdint.h>
typedef signed char BOOL;
typedef long NSInteger;
typedef unsigned long NSUInteger;
typedef double CGFloat;
typedef struct { CGFloat x, y; } NSPoint;
typedef struct { CGFloat width, height; } NSSize;
typedef struct { NSPoint origin; NSSize size; } NSRect;
static inline NSRect NSMakeRect(CGFloat x, CGFloat y, CGFloat w, CGFloat h) {
    NSRect r = {{x, y}, {w, h}};
    return r;
}
static inline NSSize NSMakeSize(CGFloat w, CGFloat h) {
    NSSize s = {w, h};
    return s;
}
#define nil ((id)0)
#define YES ((BOOL)1)
#define NO ((BOOL)0)

__attribute__((objc_root_class))
@interface NSObject {
    Class isa_; // first word: the class pointer
    unsigned refs;
}
+ (id)alloc;
+ (Class)class;
- (id)init;
- (id)retain;
- (void)release;
- (id)autorelease;
- (void)dealloc;
- (BOOL)isEqual:(id)other;
- (Class)class;
@end

@interface NSString : NSObject
+ (id)stringWithUTF8String:(const char *)s;
- (const char *)UTF8String;
- (NSUInteger)length;
- (BOOL)isEqualToString:(NSString *)other;
@end

// Layout fixed by the compiler's GNUstep v1 literal: {isa, c_string, len}.
// Its own root so NSObject's ivars do not shift the fields.
__attribute__((objc_root_class))
@interface NSConstantString {
    Class isa_; // first word: the class pointer
    const char *c_string;
    unsigned int len;
}
- (const char *)UTF8String;
- (NSUInteger)length;
- (BOOL)isEqualToString:(NSString *)other;
- (BOOL)isEqual:(id)other;
- (id)retain;
- (void)release;
- (id)autorelease;
- (Class)class;
@end

// The GCC runtime (Debian libobjc4) retypes every literal to its built-in
// NXConstantString, same layout; tests/root.m adds the string methods to it.
__attribute__((objc_root_class))
@interface NXConstantString {
    Class isa_;
    const char *c_string;
    unsigned int len;
}
@end

@interface NSArray : NSObject
+ (id)arrayWithObjects:(id *)objs count:(NSUInteger)n;
- (NSUInteger)count;
- (id)objectAtIndex:(NSUInteger)i;
@end

// Stub bundle: a flat resource directory, like Contents/Resources.
@interface NSBundle : NSObject
+ (NSBundle *)mainBundle;
+ (void)setMainResourcePath:(const char *)path; // test hook
- (NSString *)resourcePath;
@end
