// SPDX-License-Identifier: Apache-2.0
#import <objc/NSObject.h>
@interface NSString : NSObject
- (nullable instancetype)initWithBytes:(nonnull const void *)bytes length:(unsigned long)length
                              encoding:(unsigned long)encoding;
@end
