// SPDX-License-Identifier: Apache-2.0
#include <objc/NSObject.h>

@interface NSData : NSObject
- (nonnull instancetype)initWithBytes:(const void * _Nullable)bytes length:(unsigned long)length;
@property (readonly) unsigned long length;
@property (readonly) const void * _Nonnull bytes __attribute__((objc_returns_inner_pointer));
@end
