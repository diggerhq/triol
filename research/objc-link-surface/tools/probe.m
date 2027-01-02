// Original probe (Tirol N01-3). Compiled for arm64-apple-macosx11 only to
// observe which runtime entry points clang itself emits for ordinary
// Objective-C. Never linked or run. No Apple code.
#include <objc/NSObject.h>

@interface TProbe : NSObject
@property (atomic, copy) id copied;
@property (atomic, strong) id strongAtomic;
@property (nonatomic, strong) id plain;
@property (nonatomic, copy) id plainCopy;
@property (atomic) struct TPair { long a, b, c; } pair;
@end

@implementation TProbe
- (instancetype)init { return [super init]; }
+ (id)make { return [[self alloc] init]; }
+ (id)fresh { return [self new]; }
- (Class)cls { return [self class]; }
- (BOOL)kinds:(id)o { return [o isKindOfClass:[TProbe class]] && [o respondsToSelector:@selector(cls)]; }
- (void)sync:(id)o { @synchronized (o) { [o self]; } }
- (long)walk:(id)collection {
  long n = 0;
  for (id x in collection) { (void)x; n++; }
  return n;
}
- (void)guarded:(id)o {
  @try { [o self]; } @catch (TProbe *p) { [p self]; } @catch (id any) { @throw; } @finally { [o self]; }
}
- (void)pool { @autoreleasepool { [TProbe make]; } }
@end
