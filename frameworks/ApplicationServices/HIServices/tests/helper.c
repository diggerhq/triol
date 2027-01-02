/* Accessibility helper (test configuration only): the client side of the
 * U21 evidence. Modes:
 *   helper untrusted <pid>   every gated call must be refused
 *   helper trusted <pid>     list windows, observe, AXPress, event tap
 *   helper unsupported <n>   call a known-unimplemented symbol (must trap)
 * Prints one log line per observation; check.sh compares the log. */
#define _GNU_SOURCE
#include "HIServices.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static char *str(CFTypeRef s)
{
    static char buf[4][256];
    static int k;
    char *b = buf[k++ & 3];
    if (!s || CFGetTypeID(s) != CFStringGetTypeID() ||
        !CFStringGetCString(s, b, 256, kCFStringEncodingUTF8))
        snprintf(b, 256, "<not a string>");
    return b;
}

static char *attr(AXUIElementRef e, CFStringRef a)
{
    CFTypeRef v = 0;
    AXError err = AXUIElementCopyAttributeValue(e, a, &v);
    static char ring[4][256];
    static int k;
    char *out = ring[k++ & 3];
    if (err) {
        snprintf(out, 256, "<error %d>", err);
        return out;
    }
    snprintf(out, 256, "%s", str(v));
    CFRelease(v);
    return out;
}

static int notified;
static void onNotify(AXObserverRef o, AXUIElementRef e, CFStringRef n,
                     void *refcon)
{
    (void)o;
    notified++;
    printf("observer: %s %s title=%s\n", str(n), (char *)refcon,
           attr(e, kAXTitleAttribute));
}

static int seen;
static CGEventRef onTap(CGEventTapProxy p, CGEventType t, CGEventRef e,
                        void *refcon)
{
    (void)p;
    (void)refcon;
    if (!e) {
        printf("tap: disabled %u\n", t);
        return e;
    }
    int64_t k = CGEventGetIntegerValueField(e, kCGKeyboardEventKeycode);
    seen++;
    printf("tap: saw t=%u k=%02llx", t, (unsigned long long)k);
    if (k == 0x00) { /* kVK_ANSI_A -> kVK_ANSI_B */
        CGEventSetIntegerValueField(e, kCGKeyboardEventKeycode, 0x0b);
        printf(" rewrote k=0b");
    }
    printf("\n");
    fflush(stdout);
    return e;
}

static int untrusted(pid_t pid)
{
    printf("trusted=%d\n", AXIsProcessTrusted());
    AXUIElementRef app = AXUIElementCreateApplication(pid);
    CFTypeRef v = 0;
    printf("windows: error %d\n",
           AXUIElementCopyAttributeValue(app, kAXWindowsAttribute, &v));
    AXObserverRef o = 0;
    printf("observer: error %d\n", AXObserverCreate(pid, onNotify, &o));
    CFMachPortRef tap = CGEventTapCreate(kCGSessionEventTap,
                                         kCGHeadInsertEventTap, 0,
                                         CGEventMaskBit(kCGEventKeyDown),
                                         onTap, 0);
    printf("tap: %s\n", tap ? "created" : "refused");
    CFRelease(app);
    return v || o || tap;
}

