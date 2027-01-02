// ARM64 guest diagnostic. A window number and visibility are not pixel evidence.
#import <AppKit/NSApplication.h>
#import <AppKit/NSWindow.h>
#include <unistd.h>
#include <string.h>

#ifdef TIROL_CHECK_SCREEN
#import <AppKit/NSScreen.h>
static BOOL matches(NSRect rect, CGFloat width, CGFloat height) {
    return rect.origin.x == 0 && rect.origin.y == 0 &&
           rect.size.width == width && rect.size.height == height;
}
#endif

#define TRACE(message) (void)write(2, message "\n", sizeof(message))

int main(int argc, char **argv) {
    TRACE("window: entered");
    @autoreleasepool {
        TRACE("window: pool");
        NSApplication *app = [NSApplication sharedApplication];
        if (!app) return 41;
        TRACE("window: application");
#ifdef TIROL_CHECK_SCREEN
        NSScreen *screen = [NSScreen mainScreen];
        if (!screen || [[NSScreen screens] count] != 1) return 47;
        if (!matches([screen frame], 400, 300) ||
            !matches([screen visibleFrame], 400, 300)) return 48;
        if ([screen backingScaleFactor] != 2 ||
            !matches([screen convertRectToBacking:[screen frame]], 800, 600)) return 49;
        TRACE("window: screen");
#endif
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
        if (argc == 2 && strcmp(argv[1], "--present") == 0) {
            [app activateIgnoringOtherApps:YES];
            TRACE("window: dispatch");
            [app run];
        }
        [window orderOut:nil];
        if ([window isVisible]) return 46;
        [window release];
    }
    TRACE("window: finished");
    return 37;
}
