// ARM64 guest diagnostic. A window number and visibility are not pixel evidence.
#import <AppKit/NSApplication.h>
#import <AppKit/NSWindow.h>
#include <unistd.h>

#define TRACE(message) (void)write(2, message "\n", sizeof(message))

int main(void) {
    TRACE("window: entered");
    @autoreleasepool {
        TRACE("window: pool");
        if (![NSApplication sharedApplication]) return 41;
        TRACE("window: application");
        NSWindow *window = [[NSWindow alloc]
            initWithContentRect:NSMakeRect(60, 60, 400, 240)
                      styleMask:NSTitledWindowMask
                        backing:NSBackingStoreBuffered
                          defer:YES];
        if (!window) return 42;
        TRACE("window: allocated");
        if ([window isVisible] || [window windowNumber] != -1) return 43;
        [window setTitle:@"Tirol window probe"];
        [window makeKeyAndOrderFront:nil];
        TRACE("window: ordered");
        if (![window isVisible]) return 44;
        if ([window windowNumber] <= 0) return 45;
        [window display];
        [window flushWindow];
        TRACE("window: flushed");
        [window orderOut:nil];
        if ([window isVisible]) return 46;
        [window release];
    }
    TRACE("window: finished");
    return 37;
}
