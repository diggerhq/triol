// SPDX-License-Identifier: Apache-2.0
#pragma once
@import TirolDataInterop;
@import TirolURLInterop;
#if __has_include(<StringInterop.h>)
@import TirolStringInterop;
#endif
#if __has_include(<ErrorInterop.h>)
@import TirolErrorInterop;
#endif
#if __has_include(<Bridges.h>) && __has_include(<StringInterop.h>) && __has_include(<ErrorInterop.h>)
@import TirolBridgeInterop;
#define TIROL_CODING_SHARED_BRIDGES 1
#endif

#pragma clang assume_nonnull begin
@protocol NSCoding
- (void)encodeWithCoder:(id)coder;
- (nullable instancetype)initWithCoder:(id)coder;
@end
@interface NSCoder : NSObject
- (void)encodeObject:(id)value forKey:(NSString *)key;
- (nullable id)decodeObjectOfClass:(Class)cls forKey:(NSString *)key;
- (nullable id)decodePropertyListForKey:(NSString *)key;
@end
@interface NSKeyedArchiver : NSCoder
@end
@interface NSKeyedUnarchiver : NSCoder
+ (nullable id)unarchivedObjectOfClass:(Class)cls fromData:(NSData *)data error:(NSError **)error;
@end

// Keep object graphs in Foundation. No untyped decode followed by a cast.
static inline void TCEncode(NSKeyedArchiver *a, NSObject *value, NSString *key) {
    [a encodeObject:value forKey:key];
}
static inline NSObject *_Nullable TCPropertyList(NSKeyedUnarchiver *a, NSString *key) {
    return [a decodePropertyListForKey:key];
}
static inline NSObject *_Nullable TCDecode(NSCoder *a, Class cls, NSString *key) {
    return [a decodeObjectOfClass:cls forKey:key];
}
static inline NSObject *_Nullable TCRoot(Class cls, NSData *data, _Bool *failed) {
    NSError *error = (NSError *)0;
    id obj = [NSKeyedUnarchiver unarchivedObjectOfClass:cls fromData:data error:&error];
    *failed = error != 0;
    return obj;
}

@interface NSJSONSerialization : NSObject
+ (nullable NSData *)dataWithJSONObject:(id)obj options:(unsigned long)opts error:(NSError **_Nullable)error;
+ (nullable id)JSONObjectWithData:(NSData *)data options:(unsigned long)opts error:(NSError **_Nullable)error;
@end
@interface NSNull : NSObject
+ (instancetype)null;
@end
#if !__has_include(<StringInterop.h>)
@interface NSArray : NSObject
- (unsigned long)count;
- (id)objectAtIndex:(unsigned long)index;
@end
#endif
@interface NSMutableArray : NSArray
+ (instancetype)array;
- (void)addObject:(id)value;
@end
#if !__has_include(<ErrorInterop.h>)
@interface NSDictionary : NSObject
@end
@interface NSMutableDictionary : NSDictionary
- (void)setObject:(id)value forKey:(id)key;
@end
#endif
#ifndef TIROL_CODING_SHARED_BRIDGES
@interface NSDictionary (TirolCoding)
- (NSArray *)allKeys;
- (nullable id)objectForKey:(id)key;
@end
#endif
@interface NSMutableDictionary (TirolCoding)
+ (instancetype)dictionary;
@end
@interface NSNumber (TirolCoding)
#ifndef TIROL_CODING_SHARED_BRIDGES
+ (instancetype)numberWithBool:(BOOL)value;
+ (instancetype)numberWithLongLong:(long long)value;
#endif
+ (instancetype)numberWithDouble:(double)value;
+ (instancetype)numberWithFloat:(float)value;
+ (instancetype)numberWithUnsignedLongLong:(unsigned long long)value;
- (NSString *)stringValue;
@end
@interface NSData (TirolCoding)
- (NSString *)base64EncodedStringWithOptions:(unsigned long)options;
- (nullable instancetype)initWithBase64EncodedString:(NSString *)value options:(unsigned long)options;
@end
static inline NSData *_Nullable TCJSON(NSObject *value) {
    return [NSJSONSerialization dataWithJSONObject:value options:4 error:0];
}
static inline NSObject *_Nullable TCParse(NSData *data) {
    return [NSJSONSerialization JSONObjectWithData:data options:4 error:0];
}
static inline NSObject *TCNull(void) { return [NSNull null]; }
static inline NSObject *TCArray(void) { return [NSMutableArray array]; }
static inline NSObject *TCObject(void) { return [NSMutableDictionary dictionary]; }
static inline void TCAppend(NSObject *array, NSObject *value) {
    [(NSMutableArray *)array addObject:value];
}
static inline void TCPut(NSObject *dict, NSString *key, NSObject *value) {
    [(NSMutableDictionary *)dict setObject:value forKey:key];
}
static inline NSObject *_Nullable TCKeys(NSObject *dict) {
    if (![dict isKindOfClass:[NSDictionary class]]) return 0;
    return [(NSDictionary *)dict allKeys];
}
static inline NSObject *_Nullable TCGet(NSObject *dict, NSString *key) {
    return [(NSDictionary *)dict objectForKey:key];
}
static inline long TCCount(NSObject *array) {
    if (![array isKindOfClass:[NSArray class]]) return -1;
    return (long)[(NSArray *)array count];
}
static inline NSObject *TCItem(NSObject *array, long i) {
    return [(NSArray *)array objectAtIndex:i];
}
static inline NSObject *TCBool(_Bool v) { return [NSNumber numberWithBool:v]; }
static inline NSObject *TCInt(long long v) { return [NSNumber numberWithLongLong:v]; }
static inline NSObject *TCUInt(unsigned long long v) { return [NSNumber numberWithUnsignedLongLong:v]; }
static inline NSObject *TCFloat(float v) { return [NSNumber numberWithFloat:v]; }
static inline NSObject *TCDouble(double v) { return [NSNumber numberWithDouble:v]; }
static inline NSString *TCNumberText(NSNumber *n) { return [n stringValue]; }
static inline NSString *TCBase64(NSData *data) { return [data base64EncodedStringWithOptions:0]; }
#pragma clang assume_nonnull end
#undef TIROL_CODING_SHARED_BRIDGES
