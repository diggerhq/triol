// Synthetic G8-style fixture: one window with every U03 control. Replays
// tests/input.tsv and prints the action/target trace and layout frames.
#import "Controls.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

extern int live;
extern NSWindow *replayWindow;
extern NSEvent *readEvent(NSUInteger *directive);
extern void dropPending(void);
extern void drainStrings(void);
extern const char *sel_getName(SEL);
extern const char *object_getClassName(id);

static NSString *S(const char *s) { return [NSString stringWithUTF8String:s]; }

@interface Recorder : U01Object
@end
@implementation Recorder
- (void)log:(SEL)a from:(NSControl *)c {
    printf("action %s tag=%ld", sel_getName(a), (long)[c tag]);
    if ([(id)c class] == [NSTextField class]) printf(" string=%s", [[c stringValue] UTF8String]);
    else if ([(id)c class] == [NSPopUpButton class])
        printf(" index=%ld title=%s", (long)[(NSPopUpButton *)c indexOfSelectedItem],
               [[(NSPopUpButton *)c titleOfSelectedItem] UTF8String]);
    else if ([(id)c class] == [NSSegmentedControl class])
        printf(" segment=%ld", (long)[(NSSegmentedControl *)c selectedSegment]);
    else if ([(id)c class] == [NSButton class]) printf(" state=%ld", (long)[(NSButton *)c state]);
    else printf(" value=%g", [c doubleValue]);
    printf("\n");
}
- (void)push:(id)s { [self log:_cmd from:s]; }
- (void)check:(id)s { [self log:_cmd from:s]; }
- (void)radio:(id)s { [self log:_cmd from:s]; }
- (void)field:(id)s { [self log:_cmd from:s]; }
- (void)slider:(id)s { [self log:_cmd from:s]; }
- (void)popup:(id)s { [self log:_cmd from:s]; }
- (void)segment:(id)s { [self log:_cmd from:s]; }
- (void)stepper:(id)s { [self log:_cmd from:s]; }
@end

@interface Host : NSWindow
@end
@implementation Host
- (void)chainAction:(id)s { printf("action chainAction: tag=%ld target=window\n", (long)[s tag]); }
- (void)mouseDown:(NSEvent *)e { (void)e; puts("window mouseDown"); }
@end

@interface Picture : U01Object
@end
@implementation Picture
- (NSSize)size { return (NSSize){32, 32}; }
@end

static NSView *views[32];
static unsigned nviews;
static id place(NSView *parent, NSView *v, double x, double y) {
    NSRect f = [v frame];
    [v setFrame:(NSRect){{x, y}, f.size}];
    [parent addSubview:v];
    [v release];
    views[nviews++] = v;
    return v;
}
static void frames(void) {
    for (unsigned i = 0; i < nviews; i++) {
        NSRect f = [views[i] frame];
        printf("frame %s %g %g %g %g\n", object_getClassName(views[i]),
               f.origin.x, f.origin.y, f.size.width, f.size.height);
    }
}

