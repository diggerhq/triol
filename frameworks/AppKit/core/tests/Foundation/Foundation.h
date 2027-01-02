// Single-threaded host test root. No SDK headers required.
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
- (id)retain;
- (void)release;
- (void)dealloc;
@end
