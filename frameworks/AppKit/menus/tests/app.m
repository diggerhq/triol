// "Tally": an original stand-in for the G8 app's menus (no G8 binary yet).
#import "../Menus.h"
#include <stdio.h>
#include <stdlib.h>

void Trace(const char *fmt, ...);

// Independent of Menus.m: the receiver re-checks its own rule. A disabled
// item that still delivers its action is a failure of the menu code.
static void Guard(id target, id sender, SEL a) {
    if (![sender isKindOfClass:[NSMenuItem class]]) return;
    BOOL ok = [sender isEnabled];
    if ([target respondsToSelector:@selector(validateMenuItem:)])
        ok = ok && [(id<NSMenuItemValidation>)target validateMenuItem:sender];
    if (!ok) {
        (void)a;
        printf("T0 PANIC disabled_item_fired\n");
        fflush(stdout);
        exit(70);
    }
}

@interface TallyView : NSView {
    int value, undo[16], depth;
}
@end
@implementation TallyView
- (void)push { if (depth < 16) undo[depth++] = value; }
- (void)increment:(id)s { Guard(self, s, _cmd); [self push]; value++; Trace("A increment: view value=%d", value); }
- (void)addTen:(id)s { Guard(self, s, _cmd); [self push]; value += 10; Trace("A addTen: view value=%d", value); }
- (void)reset:(id)s { Guard(self, s, _cmd); [self push]; value = 0; Trace("A reset: view value=%d", value); }
- (void)undo:(id)s { Guard(self, s, _cmd); value = undo[--depth]; Trace("A undo: view value=%d", value); }
- (BOOL)validateMenuItem:(NSMenuItem *)i {
    SEL a = [i action];
    if (a == @selector(undo:)) return depth > 0;
    if (a == @selector(reset:)) return value != 0;
    return YES;
}
@end

@interface Tally : NSObject {
    NSMenu *context;
    int made;
}
@end
@implementation Tally
- (void)newDocument:(id)s {
    Guard(self, s, _cmd);
    TallyView *v = [TallyView alloc];
    [v setMenu:context];
    [NSApp addWindow:[[NSWindow alloc] initWithContentView:v]];
    Trace("A newDocument: delegate made=%d", ++made);
}
- (void)bold:(id)s { Guard(self, s, _cmd); Trace("A bold: delegate"); }
- (void)plain:(id)s { Guard(self, s, _cmd); Trace("A plain: delegate"); }
- (void)dump:(id)s { Guard(self, s, _cmd); Trace("A dump: delegate"); }
- (void)launch {
    NSMenu *bar = [[NSMenu alloc] initWithTitle:@"Main"];
    NSMenu *app = [[NSMenu alloc] initWithTitle:@"Tally"];
    NSMenu *svc = [[NSMenu alloc] initWithTitle:@"Services"];
    NSMenu *file = [[NSMenu alloc] initWithTitle:@"File"];
    NSMenu *edit = [[NSMenu alloc] initWithTitle:@"Edit"];
    NSMenu *format = [[NSMenu alloc] initWithTitle:@"Format"];
    NSMenuItem *i;

    [app addItemWithTitle:@"About Tally" action:@selector(orderFrontStandardAboutPanel:) keyEquivalent:@""];
    [app addItem:[NSMenuItem separatorItem]];
    [[app addItemWithTitle:@"Services" action:(SEL)0 keyEquivalent:@""] setSubmenu:svc];
    [app addItem:[NSMenuItem separatorItem]];
    [app addItemWithTitle:@"Hide Tally" action:@selector(hide:) keyEquivalent:@"h"];
    [app addItemWithTitle:@"Quit Tally" action:@selector(terminate:) keyEquivalent:@"q"];

    [file addItemWithTitle:@"New" action:@selector(newDocument:) keyEquivalent:@"n"];
    [file addItemWithTitle:@"Open Recent" action:(SEL)0 keyEquivalent:@""];
    [file addItemWithTitle:@"Close" action:@selector(performClose:) keyEquivalent:@"w"];
    [[file addItemWithTitle:@"Dump" action:@selector(dump:) keyEquivalent:@"d"] setHidden:YES];

    [edit addItemWithTitle:@"Undo" action:@selector(undo:) keyEquivalent:@"z"];
    [edit addItem:[NSMenuItem separatorItem]];
    [edit addItemWithTitle:@"Add One" action:@selector(increment:) keyEquivalent:@"k"];
    [edit addItemWithTitle:@"Reset" action:@selector(reset:) keyEquivalent:@"K"];
    i = [edit addItemWithTitle:@"Add Ten" action:@selector(addTen:) keyEquivalent:@"k"];
    [i setKeyEquivalentModifierMask:NSEventModifierFlagCommand | NSEventModifierFlagOption];

    [format setAutoenablesItems:NO];
    i = [format addItemWithTitle:@"Bold" action:@selector(bold:) keyEquivalent:@"b"];
    [i setTarget:self];
    [i setEnabled:NO];
    [[format addItemWithTitle:@"Plain" action:@selector(plain:) keyEquivalent:@"p"] setTarget:self];

    NSMenu *tops[4] = {app, file, edit, format};
    for (int k = 0; k < 4; k++) {
        [[bar addItemWithTitle:@"" action:(SEL)0 keyEquivalent:@""] setSubmenu:tops[k]];
        [tops[k] release];
    }

    context = [[NSMenu alloc] initWithTitle:@""];
    [context addItemWithTitle:@"Add One" action:@selector(increment:) keyEquivalent:@""];
    [context addItemWithTitle:@"Reset" action:@selector(reset:) keyEquivalent:@""];
    [context addItem:[NSMenuItem separatorItem]];
    [context addItemWithTitle:@"Undo" action:@selector(undo:) keyEquivalent:@""];

    [NSApp setServicesMenu:svc];
    [svc release];
    [NSApp setMainMenu:bar];
}
@end

void AppLaunch(void) {
    [NSApplication sharedApplication];
    Tally *t = [[Tally alloc] init];
    [NSApp setDelegate:t];
    [t launch];
}
