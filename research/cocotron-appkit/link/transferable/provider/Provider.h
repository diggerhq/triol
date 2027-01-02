// SPDX-License-Identifier: Apache-2.0
#include <objc/NSObject.h>
@class NSString, NSData, NSDictionary;
#pragma clang assume_nonnull begin
__attribute__((swift_attr("@Sendable")))
@interface NSProgress : NSObject
+ (NSProgress *)discreteProgressWithTotalUnitCount:(long long)units
    __attribute__((swift_name("discrete(_:)")));
@property long long completedUnitCount;
@end
@interface NSError : NSObject
- (instancetype)initWithDomain:(NSString *)domain code:(long)code userInfo:(nullable NSDictionary *)info;
@property(readonly) long code;
@property(readonly) NSString *domain;
@end
typedef void (^TirolDataCallback)(NSData * _Nullable, NSError * _Nullable) __attribute__((swift_attr("@Sendable")));
@interface NSItemProvider : NSObject
- (void)registerDataRepresentationForTypeIdentifier:(NSString *)identifier
                                        visibility:(long)visibility
                                       loadHandler:(NSProgress *(^)(TirolDataCallback))handler
    __attribute__((swift_name("registerData(_:visibility:handler:)")));
- (NSProgress *)loadDataRepresentationForTypeIdentifier:(NSString *)identifier
                                      completionHandler:(TirolDataCallback)completion
    __attribute__((swift_name("loadData(_:completion:)")));
@end
#pragma clang assume_nonnull end
