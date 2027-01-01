// N01-3 minimal Foundation consumer (original). It declares the two
// Foundation classes it uses itself, so no Foundation header is needed;
// <objc/NSObject.h> comes from the pinned objc4 checkout at compile time.
// Links against the darling-foundation objects plus libobjc.tbd.
#include <objc/NSObject.h>
@interface NSString : NSObject
+ (id)stringWithUTF8String:(const char *)s;
- (unsigned long)length;
@end
@interface NSArray : NSObject
+ (id)arrayWithObjects:(id)first, ...;
- (unsigned long)count;
@end
int main(void) {
  NSObject *o = [[NSObject alloc] init];
  NSString *s = [NSString stringWithUTF8String:"tirol"];
  NSArray *a = [NSArray arrayWithObjects:o, s, nil];
  return ([a count] == 2 && [s length] == 5) ? 0 : 1;
}
