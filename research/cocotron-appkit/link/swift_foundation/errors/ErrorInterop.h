// SPDX-License-Identifier: Apache-2.0
#import <objc/NSObject.h>
@class NSString;
#pragma clang assume_nonnull begin
@interface NSDictionary : NSObject
@end
@interface NSMutableDictionary : NSDictionary
- (instancetype)init;
- (void)addEntriesFromDictionary:(NSDictionary *)entries;
- (void)setObject:(id)value forKey:(id)key;
@end
@interface NSError : NSObject
- (instancetype)initWithDomain:(NSString *)domain code:(long)code userInfo:(nullable NSDictionary *)info;
@property(readonly) NSString *domain;
@property(readonly) long code;
@property(readonly, nullable) NSDictionary *userInfo;
@property(readonly) NSString *localizedDescription;
@end

@protocol TirolErrorText
- (nullable const char *)UTF8String;
- (unsigned long)lengthOfBytesUsingEncoding:(unsigned long)encoding;
@end
static inline const void * _Nullable TirolErrorBytes(NSString *value) {
    return [(id<TirolErrorText>)value UTF8String];
}
static inline unsigned long TirolErrorLength(NSString *value) {
    return [(id<TirolErrorText>)value lengthOfBytesUsingEncoding:4];
}
static inline NSError *TirolMakeError(NSString *domain, long code, NSDictionary *_Nullable existing,
        NSString *_Nullable description,
        NSString *_Nullable reason, NSString *_Nullable recovery, NSString *_Nullable help) {
    NSMutableDictionary *info = [[NSMutableDictionary alloc] init];
    if (existing) [info addEntriesFromDictionary:existing];
    if (description) [info setObject:description forKey:@"NSLocalizedDescription"];
    if (reason) [info setObject:reason forKey:@"NSLocalizedFailureReason"];
    if (recovery) [info setObject:recovery forKey:@"NSLocalizedRecoverySuggestion"];
    if (help) [info setObject:help forKey:@"NSHelpAnchor"];
    NSError *result = [[NSError alloc] initWithDomain:domain code:code userInfo:info];
#if !__has_feature(objc_arc)
    [info release];
    [result autorelease];
#endif
    return result;
}
#pragma clang assume_nonnull end
