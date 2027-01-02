// Host stand-ins for U01 (frameworks/AppKit/core) and the ports U03 needs.
// Test configuration only; never linked into a guest.
#import "Controls.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

extern id class_createInstance(Class, unsigned long);
extern id object_dispose(id);
extern const char *object_getClassName(id);

int live;

@implementation NSObject
+ (Class)class { return self; }
+ (id)alloc {
    NSObject *obj = class_createInstance(self, 0);
    obj->refs = 1;
    live++;
    return obj;
}
- (id)init { return self; }
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-objc-isa-usage"
- (Class)class { return isa; } // host root only; Foundation supplies -class
#pragma clang diagnostic pop
- (id)retain { refs++; return self; }
- (void)release { if (!--refs) [self dealloc]; }
- (void)dealloc { live--; object_dispose(self); }
@end

// Autorelease is out of scope: the test releases strings after the run.
static NSString *pool[256];
static unsigned pooled;
@implementation NSString
+ (id)stringWithUTF8String:(const char *)s {
    NSString *o = [[self alloc] init];
    o->bytes = strdup(s);
    if (pooled == 256) abort();
    pool[pooled++] = o;
    return o;
}
- (const char *)UTF8String { return bytes; }
- (NSUInteger)length { return strlen(bytes); }
- (BOOL)isEqualToString:(NSString *)o { return !strcmp(bytes, [o UTF8String]); }
- (void)dealloc { free(bytes); [super dealloc]; }
@end
void drainStrings(void) { while (pooled) [pool[--pooled] release]; }

_Noreturn void U01Unsupported(const char *reason) {
    fflush(stdout);
    fprintf(stderr, "T0 UNSUPPORTED 0 %s\n", reason);
    exit(77);
}

@implementation U01Object
- (void)doesNotRecognizeSelector:(SEL)s { (void)s; U01Unsupported("objc_selector"); }
@end

@implementation NSEvent
- (id)initWithType:(NSUInteger)t window:(NSWindow *)w location:(NSPoint)p {
    return [self initWithType:t window:w location:p characters:nil];
}
- (id)initWithType:(NSUInteger)t window:(NSWindow *)w location:(NSPoint)p characters:(NSString *)c {
    if ((self = [super init])) {
        kind = t;
        location = p;
        target = [(id)w retain];
        chars = [c retain];
    }
    return self;
}
- (NSUInteger)type { return kind; }
- (NSPoint)locationInWindow { return location; }
- (NSWindow *)window { return target; }
- (NSString *)characters { return chars; }
- (void)dealloc { [(id)target release]; [chars release]; [super dealloc]; }
@end

@implementation NSResponder
- (NSResponder *)nextResponder { return next; }
- (void)setNextResponder:(NSResponder *)r { next = r; }
- (void)mouseDown:(NSEvent *)e { [next mouseDown:e]; }
- (void)mouseUp:(NSEvent *)e { [next mouseUp:e]; }
- (void)mouseDragged:(NSEvent *)e { [next mouseDragged:e]; }
- (void)keyDown:(NSEvent *)e { [next keyDown:e]; }
@end

static NSView *drawing;
@interface NSView ()
- (void)stubSetWindow:(NSWindow *)w;
@end
@implementation NSView
- (void)stubSetWindow:(NSWindow *)w { owner = w; }
- (id)initWithFrame:(NSRect)r {
    if ((self = [super init])) frame = r;
    return self;
}
- (void)dealloc {
    for (unsigned i = 0; i < count; i++) [children[i] release];
    [super dealloc];
}
- (NSRect)frame { return frame; }
- (NSRect)bounds { return (NSRect){{0, 0}, frame.size}; }
- (void)setFrame:(NSRect)r { frame = r; }
- (void)setFrameSize:(NSSize)s { frame.size = s; }
- (NSView *)superview { return parent; }
- (NSWindow *)window { return owner ? owner : [parent window]; }
- (void)addSubview:(NSView *)c {
    if (count == 32) U01Unsupported("appkit_subviews");
    children[count++] = [c retain];
    c->parent = self;
    [c setNextResponder:self];
}
- (unsigned)u03SubviewCount { return count; }
- (NSView *)u03SubviewAt:(unsigned)i { return children[i]; }
- (NSView *)hitTest:(NSPoint)p {
    NSRect f = frame;
    if (p.x < f.origin.x || p.y < f.origin.y || p.x >= f.origin.x + f.size.width ||
        p.y >= f.origin.y + f.size.height) return nil;
    NSPoint l = {p.x - f.origin.x, p.y - f.origin.y};
    for (unsigned i = count; i; --i) {
        NSView *hit = [children[i-1] hitTest:l];
        if (hit) return hit;
    }
    return self;
}
- (NSPoint)convertPoint:(NSPoint)p fromView:(NSView *)v {
    if (v) U01Unsupported("appkit_convert_view");
    for (NSView *a = self; a; a = a->parent) p.x -= a->frame.origin.x, p.y -= a->frame.origin.y;
    return p;
}
- (void)setNeedsDisplayInRect:(NSRect)r { (void)r; }
- (void)setNeedsDisplay:(BOOL)f { (void)f; }
- (void)drawRect:(NSRect)d { (void)d; }
- (void)display {
    NSView *saved = drawing;
    drawing = self;
    [self drawRect:[self bounds]];
    for (unsigned i = 0; i < count; i++) [children[i] display];
    drawing = saved;
}
@end

