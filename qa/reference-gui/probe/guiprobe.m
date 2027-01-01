// Tirol E02 GUI probe. Original code, Apache-2.0.
//
// A background macOS app (GuiProbe.app, LSUIElement) that serves one client over a
// Unix socket, one JSON object per line each way. It launches the target app, reads
// its accessibility tree, posts input events and captures one window's pixels.
// Being its own app, it is the process macOS privacy grants (Accessibility, Post
// Events, Screen Recording) attach to, and it runs inside the user's GUI session.
//
// Coordinates are global display points, top-left origin (CoreGraphics). Pixels are
// written as raw 8-bit sRGB RGBA rows (no PNG encoder here), at the window's point
// size (nominal resolution): the harness crops the viewport and compares.
//
// Build: see ../build.sh. Usage: GuiProbe.app/Contents/MacOS/guiprobe serve SOCKET
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#include <dlfcn.h>
#include <sys/socket.h>
#include <sys/un.h>

static const int kProbeVersion = 0;
static NSMutableDictionary<NSNumber *, NSTask *> *gTasks;

static NSDictionary *fail(NSString *msg) { return @{@"ok": @NO, @"error": msg}; }

// ------------------------------------------------------------------ launch / quit

static NSDictionary *opLaunch(NSDictionary *req) {
    NSString *exe = req[@"exe"], *cwd = req[@"cwd"], *outp = req[@"stdout"], *errp = req[@"stderr"];
    if (![exe isKindOfClass:NSString.class] || ![cwd isKindOfClass:NSString.class]) return fail(@"launch needs exe and cwd");
    NSTask *t = [NSTask new];
    t.executableURL = [NSURL fileURLWithPath:exe];
    t.arguments = req[@"args"] ?: @[];
    t.environment = req[@"env"] ?: @{};
    t.currentDirectoryURL = [NSURL fileURLWithPath:cwd isDirectory:YES];
    t.standardInput = [NSFileHandle fileHandleWithNullDevice];
    for (NSString *p in @[outp, errp]) [[NSFileManager defaultManager] createFileAtPath:p contents:nil attributes:nil];
    t.standardOutput = [NSFileHandle fileHandleForWritingAtPath:outp];
    t.standardError = [NSFileHandle fileHandleForWritingAtPath:errp];
    NSError *e = nil;
    if (![t launchAndReturnError:&e]) return fail([NSString stringWithFormat:@"launch failed: %@", e.localizedDescription]);
    @synchronized (gTasks) { gTasks[@(t.processIdentifier)] = t; }
    return @{@"ok": @YES, @"pid": @(t.processIdentifier)};
}

static NSDictionary *opStatus(NSDictionary *req) {
    NSTask *t;
    @synchronized (gTasks) { t = gTasks[req[@"pid"]]; }
    if (!t) return fail(@"unknown pid");
    if (t.running) return @{@"ok": @YES, @"running": @YES};
    BOOL sig = t.terminationReason == NSTaskTerminationReasonUncaughtSignal;
    return @{@"ok": @YES, @"running": @NO,
             @"exit": sig ? NSNull.null : @(t.terminationStatus),
             @"signal": sig ? @(t.terminationStatus) : NSNull.null};
}

static NSDictionary *opQuit(NSDictionary *req) {
    pid_t pid = [req[@"pid"] intValue];
    __block BOOL sent = NO;
    dispatch_sync(dispatch_get_main_queue(), ^{
        NSRunningApplication *a = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        if (a) sent = [req[@"force"] boolValue] ? [a forceTerminate] : [a terminate];
    });
    return @{@"ok": @YES, @"sent": @(sent)};
}

static BOOL isActive(pid_t pid) {
    __block BOOL on = NO;
    dispatch_sync(dispatch_get_main_queue(), ^{
        on = [NSRunningApplication runningApplicationWithProcessIdentifier:pid].isActive;
    });
    return on;
}

// Ask for activation, then watch for up to wait_ms: since macOS 14 a request from a
// background app may be ignored, and the harness needs to know.
static NSDictionary *opActivate(NSDictionary *req) {
    pid_t pid = [req[@"pid"] intValue];
    int wait_ms = req[@"wait_ms"] ? [req[@"wait_ms"] intValue] : 1500;
    __block BOOL asked = NO;
    if (![req[@"check_only"] boolValue])
        dispatch_sync(dispatch_get_main_queue(), ^{
            NSRunningApplication *a = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
            asked = [a activateWithOptions:NSApplicationActivateAllWindows];
        });
    BOOL on = isActive(pid);
    for (int t = 0; !on && t < wait_ms; t += 50) { usleep(50000); on = isActive(pid); }
    return @{@"ok": @YES, @"activated": @(asked), @"active": @(on)};
}

