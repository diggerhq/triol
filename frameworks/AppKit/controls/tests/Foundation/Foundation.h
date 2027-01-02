// Single-threaded host test root for U03. No SDK headers required.
// Mirrors frameworks/AppKit/core/tests/Foundation (U01 265783f) plus NSString.
typedef signed char BOOL;
typedef long NSInteger;
typedef unsigned long NSUInteger;
typedef struct { double x, y; } NSPoint;
typedef struct { double width, height; } NSSize;
typedef struct { NSPoint origin; NSSize size; } NSRect;
#define nil ((id)0)
#define YES ((BOOL)1)
#define NO ((BOOL)0)
__attribute__((objc_root_class))
@interface NSObject {
    Class isa;
    unsigned refs;
}
+ (id)alloc;
+ (Class)class;
- (id)init;
- (Class)class;
- (id)retain;
- (void)release;
- (void)dealloc;
@end

// STUB: stands in for Foundation's NSString. UTF-8 bytes only.
@interface NSString : NSObject {
    char *bytes;
}
+ (id)stringWithUTF8String:(const char *)s;
- (const char *)UTF8String;
- (NSUInteger)length;
- (BOOL)isEqualToString:(NSString *)other;
@end
