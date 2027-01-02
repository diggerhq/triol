// SPDX-License-Identifier: Apache-2.0
#import <objc/NSObject.h>
#if __has_include(<TirolSharedURL.h>)
#include <TirolSharedURL.h>
#else
#pragma clang assume_nonnull begin
@interface NSString : NSObject
- (instancetype)initWithBytes:(const void *)bytes length:(unsigned long)length
                     encoding:(unsigned long)encoding;
@end
#pragma clang assume_nonnull end
#endif

#pragma clang assume_nonnull begin
typedef NSString *NSNotificationName __attribute__((swift_wrapper(struct)));
@interface NSNotification : NSObject
@property (readonly) NSNotificationName name;
@property (readonly) NSObject * _Nullable object;
@property (readonly) NSObject * _Nullable userInfo;
@end
@interface NSNotificationCenter : NSObject
- (NSObject *)addObserverForName:(NSNotificationName)name object:(id _Nullable)sender
                           queue:(NSObject * _Nullable)queue usingBlock:(void (^)(NSNotification *))body;
- (void)removeObserver:(NSObject *)observer __attribute__((swift_name("removeObserver(_:)")));
@end
// Keep sender identity without asking Swift to bridge an Objective-C id to Any.
static inline NSObject *TirolObserve(NSNotificationCenter *center, NSNotificationName name,
                                     const void * _Nullable sender, void (^body)(NSNotification *)) {
    return [center addObserverForName:name object:(__bridge id)sender queue:0 usingBlock:body];
}
@interface NSRecursiveLock : NSObject
- (instancetype)init;
- (void)lock;
- (void)unlock;
@end
@protocol TirolDictionaryAccess
- (NSObject *)keyEnumerator;
- (NSObject * _Nullable)nextObject;
- (NSObject * _Nullable)objectForKey:(NSObject *)key;
- (const char * _Nullable)UTF8String;
@end
static inline NSObject *TirolKeys(NSObject *dict) {
    return [(id<TirolDictionaryAccess>)dict keyEnumerator];
}
static inline NSObject * _Nullable TirolNextKey(NSObject *keys) {
    return [(id<TirolDictionaryAccess>)keys nextObject];
}
static inline NSObject * _Nullable TirolValue(NSObject *dict, NSObject *key) {
    return [(id<TirolDictionaryAccess>)dict objectForKey:key];
}
static inline const char * _Nullable TirolKeyText(NSObject *key) {
    if (![key respondsToSelector:@selector(UTF8String)]) return 0;
    return [(id<TirolDictionaryAccess>)key UTF8String];
}
#pragma clang assume_nonnull end