int main(void) {
    Recorder *r = [[Recorder alloc] init];
    NSWindow *w = [[Host alloc] initWithContentRect:(NSRect){{100, 100}, {480, 320}} styleMask:1 backing:2 defer:NO];
    replayWindow = w;
    NSView *root = [w contentView];

    NSButton *push = place(root, [NSButton buttonWithTitle:S("OK") target:r action:@selector(push:)], 20, 280);
    [push setTag:1];
    NSButton *off = place(root, [NSButton buttonWithTitle:S("Stop") target:r action:@selector(push:)], 120, 280);
    [off setTag:12];
    [off setEnabled:NO];
    NSButton *check = place(root, [NSButton checkboxWithTitle:S("Wrap") target:r action:@selector(check:)], 20, 250);
    [check setTag:2];
    [check setAllowsMixedState:YES];
    NSButton *left = place(root, [NSButton radioButtonWithTitle:S("Left") target:r action:@selector(radio:)], 20, 220);
    [left setTag:3];
    NSButton *right = place(root, [NSButton radioButtonWithTitle:S("Right") target:r action:@selector(radio:)], 100, 220);
    [right setTag:4];
    NSButton *toggle = place(root, [NSButton buttonWithTitle:S("Bold") target:r action:@selector(push:)], 200, 280);
    [toggle setButtonType:NSButtonTypePushOnPushOff];
    [toggle setTag:13];
    NSTextField *label = place(root, [NSTextField labelWithString:S("Name:")], 20, 190);
    [label setTag:5];
    NSTextField *field = place(root, [NSTextField textFieldWithString:S("abc")], 80, 188);
    [field setFrameSize:(NSSize){120, [field frame].size.height}];
    [field setTag:6];
    [field setTarget:r];
    [field setAction:@selector(field:)];
    NSSlider *slider = place(root, [NSSlider sliderWithValue:50 minValue:0 maxValue:100 target:r action:@selector(slider:)], 20, 150);
    [slider setFrameSize:(NSSize){221, [slider frame].size.height}];
    [slider setTag:7];
    NSPopUpButton *popup = place(root, [[NSPopUpButton alloc] initWithFrame:(NSRect){{0, 0}, {0, 0}} pullsDown:NO], 20, 110);
    [popup addItemWithTitle:S("Red")];
    [popup addItemWithTitle:S("Green")];
    [popup addItemWithTitle:S("Blue")];
    [popup sizeToFit];
    [popup setTag:8];
    [popup setTarget:r];
    [popup setAction:@selector(popup:)];
    NSSegmentedControl *seg = place(root, [[NSSegmentedControl alloc] initWithFrame:(NSRect){{0, 0}, {0, 0}}], 20, 70);
    [seg setSegmentCount:3];
    [seg setLabel:S("One") forSegment:0];
    [seg setLabel:S("Two") forSegment:1];
    [seg setLabel:S("Three") forSegment:2];
    [seg setSelectedSegment:0];
    [seg sizeToFit];
    [seg setTag:9];
    [seg setTarget:r];
    [seg setAction:@selector(segment:)];
    NSStepper *step = place(root, [[NSStepper alloc] initWithFrame:(NSRect){{0, 0}, {0, 0}}], 250, 60);
    [step setMaxValue:3];
    [step sizeToFit];
    [step setTag:10];
    [step setTarget:r];
    [step setAction:@selector(stepper:)];
    Picture *pic = [[Picture alloc] init];
    NSImageView *image = place(root, [NSImageView imageViewWithImage:pic], 300, 100);
    [pic release];
    [image setTag:11];
    NSProgressIndicator *bar = place(root, [[NSProgressIndicator alloc] initWithFrame:(NSRect){{0, 0}, {200, 0}}], 20, 30);
    [bar sizeToFit];
    [bar setIndeterminate:NO];
    [bar setDoubleValue:40];
    NSProgressIndicator *spin = place(root, [[NSProgressIndicator alloc] initWithFrame:(NSRect){{0, 0}, {0, 0}}], 300, 20);
    [spin setStyle:NSProgressIndicatorStyleSpinning];
    [spin sizeToFit];
    [spin startAnimation:nil];
    NSBox *box = place(root, [[NSBox alloc] initWithFrame:(NSRect){{0, 0}, {200, 110}}], 260, 150);
    [box setTitle:S("Options")];
    NSButton *go = place([box contentView], [NSButton buttonWithTitle:S("Go") target:nil action:@selector(chainAction:)], 10, 10);
    [go setTag:14];

    for (;;) {
        NSUInteger d;
        NSEvent *e = readEvent(&d);
        if (!e) break;
        if (d == 900) frames();
        else if (d == 901) [root display];
        else if (d) U01Unsupported("u03_directive");
        else {
            NSPoint p = [e locationInWindow];
            if ([e type] == NSEventTypeKeyDown) {
                const char *c = [[e characters] UTF8String];
                printf("key %s\n", !strcmp(c, "\r") ? "RET" : !strcmp(c, "\x7f") ? "DEL" : c);
            } else printf("%s %.0f %.0f\n", [e type] == NSEventTypeKeyDown ? "key" :
                   [e type] == NSEventTypeLeftMouseDown ? "down" :
                   [e type] == NSEventTypeLeftMouseUp ? "up" : "event", p.x, p.y);
            [w sendEvent:e];
        }
        [e release];
        dropPending();
    }
    assert([box contentView] && [[box contentView] frame].size.height == 110 - 10 - 16);
    [w release];
    [r release];
    drainStrings();
    if (live) { fprintf(stderr, "leak: %d objects\n", live); return 1; }
    return 0;
}
