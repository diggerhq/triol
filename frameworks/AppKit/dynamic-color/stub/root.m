// U10-3 test root: NSObject and NSString stubs. Original.
#import <Foundation/Foundation.h>
#include <stdlib.h>
#include <string.h>
extern id class_createInstance(Class, unsigned long);
extern id object_dispose(id);
int live;
@implementation NSObject
+ (Class)class { return self; }
- (Class)class { return isa_; }
+ (id)alloc {
    NSObject *obj = class_createInstance(self, 0);
    obj->refs = 1;
    live++;
    return obj;
}
- (id)init { return self; }
- (id)retain { refs++; return self; }
- (void)release { if (!--refs) [self dealloc]; }
- (id)autorelease { return self; } // stub: no pool
- (void)dealloc { live--; object_dispose(self); }
- (BOOL)isEqual:(id)other { return self == other; }
@end

@interface TestString : NSString {
@public
    char *bytes;
}
@end
@implementation NSString
+ (id)stringWithUTF8String:(const char *)s {
    TestString *t = [TestString alloc];
    t->bytes = strdup(s);
    return t;
}
- (const char *)UTF8String { return ""; }
- (BOOL)isEqualToString:(NSString *)o { return o && strcmp([self UTF8String], [o UTF8String]) == 0; }
@end
@implementation TestString
- (const char *)UTF8String { return bytes; }
- (void)dealloc { free(bytes); [super dealloc]; }
@end
#define LITERAL_METHODS                                                                    \
    -(const char *)UTF8String { return c_string; }                                         \
    -(BOOL)isEqualToString : (NSString *)o { return o && strcmp(c_string, [o UTF8String]) == 0; } \
    -(id)retain { return self; }                                                           \
    -(void)release {}                                                                      \
    -(id)autorelease { return self; }                                                      \
    -(Class)class { return isa_; }
@implementation NSConstantString
LITERAL_METHODS
@end
@implementation NXConstantString (U103String)
LITERAL_METHODS
@end
