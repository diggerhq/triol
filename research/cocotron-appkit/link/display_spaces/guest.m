// SPDX-License-Identifier: Apache-2.0
// Standalone C05 client. Use the #824 AppKit profile with --cg-screen-id.
#include "display.h"
#include <CoreGraphics/CGColor.h>

@interface NSApplication
+ (id)sharedApplication;
@end
@interface NSScreen
+ (id)mainScreen;
- (id)deviceDescription;
@end
@interface NSDictionary
- (id)objectForKey:(id)key;
@end
@interface NSNumber
- (uint32_t)unsignedIntValue;
@end
typedef struct { double x, y, width, height; } Rect;
@interface NSWindow
+ (id)alloc;
- (id)initWithContentRect:(Rect)frame styleMask:(unsigned long)mask
                  backing:(unsigned long)backing defer:(_Bool)defer;
- (void)makeKeyAndOrderFront:(id)sender;
- (long)windowNumber;
- (void)release;
@end

static int checkGray(double gray, double alpha)
{
    CGColorRef c = CGColorCreateGenericGrayGamma2_2(gray, alpha);
    if (!c) return 0;
    const double *p = CGColorGetComponents(c);
    int ok = p && CGColorGetNumberOfComponents(c) == 2 &&
        __builtin_fabs(p[0] - gray) < 1e-6 && __builtin_fabs(p[1] - alpha) < 1e-6;
    CGColorRelease(c);
    return ok;
}

static int checkWindow(uint32_t cid, int64_t wid, uint64_t expected)
{
    CFNumberRef number = CFNumberCreate(NULL, kCFNumberSInt64Type, &wid);
    if (!number) return 0;
    const void *values[] = {number};
    CFArrayRef ids = CFArrayCreate(NULL, values, 1, &kCFTypeArrayCallBacks);
    CFRelease(number);
    if (!ids) return 0;
    CFArrayRef result = CGSCopySpacesForWindows(cid, 7, ids);
    CFRelease(ids);
    if (!result) return 0;
    int64_t found;
    int ok = !expected ? CFArrayGetCount(result) == 0 :
        CFArrayGetCount(result) == 1 &&
        CFNumberGetValue(CFArrayGetValueAtIndex(result, 0), kCFNumberSInt64Type, &found) &&
        (uint64_t)found == expected;
    CFRelease(result);
    return ok;
}

int main(void)
{
    @autoreleasepool {
        if (![NSApplication sharedApplication]) return 41;
        uint32_t display = CGMainDisplayID();
        id screen = [[NSScreen mainScreen] deviceDescription];
        if (!display || [[screen objectForKey:@"NSScreenNumber"] unsignedIntValue] != display)
            return 42;
        CFUUIDRef uuid = CGDisplayCreateUUIDFromDisplayID(display);
        CFUUIDRef main = CGDisplayCreateUUIDFromDisplayID(0);
        if (!uuid || !main || !CFEqual(uuid, main) ||
            CGDisplayCreateUUIDFromDisplayID(display ^ 0x80000000u)) return 43;
        CFRelease(uuid);
        CFUUIDRef again = CGDisplayCreateUUIDFromDisplayID(display);
        if (!again || !CFEqual(again, main)) return 44;
        CFRelease(again);
        CFRelease(main);
        if (!checkGray(.95, 1) || !checkGray(0, .45)) return 45;
        uint32_t cid = CGSDefaultConnectionForThread();
        uint64_t space = CGSGetActiveSpace(cid);
        if (!cid || cid != CGSMainConnectionID() || !space ||
            CGSSpaceGetType(cid, space) != 0 || CGSGetActiveSpace(0) ||
            CGSSpaceGetType(cid, 0) != UINT32_MAX) return 46;
        NSWindow *w = [[NSWindow alloc] initWithContentRect:(Rect){60,60,400,240}
                                               styleMask:1 backing:2 defer:1];
        if (!w || [w windowNumber] != -1) return 47;
        [w makeKeyAndOrderFront:(id)0];
        long number = [w windowNumber];
        if (number <= 0 || !checkWindow(cid, number, space) ||
            !checkWindow(cid, UINT32_MAX, 0)) return 48;
        [w release];
    }
    return 37;
}
