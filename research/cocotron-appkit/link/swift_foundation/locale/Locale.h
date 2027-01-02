// SPDX-License-Identifier: Apache-2.0
#import <objc/NSObject.h>
#pragma clang assume_nonnull begin
@interface NSString : NSObject
- (instancetype)initWithBytes:(const void *)bytes length:(unsigned long)length
                     encoding:(unsigned long)encoding;
@end
@interface NSLocale : NSObject
- (instancetype)initWithLocaleIdentifier:(NSString *)identifier;
@end
static inline NSString *TirolLocaleName(const char *bytes, unsigned long length) {
    return [[NSString alloc] initWithBytes:bytes length:length encoding:4];
}
#pragma clang assume_nonnull end
