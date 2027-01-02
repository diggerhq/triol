// SPDX-License-Identifier: Apache-2.0
#import <objc/NSObject.h>
@class NSString;
@interface NSLocale : NSObject
- (nonnull instancetype)initWithLocaleIdentifier:(nonnull NSString *)identifier;
@end