// ------------------------------------------------------------------ keyboard focus (diagnostics)
// ------------------------------------------------------------------ windows

static NSDictionary *opWindows(NSDictionary *req) {
    pid_t pid = [req[@"pid"] intValue];
    CFArrayRef list = CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID);
    NSMutableArray *out = [NSMutableArray array];
    for (NSDictionary *w in (__bridge NSArray *)list) {
        if ([w[(id)kCGWindowOwnerPID] intValue] != pid) continue;
        CGRect r;
        if (!CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)w[(id)kCGWindowBounds], &r)) continue;
        [out addObject:@{@"id": w[(id)kCGWindowNumber], @"layer": w[(id)kCGWindowLayer],
                         @"bounds": @[@(r.origin.x), @(r.origin.y), @(r.size.width), @(r.size.height)]}];
    }
    if (list) CFRelease(list);
    return @{@"ok": @YES, @"windows": out};
}

// ------------------------------------------------------------------ accessibility

static id axAttr(AXUIElementRef el, CFStringRef name) {
    CFTypeRef v = NULL;
    if (AXUIElementCopyAttributeValue(el, name, &v) != kAXErrorSuccess || !v) return nil;
    return CFBridgingRelease(v);
}

static id plainValue(id v) {
    if (!v) return nil;
    if ([v isKindOfClass:NSString.class] || [v isKindOfClass:NSNumber.class]) return v;
    return nil;  // AXValue structs, elements, ranges: not part of the observation
}

static NSDictionary *axNode(AXUIElementRef el, int depth, int *budget) {
    if (depth > 40 || --(*budget) < 0) return nil;
    NSMutableDictionary *n = [NSMutableDictionary dictionary];
    NSDictionary *names = @{@"role": (id)kAXRoleAttribute, @"subrole": (id)kAXSubroleAttribute,
                            @"identifier": @"AXIdentifier", @"title": (id)kAXTitleAttribute,
                            @"description": (id)kAXDescriptionAttribute, @"enabled": (id)kAXEnabledAttribute,
                            @"focused": (id)kAXFocusedAttribute, @"value": (id)kAXValueAttribute};
    for (NSString *k in names) {
        id v = plainValue(axAttr(el, (__bridge CFStringRef)names[k]));
        if (v) n[k] = v;
    }
    CGPoint p; CGSize s;
    id pos = axAttr(el, kAXPositionAttribute), size = axAttr(el, kAXSizeAttribute);
    if (pos && size && AXValueGetValue((__bridge AXValueRef)pos, kAXValueTypeCGPoint, &p) &&
        AXValueGetValue((__bridge AXValueRef)size, kAXValueTypeCGSize, &s))
        n[@"frame"] = @[@(p.x), @(p.y), @(s.width), @(s.height)];
    NSArray *kids = axAttr(el, kAXChildrenAttribute);
    if (kids.count) {
        NSMutableArray *c = [NSMutableArray array];
        for (id k in kids) {
            NSDictionary *d = axNode((__bridge AXUIElementRef)k, depth + 1, budget);
            if (d) [c addObject:d];
        }
        n[@"children"] = c;
    }
    return n;
}

static NSDictionary *opAX(NSDictionary *req) {
    if (!AXIsProcessTrusted()) return fail(@"not trusted for Accessibility");
    AXUIElementRef app = AXUIElementCreateApplication([req[@"pid"] intValue]);
    AXUIElementSetMessagingTimeout(app, 1.0);
    NSArray *wins = axAttr(app, kAXWindowsAttribute);
    NSMutableArray *out = [NSMutableArray array];
    int budget = 5000;
    for (id w in wins) {
        NSDictionary *d = axNode((__bridge AXUIElementRef)w, 0, &budget);
        if (d) [out addObject:d];
    }
    CFRelease(app);
    if (budget < 0) return fail(@"accessibility tree over 5000 nodes");
    return @{@"ok": @YES, @"windows": out};
}

