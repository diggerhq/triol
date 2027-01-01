// AXUIElement client and NSAccessibility unit checks on the stub AppKit
// (test configuration only). Original code, Apache-2.0.
//   client          run all checks; prints one line per check, exit 0 when all pass
//   client trap     calls an unimplemented entry point (expects T0 UNSUPPORTED, exit 77)
#import <AppKit/AppKit.h>
#import "../AXUIElement.h"
#include <stdio.h>
#include <string.h>

static int failures;
#define CHECK(name, cond)                                                   \
    do {                                                                    \
        int ok_ = (cond);                                                   \
        printf("%s %s\n", ok_ ? "PASS" : "FAIL", name);                     \
        if (!ok_) failures++;                                               \
    } while (0)

static NSString *S(const char *s) { return [NSString stringWithUTF8String:s]; }

static id copy(AXUIElementRef e, const char *attr, AXError *err) {
    CFTypeRef v = 0;
    *err = AXUIElementCopyAttributeValue(e, TIROL_AXSTR(attr), &v);
    return (id)v;
}

static BOOL strAttr(AXUIElementRef e, const char *attr, const char *want) {
    AXError err;
    id v = copy(e, attr, &err);
    BOOL ok = !err && [v isKindOfClass:[NSString class]] && !strcmp([v UTF8String], want);
    [v release];
    return ok;
}

static AXError errOf(AXUIElementRef e, const char *attr) {
    AXError err;
    [copy(e, attr, &err) release];
    return err;
}

static double numAttr(AXUIElementRef e, const char *attr) {
    AXError err;
    id v = copy(e, attr, &err);
    double d = err ? -999 : [v doubleValue];
    [v release];
    return d;
}

// Child element by identifier, +1.
static AXUIElementRef child(AXUIElementRef parent, const char *attr, const char *ident) {
    AXError err;
    NSArray *kids = copy(parent, attr, &err);
    AXUIElementRef hit = 0;
    for (NSUInteger i = 0; i < [kids count] && !hit; i++)
        if (strAttr((AXUIElementRef)[kids objectAtIndex:i], "AXIdentifier", ident))
            hit = (AXUIElementRef)[[kids objectAtIndex:i] retain];
    [kids release];
    return hit;
}

static int hits;
@interface Target : NSObject
- (void)hit:(id)sender;
@end
@implementation Target
- (void)hit:(id)sender { (void)sender; hits++; }
@end

