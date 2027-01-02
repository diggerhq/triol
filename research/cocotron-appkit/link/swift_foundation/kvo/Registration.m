// SPDX-License-Identifier: Apache-2.0
#import "interop/Registration.h"
#if defined(__APPLE__)
#import <objc/NSObject.h>
@interface NSString : NSObject
+ (instancetype)stringWithUTF8String:(const char *)bytes;
@end
@interface NSObject (TirolObservation)
- (void)addObserver:(NSObject *)observer forKeyPath:(NSString *)key
            options:(NSKeyValueObservingOptions)options context:(void *)context;
- (void)removeObserver:(NSObject *)observer forKeyPath:(NSString *)key;
@end
#else
#import <Foundation/Foundation.h>
#endif

// A distinct observer per registration makes two observations of the same
// key independently removable, even on runtimes without context removal.
@interface TirolKVORegistration : NSObject {
    __weak NSObject *_subject;
    NSString *_key;
    void (^_callback)(void);
}
- (void)start:(NSObject *)object key:(NSString *)key options:(unsigned long)options
       notify:(void (^)(void))callback;
- (void)stop;
@end

@implementation TirolKVORegistration
- (void)start:(NSObject *)object key:(NSString *)key options:(unsigned long)options
       notify:(void (^)(void))callback {
    _subject = object;
    _key = key;
    _callback = callback;
    // Initial delivery can run synchronously before addObserver returns.
    [object addObserver:self forKeyPath:key options:options context:0];
}

- (void)observeValueForKeyPath:(NSString *)key ofObject:(id)object
                        change:(id)change context:(void *)context {
    void (^notify)(void);
    @synchronized (self) {
        notify = _callback;
    }
    if (notify) notify();
}

- (void)stop {
    NSObject *object;
    @synchronized (self) {
        if (!_callback) return;
        object = _subject;
        _subject = nil;
        _callback = nil;
    }
    [object removeObserver:self forKeyPath:_key];
}
@end

void *TirolKVOStart(const void *object, const char *key, unsigned long options,
                    void (^callback)(void)) {
    TirolKVORegistration *observer = [TirolKVORegistration new];
    [observer start:(__bridge NSObject *)object key:[NSString stringWithUTF8String:key]
             options:options notify:callback];
    return (__bridge_retained void *)observer;
}

void TirolKVOStop(void *registration) {
    [(__bridge TirolKVORegistration *)registration stop];
}

void TirolKVORelease(void *registration) {
    TirolKVORegistration *observer = (__bridge_transfer TirolKVORegistration *)registration;
    [observer stop];
}