// ------------------------------------------------------------------ input

static CGEventFlags flagsFor(NSArray *mods) {
    CGEventFlags f = 0;
    for (NSString *m in mods) {
        if ([m isEqual:@"shift"]) f |= kCGEventFlagMaskShift;
        else if ([m isEqual:@"ctrl"]) f |= kCGEventFlagMaskControl;
        else if ([m isEqual:@"alt"]) f |= kCGEventFlagMaskAlternate;
        else if ([m isEqual:@"cmd"]) f |= kCGEventFlagMaskCommand;
    }
    return f;
}

static void post(CGEventRef e) { CGEventPost(kCGHIDEventTap, e); CFRelease(e); usleep(15000); }

static NSDictionary *opPointer(NSDictionary *req) {
    NSString *action = req[@"action"], *button = req[@"button"] ?: @"left";
    CGPoint p = CGPointMake([req[@"x"] doubleValue], [req[@"y"] doubleValue]);
    int count = req[@"count"] ? [req[@"count"] intValue] : 1;
    CGMouseButton b = [button isEqual:@"right"] ? kCGMouseButtonRight : [button isEqual:@"middle"] ? kCGMouseButtonCenter : kCGMouseButtonLeft;
    CGEventType down = b == kCGMouseButtonLeft ? kCGEventLeftMouseDown : b == kCGMouseButtonRight ? kCGEventRightMouseDown : kCGEventOtherMouseDown;
    CGEventType up = b == kCGMouseButtonLeft ? kCGEventLeftMouseUp : b == kCGMouseButtonRight ? kCGEventRightMouseUp : kCGEventOtherMouseUp;
    post(CGEventCreateMouseEvent(NULL, kCGEventMouseMoved, p, b));
    if ([action isEqual:@"move"]) return @{@"ok": @YES};
    for (int i = 1; i <= count; i++) {
        if ([action isEqual:@"down"] || [action isEqual:@"click"]) {
            CGEventRef e = CGEventCreateMouseEvent(NULL, down, p, b);
            CGEventSetIntegerValueField(e, kCGMouseEventClickState, i);
            post(e);
        }
        if ([action isEqual:@"up"] || [action isEqual:@"click"]) {
            CGEventRef e = CGEventCreateMouseEvent(NULL, up, p, b);
            CGEventSetIntegerValueField(e, kCGMouseEventClickState, i);
            post(e);
        }
        if (![action isEqual:@"click"]) break;
    }
    return @{@"ok": @YES};
}

static NSDictionary *opFront(NSDictionary *req) {
    pid_t pid = [req[@"pid"] intValue];
    __block NSMutableDictionary *r = [@{@"ok": @YES} mutableCopy];
    dispatch_sync(dispatch_get_main_queue(), ^{
        NSRunningApplication *f = NSWorkspace.sharedWorkspace.frontmostApplication;
        r[@"front_pid"] = @(f.processIdentifier);
        r[@"front_bundle"] = f.bundleIdentifier ?: @"";
        r[@"target_active"] = @([NSRunningApplication runningApplicationWithProcessIdentifier:pid].isActive);
    });
    AXUIElementRef sys = AXUIElementCreateSystemWide();
    CFTypeRef app = NULL;
    if (AXUIElementCopyAttributeValue(sys, kAXFocusedApplicationAttribute, &app) == kAXErrorSuccess && app) {
        pid_t fp = 0;
        AXUIElementGetPid((AXUIElementRef)app, &fp);
        r[@"ax_focused_app_pid"] = @(fp);
        CFRelease(app);
    }
    CFRelease(sys);
    AXUIElementRef t = AXUIElementCreateApplication(pid);
    CFTypeRef el = NULL;
    if (AXUIElementCopyAttributeValue(t, kAXFocusedUIElementAttribute, &el) == kAXErrorSuccess && el) {
        int budget = 50;
        NSDictionary *fd = axNode((AXUIElementRef)el, 0, &budget);
        r[@"target_focused"] = fd ? (id)fd : (id)[NSNull null];
        CFRelease(el);
    }
    CFRelease(t);
    return r;
}

