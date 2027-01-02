// SPDX-License-Identifier: Apache-2.0
#import <AppKit/NSApplication.h>
#import <AppKit/NSView.h>
#import <AppKit/NSWindow.h>
#include <unistd.h>
extern NSView *scene(int);
extern void invalidate(NSView *);
extern long draws(NSView *);
int main(int argc, char **argv) {
  @autoreleasepool {
    if (![NSApplication sharedApplication])
      return 41;
    NSWindow *window =
        [[NSWindow alloc] initWithContentRect:NSMakeRect(32, 24, 336, 224)
                                    styleMask:NSBorderlessWindowMask
                                      backing:NSBackingStoreBuffered
                                        defer:YES];
    if (!window)
      return 42;
    NSView *view = scene(argc == 2);
    if (!view)
      return 43;
    [window setContentView:view];
    [window makeKeyAndOrderFront:nil];
    [view setNeedsDisplay:YES];
    [window display];
    if (draws(view) != 1)
      return 44;
#ifdef EXTRA_FLUSH
    [window flushWindow];
#endif
    invalidate(view);
    if (![view needsDisplay])
      return 45;
    write(2, "invalidated\n", 12);
    [window displayIfNeeded];
    if (draws(view) != 2)
      return 46;
    write(2, "displayed\n", 10);
    [window orderOut:nil];
    [view release];
    [window release];
  }
  return 37;
}
