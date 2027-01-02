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
typedef NSString *NSRunLoopMode __attribute__((swift_wrapper(struct)));
@interface NSTimer : NSObject
+ (NSTimer *)timerWithTimeInterval:(double)interval repeats:(_Bool)repeats
                             block:(void (^)(NSTimer *))block
    __attribute__((swift_name("repeatingTimer(_:repeats:block:)")));
@property double tolerance;
- (void)invalidate;
@end
@interface NSRunLoop : NSObject
- (void)addTimer:(NSTimer *)timer forMode:(NSRunLoopMode)mode
    __attribute__((swift_name("add(_:forMode:)")));
@end
#pragma clang assume_nonnull end
