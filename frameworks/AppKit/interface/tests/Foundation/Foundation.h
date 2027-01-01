// Test-only stand-in for Foundation, for compiling the interface headers
// alone. Original; no SDK headers. Replaced by the N-series Foundation.
typedef signed char BOOL;
typedef long NSInteger;
typedef unsigned long NSUInteger;
typedef double CGFloat;
typedef struct { CGFloat x, y; } NSPoint;
typedef struct { CGFloat width, height; } NSSize;
typedef struct { NSPoint origin; NSSize size; } NSRect;
#define nil ((id)0)
#define YES ((BOOL)1)
#define NO ((BOOL)0)
__attribute__((objc_root_class))
@interface NSObject {
    Class isa;
}
+ (id)alloc;
- (id)init;
@end
