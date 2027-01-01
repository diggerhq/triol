typedef long NSInteger;
typedef double CGFloat;
typedef _Bool BOOL;
#define YES 1
#define nil ((id)0)
typedef struct { CGFloat x, y; } NSPoint;
typedef struct { CGFloat width, height; } NSSize;
typedef struct { NSPoint origin; NSSize size; } NSRect;
typedef struct { unsigned long location, length; } NSRange;

__attribute__((objc_root_class))
@interface NSObject {
    Class runtimeClass;
    int refs;
}
+ (Class)class;
+ (id)alloc;
- (id)init;
- (id)retain;
- (void)release;
- (void)dealloc;
- (BOOL)isKindOfClass:(Class)c;
- (BOOL)respondsToSelector:(SEL)s;
@end
@interface NSView : NSObject {
    NSRect frameRect, boundsRect;
    NSView *child, *parent;
}
- (id)initWithFrame:(NSRect)rect;
- (NSRect)frame;
- (NSRect)bounds;
- (void)setFrameSize:(NSSize)size;
- (void)setBoundsOrigin:(NSPoint)origin;
- (void)addSubview:(NSView *)view;
- (NSView *)superview;
- (void)removeFromSuperview;
@end
@interface NSControl : NSView
@end