// ANSI virtual key codes (Carbon HIToolbox Events.h values are public interface facts).
static int keyCode(NSString *k) {
    static NSDictionary *m;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        m = @{@"a":@0,@"s":@1,@"d":@2,@"f":@3,@"h":@4,@"g":@5,@"z":@6,@"x":@7,@"c":@8,@"v":@9,@"b":@11,
              @"q":@12,@"w":@13,@"e":@14,@"r":@15,@"y":@16,@"t":@17,@"1":@18,@"2":@19,@"3":@20,@"4":@21,
              @"6":@22,@"5":@23,@"9":@25,@"7":@26,@"8":@28,@"0":@29,@"o":@31,@"u":@32,@"i":@34,@"p":@35,
              @"l":@37,@"j":@38,@"k":@40,@"n":@45,@"m":@46,
              @"Return":@36,@"Tab":@48,@"Space":@49,@"Backspace":@51,@"Escape":@53,@"Delete":@117,
              @"Home":@115,@"End":@119,@"PageUp":@116,@"PageDown":@121,
              @"Left":@123,@"Right":@124,@"Down":@125,@"Up":@126,
              @"F1":@122,@"F2":@120,@"F3":@99,@"F4":@118,@"F5":@96,@"F6":@97,@"F7":@98,@"F8":@100,
              @"F9":@101,@"F10":@109,@"F11":@103,@"F12":@111};
    });
    NSNumber *n = m[k];
    return n ? n.intValue : -1;
}

static NSDictionary *opKey(NSDictionary *req) {
    int code = keyCode(req[@"key"]);
    if (code < 0) return fail([NSString stringWithFormat:@"unknown key %@", req[@"key"]]);
    CGEventFlags f = flagsFor(req[@"mods"]);
    for (int d = 1; d >= 0; d--) {
        CGEventRef e = CGEventCreateKeyboardEvent(NULL, (CGKeyCode)code, d);
        CGEventSetFlags(e, f);
        post(e);
    }
    return @{@"ok": @YES};
}

static NSDictionary *opText(NSDictionary *req) {
    NSString *s = req[@"text"];
    BOOL keys = [req[@"mode"] isEqual:@"keys"];
    // unicode: one key event pair per character carrying the text, independent of the layout.
    // keys: real ANSI key codes (letters, digits, space; shift for capitals), for hosts where the
    // unicode payload is dropped.
    for (NSUInteger i = 0; i < s.length;) {
        NSRange r = [s rangeOfComposedCharacterSequenceAtIndex:i];
        unichar buf[8];
        NSUInteger n = MIN(r.length, (NSUInteger)8);
        [s getCharacters:buf range:NSMakeRange(r.location, n)];
        int code = 0;
        CGEventFlags f = 0;
        if (keys) {
            NSString *ch = [s substringWithRange:r];
            NSString *lo = ch.lowercaseString;
            code = [ch isEqual:@" "] ? 49 : keyCode(lo);
            if (code < 0 || lo.length != 1) return fail([NSString stringWithFormat:@"no key for %@", ch]);
            if (![lo isEqual:ch]) f = kCGEventFlagMaskShift;
        }
        if (f) { CGEventRef e = CGEventCreateKeyboardEvent(NULL, 56, true); CGEventSetFlags(e, f); post(e); }
        for (int d = 1; d >= 0; d--) {
            CGEventRef e = CGEventCreateKeyboardEvent(NULL, (CGKeyCode)code, d);
            CGEventSetFlags(e, f);
            if (!keys) CGEventKeyboardSetUnicodeString(e, n, buf);
            post(e);
        }
        if (f) { CGEventRef e = CGEventCreateKeyboardEvent(NULL, 56, false); CGEventSetFlags(e, 0); post(e); }
        i = NSMaxRange(r);
    }
    return @{@"ok": @YES};
}

static NSDictionary *opScroll(NSDictionary *req) {
    CGPoint p = CGPointMake([req[@"x"] doubleValue], [req[@"y"] doubleValue]);
    BOOL line = ![req[@"unit"] isEqual:@"pixel"];
    post(CGEventCreateMouseEvent(NULL, kCGEventMouseMoved, p, kCGMouseButtonLeft));
    // tirol-input: positive dy moves toward the end; a CG wheel delta > 0 scrolls toward the start.
    int32_t wy = -(int32_t)llround([req[@"dy"] doubleValue]), wx = -(int32_t)llround([req[@"dx"] doubleValue]);
    CGEventRef e = CGEventCreateScrollWheelEvent(NULL, line ? kCGScrollEventUnitLine : kCGScrollEventUnitPixel, 2, wy, wx);
    CGEventSetLocation(e, p);
    post(e);
    return @{@"ok": @YES};
}

