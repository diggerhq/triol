// SPDX-License-Identifier: Apache-2.0
#include <stdint.h>

// CGWindow.m maintains a non-owning number registry. Confine lookup and
// delegate access to the AppKit thread. TirolWindow.invalidate clears its
// delegate even if another owner keeps the platform object alive.
@interface CGWindow
+ (id)windowWithWindowNumber:(long)number;
- (id)delegate;
@end
@interface NSThread
+ (_Bool)isMainThread;
@end

__attribute__((visibility("hidden"))) int TirolMainThread(void)
{
    return [NSThread isMainThread];
}

__attribute__((visibility("hidden"))) int TirolLiveWindow(uint32_t number)
{
    CGWindow *window = [CGWindow windowWithWindowNumber:number];
    return window && [window delegate] != (id)0;
}