@implementation NSWindow
- (id)initWithContentRect:(NSRect)r styleMask:(NSUInteger)s backing:(NSUInteger)b defer:(BOOL)d {
    (void)s; (void)b; (void)d;
    if ((self = [super init])) {
        frame = r;
        content = [[NSView alloc] initWithFrame:(NSRect){{0, 0}, r.size}];
        [content stubSetWindow:self];
        [content setNextResponder:self];
    }
    return self;
}
- (void)dealloc { [content release]; [super dealloc]; }
- (NSRect)frame { return frame; }
- (NSView *)contentView { return content; }
- (BOOL)makeFirstResponder:(NSResponder *)r { first = r; return YES; }
- (NSResponder *)firstResponder { return first; }
- (void)sendEvent:(NSEvent *)e {
    NSUInteger t = [e type];
    if (t == NSEventTypeLeftMouseDown) {
        NSView *v = [content hitTest:[e locationInWindow]];
        if (v) [v mouseDown:e];
        else [self mouseDown:e];
    } else if (t == NSEventTypeKeyDown) {
        [(first ? first : (NSResponder *)self) keyDown:e];
    } else if (t == NSEventTypeLeftMouseUp || t == NSEventTypeLeftMouseDragged) {
        // Stray up/drag outside a tracking loop: AppKit delivers to the view
        // under the pointer; nothing in this fixture observes it.
    } else {
        U01Unsupported("appkit_event");
    }
}
@end

// ---- U03 ports ----
NSWindow *replayWindow;
static NSEvent *pending;
// Reads "v type x y [text]" lines; directives (type >= 900) are returned to the driver.
NSEvent *readEvent(NSUInteger *directive) {
    char line[512], text[256];
    int v;
    unsigned long type;
    double x, y;
    *directive = 0;
    for (;;) {
        if (!fgets(line, sizeof line, stdin)) return nil;
        if (line[0] == '#' || line[0] == '\n') continue;
        text[0] = 0;
        int n = sscanf(line, "%d %lu %lf %lf %255s", &v, &type, &x, &y, text);
        if (n < 4 || v != 0) U01Unsupported("u03_input_format");
        break;
    }
    *directive = type >= 900 ? type : 0;
    if (!strcmp(text, "RET")) strcpy(text, "\r");
    if (!strcmp(text, "DEL")) strcpy(text, "\x7f");
    NSString *c = text[0] ? [NSString stringWithUTF8String:text] : nil;
    return [[NSEvent alloc] initWithType:type window:replayWindow location:(NSPoint){x, y} characters:c];
}
NSEvent *U03NextEvent(void) {
    NSUInteger d;
    [pending release];
    pending = readEvent(&d);
    if (d) U01Unsupported("u03_directive_in_tracking");
    if (pending) printf("  %s %.0f %.0f\n", [pending type] == NSEventTypeLeftMouseUp ? "up" :
                        [pending type] == NSEventTypeLeftMouseDragged ? "drag" : "down",
                        [pending locationInWindow].x, [pending locationInWindow].y);
    return pending;
}
void dropPending(void) { [pending release]; pending = nil; }
double U03TextWidth(NSString *s) { return 7.0 * [s length]; } // STUB: fixed 7 pt advance
static const char *ops[] = {"fill", "stroke", "bezel", "text", "check", "dot", "dash", "arrows", "knob", "image"};
static const char *roles[] = {"face", "pressed", "accent", "track", "ink", "dim", "field"};
void U03Draw(U03Op op, NSRect r, U03Role role, NSString *text) {
    printf("  draw %s %s %g %g %g %g %s%s%s\n", object_getClassName(drawing), ops[op],
           r.origin.x, r.origin.y, r.size.width, r.size.height, roles[role],
           text ? " " : "", text ? [text UTF8String] : "");
}
