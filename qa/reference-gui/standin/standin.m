// Tirol E02 stand-in GUI app. Original code, Apache-2.0.
//
// Stands in for the G8 project-owned AppKit app until G8 exists. One fixed window
// whose content area is 320 x 200 points (the input script's viewport), every
// control carrying an accessibility identifier. Deterministic on purpose: fixed
// position, no restoration, no window animation, nothing focused at launch.
//
//   name.field  text field       save    checkbox ("Save"; commits the field)
//   progress    progress bar     scroll over the window moves it by 10 % per line;
//   progress.value  label        "40 %", the bar's value as text
//   ok          button ("OK")    status  label: "Ready", then "Hello, <name>"
//
// OK prints "ok name=<name> save=<0|1> progress=<n>" on stdout and, when Save is
// ticked, writes result.txt into $TIROL_GUI_OUT (else the working directory).
#import <AppKit/AppKit.h>

static const CGFloat W = 320, H = 200;

@interface Content : NSView
@property (weak) NSProgressIndicator *progress;
@property (weak) NSTextField *percent;
@end

@implementation Content
- (BOOL)isFlipped { return YES; }
- (void)scrollWheel:(NSEvent *)e {
    // Lines only; a positive wheel delta scrolls toward the start, so it lowers progress.
    double lines = e.hasPreciseScrollingDeltas ? e.scrollingDeltaY / 10.0 : e.scrollingDeltaY;
    double v = self.progress.doubleValue - 10.0 * round(lines);
    self.progress.doubleValue = MAX(0, MIN(100, v));
    self.percent.stringValue = [NSString stringWithFormat:@"%d %%", (int)self.progress.doubleValue];
}
@end

@interface Delegate : NSObject <NSApplicationDelegate>
@property (strong) NSWindow *window;
@property (strong) NSTextField *field, *status;
@property (strong) NSButton *save;
@property (strong) NSProgressIndicator *progress;
@end

@implementation Delegate

static NSTextField *label(NSString *s, NSRect r, NSString *ident) {
    NSTextField *t = [NSTextField labelWithString:s];
    t.frame = r;
    t.identifier = ident;
    t.accessibilityIdentifier = ident;
    return t;
}

- (void)applicationDidFinishLaunching:(NSNotification *)n {
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, W, H)
                                              styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
                                                backing:NSBackingStoreBuffered defer:NO];
    w.title = @"Tirol Stand-in";
    w.restorable = NO;
    w.animationBehavior = NSWindowAnimationBehaviorNone;
    w.releasedWhenClosed = NO;
    w.accessibilityIdentifier = @"main";
    Content *c = [[Content alloc] initWithFrame:NSMakeRect(0, 0, W, H)];
    w.contentView = c;

    [c addSubview:label(@"Name", NSMakeRect(20, 22, 60, 17), @"name.label")];
    self.field = [[NSTextField alloc] initWithFrame:NSMakeRect(90, 20, 210, 22)];
    self.field.identifier = self.field.accessibilityIdentifier = @"name.field";
    self.field.placeholderString = @"";
    [c addSubview:self.field];

    self.save = [NSButton checkboxWithTitle:@"Save" target:self action:@selector(saveChanged:)];
    self.save.frame = NSMakeRect(18, 60, 100, 18);
    self.save.identifier = self.save.accessibilityIdentifier = @"save";
    [c addSubview:self.save];

    self.progress = [[NSProgressIndicator alloc] initWithFrame:NSMakeRect(20, 100, 280, 20)];
    self.progress.style = NSProgressIndicatorStyleBar;
    self.progress.indeterminate = NO;
    self.progress.minValue = 0;
    self.progress.maxValue = 100;
    self.progress.doubleValue = 40;
    self.progress.identifier = self.progress.accessibilityIdentifier = @"progress";
    [c addSubview:self.progress];
    c.progress = self.progress;
    NSTextField *pct = label(@"40 %", NSMakeRect(20, 126, 100, 17), @"progress.value");
    [c addSubview:pct];
    c.percent = pct;

    self.status = label(@"Ready", NSMakeRect(20, 160, 180, 17), @"status");
    [c addSubview:self.status];

    NSButton *ok = [NSButton buttonWithTitle:@"OK" target:self action:@selector(ok:)];
    ok.frame = NSMakeRect(220, 154, 80, 32);
    ok.identifier = ok.accessibilityIdentifier = @"ok";
    [c addSubview:ok];

    w.restorable = NO;  // nothing to save or restore between runs
    w.initialFirstResponder = nil;
    NSRect vis = NSScreen.mainScreen.visibleFrame;
    [w setFrameTopLeftPoint:NSMakePoint(NSMinX(vis) + 80, NSMaxY(vis) - 80)];
    self.window = w;
    [w makeKeyAndOrderFront:nil];
    [w makeFirstResponder:nil];
    [NSApp activateIgnoringOtherApps:YES];
    printf("ready\n");
    fflush(stdout);
}

- (void)saveChanged:(id)sender {
    [self.window makeFirstResponder:nil];  // commit the name; keeps the caret out of later captures
}

- (void)ok:(id)sender {
    [self.window makeFirstResponder:nil];
    NSString *name = self.field.stringValue;
    BOOL save = self.save.state == NSControlStateValueOn;
    self.status.stringValue = [NSString stringWithFormat:@"Hello, %@", name];
    printf("ok name=%s save=%d progress=%d\n", name.UTF8String, save ? 1 : 0, (int)self.progress.doubleValue);
    fflush(stdout);
    if (save) {
        NSString *dir = NSProcessInfo.processInfo.environment[@"TIROL_GUI_OUT"]
                        ?: NSFileManager.defaultManager.currentDirectoryPath;
        NSString *body = [NSString stringWithFormat:@"name=%@\nprogress=%d\n", name, (int)self.progress.doubleValue];
        NSError *e = nil;
        if (![body writeToFile:[dir stringByAppendingPathComponent:@"result.txt"] atomically:NO
                      encoding:NSUTF8StringEncoding error:&e])
            fprintf(stderr, "write failed: %s\n", e.localizedDescription.UTF8String);
    }
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)a { return YES; }
- (BOOL)applicationSupportsSecureRestorableState:(NSApplication *)a { return NO; }
- (void)applicationWillTerminate:(NSNotification *)n { printf("bye\n"); fflush(stdout); }
@end

int main(int argc, const char **argv) {
    @autoreleasepool {
        // No saved window state between runs, set in code (argument defaults get NSLogged).
        [NSUserDefaults.standardUserDefaults registerDefaults:@{@"NSQuitAlwaysKeepsWindows": @NO}];
        NSApplication *app = [NSApplication sharedApplication];
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
        Delegate *d = [Delegate new];
        app.delegate = d;
        [app run];
    }
    return 0;
}
