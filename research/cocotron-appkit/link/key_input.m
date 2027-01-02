// Observe the actual AppKit window dispatch. The client never posts an event.
#import <AppKit/NSApplication.h>
#import <AppKit/NSEvent.h>
#import <AppKit/NSWindow.h>
#include <unistd.h>

static int result = 41;
@interface TirolKeyWindow : NSWindow
@end
@implementation TirolKeyWindow
- (void)sendEvent:(NSEvent *)event {
    if ([event type] != NSKeyDown && [event type] != NSKeyUp) {
        [super sendEvent:event];
        return;
    }
    if ([event window] != self || [event keyCode] != 12 ||
        ![[event characters] isEqualToString:@"q"] || [event isARepeat]) {
        result = 42;
    } else if ([event type] == NSKeyDown && result == 41) {
        result = 43;
        (void)write(2, "key: down\n", 10);
        return;
    } else if ([event type] == NSKeyUp && result == 43) {
        result = 37;
        (void)write(2, "key: up\n", 8);
    } else {
        result = 44;
    }
    [NSApp stop:nil];
}
@end

int main(void) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        NSWindow *window = [[TirolKeyWindow alloc]
            initWithContentRect:NSMakeRect(60, 60, 400, 240)
                      styleMask:NSTitledWindowMask backing:NSBackingStoreBuffered defer:YES];
        if (!window) return 45;
        [window makeKeyAndOrderFront:nil];
        [window display];
        [window flushWindow];
        [app activateIgnoringOtherApps:YES];
        (void)write(2, "key: run\n", 9);
        [app run];
        [window orderOut:nil];
        [window release];
    }
    return result;
}
