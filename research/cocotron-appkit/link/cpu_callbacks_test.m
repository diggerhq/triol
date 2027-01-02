// Native notification test. No Metal device or texture is involved.
#import <Foundation/Foundation.h>
#include <assert.h>

@class NotificationTest;
typedef void (^MTLDrawablePresentedHandler)(NotificationTest *);
@interface NotificationTest : NSObject {
    NSMutableArray *_handlers;
    BOOL _claimed;
    BOOL _published;
}
@end

@implementation NotificationTest
- (id)init {
    if ((self = [super init])) _handlers = [NSMutableArray new];
    return self;
}
- (void)dealloc {
    [_handlers release];
    [super dealloc];
}
- (void)publishSnapshot { _published = YES; }
- (BOOL)published { return _published; }
#include "cpu_callbacks.inc"
@end

int main(void) {
    @autoreleasepool {
        for (int success = 0; success <= 1; ++success) {
            NotificationTest *target = [NotificationTest new];
            __block int calls = 0;
            [target addPresentedHandler:^(NotificationTest *item) {
                assert([item published] == success);
                ++calls;
                [item _tirolPresentAfterCompletion:YES];
            }];
            [target addPresentedHandler:^(NotificationTest *item) { ++calls; }];
            [target _tirolPresentAfterCompletion:success];
            [target _tirolPresentAfterCompletion:!success];
            assert(calls == 2);
            assert([target published] == success);
            [target release];
        }
    }
}
