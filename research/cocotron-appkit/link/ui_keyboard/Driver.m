// SPDX-License-Identifier: Apache-2.0
#import <AppKit/NSApplication.h>
#import <AppKit/NSEvent.h>
#import <AppKit/NSView.h>
#import <AppKit/NSWindow.h>
#include <unistd.h>
extern NSView *scene(int);

static int result = 41;
static int pressed;
static int cancel;
@interface KeyWindow : NSWindow
@end
@implementation KeyWindow
- (BOOL)canBecomeKeyWindow {
  return YES;
}
@end

int keyEvent(NSView *view, NSEvent *event, int down) {
  NSWindow *window = [view window];
  if (window != [NSApp keyWindow] || window != [event window] ||
      [window firstResponder] != view || [event isARepeat] ||
      [event type] != (down ? NSKeyDown : NSKeyUp)) {
    result = 42;
    [NSApp stop:nil];
    return 0;
  }
  int byte = [event.characters length] == 1
                 ? [event.characters characterAtIndex:0]
                 : 0;
#ifdef TIROL_EDITOR
  static int released;
  int code = byte == 'A' ? 0 : byte == 'd' ? 2 : byte == 8 ? 51 : -1;
  if (code < 0 || [event keyCode] != code ||
      !!([event modifierFlags] & NSShiftKeyMask) != (byte == 'A')) {
#else
  if (!byte || [event keyCode] != (byte == 'x' ? 7 : 12) ||
      !!([event modifierFlags] & NSShiftKeyMask) != (byte == 'Q')) {
#endif
    result = 49;
    [NSApp stop:nil];
    return 0;
  }
  if (down) {
    char input[] = "input ?\n";
    input[6] = byte;
    write(2, input, sizeof input - 1);
    pressed = byte;
    write(2, "key down\n", 9);
  } else {
    write(2, "key up\n", 7);
    result = pressed && byte == pressed ? 37 : 43;
#ifdef TIROL_EDITOR
    if (result == 37 && !cancel && ++released < 4)
      return byte;
#endif
    [NSApp stop:nil];
  }
  return byte;
}

int main(int argc, char **argv) {
  @autoreleasepool {
    cancel = argc > 1;
    NSApplication *app = [NSApplication sharedApplication];
    NSWindow *window =
        [[KeyWindow alloc] initWithContentRect:NSMakeRect(32, 24, 336, 224)
                                     styleMask:NSBorderlessWindowMask
                                       backing:NSBackingStoreBuffered
                                         defer:YES];
    NSView *host = scene(0);
    if (!window || !host)
      return 44;
    [window setContentView:host];
    [window makeKeyAndOrderFront:nil];
    if (![window makeFirstResponder:host])
      return 45;
    [host setNeedsDisplay:YES];
    [window display];
    [app activateIgnoringOtherApps:YES];
    if ([app keyWindow] != window)
      return 46;
    if ([window firstResponder] != host)
      return 47;
    write(2, "key ready\n", 10);
    [app run];
    [window displayIfNeeded];
    write(2, "key done\n", 9);
    [window orderOut:nil];
    [host release];
    [window release];
  }
  return result;
}
int cancelIfRequested(NSView *view) {
  if (!cancel)
    return 0;
  NSWindow *window = [view window];
  if (![window makeFirstResponder:nil] || [window firstResponder] == view ||
      ![window makeFirstResponder:view]) {
    result = 48;
    [NSApp stop:nil];
    return -1;
  }
  write(2, "focus changed\n", 14);
  return 1;
}
