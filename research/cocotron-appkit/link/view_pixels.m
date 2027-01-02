// Draw through AppKit only. The guest compositor is checked independently.
#import <AppKit/NSApplication.h>
#import <AppKit/NSGraphicsContext.h>
#import <AppKit/NSView.h>
#import <AppKit/NSWindow.h>
#include <unistd.h>

static BOOL drew;
@interface TirolPixelView : NSView
@end

@implementation TirolPixelView
- (void)drawRect:(NSRect)dirty {
    CGContextRef ctx = [[NSGraphicsContext currentContext] CGContext];
    if (!ctx) return;
    // Default NSView coordinates start at the bottom left.
    CGContextSetRGBFillColor(ctx, 0, 0, 1, 1);
    CGContextFillRect(ctx, NSMakeRect(0, 0, 320, 200));
    CGContextSetRGBFillColor(ctx, 1, 0, 0, 1);
    CGContextFillRect(ctx, NSMakeRect(0, 137, 97, 63));
    CGContextSetRGBFillColor(ctx, 0, 1, 0, 1);
    CGContextFillRect(ctx, NSMakeRect(209, 0, 111, 41));
    drew = YES;
    static const char trace[] = "view: drew\n";
    (void)write(2, trace, sizeof(trace) - 1);
}
@end

int main(void) {
    @autoreleasepool {
        if (![NSApplication sharedApplication]) return 41;
        NSRect rect = NSMakeRect(0, 0, 320, 200);
        NSWindow *window = [[NSWindow alloc] initWithContentRect:rect
            styleMask:NSBorderlessWindowMask backing:NSBackingStoreBuffered defer:YES];
        if (!window) return 42;
        TirolPixelView *view = [[TirolPixelView alloc] initWithFrame:rect];
        if (!view) return 43;
        [window setContentView:view];
        [view release];
        [window orderFront:nil];
        if (![window isVisible]) return 44;
        [window display];
        // Avoid explicitly submitting an undrawn bitmap if layout stopped early.
        if (drew) [window flushWindow];
        [window orderOut:nil];
        [window release];
    }
    return drew ? 37 : 45;
}
