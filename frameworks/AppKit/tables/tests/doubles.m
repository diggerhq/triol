#import <AppKit/NSTableColumn.h>
#import <Foundation/NSArray.h>
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

extern id class_createInstance(Class, unsigned long);
extern id object_dispose(id);
extern void *class_getInstanceMethod(Class, SEL);
extern Class class_getSuperclass(Class);

@implementation NSObject
+ (Class)class { return self; }
+ (id)alloc { return [class_createInstance(self, 0) retain]; }
- (id)retain { refs++; return self; }
- (void)release { if (--refs == 0) [self dealloc]; }
- (void)dealloc { object_dispose(self); }
- (BOOL)isKindOfClass:(Class)c {
    for (Class k = runtimeClass; k; k = class_getSuperclass(k))
        if (k == c) return YES;
    return 0;
}
- (BOOL)respondsToSelector:(SEL)s { return class_getInstanceMethod(runtimeClass, s) != NULL; }
@end
@implementation NSView
- (id)initWithFrame:(NSRect)rect {
    frameRect = rect;
    boundsRect.size = rect.size;
    return self;
}
- (NSRect)frame { return frameRect; }
- (NSRect)bounds { return boundsRect; }
- (void)setFrameSize:(NSSize)size { frameRect.size = boundsRect.size = size; }
- (void)setBoundsOrigin:(NSPoint)origin { boundsRect.origin = origin; }
- (void)addSubview:(NSView *)view {
    assert(!child && !view->parent);
    child = [view retain];
    view->parent = self;
}
- (NSView *)superview { return parent; }
- (void)removeFromSuperview {
    if (!parent) return;
    parent->child = nil;
    parent = nil;
    [self release];
}
- (void)dealloc { [child removeFromSuperview]; [super dealloc]; }
@end
@implementation NSControl
@end
@implementation NSCell
- (void)setObjectValue:(id)object { value = object; }
@end
@implementation NSTableColumn
- (NSCell *)dataCell {
    if (!cell) cell = [NSCell alloc];
    return cell;
}
- (void)dealloc { [cell release]; [super dealloc]; }
@end
@implementation NSArray
- (id)copy { return [self retain]; }
@end

void TirolTablesUnsupported(const char *reason) {
    fprintf(stderr, "host unsupported %s\n", reason);
    exit(77);
}
