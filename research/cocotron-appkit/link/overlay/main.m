// SPDX-License-Identifier: Apache-2.0
#import <AppKit/NSApplication.h>
#import <AppKit/NSEvent.h>
#import <AppKit/NSSound.h>
#import <Foundation/NSNotification.h>
#include <string.h>
#include <unistd.h>

extern int __attribute__((swiftcall)) launch(int, char **) __asm__(
    "_$s6AppKit17NSApplicationMainys5Int32VAD_SpySpys4Int8VGSgGtF");
extern void __attribute__((swiftcall))
beep(Class
     __attribute__((swift_context))) __asm__("_$sSo7NSSoundC6AppKitE4beepyyFZ");

#define MARK(x) write(2, x "\n", sizeof(x))
static int phase;
@interface Observer : NSObject
@end
@implementation Observer
- (void)will:(NSNotification *)note {
  MARK("will launch");
  phase = phase == 0 && note.object == NSApp ? 1 : -1;
}
- (void)did:(NSNotification *)note {
  MARK("did launch");
  phase = phase == 1 && note.object == NSApp ? 2 : -1;
  NSEvent *event = [NSEvent otherEventWithType:NSApplicationDefined
                                      location:NSMakePoint(0, 0)
                                 modifierFlags:0
                                     timestamp:0
                                  windowNumber:0
                                       context:nil
                                       subtype:761
                                         data1:123
                                         data2:456];
  [NSApp postEvent:event atStart:YES];
  MARK("posted");
}
- (void)update:(NSNotification *)note {
  NSEvent *e = [NSApp currentEvent];
  if (phase == 2 && note.object == NSApp && [e type] == NSApplicationDefined &&
      [e subtype] == 761 && [e data1] == 123 && [e data2] == 456) {
    MARK("event observed");
    phase = 3;
    [NSApp stop:self];
  }
}
@end

int main(int argc, char **argv) {
  @autoreleasepool {
    if (argc && !strcmp(argv[0], "/bin/kit-bell")) {
      MARK("calling beep");
      beep([NSSound class]);
      MARK("beep returned");
      return 37;
    }
    Observer *observer = [Observer new];
    NSNotificationCenter *center = [NSNotificationCenter defaultCenter];
    [center addObserver:observer
               selector:@selector(will:)
                   name:NSApplicationWillFinishLaunchingNotification
                 object:nil];
    [center addObserver:observer
               selector:@selector(did:)
                   name:NSApplicationDidFinishLaunchingNotification
                 object:nil];
    [center addObserver:observer
               selector:@selector(update:)
                   name:NSApplicationDidUpdateNotification
                 object:nil];
    MARK("calling main");
    int result = launch(argc, argv);
    MARK("main returned");
    [center removeObserver:observer];
    [observer release];
    return !result && phase == 3 ? 37 : 40;
  }
}