int main(int argc, char **argv) {
    if (argc == 2 && !strcmp(argv[1], "trap")) {
        AXUIElementSetAttributeValue(AXUIElementCreateApplication(7), kAXValueAttribute, 0);
        return 0; // not reached
    }
    TirolAccessibilitySetScreenHeight(1000);
    AXUIElementRef ghost = AXUIElementCreateApplication(99);
    CHECK("trusted", AXIsProcessTrusted() == 1);
    CHECK("unregistered pid cannot complete", errOf(ghost, "AXRole") == kAXErrorCannotComplete);

    Target *t = [[Target alloc] init];
    NSApplication *app = [[NSApplication alloc] init];
    TirolAXRegisterApplication(7, app);
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(100, 500, 300, 200)];
    [w setTitle:S("Win")];
    [w setAccessibilityIdentifier:S("w")];
    NSView *content = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 300, 200)]; // not flipped
    [w setContentView:content];
    NSView *box = [[NSView alloc] initWithFrame:NSMakeRect(10, 20, 200, 100)];
    [content addSubview:box];
    NSButton *go = [NSButton buttonWithTitle:S("Go") target:t action:@selector(hit:)];
    [go setFrame:NSMakeRect(5, 6, 50, 20)];
    [go setAccessibilityIdentifier:S("go")];
    [box addSubview:go];
    NSButton *tick = [NSButton checkboxWithTitle:S("Tick") target:t action:@selector(hit:)];
    [tick setAccessibilityIdentifier:S("tick")];
    [content addSubview:tick];
    NSButton *off = [NSButton buttonWithTitle:S("Off") target:t action:@selector(hit:)];
    [off setEnabled:NO];
    [off setAccessibilityIdentifier:S("off")];
    [content addSubview:off];
    NSTextField *txt = [NSTextField labelWithString:S("hello")];
    [txt setAccessibilityIdentifier:S("txt")];
    [content addSubview:txt];
    NSTextField *hid = [NSTextField labelWithString:S("hidden")];
    [hid setHidden:YES];
    [content addSubview:hid];
    NSProgressIndicator *bar = [[[NSProgressIndicator alloc] initWithFrame:NSMakeRect(0, 0, 10, 10)] autorelease];
    [bar setAccessibilityIdentifier:S("bar")];
    [content addSubview:bar];
    NSButton *gone = [NSButton buttonWithTitle:S("Gone") target:t action:@selector(hit:)];
    [gone setAccessibilityIdentifier:S("gone")];
    [content addSubview:gone];
    [app addWindow:w];
    TFDrain();

    AXUIElementRef ax = AXUIElementCreateApplication(7);
    CHECK("application role", strAttr(ax, "AXRole", "AXApplication"));
    AXError err;
    long n = -1;
    CHECK("window count", AXUIElementGetAttributeValueCount(ax, kAXWindowsAttribute, &n) == 0 && n == 1);
    AXUIElementRef win = child(ax, "AXWindows", "w");
    CHECK("window by identifier", win != 0);
    CHECK("window title", strAttr(win, "AXTitle", "Win"));
    CHECK("window has no AXEnabled", errOf(win, "AXEnabled") == kAXErrorAttributeUnsupported);
    CHECK("window not focused until key", numAttr(win, "AXFocused") == 0);
    [w makeKeyWindow];
    CHECK("key window focused", numAttr(win, "AXFocused") == 1);
    // flattened box + tick, off, txt, bar, gone + 4 chrome; hidden label skipped
    CHECK("children flattened, hidden skipped",
          AXUIElementGetAttributeValueCount(win, kAXChildrenAttribute, &n) == 0 && n == 6 + 4);

    AXUIElementRef goEl = child(win, "AXChildren", "go");
    CHECK("button promoted through plain container", goEl != 0);
    CHECK("button role and title", strAttr(goEl, "AXRole", "AXButton") && strAttr(goEl, "AXTitle", "Go"));
    CHECK("button has no value", errOf(goEl, "AXValue") == kAXErrorNoValue);
    CHECK("unknown attribute unsupported", errOf(goEl, "AXBogus") == kAXErrorAttributeUnsupported);
    CFTypeRef junk;
    CHECK("null out is illegal", AXUIElementCopyAttributeValue(goEl, kAXRoleAttribute, 0) == kAXErrorIllegalArgument);
    CHECK("null element is illegal", AXUIElementCopyAttributeValue(0, kAXRoleAttribute, &junk) == kAXErrorIllegalArgument);

    // Frame: window content at (100,500) bottom-left; box at (10,20); go at (5,6) size 50x20.
    // Cocoa y = 500+20+6 = 526, top-left y = 1000 - 526 - 20 = 454.
    id pos = copy(goEl, "AXPosition", &err), size = copy(goEl, "AXSize", &err);
    CGPoint p = {0, 0};
    CGSize s = {0, 0};
    CGRect r;
    CHECK("position is a CGPoint AXValue", AXValueGetType((AXValueRef)pos) == kAXValueTypeCGPoint &&
                                               AXValueGetValue((AXValueRef)pos, kAXValueTypeCGPoint, &p));
    CHECK("wrong AXValue type refused", !AXValueGetValue((AXValueRef)pos, kAXValueTypeCGRect, &r));
    AXValueGetValue((AXValueRef)size, kAXValueTypeCGSize, &s);
    CHECK("frame in top-left screen points", p.x == 115 && p.y == 454 && s.width == 50 && s.height == 20);
    [pos release];
    [size release];

    id parent = copy(goEl, "AXParent", &err);
    CHECK("control parent is the window", parent && strAttr((AXUIElementRef)parent, "AXIdentifier", "w"));
    [parent release];
    parent = copy(win, "AXParent", &err);
    CHECK("window parent is the application", parent && strAttr((AXUIElementRef)parent, "AXRole", "AXApplication"));
    [parent release];

    CFArrayRef acts = 0;
    CHECK("button lists AXPress", AXUIElementCopyActionNames(goEl, &acts) == 0 && [(NSArray *)acts count] == 1);
    [(id)acts release];
    CHECK("press performs the action", AXUIElementPerformAction(goEl, kAXPressAction) == 0 && hits == 1);
    CHECK("unknown action unsupported", AXUIElementPerformAction(goEl, TIROL_AXSTR("AXShowMenu")) == kAXErrorActionUnsupported);

    AXUIElementRef tickEl = child(win, "AXChildren", "tick");
    CHECK("checkbox role", strAttr(tickEl, "AXRole", "AXCheckBox") && numAttr(tickEl, "AXValue") == 0);
    AXUIElementPerformAction(tickEl, kAXPressAction);
    CHECK("press toggles checkbox value", numAttr(tickEl, "AXValue") == 1 && hits == 2);

    AXUIElementRef offEl = child(win, "AXChildren", "off");
    CHECK("disabled reads enabled=false", numAttr(offEl, "AXEnabled") == 0);
    CHECK("press on disabled cannot complete", AXUIElementPerformAction(offEl, kAXPressAction) == kAXErrorCannotComplete && hits == 2);

    AXUIElementRef txtEl = child(win, "AXChildren", "txt");
    CHECK("label is static text with value", strAttr(txtEl, "AXRole", "AXStaticText") && strAttr(txtEl, "AXValue", "hello"));
    CHECK("press on static text unsupported", AXUIElementPerformAction(txtEl, kAXPressAction) == kAXErrorActionUnsupported);

    AXUIElementRef barEl = child(win, "AXChildren", "bar");
    CHECK("indeterminate progress has no value", barEl && errOf(barEl, "AXValue") == kAXErrorNoValue);
    [bar setIndeterminate:NO];
    [bar setDoubleValue:25];
    CHECK("progress value is a fraction", numAttr(barEl, "AXValue") == 0.25);
    CHECK("progress has no AXEnabled", errOf(barEl, "AXEnabled") == kAXErrorAttributeUnsupported);

    [go setAccessibilityLabel:S("Start the run")];
    CHECK("label override is AXDescription", strAttr(goEl, "AXDescription", "Start the run"));
    [box setAccessibilityElement:YES];
    AXUIElementRef boxEl = (AXUIElementRef)[[(NSArray *)copy(win, "AXChildren", &err) autorelease] objectAtIndex:0];
    CHECK("element container is an AXGroup holding its child",
          strAttr(boxEl, "AXRole", "AXGroup") && child(boxEl, "AXChildren", "go") != 0);

    AXUIElementRef goneEl = child(win, "AXChildren", "gone");
    CHECK("element live before removal", strAttr(goneEl, "AXRole", "AXButton"));
    [gone removeFromSuperview]; // last reference: deallocated, forgotten
    TFDrain();
    CHECK("removed view reports invalid element", errOf(goneEl, "AXRole") == kAXErrorInvalidUIElement);
    CHECK("press on removed view reports invalid element",
          AXUIElementPerformAction(goneEl, kAXPressAction) == kAXErrorInvalidUIElement);

    TFDrain();
    int before = TFLive;
    for (int i = 0; i < 50; i++) {
        id v = copy(win, "AXChildren", &err);
        [v release];
        TFDrain();
    }
    CHECK("copies balance (no leak)", TFLive == before);

    printf("%s %d failure(s)\n", failures ? "FAIL" : "PASS", failures);
    return failures ? 1 : 0;
}