// ------------------------------------------------------------------ capture

static CGImageRef captureSCK(CGWindowID wid, CGSize points, NSString **err) API_AVAILABLE(macos(14.0)) {
    __block SCWindow *win = nil;
    __block NSError *e1 = nil;
    dispatch_semaphore_t s1 = dispatch_semaphore_create(0);
    [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES
                                                 completionHandler:^(SCShareableContent *c, NSError *e) {
        for (SCWindow *w in c.windows) if (w.windowID == wid) win = w;
        e1 = e;
        dispatch_semaphore_signal(s1);
    }];
    dispatch_semaphore_wait(s1, dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC));
    if (!win) { *err = [NSString stringWithFormat:@"window %u not shareable: %@", wid, e1.localizedDescription ?: @"not found"]; return NULL; }
    SCContentFilter *f = [[SCContentFilter alloc] initWithDesktopIndependentWindow:win];
    SCStreamConfiguration *cfg = [SCStreamConfiguration new];
    cfg.width = (size_t)points.width;
    cfg.height = (size_t)points.height;
    cfg.showsCursor = NO;
    cfg.ignoreShadowsSingleWindow = YES;
    cfg.capturesShadowsOnly = NO;
    __block CGImageRef img = NULL;
    __block NSError *e2 = nil;
    dispatch_semaphore_t s2 = dispatch_semaphore_create(0);
    [SCScreenshotManager captureImageWithFilter:f configuration:cfg completionHandler:^(CGImageRef i, NSError *e) {
        if (i) img = CGImageRetain(i);
        e2 = e;
        dispatch_semaphore_signal(s2);
    }];
    dispatch_semaphore_wait(s2, dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC));
    if (!img) *err = [NSString stringWithFormat:@"ScreenCaptureKit: %@", e2.localizedDescription ?: @"timeout"];
    return img;
}

static CGImageRef captureCG(CGWindowID wid, NSString **err) {
    // Looked up at run time: the macOS 15 SDK marks it unavailable, older systems lack SCK screenshots.
    typedef CGImageRef (*Fn)(CGRect, CGWindowListOption, CGWindowID, CGWindowImageOption);
    Fn fn = (Fn)dlsym(RTLD_DEFAULT, "CGWindowListCreateImage");
    if (!fn) { *err = @"no capture API"; return NULL; }
    CGImageRef i = fn(CGRectNull, kCGWindowListOptionIncludingWindow, wid,
                      kCGWindowImageBoundsIgnoreFraming | kCGWindowImageNominalResolution);
    if (!i) *err = @"CGWindowListCreateImage returned nothing";
    return i;
}

static NSDictionary *opCapture(NSDictionary *req) {
    CGWindowID wid = [req[@"window"] unsignedIntValue];
    NSArray *b = req[@"bounds"];
    CGSize pts = CGSizeMake([b[2] doubleValue], [b[3] doubleValue]);
    NSString *err = nil, *api;
    CGImageRef img;
    if (@available(macOS 14.0, *)) { img = captureSCK(wid, pts, &err); api = @"ScreenCaptureKit"; }
    else { img = captureCG(wid, &err); api = @"CGWindowListCreateImage"; }
    if (!img) return fail(err);
    size_t w = (size_t)pts.width, h = (size_t)pts.height;
    NSMutableData *px = [NSMutableData dataWithLength:w * h * 4];
    CGColorSpaceRef srgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef ctx = CGBitmapContextCreate(px.mutableBytes, w, h, 8, w * 4, srgb,
                                             kCGImageAlphaNoneSkipLast | kCGBitmapByteOrder32Big);
    CGContextSetInterpolationQuality(ctx, kCGInterpolationNone);
    CGContextDrawImage(ctx, CGRectMake(0, 0, w, h), img);
    CGContextRelease(ctx);
    CGColorSpaceRelease(srgb);
    size_t iw = CGImageGetWidth(img), ih = CGImageGetHeight(img);
    CGImageRelease(img);
    uint8_t *p = px.mutableBytes;
    for (size_t i = 0; i < w * h; i++) p[i * 4 + 3] = 255;
    if (![px writeToFile:req[@"path"] atomically:YES]) return fail(@"cannot write pixels");
    return @{@"ok": @YES, @"w": @(w), @"h": @(h), @"source_w": @(iw), @"source_h": @(ih), @"api": api};
}

