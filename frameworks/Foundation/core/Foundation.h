// SPDX-License-Identifier: Apache-2.0
#pragma once
typedef unsigned long NSUInteger;
typedef long NSInteger;
typedef unsigned short unichar;
typedef _Bool BOOL;
typedef struct _NSRange { NSUInteger location, length; } NSRange;
@class NSString, NSDictionary;

// Provided by R01. Never define a second NSObject in Foundation.
@protocol NSObject
- (BOOL)isEqual:(id)other;
- (NSUInteger)hash;
- (BOOL)isKindOfClass:(Class)c;
- (BOOL)respondsToSelector:(SEL)s;
- (Class)class;
- (id)self;
- (id)retain;
- (oneway void)release;
- (id)autorelease;
- (NSString *)description;
@end
__attribute__((objc_root_class))
@interface NSObject <NSObject> {
    Class _isa;
}
+ (Class)class;
+ (instancetype)alloc;
+ (instancetype)new;
- (instancetype)init;
- (void)dealloc;
- (id)copy;
- (id)copyWithZone:(void *)zone;
@end

@interface NSString : NSObject {
    char *_utf8;
    unichar *_units;
    NSUInteger _length;
}
+ (instancetype)stringWithUTF8String:(const char *)bytes;
- (instancetype)initWithUTF8String:(const char *)bytes;
- (instancetype)initWithString:(NSString *)s;
- (NSUInteger)length;
- (unichar)characterAtIndex:(NSUInteger)i;
- (void)getCharacters:(unichar *)out range:(NSRange)r;
- (const char *)UTF8String;
- (BOOL)isEqualToString:(NSString *)s;
@end
@interface NSMutableString : NSString
- (void)appendString:(NSString *)suffix;
@end

@interface NSValue : NSObject { void *_pointer; }
+ (instancetype)valueWithPointer:(const void *)p;
- (void *)pointerValue;
@end
@interface NSNumber : NSValue { NSInteger _integer; }
+ (instancetype)numberWithInteger:(NSInteger)n;
+ (instancetype)numberWithInt:(int)n;
+ (instancetype)numberWithBool:(BOOL)n;
- (NSInteger)integerValue;
- (int)intValue;
- (BOOL)boolValue;
@end
@interface NSData : NSObject { void *_bytes; NSUInteger _length; }
+ (instancetype)dataWithBytes:(const void *)bytes length:(NSUInteger)n;
- (const void *)bytes;
- (NSUInteger)length;
@end
@interface NSDate : NSObject { double _seconds; }
- (instancetype)initWithTimeIntervalSinceReferenceDate:(double)t;
+ (instancetype)dateWithTimeIntervalSinceReferenceDate:(double)t;
- (double)timeIntervalSinceReferenceDate;
- (double)timeIntervalSince1970;
@end
@interface NSError : NSObject { NSString *_domain; NSInteger _code; NSDictionary *_info; }
+ (instancetype)errorWithDomain:(NSString *)domain code:(NSInteger)code userInfo:(NSDictionary *)info;
- (NSString *)domain;
- (NSInteger)code;
- (NSDictionary *)userInfo;
- (NSString *)localizedDescription;
@end
extern NSString *const NSLocalizedDescriptionKey;
@interface NSException : NSObject { NSString *_name, *_reason; NSDictionary *_info; }
+ (instancetype)exceptionWithName:(NSString *)name reason:(NSString *)reason userInfo:(NSDictionary *)info;
- (NSString *)name;
- (NSString *)reason;
- (NSDictionary *)userInfo;
- (void)raise;
@end
@interface NSIndexSet : NSObject { NSRange _range; }
+ (instancetype)indexSetWithIndexesInRange:(NSRange)range;
- (NSUInteger)count;
- (BOOL)containsIndex:(NSUInteger)i;
@end
@interface NSCharacterSet : NSObject { NSString *_members; }
+ (instancetype)characterSetWithCharactersInString:(NSString *)s;
- (BOOL)characterIsMember:(unichar)c;
@end
@interface NSUUID : NSObject { unsigned char _uuid[16]; }
- (instancetype)initWithUUIDBytes:(const unsigned char *)bytes;
- (void)getUUIDBytes:(unsigned char *)out;
- (NSString *)UUIDString;
@end

@interface NSArray : NSObject { id *_items; NSUInteger _count; }
+ (instancetype)array;
+ (instancetype)arrayWithObjects:(const id *)objects count:(NSUInteger)n;
- (NSUInteger)count;
- (id)objectAtIndex:(NSUInteger)i;
- (id)objectAtIndexedSubscript:(NSUInteger)i;
@end
@interface NSMutableArray : NSArray
- (void)addObject:(id)value;
- (void)removeObjectAtIndex:(NSUInteger)i;
@end
struct Entry;
@interface NSDictionary : NSObject { struct Entry *_entries; NSUInteger _count; }
+ (instancetype)dictionary;
+ (instancetype)dictionaryWithObjects:(const id *)values forKeys:(const id *)keys count:(NSUInteger)n;
- (NSUInteger)count;
- (id)objectForKey:(id)key;
- (id)objectForKeyedSubscript:(id)key;
@end
@interface NSMutableDictionary : NSDictionary
- (void)setObject:(id)value forKey:(id)key;
- (void)removeObjectForKey:(id)key;
@end
@interface NSSet : NSObject { NSMutableArray *_items; }
+ (instancetype)set;
+ (instancetype)setWithArray:(NSArray *)items;
- (NSUInteger)count;
- (BOOL)containsObject:(id)object;
@end
@interface NSMutableSet : NSSet
- (void)addObject:(id)value;
- (void)removeObject:(id)value;
@end
