// SPDX-License-Identifier: Apache-2.0
#import <objc/NSObject.h>
#import <objc/runtime.h>

extern int probe(NSObject *, NSObject *, NSObject *, SEL, long);
@interface Key : NSObject {
@public
  unsigned long value;
}
@end
@implementation Key
- (BOOL)isEqual:(id)other {
  return [other isKindOfClass:[Key class]] && ((Key *)other)->value == value;
}
- (NSUInteger)hash {
  return value;
}
@end

int main(void) {
  Key *a = [Key new], *b = [Key new], *c = [Key new];
  a->value = b->value = 73;
  c->value = 74;
  int rc = probe(a, b, c, @selector(isEqual:), 42);
  if (rc == 37)
    rc = probe(a, b, c, @selector(isEqual:), -1);
  [a release];
  [b release];
  [c release];
  return rc;
}
