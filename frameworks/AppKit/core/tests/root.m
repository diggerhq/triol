#import <Foundation/Foundation.h>
extern id class_createInstance(Class, unsigned long);
extern id object_dispose(id);
int live;
@implementation NSObject
+ (Class)class { return self; }
+ (id)alloc {
    NSObject *obj = class_createInstance(self, 0);
    obj->refs = 1;
    live++;
    return obj;
}
- (id)init { return self; }
- (id)retain { refs++; return self; }
- (void)release { if (!--refs) [self dealloc]; }
- (void)dealloc { live--; object_dispose(self); }
@end
