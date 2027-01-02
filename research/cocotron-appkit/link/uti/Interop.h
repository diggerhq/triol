// SPDX-License-Identifier: Apache-2.0
#include <objc/NSObject.h>

#if __has_include(<TirolSharedURL.h>)
#include <TirolSharedURL.h>
#else
#pragma clang assume_nonnull begin
@interface NSString : NSObject
- (nullable instancetype)initWithBytes:(const void *)bytes length:(unsigned long)length
                             encoding:(unsigned long)encoding;
- (const char * _Nullable)UTF8String;
- (unsigned long)lengthOfBytesUsingEncoding:(unsigned long)encoding;
@end
#pragma clang assume_nonnull end
#endif

#pragma clang assume_nonnull begin

@interface UTType : NSObject
+ (nullable UTType *)typeWithIdentifier:(NSString *)identifier;
+ (nullable UTType *)typeWithMIMEType:(NSString *)mime conformingToType:(UTType *)parent;
+ (nullable UTType *)typeWithFilenameExtension:(NSString *)ext conformingToType:(UTType *)parent;
+ (nullable UTType *)exportedTypeWithIdentifier:(NSString *)identifier conformingToType:(nullable UTType *)parent;
- (NSString *)identifier;
- (nullable NSString *)preferredMIMEType;
- (BOOL)conformsToType:(UTType *)type;
@end
#pragma clang assume_nonnull end
