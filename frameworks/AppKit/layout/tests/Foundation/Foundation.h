// U07 test stub: the Foundation subset the layout code needs. Not a Foundation.
// Single-threaded host test root; no SDK headers. Replaced when N-series lands.
typedef signed char BOOL;
typedef long NSInteger;
typedef unsigned long NSUInteger;
typedef double CGFloat;
typedef struct { CGFloat x, y; } NSPoint;
typedef struct { CGFloat width, height; } NSSize;
typedef struct { NSPoint origin; NSSize size; } NSRect;
typedef struct { CGFloat top, left, bottom, right; } NSEdgeInsets;
#define nil ((id)0)
#define YES ((BOOL)1)
#define NO ((BOOL)0)
static inline NSRect NSMakeRect(CGFloat x, CGFloat y, CGFloat w, CGFloat h) {
    NSRect r = {{x, y}, {w, h}};
    return r;
}
static inline NSSize NSMakeSize(CGFloat w, CGFloat h) {
    NSSize s = {w, h};
    return s;
}
__attribute__((objc_root_class))
@interface NSObject {
    Class isa;
    unsigned refs;
}
+ (id)alloc;
+ (Class)class;
- (Class)class;
- (id)init;
- (id)retain;
- (void)release;
- (void)dealloc;
- (BOOL)isKindOfClass:(Class)c;
@end
