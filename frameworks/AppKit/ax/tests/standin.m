// The E02 stand-in app (qa/reference-gui/standin/standin.m) rebuilt on the
// stub AppKit (test configuration only): same window, controls, identifiers
// and geometry, serving its AX tree on stdin/stdout through the U11 server.
// Original code, Apache-2.0.
//
//   standin [--unlabeled] [--filled]     serve (pid 1) until quit or EOF
//   --unlabeled  negative control: the OK button loses its label ("OK")
//   --filled     the state the Mac script reaches before pressing OK:
//                name "Ada Lovelace", Save ticked, progress 50
#import <AppKit/AppKit.h>
#import "../AXServer.h"
#include <stdio.h>
#include <string.h>

static const double W = 320, H = 200;

@interface Delegate : NSObject {
@public
    NSTextField *field, *status;
    NSButton *save;
    NSProgressIndicator *progress;
}
- (void)ok:(id)sender;
- (void)saveChanged:(id)sender;
@end

@implementation Delegate
- (void)saveChanged:(id)sender { (void)sender; }
- (void)ok:(id)sender {
    (void)sender;
    char buf[300];
    snprintf(buf, sizeof buf, "Hello, %s", [[field stringValue] UTF8String]);
    [status setStringValue:[NSString stringWithUTF8String:buf]];
    fprintf(stderr, "ok name=%s save=%d progress=%d\n", [[field stringValue] UTF8String],
            [save state] ? 1 : 0, (int)[progress doubleValue]);
}
@end

static NSTextField *label(const char *s, NSRect r, const char *ident) {
    NSTextField *t = [NSTextField labelWithString:[NSString stringWithUTF8String:s]];
    [t setFrame:r];
    [t setAccessibilityIdentifier:[NSString stringWithUTF8String:ident]];
    return t;
}

static NSString *S(const char *s) { return [NSString stringWithUTF8String:s]; }

void TirolAXAfterRequest(void) { TFDrain(); }

int main(int argc, char **argv) {
    BOOL unlabeled = NO, filled = NO;
    for (int i = 1; i < argc; i++) {
        if (!strcmp(argv[i], "--unlabeled")) unlabeled = YES;
        else if (!strcmp(argv[i], "--filled")) filled = YES;
        else { fprintf(stderr, "usage: standin [--unlabeled] [--filled]\n"); return 2; }
    }
    Delegate *d = [[Delegate alloc] init];
    NSApplication *app = [[NSApplication alloc] init];
    TirolAccessibilitySetScreenHeight(1080);
    TirolAXRegisterApplication(1, app);

    // Top-left at (80, 80) on a 1080-pt screen, like setFrameTopLeftPoint: on the Mac.
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(80, 1080 - 80 - 32 - H, W, H)];
    [w setTitle:S("Tirol Stand-in")];
    [w setAccessibilityIdentifier:S("main")];
    NSView *c = [[NSFlippedView alloc] initWithFrame:NSMakeRect(0, 0, W, H)];
    [w setContentView:c];

    [c addSubview:label("Name", NSMakeRect(20, 22, 60, 17), "name.label")];
    d->field = [[NSTextField alloc] initWithFrame:NSMakeRect(90, 20, 210, 22)];
    [d->field setAccessibilityIdentifier:S("name.field")];
    [c addSubview:d->field];

    d->save = [[NSButton checkboxWithTitle:S("Save") target:d action:@selector(saveChanged:)] retain];
    [d->save setFrame:NSMakeRect(18, 60, 100, 18)];
    [d->save setAccessibilityIdentifier:S("save")];
    [c addSubview:d->save];

    d->progress = [[NSProgressIndicator alloc] initWithFrame:NSMakeRect(20, 100, 280, 20)];
    [d->progress setIndeterminate:NO];
    [d->progress setMinValue:0];
    [d->progress setMaxValue:100];
    [d->progress setDoubleValue:40];
    [d->progress setAccessibilityIdentifier:S("progress")];
    [c addSubview:d->progress];
    NSTextField *pct = label("40 %", NSMakeRect(20, 126, 100, 17), "progress.value");
    [c addSubview:pct];

    d->status = [label("Ready", NSMakeRect(20, 160, 180, 17), "status") retain];
    [c addSubview:d->status];

    NSButton *ok = [NSButton buttonWithTitle:S(unlabeled ? "" : "OK") target:d action:@selector(ok:)];
    [ok setFrame:NSMakeRect(220, 154, 80, 32)];
    [ok setAccessibilityIdentifier:S("ok")];
    [c addSubview:ok];

    if (filled) {
        [d->field setStringValue:S("Ada Lovelace")];
        [d->save setState:1];
        [d->progress setDoubleValue:50];
        [pct setStringValue:S("50 %")];
    }
    [app addWindow:w];
    [w makeKeyWindow];
    [w makeFirstResponder:nil];
    TFDrain();
    fprintf(stderr, "ready\n");
    return TirolAXServe(0, 1);
}
