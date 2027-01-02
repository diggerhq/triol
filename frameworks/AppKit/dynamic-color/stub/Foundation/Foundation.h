// U10-3 test stub of the Foundation surface, same shapes as U10's test root
// at worker/U10 be094f3 (tests/Foundation/Foundation.h), reduced to what this
// module uses. Single-threaded host root, original, no SDK headers.
#include <stddef.h>
#include <stdint.h>
typedef signed char BOOL;
typedef long NSInteger;
typedef unsigned long NSUInteger;
typedef double CGFloat;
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
- (BOOL)isEqualToString:(NSString *)other;
@end

// Literal layout {isa, c_string, len}; the GCC runtime (Debian libobjc4)
// retypes every literal to NXConstantString, same layout (see root.m).
__attribute__((objc_root_class))
@interface NSConstantString {
    Class isa_;
    const char *c_string;
    unsigned int len;
}
@end
__attribute__((objc_root_class))
@interface NXConstantString {
    Class isa_;
    const char *c_string;
    unsigned int len;
}
@end