static int trusted(pid_t pid)
{
    printf("trusted=%d\n", AXIsProcessTrusted());
    AXUIElementRef app = AXUIElementCreateApplication(pid);
    printf("app: role=%s title=%s\n", attr(app, kAXRoleAttribute),
           attr(app, kAXTitleAttribute));
    printf("app: nope=%s\n", attr(app, CFSTR("AXNope")));

    CFTypeRef wins = 0;
    if (AXUIElementCopyAttributeValue(app, kAXWindowsAttribute, &wins) ||
        CFGetTypeID(wins) != CFArrayGetTypeID())
        return 1;
    CFIndex n = CFArrayGetCount(wins);
    printf("windows: %ld\n", (long)n);
    for (CFIndex i = 0; i < n; i++)
        printf("window: %s\n",
               attr(CFArrayGetValueAtIndex(wins, i), kAXTitleAttribute));
    AXUIElementRef main = CFArrayGetValueAtIndex(wins, 0);

    AXObserverRef obs = 0;
    AXError err = AXObserverCreate(pid, onNotify, &obs);
    printf("observer: create %d add %d\n", err,
           err ? -1
               : AXObserverAddNotification(obs, main,
                                           kAXTitleChangedNotification,
                                           "main"));
    printf("observer: again %d\n",
           AXObserverAddNotification(obs, main, kAXTitleChangedNotification,
                                     "main"));

    CFTypeRef kids = 0;
    if (AXUIElementCopyAttributeValue(main, kAXChildrenAttribute, &kids))
        return 1;
    AXUIElementRef button = 0;
    for (CFIndex i = 0; i < CFArrayGetCount(kids); i++) {
        AXUIElementRef k = CFArrayGetValueAtIndex(kids, i);
        if (!strcmp(attr(k, kAXRoleAttribute), "AXButton"))
            button = k;
    }
    if (!button)
        return 1;
    CFArrayRef acts = 0;
    AXUIElementCopyActionNames(button, &acts);
    printf("button: title=%s actions=%ld first=%s\n",
           attr(button, kAXTitleAttribute), (long)CFArrayGetCount(acts),
           str(CFArrayGetValueAtIndex(acts, 0)));
    CFRelease(acts);
    printf("button: wrong action %d\n",
           AXUIElementPerformAction(main, kAXPressAction));
    printf("button: press %d\n",
           AXUIElementPerformAction(button, kAXPressAction));
    for (int i = 0; i < 100 && !notified; i++)
        HIServicesPump(50);
    printf("observer: notified %d\n", notified);
    printf("observer: remove %d again %d\n",
           AXObserverRemoveNotification(obs, main,
                                        kAXTitleChangedNotification),
           AXObserverRemoveNotification(obs, main,
                                        kAXTitleChangedNotification));
    CFRelease(kids);
    CFRelease(wins);
    CFRelease(obs);

    CFMachPortRef tap = CGEventTapCreate(
        kCGSessionEventTap, kCGHeadInsertEventTap, kCGEventTapOptionDefault,
        CGEventMaskBit(kCGEventKeyDown) | CGEventMaskBit(kCGEventKeyUp),
        onTap, 0);
    printf("tap: %s enabled=%d\n", tap ? "created" : "refused",
           tap ? CGEventTapIsEnabled(tap) : 0);
    if (!tap)
        return 1;
    for (int down = 1; down >= 0; down--) {
        CGEventRef e = CGEventCreateKeyboardEvent(0, 0x00, down);
        CGEventPost(kCGHIDEventTap, e);
        CFRelease(e);
    }
    printf("tap ready\n");
    fflush(stdout);
    /* two posted here, four injected by check.sh through the X04 stub */
    for (int i = 0; i < 400 && seen < 6; i++)
        HIServicesPump(50);
    printf("tap: seen %d\n", seen);
    CFRelease(tap);
    CFRelease(app);
    return seen != 6;
}

int main(int argc, char **argv)
{
    setvbuf(stdout, 0, _IOLBF, 0);
    if (argc != 3)
        return 2;
    int rc = 2;
    if (!strcmp(argv[1], "untrusted"))
        rc = untrusted(atoi(argv[2]));
    else if (!strcmp(argv[1], "trusted"))
        rc = trusted(atoi(argv[2]));
    else if (!strcmp(argv[1], "unsupported")) {
        AXUIElementRef e = AXUIElementCreateSystemWide();
        if (!strcmp(argv[2], "set"))
            AXUIElementSetAttributeValue(e, kAXTitleAttribute, CFSTR("x"));
        else if (!strcmp(argv[2], "forpid"))
            CGEventTapCreateForPid(1, 0, 0, 0, onTap, 0);
        printf("unsupported: returned\n");
        rc = 0;
    }
    printf("done %d\n", rc);
    return rc;
}
