// U10 test root: NSObject, NSString, NSArray and NSBundle stubs. Original.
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
- (id)autorelease { return self; } // stub: no pool, leaks by design in tests
- (void)dealloc { live--; object_dispose(self); }
- (BOOL)isEqual:(id)other { return self == other; }
@end

@interface TestString : NSString {
    char *bytes;
}
- (id)initWithBytes:(const char *)s;
@end
@implementation NSString
+ (id)stringWithUTF8String:(const char *)s {
    TestString *t = [TestString alloc];
    return [t initWithBytes:s];
}
- (const char *)UTF8String { return ""; }
- (NSUInteger)length { return strlen([self UTF8String]); }
- (BOOL)isEqualToString:(NSString *)o {
    return o && strcmp([self UTF8String], [o UTF8String]) == 0;
}
- (BOOL)isEqual:(id)o { return [self isEqualToString:o]; }
@end
@implementation TestString
- (id)initWithBytes:(const char *)s {
    bytes = strdup(s);
    return self;
}
- (const char *)UTF8String { return bytes; }
- (void)dealloc { free(bytes); [super dealloc]; }
@end
@implementation NSConstantString
- (const char *)UTF8String { return c_string; }
- (NSUInteger)length { return len; }
- (BOOL)isEqualToString:(NSString *)o { return o && strcmp(c_string, [o UTF8String]) == 0; }
- (BOOL)isEqual:(id)o { return [self isEqualToString:o]; }
- (id)retain { return self; }
- (void)release {}
- (id)autorelease { return self; }
- (Class)class { return isa_; }
@end
@implementation NXConstantString (U10String)
- (const char *)UTF8String { return c_string; }
- (NSUInteger)length { return len; }
- (BOOL)isEqualToString:(NSString *)o { return o && strcmp(c_string, [o UTF8String]) == 0; }
- (BOOL)isEqual:(id)o { return [self isEqualToString:o]; }
- (id)retain { return self; }
- (void)release {}
- (id)autorelease { return self; }
- (Class)class { return isa_; }
@end

@interface TestArray : NSArray {
    id *items;
    NSUInteger n;
}
- (id)initWith:(id *)o count:(NSUInteger)c;
@end
@implementation NSArray
+ (id)arrayWithObjects:(id *)objs count:(NSUInteger)c {
    return [[TestArray alloc] initWith:objs count:c];
}
- (NSUInteger)count { return 0; }
- (id)objectAtIndex:(NSUInteger)i { (void)i; return nil; }
@end
@implementation TestArray
- (id)initWith:(id *)o count:(NSUInteger)c {
    items = malloc(sizeof(id) * (c ? c : 1));
    memcpy(items, o, sizeof(id) * c);
    n = c;
    return self;
}
- (NSUInteger)count { return n; }
- (id)objectAtIndex:(NSUInteger)i { return i < n ? items[i] : nil; }
@end

static NSBundle *mainBundle;
static NSString *mainPath;
@implementation NSBundle
+ (NSBundle *)mainBundle {
    if (!mainBundle) mainBundle = [NSBundle alloc];
    return mainBundle;
}
+ (void)setMainResourcePath:(const char *)p {
    mainPath = p ? [NSString stringWithUTF8String:p] : nil;
}
- (NSString *)resourcePath { return mainPath; }
@end