// ------------------------------------------------------------------ server

static NSDictionary *opHello(void) {
    BOOL screen = YES;
    if (@available(macOS 10.15, *)) screen = CGPreflightScreenCaptureAccess();
    NSScreen *main = NSScreen.screens.firstObject;
    NSOperatingSystemVersion v = NSProcessInfo.processInfo.operatingSystemVersion;
    NSString *style = [NSUserDefaults.standardUserDefaults stringForKey:@"AppleInterfaceStyle"] ?: @"Light";
    return @{@"ok": @YES, @"probe_version": @(kProbeVersion), @"pid": @(getpid()),
             @"accessibility": @(AXIsProcessTrusted()), @"screen_recording": @(screen),
             @"screen": @{@"w": @(main.frame.size.width), @"h": @(main.frame.size.height),
                          @"backing_scale": @(main.backingScaleFactor)},
             @"os_version": [NSString stringWithFormat:@"%ld.%ld.%ld", (long)v.majorVersion, (long)v.minorVersion, (long)v.patchVersion],
             @"appearance": style};
}

static NSDictionary *dispatchReq(NSDictionary *req) {
    NSString *op = req[@"op"];
    if ([op isEqual:@"hello"]) return opHello();
    if ([op isEqual:@"launch"]) return opLaunch(req);
    if ([op isEqual:@"status"]) return opStatus(req);
    if ([op isEqual:@"quit"]) return opQuit(req);
    if ([op isEqual:@"activate"]) return opActivate(req);
    if ([op isEqual:@"front"]) return opFront(req);
    if ([op isEqual:@"windows"]) return opWindows(req);
    if ([op isEqual:@"ax"]) return opAX(req);
    if ([op isEqual:@"pointer"]) return opPointer(req);
    if ([op isEqual:@"key"]) return opKey(req);
    if ([op isEqual:@"text"]) return opText(req);
    if ([op isEqual:@"scroll"]) return opScroll(req);
    if ([op isEqual:@"capture"]) return opCapture(req);
    if ([op isEqual:@"bye"]) { dispatch_async(dispatch_get_main_queue(), ^{ [NSApp terminate:nil]; }); return @{@"ok": @YES}; }
    return fail([NSString stringWithFormat:@"unknown op %@", op]);
}

static void serve(NSString *path) {
    int s = socket(AF_UNIX, SOCK_STREAM, 0);
    struct sockaddr_un a = {0};
    a.sun_family = AF_UNIX;
    strlcpy(a.sun_path, path.fileSystemRepresentation, sizeof a.sun_path);
    unlink(a.sun_path);
    if (s < 0 || bind(s, (struct sockaddr *)&a, sizeof a) != 0 || listen(s, 1) != 0) { perror("guiprobe: socket"); exit(2); }
    int c = accept(s, NULL, NULL);  // exactly one client; the probe exits when it leaves
    FILE *in = fdopen(c, "r"), *out = fdopen(dup(c), "w");
    char *line = NULL; size_t cap = 0;
    while (getline(&line, &cap, in) > 0) {
        @autoreleasepool {
            NSData *d = [NSData dataWithBytes:line length:strlen(line)];
            id req = [NSJSONSerialization JSONObjectWithData:d options:0 error:nil];
            NSDictionary *rsp = [req isKindOfClass:NSDictionary.class] ? dispatchReq(req) : fail(@"bad request");
            NSData *o = [NSJSONSerialization dataWithJSONObject:rsp options:0 error:nil];
            fwrite(o.bytes, 1, o.length, out);
            fputc('\n', out);
            fflush(out);
        }
    }
    unlink(a.sun_path);
    exit(0);
}

int main(int argc, const char **argv) {
    @autoreleasepool {
        if (argc != 3 || strcmp(argv[1], "serve") != 0) { fprintf(stderr, "usage: guiprobe serve SOCKET\n"); return 2; }
        gTasks = [NSMutableDictionary dictionary];
        NSString *path = @(argv[2]);
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [NSThread detachNewThreadWithBlock:^{ serve(path); }];
        [NSApp run];
    }
    return 0;
}
